//! 02视频部「源文件」目录的批量盘点（只读）。
//!
//! 对齐 `src/ui/clean_video_source_dialog.py`：
//!   根目录  `<素材盘>/02图像部/02视频部`（默认 `\\dabadoc`，可用 `WMS_VOLUMES` 改）
//!   扫描    递归找出每个工单下名为「源文件」的文件夹
//!   备份核对 到 `<素材盘>/01原始素材/01原始素材/<摄影师>/<产线>/<工单目录>`
//!           按「工单目录名相同」或「工单 ID 前缀相同」匹配，且目录内要有有效文件
//!
//! 本模块只**读**目录，不删除、不移动任何文件；真正的清理仍走
//! `admin_order::clean_video_source`（逐单，且受只读策略保护）。

use std::path::{Path, PathBuf};
use std::fmt::Write as _;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::paths;

/// 扫描根：02视频部。
fn video_root() -> PathBuf {
    paths::volumes().join("02图像部").join("02视频部")
}

/// 原始素材根：注意多一层同名目录（与 Python 版 `RAW_ROOT/01原始素材` 一致）。
fn raw_base() -> PathBuf {
    paths::volumes().join("01原始素材").join("01原始素材")
}

/// 一个「源文件」目录的盘点结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanItem {
    /// 产线
    pub department: String,
    /// 工单目录名（`ID 型号 名称`）
    pub order_folder: String,
    /// 相对产线目录的路径（含 00待处理 等中间层）
    pub order_folder_rel: String,
    /// 源文件目录绝对路径
    pub path: String,
    /// 非 .drp 文件数
    pub non_drp_count: u64,
    /// .drp 文件数
    pub drp_count: u64,
    /// 待清理字节
    pub size_bytes: u64,
    /// 01原始素材 里是否有可用备份
    pub has_raw_backup: bool,
    /// 命中的摄影师目录
    pub raw_photographer: String,
    /// 命中的备份路径（无备份时为空）
    pub raw_backup_path: String,
    /// 备份里有效文件数
    pub raw_file_count: u64,
    /// 备份状态说明
    pub raw_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScanReport {
    pub root: String,
    pub items: Vec<ScanItem>,
    pub no_backup_count: usize,
    pub total_files: u64,
    pub total_bytes: u64,
    /// 访问失败的路径
    pub skipped: Vec<String>,
}

/// 落盘缓存的扫描结果：带扫描时间，前端据此提示「这是什么时候扫的」。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedScan {
    /// `YYYY-MM-DD HH:MM:SS`（本地时间）。
    pub scanned_at: String,
    pub report: ScanReport,
}

/// 缓存文件位置：`%APPDATA%/素材工单系统/cache/video_scan.json`。
///
/// 与本机 `.env` 同一个用户目录（`config::user_env_path` 的父目录），
/// 安装目录可能不可写，用户目录既可写又不会被更新覆盖。
fn cache_path() -> Option<PathBuf> {
    // 直接读 APPDATA，不依赖 crate::config：本模块被集成测试以 #[path] 方式单独编译。
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("素材工单系统")
            .join("cache")
            .join("video_scan.json"),
    )
}

