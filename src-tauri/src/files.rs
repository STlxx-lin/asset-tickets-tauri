//! 素材盘文件搬运，移植 `src/ui/task_manager.py` 的 Task.run 语义。
//!
//! 安全规则（比 Python 版更严格，原因见各函数注释）：
//!   - **移动绝不覆盖**：目标已存在时，只有目标与源"类型+大小"一致才视为重复项并跳过；
//!     不一致时保留源文件、记为错误，不删除任何一方（Python 版同样如此）。
//!   - **不跟随符号链接**：链接一律跳过并记错误，避免把素材盘之外的文件搬进来或搬出去。
//!   - **路径必须落在目标根内**：所有相对路径经过规范化后校验，`..` 无法逃逸。
//!   - **删除只发生在明确的两处**：移动成功后清理源目录空子目录；退回时把文件移进 `不通过`。
//!     没有任何"删除整棵目录"的路径（Python 版里 `shutil.rmtree(不通过)` 的行为不在本期）。
//!
//! 按职责分成三个子模块，本文件只留跨模块共用的类型与路径校验：
//!   - `inventory`：盘点目录（`inventory` / `filter_by_extension`）
//!   - `transfer`：逐文件复制移动（`transfer` / `transfer_with_progress`）与空目录清理
//!   - `reject`：退回（`reject_files`，移进 `不通过` 且绝不覆盖）
//!   - `media`：只读清单与预览白名单（`list_media` / `resolve_preview_path` / `asset_url`）

use std::path::{Component, Path, PathBuf};

#[path = "files/inventory.rs"]
mod inventory;
#[path = "files/media.rs"]
mod media;
#[path = "files/reject.rs"]
mod reject;
#[path = "files/transfer.rs"]
mod transfer;

// 子模块的公开面：lib 内部按 `files::xxx` 调用，测试 crate 用 `#[path]`
// include 本文件后也靠这批 re-export 拿到同名函数，因此这里的 allow 是刻意保留的。
#[allow(unused_imports)]
pub use inventory::{filter_by_extension, inventory};
#[allow(unused_imports)]
pub use media::{asset_url, list_media, resolve_preview_path, MediaFile};
#[allow(unused_imports)]
pub(crate) use media::mime_of;
#[allow(unused_imports)]
pub use reject::reject_files;
#[allow(unused_imports)]
pub use transfer::{transfer, transfer_with_progress};

/// 系统垃圾文件：不搬运、不计失败（Mac/Windows 会自动生成）。
pub const JUNK_FILES: [&str; 6] = [
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
    ".localized",
    ".fseventsd",
    ".Spotlight-V100",
];

/// 素材子目录名：退回时跳过，避免把退回件再搬一遍。
pub const REJECT_DIR: &str = "不通过";

/// 搬运方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Copy,
    Move,
}

impl Mode {
    fn as_text(self) -> &'static str {
        match self {
            Mode::Copy => "复制",
            Mode::Move => "移动",
        }
    }
}

/// 一条相对文件路径；由 `safe_relatives` 产生，保证不含 `..`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelPath(pub String);

impl RelPath {
    pub fn join_under(&self, base: &Path) -> PathBuf {
        base.join(self.0.replace('/', std::path::MAIN_SEPARATOR_STR))
    }
}

/// 盘点结果。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inventory {
    /// 业务文件（跳过垃圾文件、`不通过` 目录、符号链接）。
    pub items: Vec<RelPath>,
    /// 被跳过的垃圾文件数量（不计失败）。
    pub junk_skipped: usize,
    /// 被跳过的符号链接数量（计失败，提示人工处理）。
    pub links_skipped: usize,
}

/// 校验相对路径：拒绝绝对路径、盘符、`..` 与空路径。
fn relative_is_safe(relative: &str) -> bool {
    if relative.trim().is_empty() {
        return false;
    }
    let normalized = relative.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute() {
        return false;
    }
    path.components().all(|component| {
        matches!(component, Component::Normal(_)) || matches!(component, Component::CurDir)
    })
}

/// 结果：搬了多少、跳过多少、有哪些错误。
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct TransferReport {
    pub mode: String,
    pub copied: usize,
    pub moved: usize,
    /// 目标已有等价副本而跳过（移动模式下源文件保持不动，交由调用方决定是否清理）。
    pub duplicates: usize,
    pub errors: Vec<String>,
}

