//! 办理工单的写库层：乐观锁 + `状态/时间/art_status` 单条原子更新 + 日志，逐条对应
//! `src/core/database.py` 的 `update_work_order_fields` / `add_log` 与 `src/core/status_sync.py`。
//!
//! 所有字段名都来自白名单常量，SQL 里不存在任何拼接自外部输入的列名。

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use sqlx::MySqlPool;

type Str = String;

/// 外部工单系统字段码映射（与 `api_manager.TIME_FIELD_MAP` 一致）。
pub const TIME_FIELD_CODES: [(&str, &str); 8] = [
    ("start_time", "f_iis2qlzmmko"),
    ("end_time", "f_4civ803ubaz"),
    ("photographer_start_time", "f_8ufkn1d1z3v"),
    ("photographer_end_time", "f_augkx557xwf"),
    ("art_start_time", "f_n9vu52g0c4f"),
    ("art_end_time", "f_pkcr94xo1py"),
    ("edit_start_time", "f_vyp0iizeom5"),
    ("edit_end_time", "f_6aocwxxqcfj"),
];

/// 一次写入所涉及的字段。用枚举而不是 `HashMap<String, Value>`，
/// 保证拼进 SQL 的列名只可能来自这几项。
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Text(Option<Str>),
    Stamp(Option<NaiveDateTime>),
}

/// 工单可写字段（枚举 = 编译期白名单）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderField {
    Status,
    ArtStatus,
    EditProductPath,
    ArtStartTime,
    ArtEndTime,
    EditStartTime,
    EditEndTime,
}

impl OrderField {
    pub fn column(self) -> &'static str {
        match self {
            OrderField::Status => "status",
            OrderField::ArtStatus => "art_status",
            OrderField::EditProductPath => "edit_product_path",
            OrderField::ArtStartTime => "art_start_time",
            OrderField::ArtEndTime => "art_end_time",
            OrderField::EditStartTime => "edit_start_time",
            OrderField::EditEndTime => "edit_end_time",
        }
    }

    /// 时间字段 → 外部系统字段码。
    pub fn api_code(self) -> Option<&'static str> {
        TIME_FIELD_CODES
            .iter()
            .find(|(name, _)| *name == self.column())
            .map(|(_, code)| *code)
    }
}

/// 读取乐观锁版本号；工单不存在返回 None。
pub async fn get_version(pool: &MySqlPool, order_id: &str) -> Result<Option<i64>, Str> {
    sqlx::query_scalar::<_, i64>("SELECT version FROM mcs_by_takuya_work_orders WHERE id = ?")
        .bind(order_id)
        .fetch_optional(pool)
        .await
        .map_err(|err| format!("读取工单 {order_id} 版本失败: {err}"))
}

/// 单条 UPDATE 原子写多个字段，可选版本校验。
/// 返回受影响行数：0 = 版本冲突或工单不存在。
pub async fn update_fields(
    pool: &MySqlPool,
    order_id: &str,
    updates: &[(OrderField, FieldValue)],
    expected_version: Option<i64>,
) -> Result<u64, Str> {
    if updates.is_empty() {
        return Ok(0);
    }
    // 列名来自 OrderField::column()（纯静态字符串），值一律走绑定参数。
    let sets = updates
        .iter()
        .map(|(field, _)| format!("{} = ?", field.column()))
        .collect::<Vec<Str>>()
        .join(", ");
    let mut sql = format!(
        "UPDATE mcs_by_takuya_work_orders SET {sets}, version = version + 1 WHERE id = ?"
    );
    if expected_version.is_some() {
        sql.push_str(" AND version = ?");
    }

    let mut query = sqlx::query(&sql);
    for (_, value) in updates {
        query = match value {
            FieldValue::Text(text) => query.bind(text.clone()),
            FieldValue::Stamp(stamp) => query.bind(*stamp),
        };
    }
    query = query.bind(order_id);
    if let Some(version) = expected_version {
        query = query.bind(version);
    }
    query
        .execute(pool)
        .await
        .map(|done| done.rows_affected())
        .map_err(|err| format!("更新工单 {order_id} 失败: {err}"))
}

