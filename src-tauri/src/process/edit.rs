//! 剪辑流程：领取素材 → 选成品路径 → 提交后期审核 → 分发运营 / 销售。
//!
//! 从 `process.rs` 拆出，行为与拆分前完全一致（仅移动代码位置）。
//! `edit_context` 是同步函数：它只读内存里的订单字段，扫描目录由调用方放进阻塞线程池。

use serde::Serialize;
use sqlx::MySqlPool;

use crate::files;
use crate::orders::{self, FieldValue, OrderBrief, OrderField};
use crate::paths;
use crate::remote;

use super::{
    key_of, local_or_error, notify_department, now_stamp, ok, record, run_transfer,
    set_local_fields, set_status_synced, set_time_synced, transfer_or_error, Actor, ProcessOutcome,
    Str,
};

// ---------------------------------------------------------------------------
// 剪辑
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct EditContext {
    pub product_dir: Option<Str>,
    pub src_video: paths::NodeStock,
    pub dest_video: paths::NodeStock,
    pub transit: paths::NodeStock,
    pub dist_ops: paths::NodeStock,
    pub dist_sales: paths::NodeStock,
}

pub fn edit_context(order: &OrderBrief) -> EditContext {
    let key = key_of(order);
    EditContext {
        product_dir: order.edit_product_path.clone(),
        src_video: paths::scan_stock("剪辑待领取", &paths::edit_src_video(&key)),
        dest_video: paths::scan_stock("剪辑待处理", &paths::edit_dest_video(&key)),
        transit: paths::scan_stock("视频待审核", &paths::edit_post_transit(&key)),
        dist_ops: paths::scan_stock("分发运营", &paths::edit_dist_ops(&key)),
        dist_sales: paths::scan_stock("分发销售", &paths::edit_dist_sales(&key)),
    }
}

