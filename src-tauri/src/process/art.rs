//! 美工流程：领取素材 → 选成品路径 → 分发运营 / 销售。
//!
//! 从 `process.rs` 拆出，行为与拆分前完全一致（仅移动代码位置）。
//! 分发前会按 `orders::blocked_dir_keywords` 检查成品目录名是否命中黑名单。

use serde::Serialize;
use sqlx::MySqlPool;

use crate::files;
use crate::orders::{self, FieldValue, OrderBrief, OrderField};
use crate::paths::{self, OrderKey};

use super::{
    key_of, notify_department, now_stamp, ok, record, run_transfer, set_local_fields,
    set_time_synced, transfer_or_error, Actor, ProcessOutcome, Str,
};

// ---------------------------------------------------------------------------
// 美工
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct ArtContext {
    pub product_dir: Option<Str>,
    pub src_img: paths::NodeStock,
    pub dest_img: paths::NodeStock,
    pub transit_ops: paths::NodeStock,
    pub transit_sales: paths::NodeStock,
    pub art_post_review_enabled: bool,
    pub blocked_keywords: Vec<Str>,
}

pub async fn art_context(pool: &MySqlPool, order: &OrderBrief) -> Result<ArtContext, Str> {
    let key = key_of(order);
    let transit = paths::art_post_transit(&key);
    // 4 个目录的递归统计是同步 IO，放进阻塞线程池
    let scan_key = key.clone();
    let scan_transit = transit.clone();
    let (src_img, dest_img, transit_ops, transit_sales) =
        tauri::async_runtime::spawn_blocking(move || {
            (
                paths::scan_stock("美工待领取", &paths::art_src_img(&scan_key)),
                paths::scan_stock("美工待处理", &paths::art_dest_img(&scan_key)),
                paths::scan_stock("待审批-运营", &scan_transit.join("01运营")),
                paths::scan_stock("待审批-销售", &scan_transit.join("02销售")),
            )
        })
        .await
        .map_err(|err| format!("美工上下文线程异常: {err}"))?;
    Ok(ArtContext {
        product_dir: order.edit_product_path.clone(),
        src_img,
        dest_img,
        transit_ops,
        transit_sales,
        art_post_review_enabled: orders::feature_enabled(pool, "art_post_review_enabled", "1").await,
        blocked_keywords: orders::blocked_dir_keywords(pool).await,
    })
}