/// `_apply_local` 的结果分类，便于命令层给出一致的提示文案。
#[derive(Debug, Clone, PartialEq)]
pub enum LocalWrite {
    Written,
    VersionConflict { from: i64, to: i64 },
    Missing,
}

/// 乐观锁写入：先读版本 → 带版本更新 → 失败时再读一次判断是"被改过"还是"不存在"。
pub async fn apply_local(
    pool: &MySqlPool,
    order_id: &str,
    updates: &[(OrderField, FieldValue)],
) -> Result<LocalWrite, Str> {
    let Some(version) = get_version(pool, order_id).await? else {
        return Ok(LocalWrite::Missing);
    };
    let affected = update_fields(pool, order_id, updates, Some(version)).await?;
    if affected > 0 {
        return Ok(LocalWrite::Written);
    }
    match get_version(pool, order_id).await? {
        Some(now) if now != version => Ok(LocalWrite::VersionConflict { from: version, to: now }),
        Some(_) => Ok(LocalWrite::Written),
        None => Ok(LocalWrite::Missing),
    }
}

/// 把 `LocalWrite` 翻译成给人看的原因（与 Python 版文案一致）。
pub fn describe_local(order_id: &str, outcome: &LocalWrite) -> Option<Str> {
    match outcome {
        LocalWrite::Written => None,
        LocalWrite::VersionConflict { from, to } => Some(format!(
            "工单{order_id}已被其他客户端修改（版本 {from} → {to}），请刷新工单列表后重试"
        )),
        LocalWrite::Missing => Some(format!(
            "工单{order_id}不存在（可能已被删除），已跳过更新"
        )),
    }
}

/// 回滚（不带版本校验），失败时返回可读原因。
pub async fn rollback(
    pool: &MySqlPool,
    order_id: &str,
    updates: &[(OrderField, FieldValue)],
) -> Option<Str> {
    match update_fields(pool, order_id, updates, None).await {
        Ok(affected) if affected > 0 => None,
        Ok(code) => Some(format!("回滚工单{order_id}失败(影响行数: {code})")),
        Err(err) => Some(format!("回滚工单{order_id}失败: {err}")),
    }
}

