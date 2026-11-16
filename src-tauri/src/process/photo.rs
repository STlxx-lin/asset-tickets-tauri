//! 采购 / 摄影流程：上传素材 → 分发图片 / 分发视频。
//!
//! 从 `process.rs` 拆出（拆分前该文件 1472 行、含 9 套角色流程）。
//! 行为、错误文案、判定顺序与拆分前完全一致（仅移动代码位置）。

use serde::Serialize;
use sqlx::MySqlPool;

use crate::db;
use crate::files;
use crate::orders::{self, OrderBrief};
use crate::paths;
use crate::remote;

use super::{
    key_of, notify_department, ok, record, run_transfer, set_status_synced, transfer_or_error,
    Actor, ProcessOutcome, Str,
};

// ---------------------------------------------------------------------------
// 采购 / 摄影
// ---------------------------------------------------------------------------

/// 摄影在分发视频前需要处于的状态（视频审核关闭时的要求）。
const POST_APPROVED: [&str; 8] = [
    "审核通过",
    "后期待领取",
    "后期处理中",
    "正在剪辑",
    "视频后期审核中",
    "后期审核通过",
    "后期已完成",
    "美工已完成",
];

/// 摄影/采购办理页需要的上下文：每个摄影师上传目录的素材量 + 分发按钮是否可用。
#[derive(Debug, Serialize)]
pub struct PhotoContext {
    pub photographers: Vec<&'static str>,
    pub uploads: Vec<paths::NodeStock>,
    pub dist_image: paths::NodeStock,
    pub dist_video: paths::NodeStock,
    pub video_review_enabled: bool,
    pub can_distribute_image: bool,
    pub can_distribute_video: bool,
}

pub async fn photo_context(pool: &MySqlPool, order: &OrderBrief) -> Result<PhotoContext, Str> {
    let key = key_of(order);
    // 8 个摄影师上传目录 + 2 个分发目录的递归统计是同步 IO（网络盘上逐个条目要读 metadata），
    // 整体放进阻塞线程池；对外签名与返回结构保持不变。
    let scan_key = key.clone();
    let (uploads, dist_image, dist_video) = tauri::async_runtime::spawn_blocking(move || {
        let uploads = paths::PHOTOGRAPHERS
            .iter()
            .map(|name| paths::scan_stock(name, &paths::photography_upload(name, &scan_key)))
            .collect();
        let dist_image = paths::scan_stock("美工待领取-图片", &paths::photography_dist_img(&scan_key));
        let dist_video = paths::scan_stock("美工待领取-视频", &paths::photography_dist_video(&scan_key));
        (uploads, dist_image, dist_video)
    })
    .await
    .map_err(|err| format!("摄影上下文线程异常: {err}"))?;
    let video_review_enabled = orders::feature_enabled(pool, "video_review_enabled", "1").await;

    // 分发图片：摄影上传状态即可；被退回重拍后必须先重新上传
    let can_distribute_image = order.status != "重新拍摄";
    let can_distribute_video = if video_review_enabled {
        POST_APPROVED.contains(&order.status.as_str())
    } else {
        order.status != "重新拍摄"
    };

    Ok(PhotoContext {
        photographers: paths::PHOTOGRAPHERS.to_vec(),
        uploads,
        dist_image,
        dist_video,
        video_review_enabled,
        can_distribute_image,
        can_distribute_video,
    })
}