/// 美工领取素材：写 `art_start_time` + `art_status`='美工设计中'（时间走外部同步）。
pub async fn art_claim(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    api_token: &str,
) -> Result<ProcessOutcome, Str> {
    let key = key_of(order);
    let src = paths::art_src_img(&key);
    let dest = paths::art_dest_img(&key);
    // 只搬图片类文件：视频留在"美工待领取/02视频"给剪辑领取
    let items = files::filter_by_extension(files::inventory(&src).items, &paths::IMG_EXTS);
    if items.is_empty() {
        return Err(format!(
            "素材目录中没有可领取的图片：
{}",
            src.to_string_lossy()
        ));
    }
    let report = run_transfer(&src, &dest, &items, files::Mode::Move);
    transfer_or_error(&report, "美工领取素材")?;
    if let Err(err) = set_time_synced(
        pool,
        order,
        OrderField::ArtStartTime,
        None,
        Some("美工设计中"),
        api_token,
    )
    .await
    {
        // 文件已搬走但状态没写进去：明确告知用户去哪里找，避免以为数据丢了
        return Err(format!(
            "{err}
注意：素材已移动到 {}，请把状态修正后再继续。",
            dest.to_string_lossy()
        ));
    }
    let trace = record(
        pool,
        actor,
        "美工领取素材",
        format!(
            "工单ID={}, 角色=美工, 源路径={}, 目标路径={}, 文件数={}",
            order.id,
            src.to_string_lossy(),
            dest.to_string_lossy(),
            report.moved
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_art_status = Some(String::from("美工设计中"));
    Ok(outcome)
}

/// 美工选择成品路径：写 `edit_product_path` + `art_end_time` + `art_status`='美工待分发'。
/// 成品路径若命中管理员的禁止关键字，直接拒绝。
pub async fn art_select_product(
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
            "所选路径包含禁止的目录关键字：{hit}

请选择成品目录，不要选择源文件等指定目录！"
        ));
    }
    let key = key_of(order);
    let dest = std::path::Path::new(trimmed);
    let report = export_art_work(&key, dest)?;
    let updates = [
        (OrderField::EditProductPath, FieldValue::Text(Some(trimmed.to_string()))),
        (OrderField::ArtEndTime, FieldValue::Stamp(Some(now_stamp()))),
        (
            OrderField::ArtStatus,
            FieldValue::Text(Some(String::from("美工待分发"))),
        ),
    ];
    set_local_fields(pool, order, &updates).await?;
    let trace = record(
        pool,
        actor,
        "选择成品路径",
        format!(
            "工单ID={}, 角色=美工, 成品路径={trimmed}, 移出文件数={}",
            order.id, report.moved
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_art_status = Some(String::from("美工待分发"));
    if report.duplicates > 0 {
        outcome.notes.push(format!(
            "{} 个文件在目标目录已有相同副本，源文件保留未动",
            report.duplicates
        ));
    }
    Ok(outcome)
}

/// 把美工待处理目录里**成品文件**（跳过「源文件」子目录与「不通过」）移出到用户选定的目录。
/// 没有可移出的文件时不算错误（作品可能已经在目标目录里了）。
fn export_art_work(key: &OrderKey, dest: &std::path::Path) -> Result<files::TransferReport, Str> {
    let src = paths::art_dest_img(key);
    let items: Vec<files::RelPath> = files::inventory(&src)
        .items
        .into_iter()
        .filter(|each| !each.0.split('/').any(|part| part.contains("源文件")))
        .collect();
    if items.is_empty() {
        return Ok(files::TransferReport {
            mode: String::from("移动"),
            ..files::TransferReport::default()
        });
    }
    let report = run_transfer(&src, dest, &items, files::Mode::Move);
    transfer_or_error(&report, "移出成品")?;
    Ok(report)
}

/// 美工分发运营 / 销售：写 `art_status`（审批开着进审批中，否则直接完成），纯本地。
pub async fn art_distribute(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    target: &str,
    product_dir: &str,
) -> Result<ProcessOutcome, Str> {
    let review_on = orders::feature_enabled(pool, "art_post_review_enabled", "1").await;
    let (target_label, target_text) = match target {
        "01运营" => ("运营", "领取图片并进行上架"),
        "02销售" => ("销售", "领取图片"),
        other => return Err(format!("未知分发目标: {other}")),
    };
    let key = key_of(order);
    let dest = if review_on {
        paths::art_post_transit(&key).join(target)
    } else if target == "01运营" {
        paths::art_dist_ops(&key)
    } else {
        paths::art_dist_sales(&key)
    };
    let source = product_dir.trim();
    if source.is_empty() {
        return Err(String::from("请先选择成品路径"));
    }
    if !std::path::Path::new(source).is_dir() {
        return Err(format!("成品路径不存在：\n{source}"));
    }
    let new_art = if review_on {
        "美工后期审核中"
    } else {
        "美工已完成"
    };
    let updates = [(
        OrderField::ArtStatus,
        FieldValue::Text(Some(new_art.to_string())),
    )];
    set_local_fields(pool, order, &updates).await?;
    let trace = record(
        pool,
        actor,
        &format!("美工分发{target_label}"),
        format!(
            "工单ID={}, 角色=美工, 源路径={source}, 目标路径={}",
            order.id,
            dest.to_string_lossy()
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_art_status = Some(new_art.to_string());
    let mut notes = Vec::new();
    if review_on {
        notify_department(
            pool,
            &order.department,
            "工单美工审批提请通知",
            &format!(
                "### 工单号：{}\n- 角色：美工\n- 操作：分发{target_label}并提请审批\n- 状态：美工后期审核中\n- 提示：美工已完成后期处理，成品图片已提交审批，请美工后期审批员登录系统进行审批！",
                order.id
            ),
            &mut notes,
        )
        .await;
    } else {
        notify_department(
            pool,
            &order.department,
            "工单状态变更通知",
            &format!(
                "{} {} {}，美工已完成后期处理，成品图片已分发，请{}{target_label}同事在工作时间段1小时内登录'工单管理'系统{target_text}！",
                order.id, order.model, order.name, order.department
            ),
            &mut notes,
        )
        .await;
    }
    outcome.notes = notes;
    Ok(outcome)
}