/// 把扫描结果写进缓存（先写临时文件再改名，避免写一半被读到坏 JSON）。
pub fn save_cache(report: &ScanReport) {
    let Some(path) = cache_path() else {
        return;
    };
    let payload = CachedScan {
        scanned_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        report: report.clone(),
    };
    let Ok(text) = serde_json::to_string(&payload) else {
        return;
    };
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// 读缓存：文件不存在 / 解析失败都当没有缓存（调用方去真扫一次）。
pub fn load_cache() -> Option<CachedScan> {
    let path = cache_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<CachedScan>(&text).ok()
}

/// 详情里的一个文件。
#[derive(Debug, Clone, Serialize)]
pub struct ScanFile {
    pub name: String,
    /// 相对「源文件」目录的路径（子目录用 `/` 分隔）。
    pub rel: String,
    pub size: u64,
    pub is_drp: bool,
}

/// 单个「源文件」目录的明细：文件清单（按占用从大到小，最多 `DETAIL_FILE_LIMIT` 个）+ 汇总。
#[derive(Debug, Clone, Serialize)]
pub struct ScanDetail {
    pub path: String,
    pub files: Vec<ScanFile>,
    pub files_total: usize,
    pub files_truncated: bool,
    pub non_drp_count: u64,
    pub drp_count: u64,
    pub size_bytes: u64,
}

/// 详情最多列多少个文件：源文件目录可能有上千个文件，全列出来前端会卡。
const DETAIL_FILE_LIMIT: usize = 500;

/// 校验前端传来的「源文件」目录：必须是绝对路径、落在扫描根下、且末段是「源文件」。
///
/// 前端传来的路径一律不可信：只放行扫描根目录内、且名字恰好是「源文件」的目录，
/// 其余（越界、符号链接指到别处、名字不对）一律拒绝。
pub fn validated_source_dir(path: &str) -> Result<PathBuf, String> {
    let candidate = PathBuf::from(path);
    if !candidate.is_absolute() {
        return Err("路径必须是绝对路径".to_string());
    }
    let canon = candidate
        .canonicalize()
        .map_err(|err| format!("目录不可访问：{err}"))?;
    let root = video_root()
        .canonicalize()
        .map_err(|err| format!("扫描根目录不可访问：{err}"))?;
    if !canon.starts_with(&root) {
        return Err("路径不在扫描根目录下".to_string());
    }
    if canon.file_name().and_then(|n| n.to_str()) != Some("源文件") {
        return Err("只允许查看名为「源文件」的目录".to_string());
    }
    Ok(canon)
}

/// 校验前端传来的备份目录：必须落在 01原始素材 根下。
pub fn validated_backup_dir(path: &str) -> Result<PathBuf, String> {
    let candidate = PathBuf::from(path);
    if !candidate.is_absolute() {
        return Err("路径必须是绝对路径".to_string());
    }
    let canon = candidate
        .canonicalize()
        .map_err(|err| format!("目录不可访问：{err}"))?;
    let root = raw_base()
        .canonicalize()
        .map_err(|err| format!("01原始素材盘不可访问：{err}"))?;
    if !canon.starts_with(&root) {
        return Err("路径不在 01原始素材 目录下".to_string());
    }
    Ok(canon)
}

/// 列出「源文件」目录里的文件明细（递归），口径与 `tally` 一致：垃圾文件不计、.drp 单独计数。
pub fn list_source_files(dir: &Path) -> ScanDetail {
    let mut files: Vec<ScanFile> = Vec::new();
    let (mut non_drp, mut drp, mut bytes) = (0u64, 0u64, 0u64);
    let mut total = 0usize;

    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => stack.push(path),
                Ok(kind) if kind.is_file() => {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if is_junk(&name) {
                        continue;
                    }
                    let is_drp = name.to_ascii_lowercase().ends_with(".drp");
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    if is_drp {
                        drp += 1;
                    } else {
                        non_drp += 1;
                        bytes += size;
                    }
                    total += 1;
                    if files.len() < DETAIL_FILE_LIMIT {
                        let rel = path.strip_prefix(dir).map_or_else(
                            |_| name.clone(),
                            |p| p.to_string_lossy().replace('\\', "/"),
                        );
                        files.push(ScanFile {
                            name,
                            rel,
                            size,
                            is_drp,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    // 大文件在前：一眼看出谁占地方
    files.sort_by(|a, b| b.size.cmp(&a.size));
    ScanDetail {
        path: dir.to_string_lossy().to_string(),
        files,
        files_total: total,
        files_truncated: total > DETAIL_FILE_LIMIT,
        non_drp_count: non_drp,
        drp_count: drp,
        size_bytes: bytes,
    }
}

/// 系统垃圾文件：不计入「有效素材」。
fn is_junk(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".ds_store" | "thumbs.db" | "desktop.ini"
    )
}

/// 统计目录下有效文件数（排除垃圾文件与 .drp）。
fn count_valid_files(dir: &Path) -> u64 {
    let mut count = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => stack.push(entry.path()),
                Ok(kind) if kind.is_file() => {
                    if !is_junk(&name) && !name.to_ascii_lowercase().ends_with(".drp") {
                        count += 1;
                    }
                }
                _ => {}
            }
        }
    }
    count
}

/// 递归查找目录下所有名为「源文件」的子目录，返回其父目录（工单目录）。
fn find_source_folders(root: &Path, skipped: &mut Vec<String>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            skipped.push(current.to_string_lossy().to_string());
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if !kind.is_dir() {
                continue;
            }
            if entry.file_name().to_string_lossy() == "源文件" {
                found.push(current.clone());
            } else {
                stack.push(entry.path());
            }
        }
    }
    found
}

