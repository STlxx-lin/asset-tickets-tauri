//! 工单读取、进度证据提取与版本比较。
//!
//! 进度相关的查询只取 `PROGRESS_ACTIONS` 里的 7 类动作，避免把几千条日志全拉回来。

use sqlx::{MySqlPool, Row};

use crate::progress::{LogEvidence, ProgressInput};

use super::{row_to_json, Str, ORDER_COLUMNS, ORDER_JOINS};


/// Orders of the given departments, newest creation first.
/// An empty department list means "no access": returning everything would leak data.
pub async fn get_work_orders(
    pool: &MySqlPool,
    departments: &[Str],
) -> Result<Vec<serde_json::Value>, Str> {
    if departments.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; departments.len()].join(",");
    let sql = format!(
        "SELECT {ORDER_COLUMNS} {ORDER_JOINS} WHERE d.name IN ({marks}) ORDER BY wo.created_at DESC"
    );
    let mut query = sqlx::query(&sql);
    for department in departments {
        query = query.bind(department);
    }
    let rows = query
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询工单失败: {err}"))?;
    Ok(rows.iter().map(row_to_json).collect())
}

/// One order, re-read before opening the detail drawer.
///
/// `expected_at` 是后加的列，老库没有。直接先按「有列」查询，
/// 只在 `MySQL` 报 Unknown column 时降级重试——省掉每次打开详情
/// 都先打一次 `information_schema` 的探测往返。
pub async fn get_work_order_by_id(
    pool: &MySqlPool,
    order_id: &str,
) -> Result<Option<serde_json::Value>, Str> {
    let sql = format!("SELECT {ORDER_COLUMNS}, wo.expected_at {ORDER_JOINS} WHERE wo.id = ?");
    let row = match sqlx::query(&sql).bind(order_id).fetch_optional(pool).await {
        Ok(row) => row,
        Err(err) => {
            let text = err.to_string();
            if text.contains("Unknown column") && text.contains("expected_at") {
                let fallback =
                    format!("SELECT {ORDER_COLUMNS} {ORDER_JOINS} WHERE wo.id = ?");
                sqlx::query(&fallback)
                    .bind(order_id)
                    .fetch_optional(pool)
                    .await
                    .map_err(|err| format!("查询工单 {order_id} 失败: {err}"))?
            } else {
                return Err(format!("查询工单 {order_id} 失败: {err}"));
            }
        }
    };
    Ok(row.as_ref().map(row_to_json))
}

/// Latest global activity for the dashboard's left rail.
/// 全库最近操作记录（管理员视角）；等价于不带用户过滤。
#[allow(dead_code)]
pub async fn get_recent_logs(pool: &MySqlPool, limit: i64) -> Result<Vec<serde_json::Value>, Str> {
    get_recent_logs_for(pool, None, limit).await
}

/// 最近操作记录；`user_name` 为 Some 时只返回该用户自己的记录。
/// 用户名通过参数绑定传入，不做字符串拼接。
pub async fn get_recent_logs_for(
    pool: &MySqlPool,
    user_name: Option<&str>,
    limit: i64,
) -> Result<Vec<serde_json::Value>, Str> {
    let limit = limit.clamp(1, 1000);
    let rows = match user_name {
        Some(name) => {
            sqlx::query(
                "SELECT order_id, role, user_name, action_type, details, `timestamp`, ip_address \
                 FROM mcs_by_takuya_logs WHERE user_name = ? \
                 ORDER BY `timestamp` DESC LIMIT ?",
            )
            .bind(name)
            .bind(limit)
            .fetch_all(pool)
            .await
        }
        None => {
            sqlx::query(
                "SELECT order_id, role, user_name, action_type, details, `timestamp`, ip_address \
                 FROM mcs_by_takuya_logs ORDER BY `timestamp` DESC LIMIT ?",
            )
            .bind(limit)
            .fetch_all(pool)
            .await
        }
    }
    .map_err(|err| format!("查询操作记录失败: {err}"))?;
    Ok(rows.iter().map(row_to_json).collect())
}

/// 进度推导只关心的动作类型：其余日志对 art/edit 进度没有任何影响，
/// 在 SQL 层过滤掉可以把返回行数从"全部日志"降到"每单几条"。
///
/// `视频后期审核退回` 必须在内：剪辑链要区分「已提交待审核」与「被退回待重剪」，
/// 少了这条会把退回后的工单永远显示成"后期审核中"。
pub const PROGRESS_ACTIONS: [&str; 7] = [
    "美工分发运营",
    "美工分发销售",
    "剪辑分发运营",
    "剪辑分发销售",
    "提交视频后期审核",
    "视频后期审核通过",
    "视频后期审核退回",
];

