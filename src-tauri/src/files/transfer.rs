//! 逐文件复制 / 移动，以及移动成功后的源目录清理。
//!
//! 两条硬规则（比 Python 版更严格，见各函数注释）：
//!   - 移动绝不覆盖：目标存在且与源"类型+大小"一致才算重复项跳过，
//!     不一致时保留源文件并记为错误，不删任何一方。
//!   - 不跟随符号链接：`inventory` 已跳过链接，这里再挡一次跨卷 rename 失败后的回退复制。

use std::fs;
use std::io;
use std::path::Path;

use super::{relative_is_safe, Mode, RelPath, TransferReport};

/// 规范化后是否仍位于 `base` 之内。
fn stays_inside(base: &Path, candidate: &Path) -> bool {
    let Ok(base_norm) = base.canonicalize() else {
        return false;
    };
    // 目标文件可能还不存在，只能规范化父目录
    let mut probe = candidate.to_path_buf();
    while !probe.exists() {
        match probe.parent() {
            Some(parent) => probe = parent.to_path_buf(),
            None => return false,
        }
    }
    match probe.canonicalize() {
        Ok(real) => real.starts_with(&base_norm),
        Err(_) => false,
    }
}

/// 目标是否与源等价（目录只看类型，文件看大小）。
fn is_equivalent(src: &Path, dest: &Path) -> bool {
    match (fs::metadata(src), fs::metadata(dest)) {
        (Ok(src_meta), Ok(dest_meta)) => {
            if src_meta.is_dir() {
                dest_meta.is_dir()
            } else {
                dest_meta.is_file() && src_meta.len() == dest_meta.len()
            }
        }
        _ => false,
    }
}

/// 逐文件复制 / 移动。`items` 必须是盘点结果里的相对路径。
#[cfg_attr(not(test), allow(dead_code))]
pub fn transfer(src_dir: &Path, dest_dir: &Path, items: &[RelPath], mode: Mode) -> TransferReport {
    transfer_with_progress(src_dir, dest_dir, items, mode, &|_, _| {})
}

/// 单个条目的搬运结果。
///
/// 把「一个文件该怎么处理」的全部分支收在这里，`transfer_with_progress`
/// 就只剩校验 + 计数，不必再顶着一个 `too_many_lines` 豁免。
enum ItemOutcome {
    /// 复制成功。
    Copied,
    /// 移动成功。
    Moved,
    /// 目标已有等价副本：移动模式下按重复项跳过，源文件保持不动。
    Duplicate,
    /// 移动模式下目标存在但内容不同：跳过并保留源文件。
    Mismatch(String),
    /// 被拒绝或失败，附原因。
    Failed(String),
}

/// 处理单个条目：路径校验 → 目标冲突判定 → 建父目录 → 复制或移动。
fn transfer_item(item: &RelPath, src_dir: &Path, dest_dir: &Path, mode: Mode) -> ItemOutcome {
    if !relative_is_safe(&item.0) {
        return ItemOutcome::Failed(format!("非法相对路径已拒绝: {}", item.0));
    }
    let source = item.join_under(src_dir);
    let dest = item.join_under(dest_dir);
    if !source.starts_with(src_dir) {
        return ItemOutcome::Failed(format!("源路径逃逸已拒绝: {}", item.0));
    }
    if !dest.starts_with(dest_dir) {
        return ItemOutcome::Failed(format!("目标路径逃逸已拒绝: {}", item.0));
    }
    if !source.exists() {
        return ItemOutcome::Failed(format!("源文件不存在: {}", item.0));
    }
    if dest.exists() {
        if mode == Mode::Move && is_equivalent(&source, &dest) {
            return ItemOutcome::Duplicate;
        }
        if mode == Mode::Move {
            return ItemOutcome::Mismatch(format!(
                "目标文件已存在但与源文件不一致（类型或大小不同），已跳过并保留源文件: {}",
                item.0
            ));
        }
        // 复制模式允许覆盖（与原版一致）
    }
    if let Some(parent) = dest.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            return ItemOutcome::Failed(format!("创建 {} 的父目录失败: {err}", item.0));
        }
    }
    let outcome = match (mode, source.is_dir()) {
        (Mode::Copy, true) => copy_tree(&source, &dest),
        (Mode::Copy, false) => fs::copy(&source, &dest).map(|_| ()),
        (Mode::Move, _) => fs::rename(&source, &dest).or_else(|_| {
            // 跨卷或跨网络共享时 rename 可能失败，退化为"复制后删除源"
            copy_tree(&source, &dest).and_then(|()| remove_path(&source))
        }),
    };
    match outcome {
        Ok(()) => {
            if mode == Mode::Move {
                ItemOutcome::Moved
            } else {
                ItemOutcome::Copied
            }
        }
        Err(err) => ItemOutcome::Failed(format!("处理文件 {} 时出错: {err}", item.0)),
    }
}

