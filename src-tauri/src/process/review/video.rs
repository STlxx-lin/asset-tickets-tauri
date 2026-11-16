//! 视频审核（初审）：看全部摄影师的上传目录，通过或退回重拍。

use serde::Serialize;
use sqlx::MySqlPool;

use crate::db;
use crate::files;
use crate::orders::{self, OrderBrief};
use crate::paths;

use super::super::{
    key_of, notify_department, ok, record, set_status_synced, Actor, ProcessOutcome, Str,
};

/// 视频审核页上下文：被审核目录与开关、状态门禁。
#[derive(Debug, Serialize)]
pub struct ReviewContext {
    pub enabled: bool,
    pub gate_ok: bool,
    pub gate_message: Option<Str>,
    pub review_dir: Option<Str>,
    pub stock: Option<paths::NodeStock>,
}

pub async fn video_review_context(pool: &MySqlPool, order: &OrderBrief) -> Result<ReviewContext, Str> {
    let enabled = orders::feature_enabled(pool, "video_review_enabled", "1").await;
    let gate_ok = enabled && ["视频审核中", "拍摄完成"].contains(&order.status.as_str());
    let gate_message = if !enabled {
        Some(String::from("视频审核功能未开启"))
    } else if !gate_ok {
        Some(format!(
            "当前工单状态为【{}】，不在视频审核范围（需为 视频审核中 / 拍摄完成）",
            order.status
        ))
    } else {
        None
    };
    let key = key_of(order);
    // 8 个摄影师上传目录逐个递归统计（逐条目读 metadata）是同步 IO，放进阻塞线程池
    let scan_key = key.clone();
    let (dirs, stocks) = tauri::async_runtime::spawn_blocking(move || {
        let dirs: Vec<std::path::PathBuf> = paths::PHOTOGRAPHERS
            .iter()
            .map(|name| paths::photography_upload(name, &scan_key))
            .collect();
        let stocks: Vec<paths::NodeStock> = dirs
            .iter()
            .map(|dir| paths::scan_stock("", dir))
            .filter(|stock| stock.file_count() > 0)
            .collect();
        (dirs, stocks)
    })
    .await
    .map_err(|err| format!("视频审核上下文线程异常: {err}"))?;
    Ok(ReviewContext {
        enabled,
        gate_ok,
        gate_message,
        review_dir: dirs.first().map(|dir| dir.to_string_lossy().to_string()),
        stock: stocks.into_iter().next(),
    })
}

/// 视频审核通过。
pub async fn video_review_approve(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    api_token: &str,
) -> Result<ProcessOutcome, Str> {
    let ctx = video_review_context(pool, order).await?;
    if !ctx.gate_ok {
        return Err(ctx.gate_message.unwrap_or_else(|| String::from("当前状态不可审核")));
    }
    set_status_synced(pool, order, "审核通过", api_token).await?;
    if let Err(err) = db::delete_review_feedback(pool, &order.id).await {
        log::warn!("{err}");
    }
    let trace = record(
        pool,
        actor,
        "视频审核通过",
        format!("工单ID={}, 角色=视频审核", order.id),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(String::from("审核通过"));
    let mut notes = Vec::new();
    notify_department(
        pool,
        &order.department,
        "工单状态变更通知",
        &format!(
            "### 工单号：{}\n- 角色：视频审核\n- 操作：审核通过\n- 状态：审核通过\n- 提示：视频审核已通过，摄影师现在可以分发素材了！",
            order.id
        ),
        &mut notes,
    )
    .await;
    outcome.notes = notes;
    Ok(outcome)
}

/// 视频审核退回重拍：状态先改，文件退回由文件任务期负责。
pub async fn video_review_reject(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    reason: &str,
    token: &str,
) -> Result<ProcessOutcome, Str> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(String::from("重新拍摄必须填写不通过原因"));
    }
    let ctx = video_review_context(pool, order).await?;
    if !ctx.gate_ok {
        return Err(ctx.gate_message.unwrap_or_else(|| String::from("当前状态不可审核")));
    }
    // 先改状态：状态写不进去就不动文件，文件留在原位可重试
    set_status_synced(pool, order, "重新拍摄", token).await?;

    let key = key_of(order);
    let mut moved = 0usize;
    let mut first_dir: Option<String> = None;
    let mut errors: Vec<String> = Vec::new();
    for name in paths::PHOTOGRAPHERS {
        let dir = paths::photography_upload(name, &key);
        let items = files::inventory(&dir).items;
        if items.is_empty() {
            continue;
        }
        let (count, failed) = files::reject_files(&dir, &items);
        if count > 0 && first_dir.is_none() {
            first_dir = Some(dir.to_string_lossy().into_owned());
        }
        moved += count;
        errors.extend(failed);
    }
    if moved == 0 {
        return Err(format!(
            "状态已更新为重新拍摄，但没有文件被移到「不通过」目录{}，请手动检查素材目录或联系管理员",
            if errors.is_empty() {
                String::new()
            } else {
                format!("：{}", errors.iter().take(3).cloned().collect::<Vec<_>>().join("；"))
            }
        ));
    }

    let trace = record(
        pool,
        actor,
        "视频审核退回",
        format!(
            "工单ID={}, 角色=视频审核, 不通过文件数={moved}, 原因={reason}",
            order.id
        ),
    )
    .await?;
    if let Err(err) = db::add_review_feedback(
        pool,
        &order.id,
        &format!("共 {moved} 个文件"),
        first_dir.as_deref().unwrap_or(""),
        reason,
    )
    .await
    {
        log::warn!("{err}");
    }
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(String::from("重新拍摄"));
    if !errors.is_empty() {
        outcome.notes.push(format!(
            "{} 个文件未能退回：{}",
            errors.len(),
            errors.iter().take(3).cloned().collect::<Vec<_>>().join("；")
        ));
    }
    let mut notes = Vec::new();
    let text = format!(
        "### 工单号：{}\n- 角色：视频审核\n- 操作：退回重拍\n- 状态：重新拍摄\n- 退回数量：{moved}个文件\n- 原因：{reason}",
        order.id
    );
    notify_department(
        pool,
        &order.department,
        "工单状态变更通知",
        &text,
        &mut notes,
    )
    .await;
    outcome.notes.extend(notes);
    Ok(outcome)
}