impl TransferReport {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn summary(&self) -> String {
        // `mode` 由 `Mode::as_text` 写成中文，比较时也走同一处常量，避免两套字面量。
        if self.mode == Mode::Move.as_text() {
            format!("移动 {} 个，跳过重复 {} 个", self.moved, self.duplicates)
        } else {
            format!("复制 {} 个，跳过重复 {} 个", self.copied, self.duplicates)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wms-files-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    #[test]
    fn copy_keeps_source_and_creates_nested_dirs() {
        let root = temp_root("copy");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("a.jpg"), "aaa");
        write(&src.join("sub").join("b.png"), "bb");
        let found = inventory(&src);
        assert_eq!(found.items.len(), 2);
        let report = transfer(&src, &dest, &found.items, Mode::Copy);
        assert!(report.ok(), "{:?}", report.errors);
        assert_eq!(report.copied, 2);
        assert!(src.join("a.jpg").exists());
        assert_eq!(fs::read_to_string(dest.join("sub").join("b.png")).unwrap(), "bb");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn move_removes_source_and_prunes_empty_dirs() {
        let root = temp_root("move");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("sub").join("a.mp4"), "vv");
        let report = transfer(&src, &dest, &inventory(&src).items, Mode::Move);
        assert!(report.ok(), "{:?}", report.errors);
        assert_eq!(report.moved, 1);
        assert!(!src.join("sub").join("a.mp4").exists());
        assert!(!src.join("sub").exists(), "空子目录应被清理");
        assert!(dest.join("sub").join("a.mp4").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn move_never_overwrites_different_file() {
        let root = temp_root("noover");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("a.jpg"), "source-content");
        // 大小必须不同，否则按"等价副本"跳过而不是报错
        write(&dest.join("a.jpg"), "different-dest-longer");
        let report = transfer(&src, &dest, &inventory(&src).items, Mode::Move);
        assert!(!report.ok());
        assert_eq!(report.moved, 0);
        assert!(src.join("a.jpg").exists(), "源文件必须保留");
        assert_eq!(fs::read_to_string(dest.join("a.jpg")).unwrap(), "different-dest-longer");
        assert!(report.errors[0].contains("不一致"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn move_skips_identical_duplicate_but_keeps_source() {
        let root = temp_root("dup");
        let src = root.join("src");
        let dest = root.join("dest");
        write(&src.join("a.jpg"), "same");
        write(&dest.join("a.jpg"), "same");
        let report = transfer(&src, &dest, &inventory(&src).items, Mode::Move);
        assert!(report.ok());
        assert_eq!(report.duplicates, 1);
        assert_eq!(report.moved, 0);
        assert!(src.join("a.jpg").exists(), "重复项不清源（与原版一致：由调用方决定）");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn summary_matches_pipeline_mode() {
        let root = temp_root("summary");
        let src = root.join("src");

        write(&src.join("a.jpg"), "aaa");
        let copied = transfer(&src, &root.join("copied"), &inventory(&src).items, Mode::Copy);
        assert_eq!(copied.summary(), "复制 1 个，跳过重复 0 个");

        write(&src.join("a.jpg"), "aaa");
        let moved = transfer(&src, &root.join("moved"), &inventory(&src).items, Mode::Move);
        assert_eq!(moved.summary(), "移动 1 个，跳过重复 0 个");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn inventory_skips_junk_reject_dir_and_symlinks() {
        let root = temp_root("inv");
        let src = root.join("src");
        write(&src.join("ok.jpg"), "x");
        write(&src.join(".DS_Store"), "j");
        write(&src.join("不通过").join("bad.jpg"), "b");
        write(&src.join("sub").join("ok2.mp4"), "y");
        let found = inventory(&src);
        assert_eq!(found.items.len(), 2);
        assert_eq!(found.junk_skipped, 1);
        assert!(found.items.iter().all(|each| !each.0.contains("不通过")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn escape_paths_are_rejected() {
        assert!(!relative_is_safe("../etc/passwd"));
        assert!(!relative_is_safe("a/../../b"));
        assert!(!relative_is_safe("C:\\Windows\\system32"));
        assert!(!relative_is_safe("/abs/path"));
        assert!(!relative_is_safe(""));
        assert!(relative_is_safe("sub/dir/file.jpg"));
        assert!(relative_is_safe("./file.jpg"));
    }

    #[test]
    fn reject_moves_into_reject_dir_without_overwrite() {
        let root = temp_root("reject");
        write(&root.join("a.jpg"), "new");
        write(&root.join("不通过").join("a.jpg"), "old");
        let (moved, errors) = reject_files(&root, &[RelPath("a.jpg".into())]);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(moved, 1);
        assert!(!root.join("a.jpg").exists());
        assert_eq!(fs::read_to_string(root.join("不通过").join("a.jpg")).unwrap(), "old");
        assert_eq!(fs::read_to_string(root.join("不通过").join("a_1.jpg")).unwrap(), "new");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn filter_by_extension_is_case_insensitive() {
        let items = vec![
            RelPath("A.JPG".into()),
            RelPath("b.mp4".into()),
            RelPath("c.txt".into()),
        ];
        let images = filter_by_extension(items.clone(), &[".jpg"]);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, "A.JPG");
        let videos = filter_by_extension(items, &[".mp4"]);
        assert_eq!(videos.len(), 1);
    }

    #[test]
    fn preview_reads_allowed_media() {
        let root = temp_root("preview-ok");
        write(&root.join("sub").join("a.jpg"), "JPEGDATA");
        let (real, mime, size) =
            resolve_preview_path(&root, "sub/a.jpg").expect("应能解析白名单内的图片");
        assert_eq!(mime, "image/jpeg");
        assert_eq!(size, 8);
        assert_eq!(real.file_name().unwrap(), "a.jpg");
        // 生成的 asset URL 必须做百分号编码，不能把路径原样拼进去
        let url = asset_url(&real);
        assert!(url.starts_with("http://asset.localhost/"), "URL 前缀: {url}");
        assert!(!url.contains(' '), "空格必须编码: {url}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preview_rejects_traversal_and_absolute_paths() {
        let root = temp_root("preview-escape");
        write(&root.join("a.jpg"), "x");
        // 目录穿越（反斜杠与正斜杠两种写法都要拦）
        for bad in [
            "../a.jpg",
            "sub/../../a.jpg",
            "..\\a.jpg",
            "sub\\..\\..\\a.jpg",
        ] {
            assert!(resolve_preview_path(&root, bad).is_err(), "应拒绝 {bad}");
        }
        // 绝对路径与盘符
        for bad in [r"C:\Windows\win.ini", "/etc/passwd"] {
            assert!(resolve_preview_path(&root, bad).is_err(), "应拒绝 {bad}");
        }
        // 空路径
        assert!(resolve_preview_path(&root, "   ").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preview_rejects_non_media_extensions() {
        let root = temp_root("preview-ext");
        write(&root.join("note.txt"), "hello");
        write(&root.join("run.bat"), "echo hi");
        assert!(resolve_preview_path(&root, "note.txt").is_err(), "txt 不应内联预览");
        assert!(resolve_preview_path(&root, "run.bat").is_err(), "可执行脚本绝不能预览");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preview_rejects_missing_file() {
        let root = temp_root("preview-missing");
        assert!(resolve_preview_path(&root, "nope.jpg").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preview_has_no_size_limit_for_large_videos() {
        // 真实场景里 974 MB 的 mp4 必须能播：只解析路径、不读内容，因此没有体积上限
        let root = temp_root("preview-large");
        let big = root.join("raw.mp4");
        std::fs::create_dir_all(root.as_path()).unwrap();
        // 用稀疏文件造一个大文件头（不实际写满磁盘），只验证元信息路径
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(974 * 1024 * 1024).unwrap();
        drop(f);

        let (real, mime, size) = resolve_preview_path(&root, "raw.mp4").expect("大视频应可预览");
        assert_eq!(mime, "video/mp4");
        assert_eq!(size, 974 * 1024 * 1024);
        assert!(real.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn asset_url_strips_windows_verbatim_unc_and_drive_prefixes() {
        let unc = asset_url(Path::new(r"\\?\UNC\dabadoc\03素材中心\a b.jpg"));
        assert!(!unc.contains("%3F"), "不应保留 \\\\?\\ 前缀: {unc}");
        assert!(
            unc.starts_with("http://asset.localhost/%5C%5Cdabadoc%5C"),
            "UNC 路径应还原为 \\\\server\\share: {unc}"
        );

        let drive = asset_url(Path::new(r"\\?\C:\work\a.mp4"));
        assert!(!drive.contains("%3F"), "不应保留 \\\\?\\ 前缀: {drive}");
        assert!(
            drive.starts_with("http://asset.localhost/C%3A%5Cwork%5Ca.mp4"),
            "盘符路径应还原为 C:\\...: {drive}"
        );
    }
}
