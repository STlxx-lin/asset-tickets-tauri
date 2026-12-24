//! 数据库健康检查（只读）与可修复项（幂等 DDL，不动物业数据）。

use serde::Serialize;
use sqlx::MySqlPool;

use super::{load_admin_password_hash, Str};


// ---------------------------------------------------------------------------
// 数据库检查（只读诊断，不写任何数据）
// ---------------------------------------------------------------------------

/// 单项检查结果。`level` 决定前端配色：ok / warn / error。
#[derive(Debug, Serialize)]
pub struct CheckItem {
    /// 检查项分组（表结构 / 索引 / 数据一致性 / 迁移）
    pub group: Str,
    pub name: Str,
    pub level: Str,
    pub detail: Str,
    /// 非空表示该项可一键修复，值是 `db_fix` 接受的 key；业务数据类问题恒为 None。
    pub fix_key: Option<Str>,
}

/// 表规模摘要。
#[derive(Debug, Serialize)]
pub struct TableStat {
    pub table: Str,
    pub rows: i64,
    pub data_mb: f64,
    pub index_mb: f64,
    /// 行均字节数：details 这类 TEXT 列会把它拉高
    pub bytes_per_row: f64,
}

#[derive(Debug, Serialize)]
pub struct DbCheckReport {
    pub db_name: Str,
    pub db_host: Str,
    pub server_version: Str,
    pub charset: Str,
    pub collation: Str,
    pub items: Vec<CheckItem>,
    pub tables: Vec<TableStat>,
    /// 汇总：error / warn / ok 各自数量
    pub error_count: usize,
    pub warn_count: usize,
    pub ok_count: usize,
}

fn push(items: &mut Vec<CheckItem>, group: &str, name: impl Into<Str>, level: &str, detail: impl Into<Str>) {
    items.push(CheckItem {
        group: group.to_string(),
        name: name.into(),
        level: level.to_string(),
        detail: detail.into(),
        fix_key: None,
    });
}

/// 同上，但标记该项可被一键修复。
fn push_fixable(
    items: &mut Vec<CheckItem>,
    group: &str,
    name: impl Into<Str>,
    level: &str,
    detail: impl Into<Str>,
    fix: FixKind,
) {
    items.push(CheckItem {
        group: group.to_string(),
        name: name.into(),
        level: level.to_string(),
        detail: detail.into(),
        fix_key: Some(fix.key().to_string()),
    });
}

/// 表是否存在。表名来自代码内白名单，不来自外部输入。
async fn table_exists(pool: &MySqlPool, table: &str) -> Result<bool, Str> {
    let found: Option<Str> = sqlx::query_scalar(
        "SELECT table_name FROM information_schema.TABLES \
         WHERE table_schema = DATABASE() AND table_name = ?",
    )
    .bind(table)
    .fetch_optional(pool)
    .await
    .map_err(|err| format!("查询表信息失败: {err}"))?;
    Ok(found.is_some())
}

/// 某张表的索引名列表。
async fn index_names(pool: &MySqlPool, table: &str) -> Result<Vec<Str>, Str> {
    sqlx::query_scalar::<_, Str>(
        "SELECT DISTINCT index_name FROM information_schema.STATISTICS \
         WHERE table_schema = DATABASE() AND table_name = ? ORDER BY index_name",
    )
    .bind(table)
    .fetch_all(pool)
    .await
    .map_err(|err| format!("查询索引失败: {err}"))
}

/// 某张表是否存在指定列。
pub(crate) async fn column_exists(pool: &MySqlPool, table: &str, column: &str) -> Result<bool, Str> {
    let found: Option<Str> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.COLUMNS \
         WHERE table_schema = DATABASE() AND table_name = ? AND column_name = ?",
    )
    .bind(table)
    .bind(column)
    .fetch_optional(pool)
    .await
    .map_err(|err| format!("查询列信息失败: {err}"))?;
    Ok(found.is_some())
}

/// 执行一条只返回计数的 SQL（SQL 由代码内常量提供，不含外部输入）。
/// `MySQL` 的 COUNT(*) 返回 BIGINT UNSIGNED，直接按 i64 解码会报 mismatched types；
/// 这里统一包一层 `SELECT CAST((...) AS SIGNED)` 再取。
async fn count_of(pool: &MySqlPool, sql: &str) -> Result<i64, Str> {
    let signed = format!("SELECT CAST(({sql}) AS SIGNED)");
    sqlx::query_scalar::<_, i64>(&signed)
        .fetch_one(pool)
        .await
        .map_err(|err| format!("统计失败: {err}"))
}

