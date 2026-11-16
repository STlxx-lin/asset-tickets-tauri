//! 退回：把选中的文件移进 `{root}/不通过/`，保持子目录结构。
//!
//! **绝不覆盖已退回的文件**——同名时追加 `_1`、`_2` 序号（上限 9999），
//! 这样同一份文件被退回两次不会互相吞掉，审批人能看到每一稿。

use std::fs;
use std::path::Path;

use super::{relative_is_safe, RelPath, REJECT_DIR};

/// 退回：把选中的文件移进 `{root}/不通过/`，保持子目录结构。
/// 返回实际移动成功的数量与错误。目标已存在时追加序号，绝不覆盖已退回的文件。
pub fn reject_files(root: &Path, items: &[RelPath]) -> (usize, Vec<String>) {
    let mut moved = 0usize;
    let mut errors = Vec::new();
    let reject_root = root.join(REJECT_DIR);
    for item in items {
        if !relative_is_safe(&item.0) {
            errors.push(format!("非法相对路径已拒绝: {}", item.0));
            continue;
        }
        let source = item.join_under(root);
        if !source.is_file() {
            errors.push(format!("待退回文件不存在: {}", item.0));
            continue;
        }
        let mut dest = reject_root.join(item.0.replace('/', std::path::MAIN_SEPARATOR_STR));
        if dest.exists() {
            let stem = Path::new(&item.0)
                .file_stem()
                .map_or_else(
                    || String::from("file"),
                    |name| name.to_string_lossy().to_string(),
                );
            let ext = Path::new(&item.0)
                .extension()
                .map(|ext| format!(".{}", ext.to_string_lossy()))
                .unwrap_or_default();
            let parent = dest
                .parent()
                .map_or_else(|| reject_root.clone(), std::path::Path::to_path_buf);
            let mut index = 1;
            loop {
                let candidate = parent.join(format!("{stem}_{index}{ext}"));
                if !candidate.exists() {
                    dest = candidate;
                    break;
                }
                index += 1;
                if index > 9999 {
                    errors.push(format!("无法为 {} 找到可用的退回文件名", item.0));
                    break;
                }
            }
        }
        if let Some(parent) = dest.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                errors.push(format!("创建退回目录失败 {}: {err}", item.0));
                continue;
            }
        }
        let result = fs::rename(&source, &dest).or_else(|_| fs::copy(&source, &dest).and_then(|_| fs::remove_file(&source)));
        match result {
            Ok(()) => moved += 1,
            Err(err) => errors.push(format!("移动文件 {} 失败: {err}", item.0)),
        }
    }
    (moved, errors)
}
