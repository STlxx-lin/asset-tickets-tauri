//! 路径检查：一次遍历得出文件数 / 最后修改 / 空目录 / 垃圾文件，并支持删除单项路径。
//!
//! 查询日志与扫描磁盘被刻意拆成两步（`order_log_rows` / `inspect_paths`），
//! 好让扫描那一步整体进阻塞线程池——网络盘上逐目录 walk 是秒级同步 IO。

use std::path::Path;

use serde::Serialize;
use sqlx::MySqlPool;

use crate::paths::{self, OrderKey};

use super::Str;

/// 单项路径检查结果（对齐 `_inspect_path` 的字段）。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PathInspection {
    pub label: Str,
    pub path: Str,
    pub status: Str,
    pub exists: bool,
    pub file_count: usize,
    pub last_modified: Option<Str>,
    pub empty_dirs: usize,
    pub garbage: Vec<(Str, usize)>,
    pub garbage_bytes: u64,
    pub valid_files: usize,
    pub recommend_clean: bool,
    pub note: Str,
}

const GARBAGE: [&str; 7] = [
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
    ".thumbnails",
    ".localized",
    ".fseventsd",
    ".Spotlight-V100",
];

// 垃圾文件名按字面大小写判断：`GARBAGE` 已显式列出 `.DS_Store`/`Thumbs.db`/`desktop.ini` 原始形态
#[allow(clippy::case_sensitive_file_extension_comparisons)]
pub(super) fn is_garbage(name: &str) -> bool {
    GARBAGE.contains(&name) || name.starts_with("._") || name.ends_with(".tmp")
}

/// 检查一个目录：一次遍历得出文件数、最后修改、空目录、垃圾文件。
pub(super) fn inspect_path(label: &str, path: &Path, note: &str) -> PathInspection {
    let mut result = PathInspection {
        label: label.to_string(),
        path: path.to_string_lossy().to_string(),
        status: String::from("不存在"),
        exists: false,
        file_count: 0,
        last_modified: None,
        empty_dirs: 0,
        garbage: Vec::new(),
        garbage_bytes: 0,
        valid_files: 0,
        recommend_clean: false,
        note: note.to_string(),
    };
    if !path.exists() {
        if !note.is_empty() {
            result.status = String::from("已领取");
        }
        return result;
    }
    result.exists = true;
    let mut latest: Option<std::time::SystemTime> = None;
    let mut garbage: Vec<(Str, usize)> = Vec::new();
    if path.is_dir() {
        let mut stack = vec![path.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut has_any = false;
            for entry in entries.flatten() {
                has_any = true;
                let child = entry.path();
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.is_dir() {
                    stack.push(child);
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if let Ok(modified) = meta.modified() {
                    if latest.is_none() || latest.is_some_and(|current| modified > current) {
                        latest = Some(modified);
                    }
                }
                if is_garbage(&name) {
                    result.garbage_bytes += meta.len();
                    match garbage.iter_mut().find(|(known, _)| *known == name) {
                        Some((_, count)) => *count += 1,
                        None => garbage.push((name, 1)),
                    }
                } else {
                    result.valid_files += 1;
                    result.file_count += 1;
                }
            }
            if dir != path && !has_any {
                result.empty_dirs += 1;
            }
        }
    } else {
        result.file_count = 1;
        result.valid_files = 1;
        if let Ok(meta) = std::fs::metadata(path) {
            latest = meta.modified().ok();
        }
    }
    garbage.sort();
    result.garbage = garbage;
    result.status = if result.file_count > 0 {
        String::from("正常")
    } else {
        String::from("空")
    };
    result.recommend_clean = result.valid_files == 0 && (result.empty_dirs > 0 || !result.garbage.is_empty());
    if let Some(stamp) = latest {
        if let Ok(elapsed) = stamp.duration_since(std::time::UNIX_EPOCH) {
            let secs = i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX);
            let local = chrono::DateTime::from_timestamp(secs, 0)
                .map(|utc| utc.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string());
            result.last_modified = local;
        }
    }
    result
}