/// 必需的六张业务表。缺任何一张，对应功能整块不可用。
const REQUIRED_TABLES: [&str; 6] = [
    "mcs_by_takuya_work_orders",
    "mcs_by_takuya_logs",
    "mcs_by_takuya_users",
    "mcs_by_takuya_roles",
    "mcs_by_takuya_departments",
    "mcs_by_takuya_versions",
];

/// 1. 必需表是否存在。
async fn check_required_tables(pool: &MySqlPool, items: &mut Vec<CheckItem>) -> Result<(), Str> {
    for table in REQUIRED_TABLES {
        if table_exists(pool, table).await? {
            push(items, "表结构", table, "ok", "存在");
        } else {
            push(items, "表结构", table, "error", "缺失，相关功能不可用");
        }
    }
    Ok(())
}

/// 返回缺失的必需表名（空表示齐全）。
///
/// 供切换数据库前的探测使用：目标库若缺表，切过去也是不可用状态，不如不切。
pub async fn missing_required_tables(pool: &MySqlPool) -> Result<Vec<Str>, Str> {
    let mut missing = Vec::new();
    for table in REQUIRED_TABLES {
        if !table_exists(pool, table).await? {
            missing.push(table.to_string());
        }
    }
    Ok(missing)
}

/// 2. 迁移 001 / 004 的产物是否到位（两者都能一键修复）。
async fn check_migrations(pool: &MySqlPool, items: &mut Vec<CheckItem>) -> Result<(), Str> {
    if table_exists(pool, "mcs_by_takuya_audit").await? {
        push(items, "迁移", "审计表 mcs_by_takuya_audit", "ok", "已建立（001）");
    } else {
        push_fixable(
            items,
            "迁移",
            "审计表 mcs_by_takuya_audit",
            "warn",
            "未建立：管理员登录与删除操作不会留痕（可点右侧「修复」建立）",
            FixKind::AuditTable,
        );
    }
    if column_exists(pool, "mcs_by_takuya_work_orders", "edit_product_path").await? {
        push(items, "迁移", "工单表 edit_product_path 列", "ok", "已存在（004）");
    } else {
        push_fixable(
            items,
            "迁移",
            "工单表 edit_product_path 列",
            "warn",
            "缺失：成品路径无法保存（可点右侧「修复」添加可空列）",
            FixKind::EditProductPathColumn,
        );
    }
    Ok(())
}

/// 3. 管理员密码落库状态：设置表是否就绪、库内密码是否已设置、摘要格式是否可用。
///
/// 密码摘要本身绝不进入报告（只报「已设置/未设置」与格式是否合法）。
async fn check_admin_password(pool: &MySqlPool, items: &mut Vec<CheckItem>) -> Result<(), Str> {
    if !table_exists(pool, "app_system_settings").await? {
        push_fixable(
            items,
            "管理员密码",
            "设置表 app_system_settings",
            "warn",
            "未建立：管理员密码只能依赖 .env（可点右侧「修复」建立设置表）",
            FixKind::SystemSettingsTable,
        );
        return Ok(());
    }
    push(items, "管理员密码", "设置表 app_system_settings", "ok", "存在");

    match load_admin_password_hash(pool).await {
        Some(hash) => {
            // 格式自检：算法前缀 + 4 段结构。格式不对时登录会一律失败，必须标出来。
            let well_formed = hash.starts_with("pbkdf2_sha256$") && hash.split('$').count() == 4;
            if well_formed {
                push(
                    items,
                    "管理员密码",
                    "库内管理员密码",
                    "ok",
                    "已设置（登录优先用库内密码，.env 仅作回退）",
                );
            } else {
                push(
                    items,
                    "管理员密码",
                    "库内管理员密码",
                    "error",
                    "摘要格式无法识别，管理员登录会一直失败：请在设置页重设密码",
                );
            }
        }
        None => push(
            items,
            "管理员密码",
            "库内管理员密码",
            "warn",
            "未设置：当前只能依赖 .env 的 ADMIN_PASSWORD；建议在设置页设置以便在线修改",
        ),
    }
    Ok(())
}

