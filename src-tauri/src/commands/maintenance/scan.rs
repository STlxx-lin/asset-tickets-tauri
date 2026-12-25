//! 02视频部源目录扫描与导出（只读）：扫描结果只落盘到用户选的目录，
//! 不删除、不移动任何素材。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{ipc::Channel, State};

use crate::commands::AppState;
use super::media::AdminTokenArgs;

/// 批量扫描 02视频部 源目录（仅管理员，只读）。
///
/// 列出每个工单目录的待清理文件与占用空间，并核对 01原始素材 是否有备份。
/// 不删除、不移动任何文件；清理仍需逐单通过 `order_clean_video`。
#[tauri::command]
pub async fn video_scan_sources(
    state: State<'_, Arc<AppState>>,
    args: AdminTokenArgs,
    on_progress: Channel<crate::video_scan::ScanProgress>,
) -> Result<crate::video_scan::ScanReport, String> {
    state.require_admin(args.admin_token)?;
    // 扫描是同步递归 `std::fs::read_dir`（网络盘慢时数百毫秒到数秒），必须放到阻塞线程池，
    // 否则会占住 tokio worker、卡住同一运行时上的其它命令。
    // 进度经 Channel 推给前端：阶段心跳 + 每核对完一个工单就推一条 item。
    let report = tauri::async_runtime::spawn_blocking(move || {
        crate::video_scan::scan_with(&|event| {
            let _ = on_progress.send(event);
        })
    })
    .await
    .map_err(|err| format!("扫描线程异常: {err}"))?;
    // 真扫完才刷新缓存：页面下次进来直接显示这份结果，不用再扫几分钟
    crate::video_scan::save_cache(&report);
    Ok(report)
}

/// 读上次扫描的缓存（没有缓存返回 null，前端据此决定要不要真扫）。
///
/// 缓存只在点「重新扫描」时刷新；页面进来先显示缓存，避免每次进页面都重扫一遍素材盘。
#[tauri::command]
pub fn video_scan_cached() -> Option<crate::video_scan::CachedScan> {
    crate::video_scan::load_cache()
}

#[derive(Debug, Deserialize)]
pub struct ScanExportArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    /// 导出格式：csv / txt
    pub format: String,
    /// 保存目录（由前端文件对话框取得）
    pub dir: String,
}

#[derive(Debug, Serialize)]
pub struct ScanExportResult {
    pub path: String,
    pub rows: usize,
}

/// 扫描一次并导出（纯同步）。只由 `video_scan_export` 的阻塞闭包调用，
/// 调用点唯一 ⇒ 一次导出只对素材盘做一次全量递归。
pub(crate) fn export_scan_report(dir: &str, is_txt: bool) -> Result<ScanExportResult, String> {
    // 导出用当前显示的那份结果：有缓存就用缓存，避免「导出时偷偷重扫一遍」导致
    // 导出的内容和页面上看到的对不上。没有缓存（从未扫过）才真扫。
    let report = crate::video_scan::load_cache().map_or_else(
        crate::video_scan::scan_video_sources,
        |cached| cached.report,
    );
    write_scan_report(&report, dir, is_txt)
}

/// 选格式 + 写盘（同步），错误文案与导出前逐字一致。
pub(crate) fn write_scan_report(
    report: &crate::video_scan::ScanReport,
    dir: &str,
    is_txt: bool,
) -> Result<ScanExportResult, String> {
    if report.items.is_empty() {
        return Err(String::from("当前没有可导出的扫描结果"));
    }
    let dir = std::path::Path::new(dir.trim());
    if !dir.is_dir() {
        return Err(format!("导出目录不存在：{}", dir.display()));
    }
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let (ext, body) = if is_txt {
        ("txt", crate::video_scan::to_text(report))
    } else {
        ("csv", crate::video_scan::to_csv(report))
    };
    let target = dir.join(format!("02视频部_源目录扫描_{stamp}.{ext}"));
    std::fs::write(&target, body).map_err(|err| format!("写入导出文件失败: {err}"))?;
    Ok(ScanExportResult {
        path: target.to_string_lossy().to_string(),
        rows: report.items.len(),
    })
}

/// 导出扫描结果为 CSV / 文本，写入用户选择的目录（仅管理员）。
#[tauri::command]
pub async fn video_scan_export(
    state: State<'_, Arc<AppState>>,
    args: ScanExportArgs,
) -> Result<ScanExportResult, String> {
    state.require_admin(args.admin_token)?;
    // 扫描 / 选格式 / 写盘全部在同一个阻塞闭包里完成：只扫描一次，
    // 也不会把同步递归与同步写盘压到 tokio worker 上。
    let dir = args.dir.trim().to_string();
    let is_txt = args.format.eq_ignore_ascii_case("txt");
    tauri::async_runtime::spawn_blocking(move || export_scan_report(&dir, is_txt))
        .await
        .map_err(|err| format!("导出线程异常: {err}"))?
}
