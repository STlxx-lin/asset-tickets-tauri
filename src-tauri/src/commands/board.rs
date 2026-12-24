//! 首屏与列表页的唯一数据来源：启动载荷、工单列表、只读详情、下拉字典。
//!
//! 这一组全部只读。部门范围由服务端按本机 IP 反查推导
//! （`AppState::resolve_departments`），前端传上来的 `departments`
//! 参数刻意不用——见 `work_orders` 上的 `unused_variables`。

use std::collections::HashMap;
use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::config::APP_VERSION;
use crate::db::{self, UserRecord};
use crate::local_ip;
use crate::progress::{
    calculate_art_status, calculate_edit_status, calculate_role_finished_steps, LogEvidence,
};

use super::state::AppState;

/// What the boot screen needs: connection state, machine identity, lookups.
#[derive(Debug, Serialize)]
pub struct BootstrapInfo {
    pub app_version: String,
    pub db_connected: bool,
    pub db_error: Option<String>,
    pub local_ip: String,
    pub roles: Vec<String>,
    pub departments: Vec<String>,
    pub users: Vec<UserRecord>,
    pub admin_configured: bool,
    pub latest_version: Option<String>,
    /// 当前实际使用的库与主机：启动页底部的 `DB:` 标签用它渲染，避免写死。
    pub db_name: String,
    pub db_host: String,
    /// 当前库是否生产库。启动页据此把底部标签标成「生产 / 测试」，
    /// 免得用久了忘记自己在哪个库上改数据。
    pub db_prod: bool,
}

/// One dashboard row: the order fields plus the two derived progress labels.
#[derive(Debug, Serialize)]
pub struct OrderRow {
    #[serde(flatten)]
    pub order: serde_json::Value,
    pub art_progress: String,
    pub edit_progress: String,
}

/// Read-only detail payload.
#[derive(Debug, Serialize)]
pub struct OrderDetail {
    pub order: serde_json::Value,
    pub logs: Vec<serde_json::Value>,
    pub art_progress: String,
    pub edit_progress: String,
    pub art_finished_steps: Vec<String>,
    pub edit_finished_steps: Vec<String>,
    pub feedbacks: Vec<db::ReviewFeedback>,
}

/// Read the text form of one field from a JSON object. Missing and null become None.
fn field_of(row: &serde_json::Value, key: &str) -> Option<String> {
    let found = row.get(key);
    if let Some(value) = found {
        if value.is_null() {
            return None;
        }
        if let Some(text) = value.as_str() {
            return Some(text.to_string());
        }
        return Some(value.to_string());
    }
    None
}

pub(crate) fn evidence_of(row: &serde_json::Value) -> LogEvidence {
    LogEvidence {
        order_id: field_of(row, "order_id"),
        action_type: field_of(row, "action_type").unwrap_or_default(),
        details: field_of(row, "details"),
        role: field_of(row, "role"),
        timestamp: field_of(row, "timestamp"),
    }
}


/// 当反馈表尚无记录而工单正处于退回状态时，从最新一条退回日志提取 `原因=` 兜底展示。
pub fn fallback_feedback_from_logs(
    order: &serde_json::Value,
    logs: &[serde_json::Value],
) -> Vec<db::ReviewFeedback> {
    let status = field_of(order, "status").unwrap_or_default();
    let art_status = field_of(order, "art_status").unwrap_or_default();
    let is_rejected = matches!(status.trim(), "重新拍摄" | "后期重新剪辑")
        || art_status.trim() == "美工后期重新制作";
    if !is_rejected {
        return Vec::new();
    }
    for log in logs {
        let action = field_of(log, "action_type").unwrap_or_default();
        if !matches!(
            action.trim(),
            "视频审核退回" | "视频后期审核退回" | "美工后期审批退回"
        ) {
            continue;
        }
        let details = field_of(log, "details").unwrap_or_default();
        if let Some((_, tail)) = details.split_once("原因=") {
            let reason = tail.trim();
            if !reason.is_empty() {
                return vec![db::ReviewFeedback {
                    file_name: action,
                    directory: String::new(),
                    reason: reason.to_string(),
                    created_at: field_of(log, "timestamp").unwrap_or_default(),
                }];
            }
        }
    }
    Vec::new()
}

/// Boot payload: the pool is connected during setup, then IP / roles / departments / users.
///
/// 启动页在等本函数，原来串行的 4 个库查询改为并发：连接池里多个连接
/// 同时发起（部门/角色/用户互不依赖），把 ~4 个 RTT 压成 1 个。
#[tauri::command]
pub async fn bootstrap(state: State<'_, Arc<AppState>>) -> Result<BootstrapInfo, String> {
    let mut roles: Vec<String> = Vec::new();
    let mut departments: Vec<String> = Vec::new();
    let mut users: Vec<UserRecord> = Vec::new();
    let mut latest_version: Option<String> = None;
    let mut db_error = state.connect_error.clone();
    let mut admin_configured = !state.config().pw.trim().is_empty();

    if let Some(pool) = state.pool() {
        let pool = pool.as_ref();
        // 4 个独立查询并发：用户/角色/部门/最新版本。
        // 失败信息集中在 db_error，首个错误优先；其余错误记录到日志。
        let (users_r, roles_r, departments_r, latest_r, admin_hash_r) = tokio::join!(
            db::get_users(pool),
            db::get_roles(pool),
            db::get_departments(pool),
            db::get_latest_version(pool),
            db::load_admin_password_hash(pool),
        );
        match users_r {
            Ok(found) => users = found,
            Err(err) => db_error = Some(err),
        }
        if let Err(err) = roles_r.map(|found| roles = found) {
            db_error.get_or_insert(err);
        }
        if let Err(err) = departments_r.map(|found| departments = found) {
            db_error.get_or_insert(err);
        }
        latest_version = latest_r.ok().flatten();
        admin_configured = admin_configured || admin_hash_r.is_some();

        let registered = users
            .iter()
            .map(|user| user.ip.trim().to_string())
            .collect::<Vec<String>>()
            .join(",");
        let cfg = state.config();

        return Ok(BootstrapInfo {
            app_version: APP_VERSION.to_string(),
            db_connected: db_error.is_none(),
            db_error,
            local_ip: local_ip::detect(&registered, &cfg.db_host),
            roles,
            departments,
            users,
            admin_configured,
            latest_version,
            db_name: cfg.db_name.clone(),
            db_host: cfg.db_host.clone(),
            db_prod: cfg.is_prod_db(),
        });
    }

    let cfg = state.config();
    Ok(BootstrapInfo {
        app_version: APP_VERSION.to_string(),
        db_connected: false,
        db_error: db_error.or_else(|| Some(String::from("数据库未连接"))),
        local_ip: local_ip::detect("", &cfg.db_host),
        roles,
        departments,
        users,
        admin_configured,
        latest_version,
        db_name: cfg.db_name.clone(),
        db_host: cfg.db_host.clone(),
        db_prod: cfg.is_prod_db(),
    })
}

