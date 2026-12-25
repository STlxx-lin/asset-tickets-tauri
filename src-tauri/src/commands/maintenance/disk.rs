//! 删除工单 / 路径检查与删除 / 清理视频源：这一组都会**真的删素材盘上的文件**，
//! 因此每条命令都先过 `nas_policy::ensure_writable` 与 `require_admin` 两道闸门，
//! 且把递归 walk / 删除整体放进阻塞线程池。

use std::sync::Arc;

use serde::Deserialize;
use sqlx::MySqlPool;
use tauri::State;

use crate::admin_order;
use crate::commands::AppState;
use crate::db;
use crate::nas_policy;
use crate::orders;
use crate::paths;
use crate::permissions;

#[derive(Debug, Deserialize)]
pub struct OrderIdArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    #[serde(rename = "orderId")]
    pub order_id: String,
}

pub(crate) async fn load_key(
    pool: &MySqlPool,
    order_id: &str,
) -> Result<(paths::OrderKey, Option<String>), String> {
    let order = orders::get_order_brief(pool, order_id)
        .await?
        .ok_or_else(|| format!("工单{order_id}不存在（可能已被删除），请刷新工单列表"))?;
    let key = paths::OrderKey {
        department: order.department,
        id: order.id,
        model: order.model,
        name: order.name,
    };
    Ok((key, order.edit_product_path))
}

/// 删除预览：列出全部关联路径与存在状态（管理员确认前查看）。
#[tauri::command]
pub async fn order_delete_preview(
    state: State<'_, Arc<AppState>>,
    args: OrderIdArgs,
) -> Result<admin_order::DeletePreview, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let (key, product) = load_key(pool, &args.order_id).await?;
    // 24 条模板路径的 exists 探测走的是网络盘：必须放到阻塞线程池
    tauri::async_runtime::spawn_blocking(move || admin_order::delete_preview(&key, product.as_deref()))
        .await
        .map_err(|err| format!("删除预览线程异常: {err}"))
}

/// 删除工单（仅管理员）：先删磁盘路径，全部成功后再删数据库行。
#[tauri::command]
pub async fn order_delete(
    state: State<'_, Arc<AppState>>,
    args: OrderIdArgs,
) -> Result<admin_order::DeleteOutcome, String> {
    state.require_admin(args.admin_token)?;
    nas_policy::ensure_writable("删除工单")?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let (key, product) = load_key(pool, &args.order_id).await?;
    let outcome = admin_order::delete_order(pool, &key, product.as_deref()).await?;
    let _ = orders::add_log(pool, "管理员", "删除工单", &format!("ID={}", key.id), "", "管理员").await;
    crate::commands::gallery::invalidate_cache();
    db::audit(pool, "order_delete", &format!("删除工单 ID={} 部门={} 名称={}", key.id, key.department, key.name), "").await;
    Ok(outcome)
}

/// 路径检查（仅管理员）：逐个目录统计文件、空目录、垃圾文件与最后修改时间。
#[tauri::command]
pub async fn order_path_check(
    state: State<'_, Arc<AppState>>,
    args: OrderIdArgs,
) -> Result<Vec<admin_order::PathInspection>, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let (key, _) = load_key(pool, &args.order_id).await?;
    // 先取日志（异步 SQL），再逐目录 walk（同步 IO）——walk 必须离开 tokio worker
    let rows = admin_order::order_log_rows(pool, &key.id).await?;
    tauri::async_runtime::spawn_blocking(move || admin_order::inspect_paths(&key, &rows))
        .await
        .map_err(|err| format!("路径检查线程异常: {err}"))
}

#[derive(Debug, Deserialize)]
pub struct DeletePathArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    #[serde(rename = "orderId")]
    pub order_id: String,
    pub path: String,
}

