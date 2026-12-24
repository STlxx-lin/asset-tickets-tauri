//! 路径权限盘查（只读）：按角色展开基础目录后逐项探测读写。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::AppState;
use crate::db;
use crate::permissions;


/// 路径权限检查：按角色展开基础目录并逐项探测读写（仅管理员）。
#[derive(Debug, Deserialize)]
pub struct PermissionArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    /// 管理员传空数组 = 检查全部角色
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub departments: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PermissionReport {
    pub share_reachable: bool,
    pub targets: usize,
    pub results: Vec<permissions::PermissionResult>,
}

#[tauri::command]
pub async fn path_permission_check(
    state: State<'_, Arc<AppState>>,
    args: PermissionArgs,
) -> Result<PermissionReport, String> {
    state.require_admin(args.admin_token)?;
    let departments = if args.departments.is_empty() {
        let pool = state.require_pool()?;
        db::get_departments(pool.as_ref()).await?
    } else {
        args.departments.clone()
    };
    let roles = if args.roles.is_empty() {
        vec![
            "摄影".to_string(),
            "美工".to_string(),
            "剪辑".to_string(),
            "视频审核".to_string(),
            "视频后期审核".to_string(),
            "美工后期审批".to_string(),
            "运营".to_string(),
            "销售".to_string(),
            "采购".to_string(),
        ]
    } else {
        args.roles.clone()
    };
    // target 展开（读角色/部门目录模板）与逐项探测（带 2 秒超时、read_dir）都是同步 IO，
    // 连 share_reachable 的共享盘探测一起放进阻塞线程池，不占异步运行时
    let (targets, results, share_reachable) = tauri::async_runtime::spawn_blocking(move || {
        let targets = permissions::expand_targets(&roles, &departments);
        let count = targets.len();
        let results = permissions::check_all(&targets);
        (count, results, permissions::share_reachable())
    })
    .await
    .map_err(|err| format!("权限检查线程异常: {err}"))?;
    Ok(PermissionReport {
        share_reachable,
        targets,
        results,
    })
}
