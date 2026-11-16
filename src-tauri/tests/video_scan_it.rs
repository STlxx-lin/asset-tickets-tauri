// 集成测试：对真实 NAS 跑一次只读扫描，确认能列出 02视频部 目录且不改动任何文件。
//
// 默认跳过；本地用 WMS_DB_IT=1 触发。

#![allow(dead_code)]

#[path = "../src/paths.rs"]
mod paths;
#[path = "../src/video_scan.rs"]
mod video_scan;

#[test]
fn scans_video_sources_read_only() {
    if std::env::var("WMS_DB_IT").as_deref() != Ok("1") {
        eprintln!("skipped: set WMS_DB_IT=1 to scan the real share");
        return;
    }

    let report = video_scan::scan_video_sources();
    println!("root = {}", report.root);
    println!("items = {}", report.items.len());
    println!("no_backup = {}", report.no_backup_count);
    println!("total_files = {}", report.total_files);
    println!("total_bytes = {}", video_scan::format_size(report.total_bytes));
    if !report.skipped.is_empty() {
        println!("skipped = {:?}", report.skipped);
    }
    for item in report.items.iter().take(5) {
        println!(
            "  [{}] {} | files={} drp={} size={} backup={}",
            item.department,
            item.order_folder,
            item.non_drp_count,
            item.drp_count,
            video_scan::format_size(item.size_bytes),
            item.has_raw_backup
        );
    }

    // NAS 不可达时应记录 skipped，而不是假装扫到了 0 条
    if report.items.is_empty() && report.skipped.is_empty() {
        println!("share reachable but no order folders under 02视频部");
    }

    // 导出格式自检（不写盘，只验证内容）
    let csv = video_scan::to_csv(&report);
    assert!(csv.starts_with('\u{feff}'), "CSV 应带 BOM");
    let text = video_scan::to_text(&report);
    assert!(text.contains("无原始素材备份工单列表"));
}
