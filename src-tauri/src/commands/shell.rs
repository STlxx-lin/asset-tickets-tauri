//! 桌面壳层命令：版本闸门、打开目录、任务面板、报表、只读标记、前端日志，
//! 以及创建工单反馈。
//!
//! 这里既不碰工单办理链，也不碰系统设置。唯一的写操作是 `order_feedback`
//! ——它只往外部工单系统发一次请求并补一条本地日志，不回写工单状态。

use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::config::APP_VERSION;
use crate::db;
use crate::nas_policy;
use crate::orders;
use crate::paths;
use crate::remote;

use super::maintenance::OrderIdArgs;
use super::state::AppState;

#[derive(Debug, Serialize)]
pub struct GateInfo {
    pub version: String,
    pub latest: Option<String>,
    pub expired: bool,
}

fn spawn_open_folder(path: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    cmd.spawn()
        .map_err(|err| format!("启动文件管理器失败（{}）: {err}", path.to_string_lossy()))?;
    Ok(())
}

/// 打开工单所属部门的「01原始素材」根目录（部门子目录优先，不存在时退回 01原始素材 根目录）。
#[tauri::command]
// Tauri IPC 入参由前端反序列化后按值传入，改 `&str` 会破坏命令宏签名
#[allow(clippy::needless_pass_by_value)]
pub fn open_order_raw_root(department: String) -> Result<String, String> {
    let dept = department.trim();
    if dept.contains("..") || dept.contains('/') || dept.contains('\\') || dept.contains('\0') {
        return Err(String::from("非法部门路径参数"));
    }
    let raw_root = paths::volumes().join("01原始素材");
    let dept_dir = if dept.is_empty() {
        raw_root.clone()
    } else {
        raw_root.join(dept)
    };
    let target = if dept_dir.exists() {
        dept_dir
    } else if raw_root.exists() {
        raw_root
    } else {
        return Err(format!("素材根目录不存在: {}", dept_dir.to_string_lossy()));
    };
    spawn_open_folder(&target)?;
    Ok(target.to_string_lossy().into_owned())
}

/// 创建工单反馈（仅管理员）：只在外部工单系统建单，不回写本地库（与 Python 版一致）。
#[tauri::command]
pub async fn order_feedback(
    state: State<'_, Arc<AppState>>,
    args: OrderIdArgs,
) -> Result<String, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let order = orders::get_order_brief(pool, &args.order_id)
        .await?
        .ok_or_else(|| format!("工单{}不存在（可能已被删除），请刷新工单列表", args.order_id))?;
    let db_order = db::get_work_order_by_id(pool, &args.order_id).await?;
    let text_of = |key: &str| -> String {
        db_order
            .as_ref()
            .and_then(|row| row.get(key))
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let payload = remote::CreatePayload {
        id: order.id.clone(),
        model: order.model.clone(),
        name: order.name.clone(),
        requester: text_of("requester"),
        status: order.status.clone(),
        project_type: text_of("project_type"),
        project_content: text_of("project_content"),
    };
    let token = orders::api_token(pool, &state.config().api_token).await;
    let outcome = remote::create_order(&payload, &token).await;
    match &outcome {
        Ok(()) => {
            let _ = orders::add_log(
                pool,
                "管理员",
                "创建工单反馈",
                &format!("ID={}", order.id),
                "",
                "管理员",
            )
            .await;
        }
        Err(err) => log::warn!("创建工单反馈 {err}"),
    }
    outcome.map(|()| format!("工单 {} 反馈已提交到外部系统", order.id))
}

/// 任务面板：拉取当前会话的文件任务列表。
#[tauri::command]
pub fn file_tasks() -> Vec<crate::tasks::FileTask> {
    crate::tasks::list()
}

/// 只统计调用者可见的产线，空列表直接返回空报表（与仪表盘同一权限口径）。
#[tauri::command]
pub async fn report_overview(
    state: State<'_, Arc<AppState>>,
    scope: crate::reports::ReportScope,
) -> Result<crate::reports::ReportOverview, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    crate::reports::overview(pool, &scope).await
}

/// 当前是否处于 NAS 只读模式（前端据此隐藏/置灰会写素材盘的操作）。
#[tauri::command]
pub fn nas_readonly_status() -> bool {
    nas_policy::is_read_only()
}

/// Forward a webview error into the Rust log so terminal output shows it.
#[tauri::command]
// 同上：`level` 由前端按值传入，改引用会破坏 IPC 契约
#[allow(clippy::needless_pass_by_value)]
pub fn client_log(level: Option<String>, message: &str) {
    match level.as_deref() {
        Some("error") | None => log::error!(target: "frontend", "{message}"),
        _ => log::info!(target: "frontend", "{message}"),
    }
}

/// Version gate: the DB's newest version beats this build.
#[tauri::command]
pub fn version_gate(latest: Option<String>) -> GateInfo {
    let expired = latest
        .as_deref()
        .is_some_and(|value| db::version_gt(value, APP_VERSION));
    GateInfo {
        version: APP_VERSION.to_string(),
        latest,
        expired,
    }
}