/// 统计源文件目录：非 .drp 数量、.drp 数量、待清理字节。
// 文件名已在调用处 `to_lowercase()`，此处字面比对与 Python 版口径一致
#[allow(clippy::case_sensitive_file_extension_comparisons)]
fn tally(source_dir: &Path) -> (u64, u64, u64) {
    let (mut non_drp, mut drp, mut bytes) = (0u64, 0u64, 0u64);
    let mut stack = vec![source_dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => stack.push(path),
                Ok(kind) if kind.is_file() => {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    if name.ends_with(".drp") {
                        drp += 1;
                    } else if !is_junk(&name) {
                        non_drp += 1;
                        bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
                    }
                }
                _ => {}
            }
        }
    }
    (non_drp, drp, bytes)
}

/// 扫描进度事件（通过每次请求独立的 `Channel` 推给前端）。
///
/// - `stage`：阶段切换与心跳（index / find / check / done）
/// - `item`：某个工单目录核对完成，前端可以立刻渲染这一行
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ScanProgress {
    Stage {
        stage: String,
        message: String,
        done: usize,
        total: usize,
        elapsed_ms: u64,
    },
    Item {
        done: usize,
        total: usize,
        item: ScanItem,
    },
}

/// 01原始素材 里的一个候选目录（索引项）。
struct RawIndexEntry {
    photographer: String,
    department: String,
    name: String,
    path: PathBuf,
}

/// 一次遍历建好 01原始素材 的候选目录索引；返回（索引, 盘是否可达）。
///
/// 原来的实现是**每个工单**都把整棵树重走一遍（摄影师 × 产线 × 候选目录），
/// 几百个工单就是几百次全树遍历，全落在 SMB 上。索引一次后，
/// 每个工单只做内存匹配，核对口径与遍历顺序保持不变。
fn build_raw_index() -> (Vec<RawIndexEntry>, bool) {
    let base = raw_base();
    if !base.is_dir() {
        return (Vec::new(), false);
    }
    let Ok(photographers) = std::fs::read_dir(&base) else {
        return (Vec::new(), false);
    };
    let mut out = Vec::new();
    for photographer in photographers.flatten() {
        if !photographer.file_type().map(|k| k.is_dir()).unwrap_or(false) {
            continue;
        }
        let pg_name = photographer.file_name().to_string_lossy().to_string();
        let pg_dir = photographer.path();
        let Ok(depts) = std::fs::read_dir(&pg_dir) else {
            continue;
        };
        for dept_dir in depts.flatten() {
            if !dept_dir.file_type().map(|k| k.is_dir()).unwrap_or(false) {
                continue;
            }
            let dept_name = dept_dir.file_name().to_string_lossy().to_string();
            let Ok(candidates) = std::fs::read_dir(dept_dir.path()) else {
                continue;
            };
            for candidate in candidates.flatten() {
                if !candidate.file_type().map(|k| k.is_dir()).unwrap_or(false) {
                    continue;
                }
                out.push(RawIndexEntry {
                    photographer: pg_name.clone(),
                    department: dept_name.clone(),
                    name: candidate.file_name().to_string_lossy().to_string(),
                    path: candidate.path(),
                });
            }
        }
    }
    (out, true)
}