/// 从 details 里取出 `工单ID=` 后面的值，写入 `logs.order_id` 加速按工单查询。
/// 与 `database.add_log` 完全一致：取到第一个逗号为止，空串视为 None。
pub fn extract_order_id(details: &str) -> Option<Str> {
    let (_, rest) = details.split_once("工单ID=")?;
    let value = rest.split(',').next().unwrap_or("").trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

/// 写一条操作日志。
pub async fn add_log(
    pool: &MySqlPool,
    role: &str,
    action_type: &str,
    details: &str,
    ip_address: &str,
    user_name: &str,
) -> Result<(), Str> {
    let order_id = extract_order_id(details);
    sqlx::query(
        "INSERT INTO mcs_by_takuya_logs (role, action_type, details, ip_address, user_name, order_id) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(role)
    .bind(action_type)
    .bind(details)
    .bind(ip_address)
    .bind(user_name)
    .bind(order_id)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|err| format!("记录日志失败: {err}"))
}

/// 工单在某角色视角下需要的最小信息。
#[derive(Debug, Clone, Serialize)]
pub struct OrderBrief {
    pub id: Str,
    pub department: Str,
    pub model: Str,
    pub name: Str,
    pub status: Str,
    pub art_status: Option<Str>,
    pub edit_product_path: Option<Str>,
    pub version: i64,
}

/// 读工单（含 version / `edit_product_path`，办理门禁需要）。
pub async fn get_order_brief(pool: &MySqlPool, order_id: &str) -> Result<Option<OrderBrief>, Str> {
    let row = sqlx::query_as::<_, (Str, Option<Str>, Option<Str>, Option<Str>, Option<Str>, Option<Str>, Option<Str>, Option<i64>)>(
        "SELECT wo.id, d.name, wo.model, wo.name, wo.status, wo.art_status, wo.edit_product_path, wo.version \
         FROM mcs_by_takuya_work_orders wo \
         JOIN mcs_by_takuya_departments d ON wo.department_id = d.id \
         WHERE wo.id = ?",
    )
    .bind(order_id)
    .fetch_optional(pool)
    .await
    .map_err(|err| format!("查询工单 {order_id} 失败: {err}"))?;

    Ok(row.map(
        |(id, department, model, name, status, art_status, edit_product_path, version)| OrderBrief {
            id,
            department: department.unwrap_or_default(),
            model: model.unwrap_or_default(),
            name: name.unwrap_or_default(),
            status: status.unwrap_or_default(),
            art_status,
            edit_product_path,
            version: version.unwrap_or(0),
        },
    ))
}

/// 功能开关：读 `app_system_settings`，键不存在时用默认值（'1' = 开启）。
pub async fn feature_enabled(pool: &MySqlPool, key: &str, default: &str) -> bool {
    let value = sqlx::query_scalar::<_, Str>(
        "SELECT setting_value FROM app_system_settings WHERE setting_key = ?",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| default.to_string());
    value == "1"
}

/// 读一项字符串设置（缺失返回空串）。
pub async fn system_setting(pool: &MySqlPool, key: &str) -> Str {
    sqlx::query_scalar::<_, Str>(
        "SELECT setting_value FROM app_system_settings WHERE setting_key = ?",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
}

/// 禁止作为成品路径的目录关键字（逗号分隔）。
pub async fn blocked_dir_keywords(pool: &MySqlPool) -> Vec<Str> {
    system_setting(pool, "product_dir_blocked_keywords")
        .await
        .split(',')
        .map(|each| each.trim().to_string())
        .filter(|each| !each.is_empty())
        .collect()
}

/// 某工单最新的相关日志（用于 `has_pending_edit_review`）。
pub async fn recent_actions(pool: &MySqlPool, order_id: &str) -> Result<Vec<Str>, Str> {
    sqlx::query_scalar::<_, Str>(
        "SELECT action_type FROM mcs_by_takuya_logs WHERE order_id = ? \
         ORDER BY timestamp DESC, id DESC",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(|err| format!("查询工单 {order_id} 操作日志失败: {err}"))
}

/// 剪辑已提交视频后期审核且尚未通过（与 `status_sync.has_pending_edit_review` 一致）。
///
/// `actions` 由 [`recent_actions`] 按时间倒序给出，所以命中的第一条就是最新一条剪辑链事件：
/// 只有它是「提交视频后期审核」才算待审核。退回后再重新提交会重新命中提交，无需额外状态。
/// 列表里的「后期重新剪辑」是状态名而非日志动作，保留只为与 Python 版逐字对齐。
pub fn pending_edit_review(actions: &[Str]) -> bool {
    let relevant = [
        "提交视频后期审核",
        "视频后期审核通过",
        "视频后期审核退回",
        "后期重新剪辑",
    ];
    for action in actions {
        if relevant.contains(&action.as_str()) {
            return action == "提交视频后期审核";
        }
    }
    false
}

/// 美工后期审批：从历史日志恢复已通过的侧（"运营" / "销售"）。
pub async fn approved_art_sides(pool: &MySqlPool, order_id: &str) -> Vec<Str> {
    let Ok(rows) = sqlx::query_scalar::<_, Option<Str>>(
        "SELECT details FROM mcs_by_takuya_logs \
         WHERE order_id = ? AND action_type = '美工后期审批通过'",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    else {
        return Vec::new();
    };
    let mut sides: Vec<Str> = Vec::new();
    for details in rows.into_iter().flatten() {
        for label in ["运营", "销售"] {
            let marker = format!("分发侧={label}");
            if details.contains(&marker) && !sides.iter().any(|each| each == label) {
                sides.push(label.to_string());
            }
        }
    }
    sides
}

/// 通知配置表的一行。
#[derive(Debug, Deserialize)]
pub struct LineNotification {
    pub notification_type: Str,
    #[serde(default)]
    pub dingtalk_webhook: Str,
    #[serde(default)]
    pub dingtalk_secret: Str,
    #[serde(default)]
    pub wechat_work_webhook: Str,
}

/// 读某产线的通知配置；表或行缺失时返回 None。
pub async fn line_notification(pool: &MySqlPool, department: &str) -> Option<LineNotification> {
    let row = sqlx::query_as::<_, (Str, Option<Str>, Option<Str>, Option<Str>)>(
        "SELECT notification_type, dingtalk_webhook, dingtalk_secret, wechat_work_webhook \
         FROM app_notification_line_settings WHERE line_name = ?",
    )
    .bind(department)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()?;
    Some(LineNotification {
        notification_type: row.0,
        dingtalk_webhook: row.1.unwrap_or_default(),
        dingtalk_secret: row.2.unwrap_or_default(),
        wechat_work_webhook: row.3.unwrap_or_default(),
    })
}

/// 外部系统 API Token：数据库 `app_system_settings.api_token` 优先，其次 `.env`。
pub async fn api_token(pool: &MySqlPool, fallback: &str) -> Str {
    let stored = system_setting(pool, "api_token").await;
    if stored.is_empty() {
        fallback.to_string()
    } else {
        stored
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_id_is_extracted_after_marker() {
        assert_eq!(
            extract_order_id("工单ID=1001, 角色=美工, 源路径=x"),
            Some("1001".to_string())
        );
        assert_eq!(extract_order_id("工单ID=1001"), Some("1001".to_string()));
        assert_eq!(extract_order_id("工单ID= , 角色=美工"), None);
        assert_eq!(extract_order_id("没有标记"), None);
    }

    #[test]
    fn field_columns_are_static_whitelist() {
        assert_eq!(OrderField::Status.column(), "status");
        assert_eq!(OrderField::ArtStatus.column(), "art_status");
        assert_eq!(OrderField::EditProductPath.column(), "edit_product_path");
        assert_eq!(OrderField::ArtStartTime.column(), "art_start_time");
        assert_eq!(OrderField::EditEndTime.api_code(), Some("f_6aocwxxqcfj"));
        assert_eq!(OrderField::Status.api_code(), None);
    }

    #[test]
    fn pending_review_reads_the_newest_relevant_action() {
        // 最新一条是"提交视频后期审核" → 待审核
        assert!(pending_edit_review(&[
            "提交视频后期审核".into(),
            "视频后期审核通过".into()
        ]));
        // 最新一条是"通过" → 不待审核
        assert!(!pending_edit_review(&[
            "视频后期审核通过".into(),
            "提交视频后期审核".into()
        ]));
        // 无关日志被跳过
        assert!(pending_edit_review(&[
            "剪辑领取素材".into(),
            "提交视频后期审核".into()
        ]));
        assert!(!pending_edit_review(&["剪辑领取素材".into()]));
        assert!(!pending_edit_review(&[]));
        // 最新一条是"退回" → 等剪辑重新提交，不算待审核（与队列里的"重新剪辑"标签一致）
        assert!(!pending_edit_review(&[
            "视频后期审核退回".into(),
            "提交视频后期审核".into()
        ]));
        // 退回后重新提交 → 最新是提交，重新进入待审核
        assert!(pending_edit_review(&[
            "提交视频后期审核".into(),
            "视频后期审核退回".into()
        ]));
    }

    #[test]
    fn local_write_messages_match_python_wording() {
        let conflict = LocalWrite::VersionConflict { from: 3, to: 4 };
        assert!(describe_local("1001", &conflict)
            .unwrap()
            .contains("已被其他客户端修改（版本 3 → 4）"));
        assert!(describe_local("1001", &LocalWrite::Missing)
            .unwrap()
            .contains("不存在"));
        assert!(describe_local("1001", &LocalWrite::Written).is_none());
    }
}
