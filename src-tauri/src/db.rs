//! Data access layer, ported from `src/core/database.py`.
//!
//! Dashboard queries stay read-only; the settings commands (roles / departments /
//! users) write on behalf of the admin only and are gated in `commands.rs`.
//!
//! 按职责分了六个子模块（T17 拆分，原单文件 1562 行）：
//! - `users`：角色 / 部门 / 项目类型 / 用户 CRUD
//! - `logs`：日志分页查询与筛选项
//! - `orders`：工单读取、进度证据提取、版本比较
//! - `health`：数据库健康检查与可修复项（只读 + 幂等 DDL）
//! - `settings`：审核反馈 / 通知设置 / 功能开关
//! - `admin_auth`：管理员密码摘要的存取与校验（PBKDF2，库内优先、`.env` 回退）
//!
//! 本文件只留共享件：连接、审计写入、行转 JSON、通用 LIKE 构造。

use sqlx::{Column, MySqlPool, Row, TypeInfo, ValueRef};

// 集成测试用 `#[path = "../src/db.rs"] mod db;` 把本文件整个拉进测试 crate，
// 裸 `mod health;` 会去 `tests/../src/health.rs` 找文件而失败。
// 写死相对 src/ 的路径，lib 构建与测试 include 两种形态都能解析。
#[path = "db/health.rs"]
mod health;
#[path = "db/admin_auth.rs"]
mod admin_auth;
#[path = "db/logs.rs"]
mod logs;
#[path = "db/orders.rs"]
mod orders;
#[path = "db/settings.rs"]
mod settings;
#[path = "db/users.rs"]
mod users;

// 子模块里 `pub(crate)` 的条目全部经 glob re-export 回到 `db::` 命名空间，
// 调用方（`commands` / `tests`）看到的路径与拆分前完全一样。
// 集成测试把本文件当模块 include 时只会用到其中几个，其余在那些 crate 里是「未使用导入」，
// 这属于预期（它们是对外表面而非本 crate 自用），统一 allow 掉。
#[allow(unused_imports)]
pub(crate) use health::*;
#[allow(unused_imports)]
pub(crate) use admin_auth::*;
#[allow(unused_imports)]
pub(crate) use logs::*;
#[allow(unused_imports)]
pub(crate) use orders::*;
#[allow(unused_imports)]
pub(crate) use settings::*;
#[allow(unused_imports)]
pub(crate) use users::*;

/// Text alias kept local so signatures stay readable.
pub(crate) type Str = String;

/// 把可选筛选项转成 `%xx%` 的 LIKE 模式；空串或纯空白视为「不过滤」。
pub(crate) fn like_pattern(value: Option<&Str>) -> Option<Str> {
    value
        .map(|text| text.trim())
        .filter(|text| !text.is_empty())
        .map(|text| format!("%{text}%"))
}

const ORDER_COLUMNS: &str = "wo.id, d.name AS department, wo.model, wo.name, \
     wo.creator, wo.requester, wo.type, wo.status, wo.art_status, wo.created_at, \
     pt.name AS project_type, pc.name AS project_content, \
     wo.project_type_id, wo.project_content_id, wo.remarks, \
     wo.art_start_time, wo.art_end_time, wo.edit_start_time, wo.edit_end_time";

const ORDER_JOINS: &str = "FROM mcs_by_takuya_work_orders wo \
     JOIN mcs_by_takuya_departments d ON wo.department_id = d.id \
     LEFT JOIN mcs_by_takuya_project_types pt ON wo.project_type_id = pt.id \
     LEFT JOIN mcs_by_takuya_project_contents pc ON wo.project_content_id = pc.id";