/// 在索引里找对应备份：返回（是否有有效备份、摄影师、路径、文件数、说明）。
///
/// 匹配口径与遍历顺序和旧实现一致：目录名相同（忽略大小写与首尾空格）或工单 ID 前缀相同，
/// 取第一个有有效文件的候选；都没有时退回第一个空目录。
fn find_raw_backup(
    index: &[RawIndexEntry],
    base_reachable: bool,
    department: &str,
    folder_name: &str,
) -> (bool, String, String, u64, String) {
    if !base_reachable {
        return (false, String::new(), String::new(), 0, "01原始素材盘不可达".into());
    }
    let target = folder_name.trim().to_lowercase();
    let order_id = folder_name.split_whitespace().next().unwrap_or("").to_string();
    let mut empty_candidate: Option<(String, String)> = None;

    for entry in index {
        let matched = entry.name.trim().to_lowercase() == target
            || (order_id.len() >= 6 && entry.name.starts_with(&order_id));
        if !matched {
            continue;
        }
        let count = count_valid_files(&entry.path);
        if count > 0 {
            let note = if entry.department == department {
                format!("存在 ({} · {count}个文件)", entry.photographer)
            } else {
                format!(
                    "存在 ({} · {} · {count}个文件)",
                    entry.photographer, entry.department
                )
            };
            return (
                true,
                entry.photographer.clone(),
                entry.path.to_string_lossy().to_string(),
                count,
                note,
            );
        }
        if empty_candidate.is_none() {
            empty_candidate = Some((
                entry.photographer.clone(),
                entry.path.to_string_lossy().to_string(),
            ));
        }
    }

    match empty_candidate {
        Some((pg, path)) => (false, pg.clone(), path, 0, format!("原始目录为空 ({pg} · 0个文件)")),
        None => (false, String::new(), String::new(), 0, "01原始素材无对应文件夹".into()),
    }
}

/// 扫描 02视频部 下全部「源文件」目录（不带进度，导出路径用）。
pub fn scan_video_sources() -> ScanReport {
    scan_with(&|_| {})
}

/// 扫描并把进度交给 `sink`（前端经 Channel 订阅）。
///
/// 阶段：index（建原始素材索引）→ find（按产线找源文件目录）→ check（逐个核对并推 item）→ done。
pub fn scan_with(sink: &(dyn Fn(ScanProgress) + Sync)) -> ScanReport {
    let started = Instant::now();
    let stage = |name: &str, done: usize, total: usize, message: String| {
        sink(ScanProgress::Stage {
            stage: name.to_string(),
            message,
            done,
            total,
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        });
    };

    let root = video_root();
    let mut report = ScanReport {
        root: root.to_string_lossy().to_string(),
        ..Default::default()
    };

    stage("index", 0, 1, "正在建立 01原始素材 索引…".to_string());

    if !root.is_dir() {
        report
            .skipped
            .push(format!("{}（不存在或不可访问）", report.root));
        return report;
    }

    let Ok(departments) = std::fs::read_dir(&root) else {
        report.skipped.push(report.root.clone());
        return report;
    };

    let mut dept_dirs: Vec<PathBuf> = departments
        .flatten()
        .filter(|e| e.file_type().map(|k| k.is_dir()).unwrap_or(false))
        .map(|e| e.path())
        .collect();
    dept_dirs.sort();

    let (raw_index, base_reachable) = build_raw_index();
    stage(
        "index",
        1,
        1,
        if base_reachable {
            format!("原始素材索引完成（{} 个候选目录）", raw_index.len())
        } else {
            "01原始素材盘不可达，将全部标记为无备份".to_string()
        },
    );

    // 先把全部「源文件」目录找出来，核对阶段才有确定的总进度
    let targets = collect_targets(&dept_dirs, &mut report.skipped, sink, started);
    let total = targets.len();
    stage(
        "check",
        0,
        total,
        format!("找到 {total} 个源文件目录，开始逐个核对…"),
    );

    for (index, (department, order_dir, dept_path)) in targets.iter().enumerate() {
        let item = build_item(department, order_dir, dept_path, &raw_index, base_reachable);
        report.total_files += item.non_drp_count;
        report.total_bytes += item.size_bytes;
        if !item.has_raw_backup {
            report.no_backup_count += 1;
        }
        sink(ScanProgress::Item {
            done: index + 1,
            total,
            item: item.clone(),
        });
        let folder = item.order_folder.clone();
        report.items.push(item);
        stage(
            "check",
            index + 1,
            total,
            format!("正在核对 {}/{}：{folder}", index + 1, total),
        );
    }

    // 无备份的排前面，其次按占用从大到小
    report.items.sort_by(|a, b| {
        a.has_raw_backup
            .cmp(&b.has_raw_backup)
            .then(b.size_bytes.cmp(&a.size_bytes))
    });
    stage(
        "done",
        total,
        total,
        format!(
            "扫描完成：{} 个工单目录，{} 个无备份",
            report.items.len(),
            report.no_backup_count
        ),
    );
    report
}

