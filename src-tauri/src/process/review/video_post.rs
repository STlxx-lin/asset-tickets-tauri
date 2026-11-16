//! 视频后期审核：只看剪辑提交的成品路径，通过或退回重剪。

use sqlx::MySqlPool;

use crate::db;
use crate::files;
use crate::orders::{self, OrderBrief};
use crate::paths;

use super::super::{
    notify_department, ok, record, set_status_synced, Actor, ProcessOutcome, Str,
};
use super::video::ReviewContext;

pub async fn video_post_review_context(
    pool: &MySqlPool,
    order: &OrderBrief,
) -> Result<ReviewContext, Str> {
    let enabled = orders::feature_enabled(pool, "video_post_review_enabled", "1").await;
    let pending = orders::recent_actions(pool, &order.id)
        .await
        .map(|actions| orders::pending_edit_review(&actions))
        .unwrap_or(false);
    let gate_ok = enabled && (order.status == "视频后期审核中" || pending);
    let gate_message = review_gate_message(enabled, gate_ok, &order.status);
    let review_dir = order.edit_product_path.clone();
    // 成品目录递归统计是同步 IO，单独放进阻塞线程池
    let scan_dir = review_dir.clone();
    let stock = tauri::async_runtime::spawn_blocking(move || {
        scan_dir
            .as_deref()
            .map(|dir| paths::scan_stock("视频待审核", std::path::Path::new(dir)))
    })
    .await
    .map_err(|err| format!("视频后期审核上下文线程异常: {err}"))?;
    Ok(ReviewContext {
        enabled,
        gate_ok,
        gate_message,
        review_dir,
        stock,
    })
}

/// 不可审核的原因文案。
///
/// 「后期重新剪辑」意味着上一轮已退回、在等剪辑重新提交；说清楚在等谁，
/// 否则审批人只看到「没有待审核记录」，会误以为系统没识别到剪辑状态。
fn review_gate_message(enabled: bool, gate_ok: bool, status: &str) -> Option<Str> {
    if !enabled {
        return Some(String::from("视频后期审核功能未开启"));
    }
    if gate_ok {
        return None;
    }
    if status == "后期重新剪辑" {
        return Some(String::from(
            "剪辑已被退回，正在等待重新剪辑并重新提交，暂不可审核",
        ));
    }
    Some(format!("当前工单状态为【{status}】，且没有待审核的提交记录"))
}

/// 视频后期审核通过。
pub async fn video_post_approve(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    api_token: &str,
) -> Result<ProcessOutcome, Str> {
    let ctx = video_post_review_context(pool, order).await?;
    if !ctx.gate_ok {
        return Err(ctx.gate_message.unwrap_or_else(|| String::from("当前状态不可审核")));
    }
    set_status_synced(pool, order, "后期审核通过", api_token).await?;
    if let Err(err) = db::delete_review_feedback(pool, &order.id).await {
        log::warn!("{err}");
    }
    let trace = record(
        pool,
        actor,
        "视频后期审核通过",
        format!(
            "工单ID={}, 角色=视频后期审核, 成品路径={}",
            order.id,
            order.edit_product_path.clone().unwrap_or_default()
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(String::from("后期审核通过"));
    let mut notes = Vec::new();
    notify_department(
        pool,
        &order.department,
        "工单后期审核通过通知",
        &format!(
            "### 工单号：{}\n- 角色：视频后期审核\n- 操作：审核通过\n- 状态：后期审核通过\n- 提示：视频后期审核已通过，请剪辑师登录系统进行成品分发！",
            order.id
        ),
        &mut notes,
    )
    .await;
    outcome.notes = notes;
    Ok(outcome)
}

/// 视频后期审核退回重剪。
pub async fn video_post_reject(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    reason: &str,
    token: &str,
) -> Result<ProcessOutcome, Str> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(String::from("退回重剪必须填写退回原因"));
    }
    let ctx = video_post_review_context(pool, order).await?;
    if !ctx.gate_ok {
        return Err(ctx.gate_message.unwrap_or_else(|| String::from("当前状态不可审核")));
    }
    set_status_synced(pool, order, "后期重新剪辑", token).await?;

    let product_dir = order.edit_product_path.clone().unwrap_or_default();
    let root = std::path::Path::new(product_dir.trim());
    let items = files::filter_by_extension(files::inventory(root).items, &paths::VID_EXTS);
    if items.is_empty() {
        return Err(format!(
            "状态已更新为后期重新剪辑，但成品目录里没有可退回的视频：\n{product_dir}"
        ));
    }
    let (moved, errors) = files::reject_files(root, &items);
    if moved == 0 {
        return Err(format!(
            "状态已更新为后期重新剪辑，但文件退回全部失败：\n{}",
            errors.iter().take(3).cloned().collect::<Vec<_>>().join("；")
        ));
    }

    let trace = record(
        pool,
        actor,
        "视频后期审核退回",
        format!(
            "工单ID={}, 角色=视频后期审核, 不通过文件数={moved}, 原因={reason}",
            order.id
        ),
    )
    .await?;
    if let Err(err) = db::add_review_feedback(
        pool,
        &order.id,
        &format!("共 {moved} 个文件"),
        product_dir.trim(),
        reason,
    )
    .await
    {
        log::warn!("{err}");
    }
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(String::from("后期重新剪辑"));
    if !errors.is_empty() {
        outcome.notes.push(format!(
            "{} 个文件未能退回：{}",
            errors.len(),
            errors.iter().take(3).cloned().collect::<Vec<_>>().join("；")
        ));
    }
    let mut notes = Vec::new();
    let text = format!(
        "### 工单号：{}\n- 角色：视频后期审核\n- 操作：退回重剪\n- 状态：后期重新剪辑\n- 退回数量：{moved}个文件\n- 原因：{reason}",
        order.id
    );
    notify_department(
        pool,
        &order.department,
        "工单后期审核退回通知",
        &text,
        &mut notes,
    )
    .await;
    outcome.notes.extend(notes);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::review_gate_message;

    #[test]
    fn rejected_order_explains_which_chain_is_waiting() {
        let message = review_gate_message(true, false, "后期重新剪辑").expect("应有拒绝原因");
        assert!(message.contains("等待重新剪辑"), "文案应说明在等剪辑重新提交：{message}");
        assert!(!message.contains("没有待审核"), "不应再用通用文案：{message}");
    }

    #[test]
    fn other_statuses_keep_the_generic_message() {
        let message = review_gate_message(true, false, "拍摄中").expect("应有拒绝原因");
        assert_eq!(message, "当前工单状态为【拍摄中】，且没有待审核的提交记录");
    }

    #[test]
    fn enabled_gate_has_no_message_and_disabled_feature_wins() {
        assert!(review_gate_message(true, true, "视频后期审核中").is_none());
        let disabled = review_gate_message(false, false, "视频后期审核中").expect("应说明功能未开启");
        assert_eq!(disabled, "视频后期审核功能未开启");
    }
}
