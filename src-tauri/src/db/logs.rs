//! 日志分页查询与滤项（角色 / 用户 / 动作类型 / IP / 时间区间）。

use serde::{Deserialize, Serialize};
use sqlx::MySqlPool;

use super::{like_pattern, row_to_json, Str};

/// 日志中心的筛选条件。时间为空表示不限，格式 `YYYY-MM-DD HH:MM:SS`。
#[derive(Debug, Default, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LogFilter {
    pub role: Option<Str>,
    pub user_name: Option<Str>,
    pub action_type: Option<Str>,
    pub ip: Option<Str>,
    pub start_time: Option<Str>,
    pub end_time: Option<Str>,
}

#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub limit: i64,
    pub offset: i64,
}

/// 一页日志 + 「后面是否还有」。
#[derive(Debug, Serialize)]
pub struct LogPage {
    pub rows: Vec<serde_json::Value>,
    pub has_more: bool,
}

/// 日志分页查询。与 `database.get_logs` 的条件一致：
/// 角色/操作类型精确匹配，姓名/IP 模糊匹配，时间区间闭区间，按时间倒序。
pub async fn find_logs(pool: &MySqlPool, filter: &LogFilter, page: Page) -> Result<LogPage, Str> {
    let mut clauses: Vec<&str> = Vec::new();
    let mut binds: Vec<Str> = Vec::new();

    if let Some(role) = filter.role.as_ref().filter(|v| !v.trim().is_empty()) {
        clauses.push("role = ?");
        binds.push(role.trim().to_string());
    }
    if let Some(pattern) = like_pattern(filter.user_name.as_ref()) {
        clauses.push("user_name LIKE ?");
        binds.push(pattern);
    }
    if let Some(action) = filter.action_type.as_ref().filter(|v| !v.trim().is_empty()) {
        clauses.push("action_type = ?");
        binds.push(action.trim().to_string());
    }
    if let Some(pattern) = like_pattern(filter.ip.as_ref()) {
        clauses.push("ip_address LIKE ?");
        binds.push(pattern);
    }
    if let Some(start) = filter.start_time.as_ref().filter(|v| !v.trim().is_empty()) {
        clauses.push("timestamp >= ?");
        binds.push(start.trim().to_string());
    }
    if let Some(end) = filter.end_time.as_ref().filter(|v| !v.trim().is_empty()) {
        clauses.push("timestamp <= ?");
        binds.push(end.trim().to_string());
    }

    let mut sql = Str::from(
        "SELECT role, user_name, action_type, details, timestamp, ip_address FROM mcs_by_takuya_logs",
    );
    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
    sql.push_str(" ORDER BY timestamp DESC LIMIT ? OFFSET ?");

    let limit = page.limit.clamp(1, 1000);
    let mut query = sqlx::query(&sql);
    for value in &binds {
        query = query.bind(value);
    }
    let rows = query
        .bind(limit + 1)
        .bind(page.offset.max(0))
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询日志失败: {err}"))?;

    let has_more = i64::try_from(rows.len()).unwrap_or(i64::MAX) > limit;
    Ok(LogPage {
        rows: rows.iter().take(usize::try_from(limit).unwrap_or(0)).map(row_to_json).collect(),
        has_more,
    })
}

/// 日志里出现过的操作类型（筛选项）。
pub async fn get_action_types(pool: &MySqlPool) -> Result<Vec<Str>, Str> {
    sqlx::query_scalar("SELECT DISTINCT action_type FROM mcs_by_takuya_logs ORDER BY action_type")
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询操作类型失败: {err}"))
}

/// 日志里出现过的姓名（筛选项）。
pub async fn get_user_names(pool: &MySqlPool) -> Result<Vec<Str>, Str> {
    sqlx::query_scalar("SELECT DISTINCT user_name FROM mcs_by_takuya_logs ORDER BY user_name")
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询用户姓名失败: {err}"))
}