/// 按产线找出全部「源文件」目录：返回（产线名, 工单目录, 产线路径）。
fn collect_targets(
    dept_dirs: &[PathBuf],
    skipped: &mut Vec<String>,
    sink: &(dyn Fn(ScanProgress) + Sync),
    started: Instant,
) -> Vec<(String, PathBuf, PathBuf)> {
    let mut targets = Vec::new();
    for (index, dept_path) in dept_dirs.iter().enumerate() {
        let department = dept_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        sink(ScanProgress::Stage {
            stage: "find".to_string(),
            message: format!(
                "正在查找源文件目录：{department}（{}/{}）",
                index + 1,
                dept_dirs.len()
            ),
            done: index,
            total: dept_dirs.len(),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        });
        for order_dir in find_source_folders(dept_path, skipped) {
            targets.push((department.clone(), order_dir, dept_path.clone()));
        }
    }
    targets
}

/// 核对单个工单目录：统计源文件 + 在索引里找原始素材备份。
fn build_item(
    department: &str,
    order_dir: &Path,
    dept_path: &Path,
    raw_index: &[RawIndexEntry],
    base_reachable: bool,
) -> ScanItem {
    let folder_name = order_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let rel = order_dir.strip_prefix(dept_path).map_or_else(
        |_| folder_name.clone(),
        |p| p.to_string_lossy().replace('\\', "/"),
    );
    let source_dir = order_dir.join("源文件");
    let (non_drp, drp, bytes) = tally(&source_dir);

    // 与 Python 版一致：源文件目录为空也列出，方便看到"占位"工单
    let (has_backup, photographer, backup_path, raw_count, status) =
        find_raw_backup(raw_index, base_reachable, department, &folder_name);

    ScanItem {
        department: department.to_string(),
        order_folder: folder_name,
        order_folder_rel: rel,
        path: source_dir.to_string_lossy().to_string(),
        non_drp_count: non_drp,
        drp_count: drp,
        size_bytes: bytes,
        has_raw_backup: has_backup,
        raw_photographer: photographer,
        raw_backup_path: backup_path,
        raw_file_count: raw_count,
        raw_status: status,
    }
}

/// 导出 CSV（UTF-8 BOM，便于 Excel 直接打开中文）。
pub fn to_csv(report: &ScanReport) -> String {
    let mut out = String::from("\u{feff}");
    out.push_str("产线,工单目录,相对路径,原始素材核对,待清理文件数(非.drp),占用空间,保留.drp数,源文件夹\n");
    for item in &report.items {
        out.push_str(&csv_row(&[
            &item.department,
            &item.order_folder,
            &item.order_folder_rel,
            &item.raw_status,
            &item.non_drp_count.to_string(),
            &format_size(item.size_bytes),
            &item.drp_count.to_string(),
            &item.path,
        ]));
    }
    out
}

