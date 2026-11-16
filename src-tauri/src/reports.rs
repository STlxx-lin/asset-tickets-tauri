//! 报表中心：全部为**只读统计**，不改库、不碰素材盘。
//!
//! 三个维度（与用户确认的统计口径一致）：
//!   1. 工单量与状态分布：按产线 / 状态 / 月份计数；
//!   2. 各环节耗时：用操作日志的时间戳推导每个节点的平均停留时长与中位数，找瓶颈；
//!   3. 人员产出：按日志里的执行人统计完成量与涉及的工单数。

use std::collections::HashMap;

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use sqlx::MySqlPool;

type Str = String;

/// 查询范围：产线 + 日期（含端点，`YYYY-MM-DD`）。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ReportScope {
    #[serde(default)]
    pub departments: Vec<Str>,
    pub start: Str,
    pub end: Str,
}

/// 一个计数项。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CountItem {
    pub label: Str,
    pub count: i64,
    /// 占比（0–100，保留一位小数）
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderTotals {
    pub total: i64,
    pub by_department: Vec<CountItem>,
    pub by_status: Vec<CountItem>,
    pub by_month: Vec<CountItem>,
}

impl OrderTotals {
    pub fn empty() -> Self {
        Self {
            total: 0,
            by_department: Vec::new(),
            by_status: Vec::new(),
            by_month: Vec::new(),
        }
    }
}

/// 环节耗时。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StageDuration {
    pub stage: Str,
    /// 参与统计的工单日志条数
    pub samples: usize,
    /// 平均小时数
    pub avg_hours: f64,
    /// 中位小时数（抗极端值）
    pub median_hours: f64,
    pub min_hours: f64,
    pub max_hours: f64,
}

/// 人员产出。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PersonOutput {
    pub name: Str,
    pub role: Str,
    /// 完成类动作的次数
    pub actions: i64,
    /// 涉及的不同工单数
    pub orders: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportOverview {
    pub scope: ReportScope,
    pub totals: OrderTotals,
    pub stages: Vec<StageDuration>,
    pub people: Vec<PersonOutput>,
}

/// 日志里哪些动作算"一个环节结束"。
pub const STAGE_ACTIONS: [&str; 7] = [
    "上传素材",
    "分发图片",
    "分发视频",
    "美工领取素材",
    "剪辑领取素材",
    "提交视频后期审核",
    "后期已完成",
];

/// 只统计"完成/推进"类动作，避免把驳回、查看也计入产出。
fn is_output_action(action: &str) -> bool {
    matches!(
        action,
        "上传素材"
            | "分发图片"
            | "分发视频"
            | "运营领取素材"
            | "销售领取素材"
            | "美工领取素材"
            | "剪辑领取素材"
            | "提交视频后期审核"
            | "视频审核通过"
            | "视频后期审核通过"
            | "美工后期审批通过"
            | "剪辑分发运营"
            | "剪辑分发销售"
            | "美工分发运营"
            | "美工分发销售"
            | "添加产品信息"
    )
}

/// 计算占比（处理空集合与极小数）。
// 占比统计：工单量为小整数，转 `f64` 只用于展示一位小数百分比
#[allow(clippy::cast_precision_loss)]
pub fn percent(part: i64, total: i64) -> f64 {
    if total <= 0 {
        return 0.0;
    }
    ((part as f64) * 1000.0 / (total as f64)).round() / 10.0
}

fn sorted_items(mut counts: HashMap<Str, i64>, total: i64) -> Vec<CountItem> {
    let mut items: Vec<CountItem> = counts
        .drain()
        .map(|(label, count)| CountItem {
            label,
            count,
            percent: percent(count, total),
        })
        .collect();
    items.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
    items
}