/// 3. 关键索引：这些索引是列表与日志查询走索引的前提，缺失会退化为全表扫描。
async fn check_indexes(pool: &MySqlPool, items: &mut Vec<CheckItem>) -> Result<(), Str> {
    let log_indexes = if table_exists(pool, "mcs_by_takuya_logs").await? {
        index_names(pool, "mcs_by_takuya_logs").await?
    } else {
        Vec::new()
    };
    for (name, why, fix) in [
        (
            "idx_logs_order_time",
            "按工单查进度日志",
            FixKind::LogsOrderTimeIndex,
        ),
        (
            "idx_logs_action_time",
            "日志中心按操作类型筛选",
            FixKind::LogsActionTimeIndex,
        ),
    ] {
        if log_indexes.iter().any(|i| i == name) {
            push(
                items,
                "索引",
                format!("logs.{name}"),
                "ok",
                format!("存在（{why}）"),
            );
        } else {
            push_fixable(
                items,
                "索引",
                format!("logs.{name}"),
                "warn",
                format!("缺失：{why} 会退化为全表扫描（可点右侧「修复」建立）"),
                fix,
            );
        }
    }
    Ok(())
}

/// 用户表：IP 唯一、角色非空。
async fn check_users(pool: &MySqlPool, items: &mut Vec<CheckItem>) -> Result<(), Str> {
    let dup: i64 = count_of(
        pool,
        "SELECT COUNT(*) FROM ( \
           SELECT ip FROM mcs_by_takuya_users WHERE ip IS NOT NULL AND ip <> '' \
           GROUP BY ip HAVING COUNT(*) > 1 \
         ) t",
    )
    .await?;
    if dup == 0 {
        push(items, "数据一致性", "用户表 IP 唯一", "ok", "无重复");
    } else {
        push(
            items,
            "数据一致性",
            "用户表 IP 唯一",
            "error",
            format!("{dup} 个 IP 重复登记：同一台机器会被随机识别成不同身份"),
        );
    }
    let empty_role: i64 = count_of(
        pool,
        "SELECT COUNT(*) FROM mcs_by_takuya_users WHERE role IS NULL OR role = ''",
    )
    .await?;
    if empty_role == 0 {
        push(items, "数据一致性", "用户角色非空", "ok", "全部已配置");
    } else {
        push(
            items,
            "数据一致性",
            "用户角色非空",
            "warn",
            format!("{empty_role} 个用户没有角色，登录后无法办理任何工单"),
        );
    }
    Ok(())
}

/// 工单表：产线关联不能悬空。
async fn check_orders(pool: &MySqlPool, items: &mut Vec<CheckItem>) -> Result<(), Str> {
    let orphan: i64 = count_of(
        pool,
        "SELECT COUNT(*) FROM mcs_by_takuya_work_orders wo \
         LEFT JOIN mcs_by_takuya_departments d ON wo.department_id = d.id \
         WHERE wo.department_id IS NULL OR d.id IS NULL",
    )
    .await?;
    if orphan == 0 {
        push(items, "数据一致性", "工单产线关联", "ok", "全部指向有效产线");
    } else {
        push(
            items,
            "数据一致性",
            "工单产线关联",
            "warn",
            format!("{orphan} 张工单的产线不存在或为空，这些工单不会出现在任何人的列表里"),
        );
    }
    Ok(())
}

/// 日志表：`order_id` 为空的条数（只报数，不算异常）。
async fn check_logs(pool: &MySqlPool, items: &mut Vec<CheckItem>) -> Result<(), Str> {
    let no_order: i64 = count_of(
        pool,
        "SELECT COUNT(*) FROM mcs_by_takuya_logs WHERE order_id IS NULL OR order_id = ''",
    )
    .await?;
    // 非工单日志（管理员登录等）本来就没有 order_id，不算异常
    push(
        items,
        "数据一致性",
        "日志 order_id 为空",
        "ok",
        format!("{no_order} 条（管理员/系统级日志，属正常）"),
    );
    Ok(())
}

/// 4. 数据一致性（逐个表探测，表不存在就整段跳过）。
async fn check_consistency(pool: &MySqlPool, items: &mut Vec<CheckItem>) -> Result<(), Str> {
    if table_exists(pool, "mcs_by_takuya_users").await? {
        check_users(pool, items).await?;
    }
    if table_exists(pool, "mcs_by_takuya_work_orders").await? {
        check_orders(pool, items).await?;
    }
    if table_exists(pool, "mcs_by_takuya_logs").await? {
        check_logs(pool, items).await?;
    }
    Ok(())
}