/// 导出纯文本报告（只列无备份项，与原版「导出无备份」一致）。
pub fn to_text(report: &ScanReport) -> String {
    let no_backup: Vec<&ScanItem> = report.items.iter().filter(|i| !i.has_raw_backup).collect();
    let mut out = String::from("# 02视频部 无原始素材备份工单列表\n");
    let _ = writeln!(out, "# 扫描目录: {}", report.root);
    let _ = write!(out, "# 无备份: {} 条 / 共 {} 条\n\n", no_backup.len(), report.items.len());
    for (index, item) in no_backup.iter().enumerate() {
        let _ = writeln!(out, "{}. [{}] {}", index + 1, item.department, item.order_folder_rel);
        let _ = writeln!(out, "   路径: {}", item.path);
        let _ = writeln!(out, "   核对: {}", item.raw_status);
        let _ = write!(
            out,
            "   待清理文件: {} 个 ({}), 保留 .drp: {} 个\n\n",
            item.non_drp_count,
            format_size(item.size_bytes),
            item.drp_count
        );
    }
    out
}

fn csv_row(fields: &[&str]) -> String {
    let escaped: Vec<String> = fields
        .iter()
        .map(|f| {
            if f.contains([',', '"', '\n']) {
                format!("\"{}\"", f.replace('"', "\"\""))
            } else {
                (*f).to_string()
            }
        })
        .collect();
    escaped.join(",") + "\n"
}

/// 人类可读的字节数（对齐原版 `_format_size`）。
// 展示用字节数换算：`u64` 转 `f64` 只服务于 B/KB/MB/GB 单位舍入，GB 量级精度损失可忽略
#[allow(clippy::cast_precision_loss)]
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes_like_the_python_version() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn csv_escapes_commas_and_quotes() {
        let report = ScanReport {
            items: vec![ScanItem {
                department: "01标签机械".into(),
                order_folder: "1001 A1 标签, 含逗号".into(),
                order_folder_rel: "00待处理/1001 A1".into(),
                path: r"\\x\y".into(),
                non_drp_count: 3,
                drp_count: 1,
                size_bytes: 2048,
                has_raw_backup: false,
                raw_photographer: String::new(),
                raw_backup_path: String::new(),
                raw_file_count: 0,
                raw_status: "01原始素材无对应文件夹".into(),
            }],
            ..Default::default()
        };
        let csv = to_csv(&report);
        assert!(csv.starts_with('\u{feff}'), "应带 BOM");
        assert!(csv.contains("\"1001 A1 标签, 含逗号\""), "含逗号需加引号");
        assert!(csv.contains("2.0 KB"));
    }

    #[test]
    fn text_lists_only_items_without_backup() {
        let item = |folder: &str, has_backup: bool| ScanItem {
            department: "01标签机械".into(),
            order_folder: folder.into(),
            order_folder_rel: folder.into(),
            path: format!("p/{folder}"),
            non_drp_count: 1,
            drp_count: 0,
            size_bytes: 10,
            has_raw_backup: has_backup,
            raw_photographer: String::new(),
            raw_backup_path: String::new(),
            raw_file_count: 0,
            raw_status: String::from("x"),
        };
        let report = ScanReport {
            root: r"\\x\02视频部".into(),
            items: vec![item("有备份的", true), item("无备份的", false)],
            ..Default::default()
        };
        let text = to_text(&report);
        assert!(text.contains("无备份的"));
        assert!(!text.contains("有备份的"));
        assert!(text.contains("无备份: 1 条 / 共 2 条"));
    }

    #[test]
    fn junk_files_are_not_counted() {
        assert!(is_junk(".DS_Store"));
        assert!(is_junk("Thumbs.db"));
        assert!(!is_junk("clip.mp4"));
    }
}