/// 从 (工单, 状态, 产线, 创建时间) 聚合出总数与三张分布表。
pub fn totals_from_rows(rows: &[(Str, Str, Str, Str)]) -> OrderTotals {
    let total = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    let mut by_department: HashMap<Str, i64> = HashMap::new();
    let mut by_status: HashMap<Str, i64> = HashMap::new();
    let mut by_month: HashMap<Str, i64> = HashMap::new();
    for (_, status, department, created) in rows {
        *by_department.entry(department.clone()).or_default() += 1;
        let status_key = if status.trim().is_empty() {
            String::from("未设置")
        } else {
            status.clone()
        };
        *by_status.entry(status_key).or_default() += 1;
        let month = if created.len() >= 7 {
            created[..7].to_string()
        } else {
            String::from("未知")
        };
        *by_month.entry(month).or_default() += 1;
    }
    let mut months = sorted_items(by_month, total);
    // 月份按时间正序，便于看趋势
    months.sort_by(|a, b| a.label.cmp(&b.label));
    OrderTotals {
        total,
        by_department: sorted_items(by_department, total),
        by_status: sorted_items(by_status, total),
        by_month: months,
    }
}

fn parse_time(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M:%S").ok()
}

/// 一条日志：(工单ID, 动作, 时间)。
pub type LogRow = (Str, Str, Str);