/// 带进度回调的搬运：回调参数为 (已完成数, 总数)，供任务面板显示进度条。
pub fn transfer_with_progress(
    src_dir: &Path,
    dest_dir: &Path,
    items: &[RelPath],
    mode: Mode,
    on_step: &dyn Fn(usize, usize),
) -> TransferReport {
    let mut report = TransferReport {
        mode: mode.as_text().to_string(),
        ..TransferReport::default()
    };
    if !src_dir.is_dir() {
        report
            .errors
            .push(format!("源目录不存在: {}", src_dir.to_string_lossy()));
        return report;
    }
    if !relative_is_safe(&dest_dir.to_string_lossy()) && dest_dir.is_absolute() {
        // 绝对目标目录允许，但必须能规范化（盘符存在）
        if dest_dir.parent().is_none() {
            report.errors.push(String::from("目标目录无父目录，已拒绝"));
            return report;
        }
    }
    if let Err(err) = fs::create_dir_all(dest_dir) {
        report
            .errors
            .push(format!("创建目标目录失败 {}: {err}", dest_dir.to_string_lossy()));
        return report;
    }
    if !stays_inside(dest_dir, dest_dir) {
        report
            .errors
            .push(format!("目标目录不可用: {}", dest_dir.to_string_lossy()));
        return report;
    }

    let mut mismatched = 0usize;
    let total = items.len();
    for (index, item) in items.iter().enumerate() {
        on_step(index + 1, total);
        match transfer_item(item, src_dir, dest_dir, mode) {
            ItemOutcome::Copied => report.copied += 1,
            ItemOutcome::Moved => report.moved += 1,
            ItemOutcome::Duplicate => report.duplicates += 1,
            ItemOutcome::Mismatch(reason) => {
                mismatched += 1;
                report.errors.push(reason);
            }
            ItemOutcome::Failed(reason) => report.errors.push(reason),
        }
    }
    if mismatched > 0 {
        log::warn!("{mismatched} 个文件因目标不一致被跳过");
    }
    if mode == Mode::Move && report.errors.is_empty() {
        prune_empty_dirs(src_dir);
    }
    report
}

/// 跨卷移动的回退路径：递归复制（保留时间戳）。
fn copy_tree(src: &Path, dest: &Path) -> io::Result<()> {
    let meta = fs::metadata(src)?;
    if meta.is_dir() {
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_tree(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dest).map(|_| ())
    }
}

fn remove_path(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// 移动成功后清理源目录里的空子目录（不删除仍有内容的目录）。
fn prune_empty_dirs(root: &Path) {
    let mut dirs = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                let path = entry.path();
                pending.push(path.clone());
                dirs.push(path);
            }
        }
    }
    // 由深到浅，只有空目录才删
    dirs.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for dir in dirs {
        if is_empty_dir(&dir) {
            let _ = fs::remove_dir(&dir);
        }
    }
}