/// 剪辑领取素材：写 `edit_start_time` + status='后期处理中'。
pub async fn edit_claim(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    token: &str,
) -> Result<ProcessOutcome, Str> {
    let key = key_of(order);
    let src = paths::edit_src_video(&key);
    let dest = paths::edit_dest_video(&key);
    let items = files::filter_by_extension(files::inventory(&src).items, &paths::VID_EXTS);
    if items.is_empty() {
        return Err(format!(
            "素材目录中没有可领取的视频：\n{}",
            src.to_string_lossy()
        ));
    }
    let report = run_transfer(&src, &dest, &items, files::Mode::Move);
    transfer_or_error(&report, "剪辑领取素材")?;
    if let Err(err) = set_time_synced(
        pool,
        order,
        OrderField::EditStartTime,
        Some("后期处理中"),
        None,
        token,
    )
    .await
    {
        return Err(format!(
            "{err}\n注意：素材已移动到 {}，请把状态修正后再继续。",
            dest.to_string_lossy()
        ));
    }
    let trace = record(
        pool,
        actor,
        "剪辑领取素材",
        format!(
            "工单ID={}, 角色=剪辑, 源路径={}, 目标路径={}, 文件数={}",
            order.id,
            src.to_string_lossy(),
            dest.to_string_lossy(),
            report.moved
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(String::from("后期处理中"));
    Ok(outcome)
}

/// 剪辑选择成品路径：写 `edit_product_path` + `edit_end_time`（不改状态）。
pub async fn edit_select_product(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    product_dir: &str,
) -> Result<ProcessOutcome, Str> {
    let trimmed = product_dir.trim();
    if trimmed.is_empty() {
        return Err(String::from("请选择成品文件夹"));
    }
    let keywords = orders::blocked_dir_keywords(pool).await;
    if let Some(hit) = paths::blocked_keyword_hit(trimmed, &keywords) {
        return Err(format!(
            "所选路径包含禁止的目录关键字：{hit}\n\n请选择成品目录，不要选择源文件等指定目录！"
        ));
    }
    let key = key_of(order);
    let dest = std::path::Path::new(trimmed);
    // 剪辑成品只搬视频，且跳过「源文件」「不通过」
    let src = paths::edit_dest_video(&key);
    let items: Vec<files::RelPath> =
        files::filter_by_extension(files::inventory(&src).items, &paths::VID_EXTS)
            .into_iter()
            .filter(|each| !each.0.split('/').any(|part| part.contains("源文件") || part.contains("不通过")))
            .collect();
    let moved = if items.is_empty() {
        0
    } else {
        let report = run_transfer(&src, dest, &items, files::Mode::Move);
        transfer_or_error(&report, "移出成品")?;
        report.moved
    };
    let updates = [
        (OrderField::EditProductPath, FieldValue::Text(Some(trimmed.to_string()))),
        (OrderField::EditEndTime, FieldValue::Stamp(Some(now_stamp()))),
    ];
    set_local_fields(pool, order, &updates).await?;
    let trace = record(
        pool,
        actor,
        "选择成品路径",
        format!(
            "工单ID={}, 角色=剪辑, 成品路径={trimmed}, 移出文件数={moved}",
            order.id
        ),
    )
    .await?;
    Ok(ok(order, trace))
}

/// 剪辑提交视频后期审核：成品路径写中转目录 + status='视频后期审核中'，失败整体回滚。
pub async fn edit_submit(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    token: &str,
) -> Result<ProcessOutcome, Str> {
    let key = key_of(order);
    let trimmed = order.edit_product_path.clone().unwrap_or_default().trim().to_string();
    if trimmed.is_empty() {
        return Err(String::from("请先选择成品路径"));
    }
    let transit = paths::edit_post_transit(&key);
    let src_dir = std::path::Path::new(&trimmed);
    let items: Vec<files::RelPath> =
        files::filter_by_extension(files::inventory(src_dir).items, &paths::VID_EXTS)
            .into_iter()
            .filter(|each| !each.0.split('/').any(|part| part.contains("源文件") || part.contains("不通过")))
            .collect();
    if items.is_empty() {
        return Err(format!("成品路径里没有可上传的视频：\n{trimmed}"));
    }
    // 先复制进中转目录，复制失败就中止（状态不动）
    let report = run_transfer(src_dir, &transit, &items, files::Mode::Copy);
    transfer_or_error(&report, "上传成品视频")?;

    let new_status = "视频后期审核中";
    let updates = [
        (
            OrderField::EditProductPath,
            FieldValue::Text(Some(transit.to_string_lossy().to_string())),
        ),
        (
            OrderField::Status,
            FieldValue::Text(Some(new_status.to_string())),
        ),
    ];
    match orders::apply_local(pool, &order.id, &updates).await {
        Ok(done) => {
            if let Err(err) = local_or_error(&order.id, &done) {
                return Err(format!(
                    "{err}\n注意：视频已复制到中转目录 {}，请修正状态后再继续。",
                    transit.to_string_lossy()
                ));
            }
        }
        Err(err) => {
            return Err(format!(
                "{err}\n注意：视频已复制到中转目录 {}，请修正状态后再继续。",
                transit.to_string_lossy()
            ));
        }
    }
    if let Err(err) = remote::update_status(&order.id, new_status, token).await {
        let restore = [
            (OrderField::EditProductPath, FieldValue::Text(order.edit_product_path.clone())),
            (OrderField::Status, FieldValue::Text(Some(order.status.clone()))),
        ];
        let suffix = match orders::rollback(pool, &order.id, &restore).await {
            Some(rollback_err) => format!("；且本地回滚失败: {rollback_err}"),
            None => String::new(),
        };
        return Err(format!("{err}{suffix}"));
    }
    let trace = record(
        pool,
        actor,
        "提交视频后期审核",
        format!(
            "工单ID={}, 角色=剪辑, 成品路径={}, 原路径={trimmed}, 文件数={}",
            order.id,
            transit.to_string_lossy(),
            report.copied
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(new_status.to_string());
    let mut notes = Vec::new();
    let text = format!(
        "### 工单号：{}\n- 角色：剪辑\n- 操作：提请后期审核\n- 状态：视频后期审核中\n- 成品路径：{}\n- 提示：剪辑已完成视频并成功上传至中转路径，请视频后期审核员登录系统进行审核！",
        order.id,
        transit.to_string_lossy()
    );
    notify_department(
        pool,
        &order.department,
        "工单后期审核提请通知",
        &text,
        &mut notes,
    )
    .await;
    outcome.notes = notes;
    Ok(outcome)
}

/// 剪辑分发运营 / 销售：status='后期已完成'。
pub async fn edit_distribute(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    target: &str,
    token: &str,
) -> Result<ProcessOutcome, Str> {
    let (label, target_text) = match target {
        "ops" => ("运营", "领取视频"),
        "sales" => ("销售", "领取视频"),
        other => return Err(format!("未知分发目标: {other}")),
    };
    let key = key_of(order);
    let trimmed = order.edit_product_path.clone().unwrap_or_default().trim().to_string();
    if trimmed.is_empty() {
        return Err(String::from("请先选择成品路径"));
    }
    let dest = if target == "ops" {
        paths::edit_dist_ops(&key)
    } else {
        paths::edit_dist_sales(&key)
    };
    let src_dir = std::path::Path::new(&trimmed);
    let items: Vec<files::RelPath> =
        files::filter_by_extension(files::inventory(src_dir).items, &paths::VID_EXTS)
            .into_iter()
            .filter(|each| !each.0.split('/').any(|part| part.contains("源文件") || part.contains("不通过")))
            .collect();
    if items.is_empty() {
        return Err(format!("成品路径里没有可分发的视频：\n{trimmed}"));
    }
    let report = run_transfer(src_dir, &dest, &items, files::Mode::Copy);
    transfer_or_error(&report, &format!("剪辑分发{label}"))?;
    set_status_synced(pool, order, "后期已完成", token).await?;
    let trace = record(
        pool,
        actor,
        &format!("剪辑分发{label}"),
        format!(
            "工单ID={}, 角色=剪辑, 源路径={trimmed}, 目标路径={}, 文件数={}",
            order.id,
            dest.to_string_lossy(),
            report.copied
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(String::from("后期已完成"));
    let mut notes = Vec::new();
    let text = format!(
        "{} {} {}，剪辑已完成视频处理，成品视频已分发，请{}{label}同事在工作时间段1小时内登录'工单管理'系统{target_text}！",
        order.id, order.model, order.name, order.department
    );
    notify_department(
        pool,
        &order.department,
        "工单状态变更通知",
        &text,
        &mut notes,
    )
    .await;
    outcome.notes = notes;
    Ok(outcome)
}