/// 5. 表规模。
///
/// `TABLE_ROWS` / `DATA_LENGTH` / `INDEX_LENGTH` 都是 `MySQL` 的估算值，转 `f64`
/// 只用于展示 MB 量级，精度损失可忽略。
#[allow(clippy::cast_precision_loss)]
async fn table_stats(pool: &MySqlPool) -> Result<Vec<TableStat>, Str> {
    // 这些列都是 BIGINT UNSIGNED，直接用 i64 解码会报 mismatched types；
    // 在 SQL 里 CAST 成有符号再取，表大小不会超过 i64 范围。
    let rows: Vec<(Str, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT TABLE_NAME, \
                CAST(TABLE_ROWS AS SIGNED), \
                CAST(DATA_LENGTH AS SIGNED), \
                CAST(INDEX_LENGTH AS SIGNED), \
                CAST(CASE WHEN TABLE_ROWS > 0 \
                     THEN (DATA_LENGTH + INDEX_LENGTH) / TABLE_ROWS ELSE 0 END AS SIGNED) \
         FROM information_schema.TABLES \
         WHERE table_schema = DATABASE() \
         ORDER BY (DATA_LENGTH + INDEX_LENGTH) DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|err| format!("查询表规模失败: {err}"))?;
    Ok(rows
        .into_iter()
        .map(|(table, n, data, index, per_row)| TableStat {
            table,
            rows: n,
            data_mb: data as f64 / 1_048_576.0,
            index_mb: index as f64 / 1_048_576.0,
            bytes_per_row: per_row as f64,
        })
        .collect())
}

/// 大表提醒：MySQL 的 `TABLE_ROWS` 是估算值，量级够了才有意义。
fn flag_large_tables(tables: &[TableStat], items: &mut Vec<CheckItem>) {
    for stat in tables {
        if stat.rows > 5_000_000 {
            push(
                items,
                "容量",
                format!("{} 行数偏大", stat.table),
                "warn",
                format!("约 {} 行：建议按时间分区或归档历史数据", stat.rows),
            );
        }
    }
}

/// 数据库检查：表结构、关键索引、数据一致性、迁移状态、表规模。
/// 全部只读（`information_schema` + COUNT），不改任何数据。
///
/// 五段检查各自成函数（T18），这里只做编排与汇总计数，便于单独核对某一段。
pub async fn check_database(
    pool: &MySqlPool,
    db_name: &str,
    db_host: &str,
) -> Result<DbCheckReport, Str> {
    let mut items: Vec<CheckItem> = Vec::new();

    let version: Str = sqlx::query_scalar("SELECT VERSION()")
        .fetch_one(pool)
        .await
        .map_err(|err| format!("读取数据库版本失败: {err}"))?;
    let charset: Str = sqlx::query_scalar("SELECT @@character_set_database")
        .fetch_one(pool)
        .await
        .unwrap_or_else(|_| Str::from("未知"));
    let collation: Str = sqlx::query_scalar("SELECT @@collation_database")
        .fetch_one(pool)
        .await
        .unwrap_or_else(|_| Str::from("未知"));

    check_required_tables(pool, &mut items).await?;
    check_migrations(pool, &mut items).await?;
    check_admin_password(pool, &mut items).await?;
    check_indexes(pool, &mut items).await?;
    check_consistency(pool, &mut items).await?;
    let tables = table_stats(pool).await?;
    flag_large_tables(&tables, &mut items);

    let error_count = items.iter().filter(|i| i.level == "error").count();
    let warn_count = items.iter().filter(|i| i.level == "warn").count();
    let ok_count = items.iter().filter(|i| i.level == "ok").count();

    Ok(DbCheckReport {
        db_name: db_name.to_string(),
        db_host: db_host.to_string(),
        server_version: version,
        charset,
        collation,
        items,
        tables,
        error_count,
        warn_count,
        ok_count,
    })
}

// ---------------------------------------------------------------------------
// 数据库自动修复（仅限结构，绝不改业务数据）
// ---------------------------------------------------------------------------

/// 可自动修复的项。每项都是幂等的结构变更：
/// 缺表就建、缺列就加（可空）、缺索引就加。都不触碰已有行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixKind {
    AuditTable,
    EditProductPathColumn,
    LogsOrderTimeIndex,
    LogsActionTimeIndex,
    SystemSettingsTable,
}