/// 摄影上传素材（文件复制由文件任务期负责）：结束摄影、推进到视频审核中或审核通过。
pub async fn photo_upload(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    photographer: &str,
    api_token: &str,
) -> Result<ProcessOutcome, Str> {
    if !paths::PHOTOGRAPHERS.contains(&photographer) {
        return Err(format!("未知摄影师: {photographer}"));
    }
    if photographer.is_empty() {
        return Err(String::from("请先选择摄影师"));
    }
    let key = key_of(order);
    let upload_dir = paths::photography_upload(photographer, &key);
    // 上传目录递归统计是同步 IO，放进阻塞线程池
    let scan_dir = upload_dir.clone();
    let scan_name = photographer.to_string();
    let stock = tauri::async_runtime::spawn_blocking(move || {
        paths::scan_stock(&scan_name, &scan_dir)
    })
    .await
    .map_err(|err| format!("上传目录扫描线程异常: {err}"))?;
    // 上传是"把素材放进摄影师目录"，素材盘只读，不移动任何文件；
    // 目录里没有素材说明还没放，不能直接推进状态（避免空状态假成功）
    if stock.file_count() == 0 {
        return Err(format!(
            "摄影师 {photographer} 的上传目录里还没有文件：\n{}\n请先把素材放进该目录再上传。",
            upload_dir.to_string_lossy()
        ));
    }
    let trace = record(
        pool,
        actor,
        "上传素材",
        format!(
            "工单ID={}, 角色={}, 摄影师={photographer}, 目标路径={}, 文件数={}",
            order.id,
            actor.role,
            upload_dir.to_string_lossy(),
            stock.file_count()
        ),
    )
    .await?;

    // 摄影师结束时间只存在于外部系统，本地无对应列（与 Python 版一致）
    let token = api_token;
    if let Err(err) = remote::update_time(
        &order.id,
        "f_augkx557xwf",
        chrono::Local::now().timestamp(),
        token,
    )
    .await
    {
        // 与 Python 版一致：摄影时间同步失败只提示，不阻断状态推进
        log::warn!("{err}");
    }

    let video_review = orders::feature_enabled(pool, "video_review_enabled", "1").await;
    let new_status = if video_review { "视频审核中" } else { "审核通过" };
    set_status_synced(pool, order, new_status, token).await?;
    if let Err(err) = db::delete_review_feedback(pool, &order.id).await {
        log::warn!("{err}");
    }

    let mut outcome = ok(order, trace);
    outcome.new_status = Some(new_status.to_string());
    let mut notes = Vec::new();
    notify_department(
        pool,
        &order.department,
        "工单状态变更通知",
        &format!(
            "### 工单号：{}\n- 角色：{}\n- 操作：上传素材\n- 状态：{new_status}\n- 目标路径：{}",
            order.id,
            actor.role,
            upload_dir.to_string_lossy()
        ),
        &mut notes,
    )
    .await;
    outcome.notes = notes;
    Ok(outcome)
}

/// 摄影分发图片 / 视频：只在前期状态推进为「后期待领取」，后续补发保持原状态。
pub async fn photo_distribute(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    video: bool,
    api_token: &str,
) -> Result<ProcessOutcome, Str> {
    let key = key_of(order);
    let video_review = orders::feature_enabled(pool, "video_review_enabled", "1").await;
    if video {
        if order.status == "重新拍摄" {
            return Err(String::from("工单已被退回重拍，请先重新上传素材后再分发！"));
        }
        if video_review && !POST_APPROVED.contains(&order.status.as_str()) {
            return Err(String::from("需要视频审核通过后方可分发视频！"));
        }
    }
    let (label, dest) = if video {
        ("分发视频", paths::photography_dist_video(&key))
    } else {
        ("分发图片", paths::photography_dist_img(&key))
    };
    // 源目录：摄影师上传目录。分发只搬该类型文件；没有对应类型的文件就不允许推进状态
    let exts: &[&str] = if video { &paths::VID_EXTS } else { &paths::IMG_EXTS };
    let mut source = None;
    let mut items: Vec<files::RelPath> = Vec::new();
    for name in paths::PHOTOGRAPHERS {
        let dir = paths::photography_upload(name, &key);
        let found = files::filter_by_extension(files::inventory(&dir).items, exts);
        if !found.is_empty() {
            source = Some(dir);
            items = found;
            break;
        }
    }
    let Some(source) = source else {
        return Err(String::from(if video {
            "素材目录中没有可分发的视频，请先上传素材"
        } else {
            "素材目录中没有可分发的图片，请先上传素材"
        }));
    };
    let report = run_transfer(&source, &dest, &items, files::Mode::Copy);
    transfer_or_error(&report, label)?;

    let new_status = if ["审核通过", "视频审核中", "拍摄完成", "拍摄中"].contains(&order.status.as_str())
    {
        Some("后期待领取")
    } else {
        None
    };
    if let Some(status) = new_status {
        set_status_synced(pool, order, status, api_token).await?;
    }

    let trace = record(
        pool,
        actor,
        label,
        format!(
            "工单ID={}, 角色={}, 源路径={}, 目标路径={}, 文件数={}",
            order.id,
            actor.role,
            source.to_string_lossy(),
            dest.to_string_lossy(),
            report.copied
        ),
    )
    .await?;

    let mut outcome = ok(order, trace);
    outcome.new_status = new_status.map(std::string::ToString::to_string);
    let mut notes = Vec::new();
    let text = if video {
        format!(
            "{} {} {}原始视频已分发，请剪辑同事在工作时间段1小时内登录'工单管理'系统领取原始视频并进行处理！",
            order.id, order.model, order.name
        )
    } else {
        format!(
            "{} {} {}原始图片已分发，请美工同事在工作时间段1小时内登录'工单管理'系统领取原始图片并进行处理！",
            order.id, order.model, order.name
        )
    };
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