/// Logs of the given orders, used only to derive progress labels.
/// 只在 SQL 里取进度相关的 7 类动作，避免把整张日志表的相关行拉回来。
///
/// 分块并发：MySQL 占位符有上限，工单多时一次性 IN 上千个 ID 会被拒；
/// 按 400 一块切分，块间并发（连接池内），把多块 RTT 折成一块的时间。
pub async fn get_logs_by_order_ids(
    pool: &MySqlPool,
    order_ids: &[Str],
) -> Result<Vec<LogEvidence>, Str> {
    const CHUNK: usize = 400;
    if order_ids.is_empty() {
        return Ok(Vec::new());
    }
    let act_marks = vec!["?"; PROGRESS_ACTIONS.len()].join(",");

    let chunks: Vec<&[Str]> = order_ids.chunks(CHUNK).collect();
    let mut futures = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let act_marks = act_marks.clone();
        // SQL 字符串在 async 块内部构造：query 持有对它的借用，
        // 块自持字符串直到查询完成，borrow 才不会悬垂。
        futures.push(async move {
            let id_marks = vec!["?"; chunk.len()].join(",");
            // 线上 `timestamp` 列是 TIMESTAMP，sqlx 不允许直接解码进 NaiveDateTime（只认 DATETIME），
            // 硬解会在运行时 panic 并让整个命令永不返回；显式 CAST 成 DATETIME 再取。
            let sql = format!(
                "SELECT order_id, role, user_name, action_type, details, \
                 CAST(timestamp AS DATETIME) AS log_time \
                 FROM mcs_by_takuya_logs \
                 WHERE order_id IN ({id_marks}) AND action_type IN ({act_marks}) \
                 ORDER BY timestamp DESC"
            );
            let mut query = sqlx::query(&sql);
            for order_id in chunk {
                query = query.bind(order_id);
            }
            for action in PROGRESS_ACTIONS {
                query = query.bind(action);
            }
            query.fetch_all(pool).await
        });
    }

    let results = futures::future::join_all(futures).await;
    let mut all: Vec<LogEvidence> = Vec::new();
    for rows in results {
        let rows = rows.map_err(|err| format!("查询工单日志失败: {err}"))?;
        all.extend(rows.iter().map(|row| LogEvidence {
            order_id: row.get::<Option<Str>, _>("order_id"),
            action_type: row
                .get::<Option<Str>, _>("action_type")
                .unwrap_or_default(),
            details: row.get::<Option<Str>, _>("details"),
            role: row.get::<Option<Str>, _>("role"),
            timestamp: row
                .try_get::<Option<chrono::NaiveDateTime>, _>("log_time")
                .ok()
                .flatten()
                .map(|stamp| stamp.format("%Y-%m-%d %H:%M:%S").to_string()),
        }));
    }
    Ok(all)
}

/// Full log timeline of one order, newest first.
pub async fn get_order_logs(
    pool: &MySqlPool,
    order_id: &str,
) -> Result<Vec<serde_json::Value>, Str> {
    let rows = sqlx::query(
        "SELECT role, user_name, action_type, details, timestamp \
         FROM mcs_by_takuya_logs WHERE order_id = ? ORDER BY timestamp DESC",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(|err| format!("查询工单 {order_id} 日志失败: {err}"))?;
    Ok(rows.iter().map(row_to_json).collect())
}

/// Newest row of `mcs_by_takuya_versions` (feeds the version gate).
pub async fn get_latest_version(pool: &MySqlPool) -> Result<Option<Str>, Str> {
    sqlx::query_scalar::<_, Str>(
        "SELECT version FROM mcs_by_takuya_versions ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|err| format!("查询版本信息失败: {err}"))
}


/// Dot-separated version comparison: v1.2.10 beats v1.2.9; unparsable parts count as 0.
pub fn version_gt(candidate: &str, reference: &str) -> bool {
    fn parse(text: &str) -> Vec<u64> {
        text.trim_start_matches(['v', 'V'])
            .split('.')
            .map(|part| {
                part.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<Str>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    }
    let left = parse(candidate);
    let right = parse(reference);
    for index in 0..left.len().max(right.len()) {
        let a = left.get(index).copied().unwrap_or(0);
        let b = right.get(index).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

/// Reduce an order JSON to the fields the progress rules read.
pub fn to_progress_input(order: &serde_json::Value) -> ProgressInput {
    fn text_of(order: &serde_json::Value, key: &str) -> Option<Str> {
        order.get(key).and_then(|value| {
            if value.is_null() {
                None
            } else if let Some(text) = value.as_str() {
                Some(text.to_string())
            } else {
                Some(value.to_string())
            }
        })
    }
    ProgressInput {
        id: text_of(order, "id").unwrap_or_default(),
        status: text_of(order, "status").unwrap_or_default(),
        art_status: text_of(order, "art_status"),
        art_start_time: text_of(order, "art_start_time"),
        art_end_time: text_of(order, "art_end_time"),
        edit_start_time: text_of(order, "edit_start_time"),
        edit_end_time: text_of(order, "edit_end_time"),
    }
}