impl FixKind {
    /// 从标识符解析。只接受下面这五个固定值，拒绝其他任何输入。
    pub fn parse(key: &str) -> Option<Self> {
        match key {
            "audit_table" => Some(Self::AuditTable),
            "edit_product_path" => Some(Self::EditProductPathColumn),
            "logs_order_time_index" => Some(Self::LogsOrderTimeIndex),
            "logs_action_time_index" => Some(Self::LogsActionTimeIndex),
            "system_settings_table" => Some(Self::SystemSettingsTable),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::AuditTable => "audit_table",
            Self::EditProductPathColumn => "edit_product_path",
            Self::LogsOrderTimeIndex => "logs_order_time_index",
            Self::LogsActionTimeIndex => "logs_action_time_index",
            Self::SystemSettingsTable => "system_settings_table",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AuditTable => "建立审计表 mcs_by_takuya_audit",
            Self::EditProductPathColumn => "为工单表添加 edit_product_path 列",
            Self::LogsOrderTimeIndex => "为日志表建索引 idx_logs_order_time(order_id, 时间)",
            Self::LogsActionTimeIndex => "为日志表建索引 idx_logs_action_time(action_type, 时间)",
            Self::SystemSettingsTable => "建立系统设置表 app_system_settings（管理员密码等设置）",
        }
    }
}

/// 全部可修复项（供测试遍历验证幂等；前端展示依赖检查结果里的 `fix_key`）。
#[cfg(test)]
#[allow(dead_code)]
pub const FIXABLE: [FixKind; 5] = [
    FixKind::AuditTable,
    FixKind::EditProductPathColumn,
    FixKind::LogsOrderTimeIndex,
    FixKind::LogsActionTimeIndex,
    FixKind::SystemSettingsTable,
];

/// 单项修复结果。
#[derive(Debug, Serialize)]
pub struct FixOutcome {
    pub key: Str,
    pub label: Str,
    pub applied: bool,
    /// 已经修好时给出说明（幂等，不报错）
    pub message: Str,
}

/// 执行一项修复。DDL 全部是代码内常量，不含任何外部输入；
/// 时间列名先从 `information_schema` 读出再拼进 DDL，避免写死列名出错。
pub async fn apply_fix(pool: &MySqlPool, kind: FixKind) -> Result<FixOutcome, Str> {
    let mut outcome = FixOutcome {
        key: kind.key().to_string(),
        label: kind.label().to_string(),
        applied: false,
        message: Str::new(),
    };

    match kind {
        FixKind::AuditTable => {
            if table_exists(pool, "mcs_by_takuya_audit").await? {
                outcome.message = Str::from("已存在，无需修复");
                return Ok(outcome);
            }
            sqlx::query(
                "CREATE TABLE IF NOT EXISTS mcs_by_takuya_audit ( \
                   id INT AUTO_INCREMENT PRIMARY KEY, \
                   action VARCHAR(64) NOT NULL, \
                   detail TEXT NULL, \
                   ip_address VARCHAR(45) NULL DEFAULT '', \
                   created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP, \
                   KEY idx_action (action), \
                   KEY idx_created (created_at) \
                 ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
            )
            .execute(pool)
            .await
            .map_err(|err| format!("建立审计表失败: {err}"))?;
            outcome.applied = true;
            outcome.message = Str::from("已建立");
        }
        FixKind::EditProductPathColumn => {
            if column_exists(pool, "mcs_by_takuya_work_orders", "edit_product_path").await? {
                outcome.message = Str::from("已存在，无需修复");
                return Ok(outcome);
            }
            sqlx::query(
                "ALTER TABLE mcs_by_takuya_work_orders \
                 ADD COLUMN edit_product_path VARCHAR(500) DEFAULT NULL",
            )
            .execute(pool)
            .await
            .map_err(|err| format!("添加列失败: {err}"))?;
            outcome.applied = true;
            outcome.message = Str::from("已添加（可空列，不影响现有数据）");
        }
        FixKind::SystemSettingsTable => {
            if table_exists(pool, "app_system_settings").await? {
                outcome.message = Str::from("已存在，无需修复");
                return Ok(outcome);
            }
            sqlx::query(
                "CREATE TABLE IF NOT EXISTS app_system_settings ( \
                    setting_key VARCHAR(100) PRIMARY KEY, \
                    setting_value VARCHAR(1000) NOT NULL DEFAULT '', \
                    updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP \
                ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
            )
            .execute(pool)
            .await
            .map_err(|err| format!("建立设置表失败: {err}"))?;
            outcome.applied = true;
            outcome.message = Str::from("已建立（之后可在设置页设置管理员密码）");
        }
        FixKind::LogsOrderTimeIndex | FixKind::LogsActionTimeIndex => {
            if !table_exists(pool, "mcs_by_takuya_logs").await? {
                return Err(String::from("日志表不存在，无法建索引"));
            }
            let index_name = if kind == FixKind::LogsOrderTimeIndex {
                "idx_logs_order_time"
            } else {
                "idx_logs_action_time"
            };
            if index_names(pool, "mcs_by_takuya_logs")
                .await?
                .iter()
                .any(|n| n == index_name)
            {
                outcome.message = Str::from("已存在，无需修复");
                return Ok(outcome);
            }
            // 时间列名从库里读，不写死；索引名与列名都来自代码常量与 information_schema。
            let time_col = log_time_column(pool).await?;
            let first_col = if kind == FixKind::LogsOrderTimeIndex {
                "order_id"
            } else {
                "action_type"
            };
            let ddl = format!(
                "ALTER TABLE mcs_by_takuya_logs ADD INDEX {index_name} ({first_col}, {time_col})"
            );
            sqlx::query(&ddl)
                .execute(pool)
                .await
                .map_err(|err| format!("建索引失败: {err}"))?;
            outcome.applied = true;
            outcome.message = Str::from("已建立");
        }
    }
    Ok(outcome)
}

