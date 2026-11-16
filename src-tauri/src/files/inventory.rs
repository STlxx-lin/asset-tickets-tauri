//! 盘点：递归列出一个目录下的业务文件，跳过垃圾文件、`不通过` 子目录与符号链接。
//!
//! 这里是所有搬运动作的入口——`transfer` / `reject_files` 都只接受本文件产出的
//! `RelPath`，因此"路径不含 `..`"这条不变式在源头就成立，后面的动作不必再防一次。

use std::fs;
use std::path::Path;

use super::{Inventory, RelPath, JUNK_FILES, REJECT_DIR};

/// 递归盘点目录：跳过 `不通过` 子目录、垃圾文件、符号链接。
pub fn inventory(root: &Path) -> Inventory {
    let mut found = Inventory::default();
    if !root.is_dir() {
        return found;
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if JUNK_FILES.contains(&name.as_str()) {
                found.junk_skipped += 1;
                continue;
            }
            // 符号链接一律不处理：既防止把盘外数据搬进来，也防止搬走后源头失效
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.file_type().is_symlink() {
                found.links_skipped += 1;
                continue;
            }
            if meta.is_dir() {
                if name != REJECT_DIR {
                    pending.push(path);
                }
                continue;
            }
            if let Ok(relative) = path.strip_prefix(root) {
                found.items.push(RelPath(
                    relative.to_string_lossy().replace('\\', "/"),
                ));
            }
        }
    }
    found
}

/// 只保留指定扩展名的文件（大小写不敏感）。
pub fn filter_by_extension(items: Vec<RelPath>, exts: &[&str]) -> Vec<RelPath> {
    items
        .into_iter()
        .filter(|each| {
            Path::new(&each.0)
                .extension()
                .map(|ext| format!(".{}", ext.to_string_lossy().to_lowercase()))
                .is_some_and(|ext| exts.contains(&ext.as_str()))
        })
        .collect()
}