/// Convert a query row into JSON: column names stay as aliased in SQL and values
/// are mapped by type. Date/time values become "YYYY-MM-DD HH:MM:SS" text so the
/// frontend can compare and display them as plain strings.
fn row_to_json(row: &sqlx::mysql::MySqlRow) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = match column.type_info().name() {
            "INT" | "BIGINT" | "SMALLINT" | "TINYINT" | "MEDIUMINT" => row
                .try_get_unchecked::<Option<i64>, _>(index)
                .map(serde_json::Value::from)
                .unwrap_or(serde_json::Value::Null),
            "FLOAT" | "DOUBLE" => row
                .try_get_unchecked::<Option<f64>, _>(index)
                .map(serde_json::Value::from)
                .unwrap_or(serde_json::Value::Null),
            "DATETIME" | "TIMESTAMP" | "DATE" => row
                .try_get_unchecked::<Option<chrono::NaiveDateTime>, _>(index)
                .ok()
                .flatten()
                .map_or(serde_json::Value::Null, |stamp| {
                    serde_json::Value::from(stamp.format("%Y-%m-%d %H:%M:%S").to_string())
                }),
            _ => {
                if matches!(row.try_get_raw(index), Ok(ref raw_cell) if raw_cell.is_null()) {
                    serde_json::Value::Null
                } else {
                    row.try_get_unchecked::<Option<String>, _>(index)
                        .ok()
                        .flatten()
                        .map_or(serde_json::Value::Null, serde_json::Value::from)
                }
            }
        };
        map.insert(column.name().to_string(), value);
    }
    serde_json::Value::Object(map)
}


/// Connect with the URL built by `AppConfig::database_url` (already percent-encoded).
///
/// 连接池下限保持 2：工单列表的「部门解析 + 工单 + 日志」三组查询是顺序依赖，
/// 但每个组内部的 chunk（见 `get_logs_by_order_ids`）以及「工单 + 最近操作记录」
/// 两个 IPC 之间都会并行吃连接；`min_connections` 保持温手，避免每次访问都现握手。
pub async fn connect(url: &str) -> Result<MySqlPool, Str> {
    let options: sqlx::mysql::MySqlConnectOptions = url
        .parse()
        .map_err(|err: sqlx::Error| format!("数据库连接串无效: {err}"))?;
    sqlx::mysql::MySqlPoolOptions::new()
        .min_connections(2)
        .max_connections(10)
        .connect_with(options)
        .await
        .map_err(|err| format!("数据库连接失败: {err}"))
}

/// 审计日志：管理员登录、设置写、删除/清理等敏感操作单独记到 `mcs_by_takuya_audit`，
/// 不混在工单日志里。写入失败只记 `log::warn`，不阻断业务。
/// 表结构见 `migrations/001_audit_log.sql`；表不存在时静默跳过（兼容未迁移的库）。
pub async fn audit(pool: &MySqlPool, action: &str, detail: &str, ip: &str) {
    let result = sqlx::query(
        "INSERT INTO mcs_by_takuya_audit (action, detail, ip_address) VALUES (?, ?, ?)",
    )
    .bind(action)
    .bind(detail)
    .bind(ip)
    .execute(pool)
    .await;
    if let Err(err) = result {
        log::warn!("审计日志写入失败（{action}）: {err}");
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_offsets_and_prefixes() {
        assert!(version_gt("v1.2.10", "v1.2.9"));
        assert!(!version_gt("v1.2.9", "v1.2.10"));
        assert!(version_gt("1.3", "1.2.99"));
        assert!(!version_gt("V1.0.0", "v1.0.0"));
        assert!(!version_gt("v1", "v1.0.0.0"));
        assert!(version_gt("v2", "v1.9.9"));
    }

    #[test]
    fn progress_input_reads_json_fields() {
        let order = serde_json::json!({
            "id": "2511011200",
            "status": "后期处理中",
            "art_status": null,
            "art_start_time": "2026-11-01 10:00:00",
            "edit_start_time": null,
        });
        let input = to_progress_input(&order);
        assert_eq!(input.id, "2511011200");
        assert_eq!(input.status, "后期处理中");
        assert!(input.art_status.is_none());
        assert_eq!(input.art_start_time.as_deref(), Some("2026-11-01 10:00:00"));
    }
}