/// 日志表的时间列名（表里只有一个 datetime 列，按 `information_schema` 的列序第 3 位取）。
async fn log_time_column(pool: &MySqlPool) -> Result<Str, Str> {
    let name: Option<Str> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.COLUMNS \
         WHERE table_schema = DATABASE() AND table_name = 'mcs_by_takuya_logs' \
           AND data_type IN ('datetime', 'timestamp') \
         ORDER BY ordinal_position LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|err| format!("读取日志表时间列失败: {err}"))?;
    name.ok_or_else(|| String::from("日志表没有 datetime 列，无法建时间索引"))
}

#[cfg(test)]
mod tests {
    use super::{FixKind, FIXABLE};

    #[test]
    fn parse_accepts_every_fixable_key() {
        for kind in FIXABLE {
            assert_eq!(FixKind::parse(kind.key()), Some(kind), "key 反解失败: {}", kind.key());
        }
        // 可修复项增加/删除时，这里与前端 `DbFixOutcome` 的渲染顺序要一起改
        assert_eq!(FIXABLE.len(), 5, "可修复项表长度变了就要同步这里与前端");
    }

    #[test]
    fn parse_rejects_anything_else() {
        // 前端可能传来任意字符串；除白名单固定值外一律 None，不做前缀/大小写宽容
        for bad in [
            "", "audit", "Audit_Table", "AUDIT_TABLE", "audit_table ", " audit_table",
            "logs_order_time", "idx_logs_order_time", "logs_action_time_index_x", "drop table",
            "audit_table;DROP", "../audit_table", "system_settings", "app_system_settings",
            "System_Settings_Table",
        ] {
            assert_eq!(FixKind::parse(bad), None, "不应接受 {bad:?}");
        }
    }

    #[test]
    fn key_and_label_are_stable_and_non_empty() {
        // key 是前后端契约（写进 check 结果的 fix_key），label 是给人看的文案；
        // 两者都必须非空、且四个 key 互不重复。
        let mut seen = Vec::new();
        for kind in FIXABLE {
            assert!(!kind.key().is_empty());
            assert!(!kind.label().is_empty(), "{} 没有文案", kind.key());
            assert!(!seen.contains(&kind.key()), "key 重复: {}", kind.key());
            seen.push(kind.key());
        }
        assert_eq!(
            seen,
            vec![
                "audit_table",
                "edit_product_path",
                "logs_order_time_index",
                "logs_action_time_index",
                "system_settings_table"
            ],
            "顺序与 FIXABLE 必须一致，前端按这个顺序渲染修复按钮"
        );
    }

    #[test]
    fn key_is_round_trip_stable() {
        // key() 与 parse() 必须互为逆运算，否则 apply_fix 拿不到对应的 kind
        for kind in FIXABLE {
            let parsed = FixKind::parse(kind.key()).expect("自身 key 必须可解析");
            assert_eq!(parsed.key(), kind.key());
            assert_eq!(parsed, kind);
        }
    }
}