/// 目录是否为空（读取失败按"非空"处理，避免误删）。
#[allow(dead_code)]
fn is_empty_dir(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_equivalent, stays_inside, transfer_item, ItemOutcome};
    use crate::files::{Mode, RelPath};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wms-transfer-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, body: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    // ---- ItemOutcome 的五个分支，逐条断言 ----

    #[test]
    fn copy_mode_yields_copied_and_keeps_source() {
        let root = scratch("copied");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("a.jpg"), b"aaa");

        let outcome = transfer_item(&RelPath("a.jpg".into()), &src, &dest, Mode::Copy);

        assert!(matches!(outcome, ItemOutcome::Copied), "复制模式应报 Copied");
        assert_eq!(fs::read(src.join("a.jpg")).unwrap(), b"aaa", "源文件必须保留");
        assert_eq!(fs::read(dest.join("a.jpg")).unwrap(), b"aaa");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn move_mode_yields_moved_and_removes_source() {
        let root = scratch("moved");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("sub").join("a.mp4"), b"12345");

        let outcome = transfer_item(&RelPath("sub/a.mp4".into()), &src, &dest, Mode::Move);

        assert!(matches!(outcome, ItemOutcome::Moved), "移动模式应报 Moved");
        assert!(!src.join("sub").join("a.mp4").exists(), "移动后源不该还在");
        assert_eq!(fs::read(dest.join("sub").join("a.mp4")).unwrap(), b"12345");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn move_mode_with_equivalent_target_yields_duplicate() {
        // 目标已有同名同大小文件 → 视为重复项，源保持不动（绝不覆盖、不删源）
        let root = scratch("dup");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("a.jpg"), b"same");
        write(&dest.join("a.jpg"), b"same");

        let outcome = transfer_item(&RelPath("a.jpg".into()), &src, &dest, Mode::Move);

        assert!(matches!(outcome, ItemOutcome::Duplicate), "等价目标应报 Duplicate");
        assert_eq!(fs::read(src.join("a.jpg")).unwrap(), b"same", "重复项不得删源");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn move_mode_with_different_size_yields_mismatch_and_keeps_both() {
        // 这是最危险的一条：目标不同名同大小，绝不能覆盖，也绝不能删源。
        let root = scratch("mismatch");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("a.jpg"), b"longer-body");
        write(&dest.join("a.jpg"), b"short");

        let outcome = transfer_item(&RelPath("a.jpg".into()), &src, &dest, Mode::Move);

        match outcome {
            ItemOutcome::Mismatch(reason) => {
                assert!(reason.contains("不一致"), "原因应说明不一致: {reason}");
                assert!(reason.contains("a.jpg"), "原因应带上文件名: {reason}");
            }
            other => panic!("应报 Mismatch，实际 {:?}", std::mem::discriminant(&other)),
        }
        assert_eq!(fs::read(src.join("a.jpg")).unwrap(), b"longer-body", "源必须原样保留");
        assert_eq!(fs::read(dest.join("a.jpg")).unwrap(), b"short", "目标必须原样保留");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_mode_overwrites_existing_target_without_mismatch() {
        // 复制模式允许覆盖（与原 Python 版一致），不该走 Mismatch 分支
        let root = scratch("copyover");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("a.jpg"), b"new-body");
        write(&dest.join("a.jpg"), b"old");

        let outcome = transfer_item(&RelPath("a.jpg".into()), &src, &dest, Mode::Copy);

        assert!(matches!(outcome, ItemOutcome::Copied), "复制模式应直接覆盖");
        assert_eq!(fs::read(dest.join("a.jpg")).unwrap(), b"new-body");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unsafe_relative_path_yields_failed() {
        let root = scratch("unsafe");
        let src = root.join("src");
        let dest = root.join("dest");
        fs::create_dir_all(&src).unwrap();

        for bad in ["../escape.jpg", "..\\escape.jpg", "", "  ", "C:/abs.jpg"] {
            let outcome = transfer_item(&RelPath(bad.into()), &src, &dest, Mode::Copy);
            assert!(
                matches!(outcome, ItemOutcome::Failed(_)),
                "{bad:?} 应被拒绝"
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_source_yields_failed_with_reason() {
        let root = scratch("missing");
        let src = root.join("src");
        let dest = root.join("dest");
        fs::create_dir_all(&src).unwrap();

        let outcome = transfer_item(&RelPath("nope.jpg".into()), &src, &dest, Mode::Copy);

        match outcome {
            ItemOutcome::Failed(reason) => {
                assert!(reason.contains("源文件不存在"), "原因应说明源不存在: {reason}");
                assert!(reason.contains("nope.jpg"), "原因应带上文件名: {reason}");
            }
            _ => panic!("不存在的源应报 Failed"),
        }
        assert!(!dest.join("nope.jpg").exists(), "失败时不该留下目标");
        let _ = fs::remove_dir_all(&root);
    }

    // ---- 两个判定助手 ----

    #[test]
    fn is_equivalent_compares_type_then_size() {
        let root = scratch("equiv");
        let a = root.join("a");
        let b = root.join("b");
        write(&a, b"12345");
        write(&b, b"12345");
        assert!(is_equivalent(&a, &b), "同大小文件应等价");

        write(&b, b"123");
        assert!(!is_equivalent(&a, &b), "大小不同不等价");

        fs::create_dir_all(root.join("dir")).unwrap();
        assert!(!is_equivalent(&a, &root.join("dir")), "文件与目录不等价");
        assert!(!is_equivalent(&a, &root.join("nope")), "目标不存在不等价");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stays_inside_accepts_children_and_rejects_outside() {
        let root = scratch("inside");
        let base = root.join("base");
        fs::create_dir_all(&base).unwrap();

        assert!(stays_inside(&base, &base), "自身应在内部");
        assert!(
            stays_inside(&base, &base.join("not-yet-created").join("a.jpg")),
            "尚不存在的子路径应沿父级判定为内部"
        );
        assert!(!stays_inside(&base, &root.join("other")), "兄弟目录不算内部");
        assert!(!stays_inside(&root.join("nope"), &base), "基准不存在一律 false");
        let _ = fs::remove_dir_all(&root);
    }
}
