//! 美工流程：领取素材 → 选成品路径 → 分发运营 / 销售（分发时把成品复制到待审批或素材中心）。
//!
//! 从 `process.rs` 拆出；拆分本身只移动代码位置。之后补齐了分发时的文件搬运
//! （与 Python `art.py` 的 `op_type="copy"` 一致），其余行为不变。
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
    let items = distributable_items(&src);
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

/// 盘点成品目录并过滤「源文件」子目录里的条目（成品路径与分发共用同一口径）。
/// `inventory` 已跳过 `不通过` 与垃圾文件，这里只处理业务上的排除项。
fn distributable_items(src: &std::path::Path) -> Vec<files::RelPath> {
    files::inventory(src)
        .items
        .into_iter()
        .filter(|each| !each.0.split('/').any(|part| part.contains("源文件")))
        .collect()
}

/// 分发搬运的签名：生产走 [`run_transfer`]（带任务面板），单测走 [`files::transfer`]。
type TransferFn = dyn Fn(
    &std::path::Path,
    &std::path::Path,
    &[files::RelPath],
    files::Mode,
) -> files::TransferReport;

/// 分发时的文件搬运（可测核心）：成品目录 → 待审批中转 / 素材中心，**复制**不删成品。
///
/// - 复制而非移动：与 Python `art.py` 的 `op_type="copy"` 一致，退回重做时成品还要用；
/// - 空目录直接报错：Python 原版空任务会「假成功」，把状态推到没人能领取的下一步。
/// - `transfer` 由调用方给：生产传 [`run_transfer`]，单测传 [`files::transfer`]，
///   避免碰到 `tasks` 的进程级全局状态。
fn distribute_art_files_with(
    src: &std::path::Path,
    dest: &std::path::Path,
    transfer: &TransferFn,
) -> Result<files::TransferReport, Str> {
    let items = distributable_items(src);
    if items.is_empty() {
        return Err(format!(
            "成品目录中没有可分发的文件：\n{}",
            src.to_string_lossy()
        ));
    }
    let report = transfer(src, dest, &items, files::Mode::Copy);
    transfer_or_error(&report, "美工分发")?;
    Ok(report)
}

/// 分发搬运的生产入口：任务面板能看到「进行中 → 进度 → 已完成/失败」。
fn distribute_art_files(
    src: &std::path::Path,
    dest: &std::path::Path,
) -> Result<files::TransferReport, Str> {
    distribute_art_files_with(src, dest, &run_transfer)
}

/// 美工分发运营 / 销售：先把成品复制到待审批中转（或素材中心），
/// 再写 `art_status`（审批开着进审批中，否则直接完成）。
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
    let src_dir = std::path::Path::new(source);
    if !src_dir.is_dir() {
        return Err(format!("成品路径不存在：\n{source}"));
    }
    // 先搬文件：成品文件复制进待审批 / 素材中心；搬不动或成品目录为空就中止，
    // 不推进状态也不发通知，避免下游拿到一个空目录还被告知"已分发"
    let report = distribute_art_files(src_dir, &dest)?;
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
            "工单ID={}, 角色=美工, 源路径={source}, 目标路径={}, 文件数={}",
            order.id,
            dest.to_string_lossy(),
            report.copied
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

#[cfg(test)]
mod tests {
    use super::{distribute_art_files_with, distributable_items};
    use crate::files;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// 每组测试独占临时目录，避免并行执行时互相踩。
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wms-art-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    #[test]
    fn distribute_copies_finished_files_and_keeps_source() {
        let root = scratch("copy");
        let src = root.join("成品");
        let dest = root.join("待审批").join("01运营");
        write(&src.join("a.jpg"), "aaa");
        write(&src.join("sub").join("b.png"), "bb");

        // 单测直接走 `files::transfer`，不碰 `tasks` 的进程级任务状态
        let report = distribute_art_files_with(&src, &dest, &files::transfer).expect("分发应成功");

        assert_eq!(report.copied, 2, "两个成品都该复制过去");
        assert_eq!(report.moved, 0, "分发是复制，不移动");
        assert_eq!(fs::read_to_string(dest.join("a.jpg")).unwrap(), "aaa");
        assert_eq!(fs::read_to_string(dest.join("sub").join("b.png")).unwrap(), "bb");
        assert!(src.join("a.jpg").exists(), "成品源文件必须保留（退回重做还要用）");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn distribute_skips_source_file_subdir() {
        let root = scratch("srcfile");
        let src = root.join("成品");
        let dest = root.join("待审批").join("02销售");
        write(&src.join("a.jpg"), "aaa");
        write(&src.join("源文件").join("raw.jpg"), "rrr");

        let report = distribute_art_files_with(&src, &dest, &files::transfer).expect("分发应成功");

        assert_eq!(report.copied, 1, "「源文件」子目录不参与分发");
        assert!(!dest.join("源文件").exists(), "不该把源文件目录搬过去");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn distribute_refuses_empty_product_dir() {
        let root = scratch("empty");
        let src = root.join("成品");
        let dest = root.join("待审批").join("01运营");
        fs::create_dir_all(&src).unwrap();

        let err = distribute_art_files_with(&src, &dest, &files::transfer)
            .expect_err("空成品目录必须拒绝分发，否则下游拿到空目录");

        assert!(err.contains("没有可分发的文件"), "错误文案应说明目录为空：{err}");
        assert!(err.contains(&src.to_string_lossy().into_owned()), "错误应带出目录：{err}");
        assert!(!dest.exists(), "拒绝时不该建出目标目录");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn distribute_treats_source_only_subdir_as_empty() {
        // 只有「源文件」时过滤后为空：同样要拒绝，不能"假成功"
        let root = scratch("empty-filtered");
        let src = root.join("成品");
        let dest = root.join("待审批").join("01运营");
        write(&src.join("源文件").join("raw.jpg"), "rrr");

        assert!(distribute_art_files_with(&src, &dest, &files::transfer).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn distributable_items_are_relative_and_skip_reject_dir() {
        let root = scratch("items");
        write(&root.join("a.jpg"), "aaa");
        write(&root.join("不通过").join("bad.jpg"), "bbb");

        let items = distributable_items(&root);

        assert_eq!(items.len(), 1);
        assert_eq!(&items[0].0, "a.jpg");
        let _ = fs::remove_dir_all(&root);
    }
}