/// 从日志解析四个"已领取"标记（对齐 `build_path_checks` 的日志扫描）。
pub(super) fn collected_flags(rows: &[(Str, Str)], order_id: &str) -> (bool, bool, bool, bool) {
    let mut art_ops = false;
    let mut art_sales = false;
    let mut edit_ops = false;
    let mut edit_sales = false;
    for (action, details) in rows {
        if !details.contains(&format!("工单ID={order_id}")) {
            continue;
        }
        let is_ops = action == "运营领取素材";
        let is_sales = action == "销售领取素材";
        if !is_ops && !is_sales {
            continue;
        }
        if details.contains("02视频") {
            if is_ops {
                edit_ops = true;
            } else {
                edit_sales = true;
            }
        } else if is_ops {
            art_ops = true;
        } else {
            art_sales = true;
        }
    }
    (art_ops, art_sales, edit_ops, edit_sales)
}

/// 读工单日志的 `(action_type, details)`，是路径检查里「已领取」标记的唯一来源。
///
/// 这里只做 SQL，不碰磁盘：把查询与扫描拆成两步，好让扫描部分整体进阻塞线程池。
pub(crate) async fn order_log_rows(pool: &MySqlPool, order_id: &str) -> Result<Vec<(Str, Str)>, Str> {
    let rows = sqlx::query_as::<_, (Str, Option<Str>)>(
        "SELECT action_type, details FROM mcs_by_takuya_logs WHERE order_id = ?",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(|err| format!("查询工单 {order_id} 日志失败: {err}"))?
    .into_iter()
    .map(|(action, details)| (action, details.unwrap_or_default()))
    .collect::<Vec<_>>();
    Ok(rows)
}

/// 路径检查的磁盘部分：逐项检查 24 条模板路径（网络盘慢，调用方必须放进阻塞线程池）。
///
/// 纯同步、不查库：`rows` 由 `order_log_rows` 预先取出。
pub(crate) fn inspect_paths(key: &OrderKey, rows: &[(Str, Str)]) -> Vec<PathInspection> {
    let (art_ops, art_sales, edit_ops, edit_sales) = collected_flags(rows, &key.id);
    paths::path_checks(key, art_ops, art_sales, edit_ops, edit_sales)
        .into_iter()
        .map(|check| inspect_path(&check.label, &check.path, &check.note))
        .collect()
}

/// 删除单个路径（路径检查面板里的"删除"按钮），带存在性、范围与符号链接校验。
/// 比对基于 canonicalize 后的真实路径：UNC/盘符/斜杠/大小写变体无法绕过白名单。
pub(crate) fn delete_checked_path(key: &OrderKey, path: &str) -> Result<(), Str> {
    let target = Path::new(path);
    if !target.exists() {
        return Err(String::from("路径不存在，无需删除"));
    }
    // 拒绝符号链接：删除链接指向的真实目录会越过工单白名单
    let meta = std::fs::symlink_metadata(target).map_err(|err| format!("读取路径失败 {path}: {err}"))?;
    if meta.file_type().is_symlink() {
        return Err(String::from("符号链接不允许删除，已拒绝"));
    }
    // 目标真实路径必须与白名单某项的真实路径完全一致（而非字符串等值）。
    let real = target
        .canonicalize()
        .map_err(|err| format!("解析路径失败 {path}: {err}"))?;
    let allowed = paths::path_checks(key, false, false, false, false)
        .iter()
        .filter_map(|check| check.path.canonicalize().ok())
        .any(|check_real| check_real == real);
    if !allowed {
        return Err(String::from("该路径不属于此工单，已拒绝删除"));
    }
    if target.is_dir() {
        std::fs::remove_dir_all(target).map_err(|err| format!("删除路径失败 {path}: {err}"))
    } else {
        std::fs::remove_file(target).map_err(|err| format!("删除路径失败 {path}: {err}"))
    }
}
