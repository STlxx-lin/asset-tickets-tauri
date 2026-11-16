//! 清理视频源：只删 `源文件` 目录下**非 .drp** 的文件，删完自底向上摘掉空目录。
//!
//! `.drp`（`DaVinci Resolve` 工程文件）必须原样保留，它所在的目录也随之保留。

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::paths::{self, OrderKey};

use super::Str;

/// 清理视频源预览：两个 `源文件` 目录里非 .drp 的文件数与体积，以及保留下来的 .drp 数量。
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct CleanPreview {
    pub targeted_dirs: Vec<Str>,
    pub files_to_delete: usize,
    pub bytes_to_free: u64,
    pub drp_kept: usize,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CleanOutcome {
    pub deleted: usize,
    pub bytes_freed: u64,
    pub drp_kept: usize,
    pub failures: Vec<Str>,
}

pub(super) fn walk_files(root: &Path, out: &mut Vec<(PathBuf, u64)>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            walk_files(&path, out);
        } else if meta.is_file() {
            out.push((path, meta.len()));
        }
    }
}

pub(super) fn is_drp(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.to_string_lossy().to_lowercase() == "drp")
}

/// 扫描源文件目录（供前端展示"将删除多少 / 保留多少"）。
pub(crate) fn clean_preview(key: &OrderKey) -> CleanPreview {
    let mut preview = CleanPreview::default();
    for dir in paths::edit_source_roots(key) {
        if !dir.is_dir() {
            continue;
        }
        preview.targeted_dirs.push(dir.to_string_lossy().to_string());
        let mut found = Vec::new();
        walk_files(&dir, &mut found);
        for (path, size) in found {
            if is_drp(&path) {
                preview.drp_kept += 1;
            } else {
                preview.files_to_delete += 1;
                preview.bytes_to_free += size;
            }
        }
    }
    preview
}

/// 执行清理：删除非 .drp 文件，随后自底向上移除空目录（保留 .drp 与其所在目录）。
pub(crate) fn clean_video_source(key: &OrderKey) -> CleanOutcome {
    let mut outcome = CleanOutcome {
        deleted: 0,
        bytes_freed: 0,
        drp_kept: 0,
        failures: Vec::new(),
    };
    for dir in paths::edit_source_roots(key) {
        if !dir.is_dir() {
            continue;
        }
        let mut found = Vec::new();
        walk_files(&dir, &mut found);
        for (path, size) in found {
            if is_drp(&path) {
                outcome.drp_kept += 1;
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    outcome.deleted += 1;
                    outcome.bytes_freed += size;
                }
                Err(err) => outcome
                    .failures
                    .push(format!("{} 删除失败：{err}", path.to_string_lossy())),
            }
        }
        prune_empty(&dir);
        // 清空后若 .drp 也被清掉，目录本身可以删；仍有 .drp 时保留
        if dir.is_dir() && std::fs::read_dir(&dir).map(|mut it| it.next().is_none()).unwrap_or(false) {
            let _ = std::fs::remove_dir(&dir);
        }
    }
    outcome
}

pub(super) fn prune_empty(root: &Path) {
    let mut dirs = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                stack.push(entry.path());
                dirs.push(entry.path());
            }
        }
    }
    dirs.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for dir in dirs {
        if dir != root
            && std::fs::read_dir(&dir)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false)
        {
            let _ = std::fs::remove_dir(&dir);
        }
    }
}