/// 删除单个检查路径（仅管理员，只允许本工单的模板路径）。
#[tauri::command]
pub async fn order_path_delete(
    state: State<'_, Arc<AppState>>,
    args: DeletePathArgs,
) -> Result<(), String> {
    state.require_admin(args.admin_token)?;
    nas_policy::ensure_writable("删除路径")?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let (key, _) = load_key(pool, &args.order_id).await?;
    // 存在性/白名单/符号链接三重校验 + 递归删除都是同步 IO
    let fs_key = key.clone();
    let fs_path = args.path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        permissions::require_volumes("删除路径")?;
        admin_order::delete_checked_path(&fs_key, &fs_path)
    })
    .await
    .map_err(|err| format!("删除路径线程异常: {err}"))??;
    let _ = orders::add_log(
        pool,
        "管理员",
        "删除工单路径",
        &format!("工单ID={}, 路径={}", key.id, args.path),
        "",
        "管理员",
    )
    .await;
    crate::commands::gallery::invalidate_cache();
    Ok(())
}

/// 清理视频源预览（仅管理员）：会删多少、保留多少 .drp。
#[tauri::command]
pub async fn order_clean_preview(
    state: State<'_, Arc<AppState>>,
    args: OrderIdArgs,
) -> Result<admin_order::CleanPreview, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let (key, _) = load_key(pool, &args.order_id).await?;
    // 逐目录递归统计非 .drp 文件：网络盘上可能走几百毫秒
    let preview = tauri::async_runtime::spawn_blocking(move || admin_order::clean_preview(&key))
        .await
        .map_err(|err| format!("清理预览线程异常: {err}"))?;
    Ok(preview)
}

#[derive(Debug, Deserialize)]
pub struct CleanArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    #[serde(rename = "orderId")]
    pub order_id: String,
    /// 必须等于目标工单，防止前端拿错工单
    #[serde(rename = "confirmId", default)]
    pub confirm_id: Option<String>,
}

/// 清理视频源（仅管理员）：删除源文件目录下非 .drp 的文件。
#[tauri::command]
pub async fn order_clean_video(
    state: State<'_, Arc<AppState>>,
    args: CleanArgs,
) -> Result<admin_order::CleanOutcome, String> {
    state.require_admin(args.admin_token)?;
    nas_policy::ensure_writable("清理视频源")?;
    if args.confirm_id.as_deref() != Some(args.order_id.as_str()) {
        return Err(String::from("确认的工单 ID 与目标不一致，已拒绝执行"));
    }
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let (key, _) = load_key(pool, &args.order_id).await?;
    // 删文件 + 清空目录是同步 IO，必须离开 tokio worker；key 之后写日志还要用，先克隆
    let fs_key = key.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        permissions::require_volumes("清理视频源")?;
        Ok::<_, String>(admin_order::clean_video_source(&fs_key))
    })
    .await
    .map_err(|err| format!("清理视频源线程异常: {err}"))??;
    let _ = orders::add_log(
        pool,
        "管理员",
        "清理视频源文件",
        &format!(
            "工单ID={}, 清理了 {} 个非.drp文件({} bytes), 保留了 {} 个.drp文件",
            key.id, outcome.deleted, outcome.bytes_freed, outcome.drp_kept
        ),
        "",
        "管理员",
    )
    .await;
    db::audit(
        pool,
        "order_clean_video",
        &format!(
            "清理视频源 工单ID={}, 删除 {} 个文件({} bytes)",
            key.id, outcome.deleted, outcome.bytes_freed
        ),
        "",
    )
    .await;
    crate::commands::gallery::invalidate_cache();
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::CleanArgs;

    /// 前端 `orderCleanVideo` 发的是 `confirmId`（api.ts）；键名对不上会让确认值恒为 None，
    /// 清理视频源 100% 被自身防呆拒绝。
    #[test]
    fn clean_args_reads_camel_case_confirm_id() {
        let json = r#"{"adminToken":7,"orderId":"WO-1","confirmId":"WO-1"}"#;
        let args: CleanArgs = serde_json::from_str(json).expect("confirmId 应能反序列化到 confirm_id");
        assert_eq!(args.order_id, "WO-1");
        assert_eq!(args.confirm_id.as_deref(), Some("WO-1"));
    }

    #[test]
    fn clean_args_confirm_id_is_optional() {
        let args: CleanArgs =
            serde_json::from_str(r#"{"orderId":"WO-1"}"#).expect("缺少 confirmId 时应走 default");
        assert!(args.confirm_id.is_none());
    }
}