/// 工单表单用的字典项：项目类型 + 项目内容 + 类型到内容的关联映射。只读，供新建/编辑下拉使用。
#[derive(Debug, Serialize)]
pub struct OrderDictionaries {
    pub project_types: Vec<String>,
    pub project_contents: Vec<String>,
    pub type_contents: HashMap<String, Vec<String>>,
}

#[tauri::command]
pub async fn order_dictionaries(state: State<'_, Arc<AppState>>) -> Result<OrderDictionaries, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    Ok(OrderDictionaries {
        project_types: db::get_project_types(pool).await?,
        project_contents: db::get_project_contents(pool).await?,
        type_contents: db::get_project_type_contents_map(pool).await?,
    })
}

/// Orders of the current user's departments plus derived progress labels.
/// 部门列表由服务端按本机 IP 反查 users 表推导，前端入参一律忽略（防越权看全部门）。
/// An empty resolved list means "no access" and must return nothing (privilege guard).
#[tauri::command]
pub async fn work_orders(
    state: State<'_, Arc<AppState>>,
    #[allow(unused_variables)] departments: Vec<String>,
    #[allow(non_snake_case)] adminToken: Option<u64>,
) -> Result<Vec<OrderRow>, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let began = std::time::Instant::now();
    // 管理员：全部部门；普通用户：本机 IP 反查 users.department
    let departments = state.resolve_departments(pool, adminToken).await?;
    let orders = db::get_work_orders(pool, &departments).await?;
    let after_orders = began.elapsed();
    if orders.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = orders.iter().filter_map(|row| field_of(row, "id")).collect();
    let logs = db::get_logs_by_order_ids(pool, &ids).await?;
    let after_logs = began.elapsed();

    // 按 order_id 预分桶：避免每张工单都全量扫一遍日志（O(工单 × 日志)）。
    let mut by_order: std::collections::HashMap<&str, Vec<LogEvidence>> =
        std::collections::HashMap::with_capacity(orders.len());
    for log in &logs {
        if let Some(order_id) = log.order_id.as_deref() {
            by_order.entry(order_id).or_default().push(log.clone());
        }
    }

    let rows: Vec<OrderRow> = orders
        .into_iter()
        .map(|order| {
            let input = db::to_progress_input(&order);
            let own_logs: &[LogEvidence] = by_order
                .get(input.id.as_str())
                .map(Vec::as_slice)
                .unwrap_or_default();
            OrderRow {
                art_progress: calculate_art_status(&input, own_logs),
                edit_progress: calculate_edit_status(&input, own_logs),
                order,
            }
        })
        .collect();
    log::debug!(
        "work_orders: departments={} rows={} orders={:?} logs={:?} total={:?}",
        departments.len(),
        rows.len(),
        after_orders,
        after_logs - after_orders,
        began.elapsed()
    );
    Ok(rows)
}

/// Read-only detail: re-query the order (list snapshots go stale) plus its log timeline.
///
/// 三个查询并发：工单主行 / 时间线日志 / 审核反馈互不依赖，
/// 用 `tokio::try_join!` 在同一个连接池里并行发出，省两次 RTT。
#[tauri::command]
pub async fn work_order_detail(
    state: State<'_, Arc<AppState>>,
    order_id: String,
) -> Result<Option<OrderDetail>, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();

    // 工单主行 + 时间线并发；审核反馈表可能不存在（老库）/查询失败，容错处理不阻塞详情打开
    let (order, logs, feedbacks_raw) = tokio::try_join!(
        db::get_work_order_by_id(pool, &order_id),
        db::get_order_logs(pool, &order_id),
        async { Ok::<_, String>(db::get_review_feedback(pool, &order_id).await.unwrap_or_default()) },
    )?;

    let Some(order) = order else {
        return Ok(None);
    };
    let evidence: Vec<LogEvidence> = logs.iter().map(evidence_of).collect();
    let input = db::to_progress_input(&order);
    let finished = calculate_role_finished_steps(&input, &evidence);
    let mut feedbacks = feedbacks_raw;
    if feedbacks.is_empty() {
        feedbacks = fallback_feedback_from_logs(&order, &logs);
    }
    Ok(Some(OrderDetail {
        art_progress: calculate_art_status(&input, &evidence),
        edit_progress: calculate_edit_status(&input, &evidence),
        art_finished_steps: finished.art,
        edit_finished_steps: finished.edit,
        feedbacks,
        order,
        logs,
    }))
}