/// 由日志推导各环节耗时：同一工单同一环节的多条记录取**最早**一条（首次到达）。
/// 时长 = 环节动作时间 − 该工单创建时间，单位小时。
// 环节耗时统计：分钟数与样本数均为小整数，转 `f64` 只用于展示小时均值/中位数
#[allow(clippy::cast_precision_loss)]
pub fn stages_from_logs(
    logs: &[LogRow],
    created_by_order: &HashMap<Str, Str>,
) -> Vec<StageDuration> {
    let mut first_seen: HashMap<(Str, Str), NaiveDateTime> = HashMap::new();
    for (order_id, action, time) in logs {
        if !STAGE_ACTIONS.contains(&action.as_str()) {
            continue;
        }
        let Some(stamp) = parse_time(time) else {
            continue;
        };
        let key = (order_id.clone(), action.clone());
        first_seen
            .entry(key)
            .and_modify(|existing| {
                if stamp < *existing {
                    *existing = stamp;
                }
            })
            .or_insert(stamp);
    }

    let mut buckets: HashMap<Str, Vec<f64>> = HashMap::new();
    for ((order_id, action), stamp) in first_seen {
        let Some(created_text) = created_by_order.get(&order_id) else {
            continue;
        };
        let Some(created) = parse_time(created_text) else {
            continue;
        };
        let hours = (stamp - created).num_minutes() as f64 / 60.0;
        if hours < 0.0 {
            continue;
        }
        buckets.entry(action).or_default().push(hours);
    }

    let mut stages: Vec<StageDuration> = buckets
        .into_iter()
        .map(|(stage, mut samples)| {
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let count = samples.len();
            let avg = samples.iter().sum::<f64>() / count as f64;
            let median = if count % 2 == 0 {
                f64::midpoint(samples[count / 2 - 1], samples[count / 2])
            } else {
                samples[count / 2]
            };
            StageDuration {
                stage,
                samples: count,
                avg_hours: (avg * 10.0).round() / 10.0,
                median_hours: (median * 10.0).round() / 10.0,
                min_hours: (samples[0] * 10.0).round() / 10.0,
                max_hours: (samples[count - 1] * 10.0).round() / 10.0,
            }
        })
        .collect();
    // 平均耗时从长到短：最上面就是瓶颈
    stages.sort_by(|a, b| {
        b.avg_hours
            .partial_cmp(&a.avg_hours)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    stages
}

/// 一条参与人员统计的日志：(姓名, 角色, 动作, 工单ID)。
pub type PersonRow = (Str, Str, Str, Str);

/// 按人汇总产出：次数与涉及工单数，按次数降序。
pub fn people_from_rows(rows: &[PersonRow]) -> Vec<PersonOutput> {
    struct Acc {
        role: Str,
        actions: i64,
        orders: Vec<Str>,
    }
    let mut map: HashMap<Str, Acc> = HashMap::new();
    for (name, role, action, order_id) in rows {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed == "N/A" || !is_output_action(action) {
            continue;
        }
        let entry = map.entry(trimmed.to_string()).or_insert_with(|| Acc {
            role: role.clone(),
            actions: 0,
            orders: Vec::new(),
        });
        entry.actions += 1;
        if !order_id.is_empty() && !entry.orders.iter().any(|each| each == order_id) {
            entry.orders.push(order_id.clone());
        }
    }
    let mut people: Vec<PersonOutput> = map
        .into_iter()
        .map(|(name, acc)| PersonOutput {
            name,
            role: acc.role,
            actions: acc.actions,
            orders: acc.orders.len(),
        })
        .collect();
    people.sort_by(|a, b| b.actions.cmp(&a.actions).then_with(|| a.name.cmp(&b.name)));
    people
}

/// 读取报表数据（只读）。
pub async fn overview(pool: &MySqlPool, scope: &ReportScope) -> Result<ReportOverview, Str> {
    if scope.departments.is_empty() {
        // 空部门 = 无可见范围（与仪表盘一致的权限口径）
        return Ok(ReportOverview {
            scope: scope.clone(),
            totals: OrderTotals::empty(),
            stages: Vec::new(),
            people: Vec::new(),
        });
    }
    let marks = vec!["?"; scope.departments.len()].join(",");
    let created_sql = format!(
        "SELECT wo.id, COALESCE(wo.status, ''), d.name, DATE_FORMAT(wo.created_at, '%Y-%m-%d %H:%i:%s') \
         FROM mcs_by_takuya_work_orders wo JOIN mcs_by_takuya_departments d ON wo.department_id = d.id \
         WHERE d.name IN ({marks}) AND wo.created_at >= ? AND wo.created_at < DATE_ADD(?, INTERVAL 1 DAY)"
    );
    let mut query = sqlx::query_as::<_, (Str, Option<Str>, Str, Option<Str>)>(&created_sql);
    for department in &scope.departments {
        query = query.bind(department);
    }
    let rows = query
        .bind(&scope.start)
        .bind(&scope.end)
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询工单统计失败: {err}"))?;

    let mut created_by_order: HashMap<Str, Str> = HashMap::new();
    let mut flat: Vec<(Str, Str, Str, Str)> = Vec::new();
    for (id, status, department, created) in rows {
        let created_text = created.unwrap_or_default();
        created_by_order.insert(id.clone(), created_text.clone());
        flat.push((id, status.unwrap_or_default(), department, created_text));
    }
    let totals = totals_from_rows(&flat);

    if totals.total == 0 {
        return Ok(ReportOverview {
            scope: scope.clone(),
            totals,
            stages: Vec::new(),
            people: Vec::new(),
        });
    }

    let ids: Vec<Str> = created_by_order.keys().cloned().collect();
    let id_marks = vec!["?"; ids.len()].join(",");
    // 时间列名是 timestamp（线上实测，没有 time 列）；用别名前缀避免与保留字冲突。
    let log_sql = format!(
        "SELECT COALESCE(l.order_id, ''), COALESCE(l.action_type, ''), CAST(l.timestamp AS DATETIME), \
                COALESCE(l.user_name, ''), COALESCE(l.role, '') \
         FROM mcs_by_takuya_logs l WHERE l.order_id IN ({id_marks})"
    );
    let mut log_query = sqlx::query_as::<_, (Str, Str, Option<chrono::NaiveDateTime>, Str, Str)>(&log_sql);
    for id in &ids {
        log_query = log_query.bind(id);
    }
    let log_rows = log_query
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询操作日志失败: {err}"))?;

    let mut stage_logs: Vec<LogRow> = Vec::new();
    let mut people_rows: Vec<PersonRow> = Vec::new();
    for (order_id, action, time, user_name, role) in log_rows {
        let time_text = time
            .map(|stamp| stamp.format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_default();
        stage_logs.push((order_id.clone(), action.clone(), time_text));
        people_rows.push((user_name, role, action, order_id));
    }

    Ok(ReportOverview {
        scope: scope.clone(),
        stages: stages_from_logs(&stage_logs, &created_by_order),
        people: people_from_rows(&people_rows),
        totals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<(Str, Str, Str, Str)> {
        vec![
            ("1".into(), "后期已完成".into(), "01标签机械".into(), "2026-09-02 10:00:00".into()),
            ("2".into(), "审核通过".into(), "01标签机械".into(), "2026-10-05 10:00:00".into()),
            ("3".into(), String::new(), "02标签材料".into(), "2026-10-28 09:00:00".into()),
            ("4".into(), "审核通过".into(), "02标签材料".into(), "2026-10-29 09:00:00".into()),
        ]
    }

    #[test]
    // 断言专用：样本值都是可精确表示的二进制小数，这里只校验精确相等
    #[allow(clippy::float_cmp)]
    fn totals_group_by_department_status_and_month() {
        let totals = totals_from_rows(&rows());
        assert_eq!(totals.total, 4);
        assert_eq!(totals.by_department[0].label, "01标签机械");
        assert_eq!(totals.by_department[0].count, 2);
        assert_eq!(totals.by_department[0].percent, 50.0);
        // 空状态归为「未设置」
        assert!(totals.by_status.iter().any(|each| each.label == "未设置"));
        // 月份正序
        let months: Vec<&Str> = totals.by_month.iter().map(|each| &each.label).collect();
        assert_eq!(months, vec!["2026-09", "2026-10"]);
        assert_eq!(totals.by_month[1].count, 3);
    }

    #[test]
    // 断言专用：样本值都是可精确表示的二进制小数，这里只校验精确相等
    #[allow(clippy::float_cmp)]
    fn percent_handles_zero_total() {
        assert_eq!(percent(0, 0), 0.0);
        assert_eq!(percent(1, 3), 33.3);
    }

    #[test]
    // 断言专用：样本值都是可精确表示的二进制小数，这里只校验精确相等
    #[allow(clippy::float_cmp)]
    fn stages_use_first_occurrence_and_skip_missing_orders() {
        let mut created = HashMap::new();
        created.insert("1".to_string(), "2026-10-01 08:00:00".to_string());
        created.insert("2".to_string(), "2026-10-01 08:00:00".to_string());
        let logs = vec![
            // 工单 1：首次领取在 10:00（2h），后来又领取一次 12:00 应被忽略
            ("1".into(), "美工领取素材".into(), "2026-10-01 10:00:00".into()),
            ("1".into(), "美工领取素材".into(), "2026-10-01 12:00:00".into()),
            // 工单 2：4h
            ("2".into(), "美工领取素材".into(), "2026-10-01 12:00:00".into()),
            // 未知工单：丢弃
            ("9".into(), "美工领取素材".into(), "2026-10-01 12:00:00".into()),
            // 非环节动作：忽略
            ("1".into(), "打开产品链接".into(), "2026-10-01 12:00:00".into()),
        ];
        let stages = stages_from_logs(&logs, &created);
        assert_eq!(stages.len(), 1);
        let stage = &stages[0];
        assert_eq!(stage.samples, 2);
        assert_eq!(stage.avg_hours, 3.0);
        assert_eq!(stage.median_hours, 3.0);
        assert_eq!(stage.min_hours, 2.0);
        assert_eq!(stage.max_hours, 4.0);
    }

    #[test]
    // 断言专用：样本值都是可精确表示的二进制小数，这里只校验精确相等
    #[allow(clippy::float_cmp)]
    fn stages_are_sorted_by_average_desc() {
        let mut created = HashMap::new();
        created.insert("1".to_string(), "2026-10-01 08:00:00".to_string());
        let logs = vec![
            ("1".into(), "分发图片".into(), "2026-10-01 09:00:00".into()),
            ("1".into(), "剪辑领取素材".into(), "2026-10-01 15:00:00".into()),
        ];
        let stages = stages_from_logs(&logs, &created);
        assert_eq!(stages[0].stage, "剪辑领取素材");
        assert_eq!(stages[0].avg_hours, 7.0);
    }

    #[test]
    fn people_skip_non_output_actions_and_blank_names() {
        let rows = vec![
            ("Jessie".into(), "摄影".into(), "上传素材".into(), "1".into()),
            ("Jessie".into(), "摄影".into(), "上传素材".into(), "1".into()),
            ("Jessie".into(), "摄影".into(), "分发图片".into(), "2".into()),
            // 驳回类动作不计产出
            ("Jessie".into(), "摄影".into(), "视频审核退回".into(), "3".into()),
            (String::new(), "摄影".into(), "上传素材".into(), "4".into()),
            ("N/A".into(), "摄影".into(), "上传素材".into(), "5".into()),
            ("Candy".into(), "美工".into(), "美工领取素材".into(), "2".into()),
        ];
        let people = people_from_rows(&rows);
        assert_eq!(people.len(), 2);
        assert_eq!(people[0].name, "Jessie");
        assert_eq!(people[0].actions, 3);
        assert_eq!(people[0].orders, 2, "同一工单多次动作只算一个工单");
        assert_eq!(people[1].name, "Candy");
    }
}
