//! 只读素材清单与预览白名单。
//!
//! 与 `inventory` 的区别：这里要的是**文件清单**而不是计数，且不排除 `不通过`
//! 目录——审批人必须能看到被退回的那批文件。预览走 asset 协议流式读取，
//! 因此没有体积上限，但路径必须 canonicalize 后仍在白名单根之内。

use std::fs;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::JUNK_FILES;

/// 一个素材文件：名称、相对路径、绝对路径、大小、类别。
#[derive(Debug, Clone, serde::Serialize)]
pub struct MediaFile {
    /// 相对根目录的路径（用于展示层级）
    pub rel_path: String,
    /// 绝对路径（前端用它调用系统默认程序打开）
    pub full_path: String,
    pub size: u64,
    /// image / video / other
    pub kind: String,
}

/// 列出目录下的素材文件（只读，递归、跳过垃圾文件与符号链接）。
///
/// 与 `inventory` 的区别：这里要的是**文件清单**而不是计数，
/// 且不排除 `不通过` 目录——审批人要能看到被退回的那批文件。
pub fn list_media(root: &Path, limit: usize) -> Vec<MediaFile> {
    let mut out = Vec::new();
    if !root.is_dir() {
        return out;
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut batch: Vec<_> = entries.flatten().collect();
        // 目录内按名称排序，结果稳定
        batch.sort_by_key(std::fs::DirEntry::file_name);
        for entry in batch {
            if out.len() >= limit {
                return out;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if JUNK_FILES.contains(&name.as_str()) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            // 符号链接一律跳过：读取盘外内容没有意义，也避免误开
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                pending.push(path);
                continue;
            }
            let ext = path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| format!(".{}", ext.to_ascii_lowercase()))
                .unwrap_or_default();
            let kind = if crate::paths::IMG_EXTS.contains(&ext.as_str()) {
                "image"
            } else if crate::paths::VID_EXTS.contains(&ext.as_str()) {
                "video"
            } else {
                "other"
            };
            out.push(MediaFile {
                rel_path: path
                    .strip_prefix(root)
                    .map_or_else(|_| name, |p| p.to_string_lossy().replace('\\', "/")),
                full_path: path.to_string_lossy().to_string(),
                size: meta.len(),
                kind: kind.to_string(),
            });
        }
    }
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    out
}

/// 按 MIME 推断，只允许浏览器能直接渲染的媒体类型。
pub(crate) fn mime_of(ext: &str) -> Option<&'static str> {
    Some(match ext {
        ".jpg" | ".jpeg" => "image/jpeg",
        ".png" => "image/png",
        ".gif" => "image/gif",
        ".webp" => "image/webp",
        ".bmp" => "image/bmp",
        ".mp4" => "video/mp4",
        ".tif" | ".tiff" => "image/tiff",
        ".webm" => "video/webm",
        ".mov" => "video/quicktime",
        ".m4v" => "video/x-m4v",
        ".ogg" | ".ogv" => "video/ogg",
        _ => return None,
    })
}

/// 校验并解析出可播放文件的真实绝对路径（不读内容，供 asset 协议流式播放）。
///
/// 路径安全规则（asset 协议只做流式读取，不经过内存，因此没有体积限制）：
/// - 拒绝绝对路径、盘符、`..` 与空段
/// - canonicalize 后必须仍在白名单根之内（防符号链接逃逸）
/// - 只放行图片 / 视频扩展名
/// - 没有体积上限（流式播放按需读取，974 MB 的视频也能直接播）
pub fn resolve_preview_path(root: &Path, rel_path: &str) -> Result<(PathBuf, String, u64), String> {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() {
        return Err(String::from("文件路径为空"));
    }
    let normalized = trimmed.replace('\\', "/");
    let relative = Path::new(&normalized);
    if relative.is_absolute() {
        return Err(String::from("不接受绝对路径"));
    }
    if !relative
        .components()
        .all(|component| matches!(component, std::path::Component::Normal(_)))
    {
        return Err(String::from("路径中含非法片段，已拒绝"));
    }

    let target = root.join(relative);
    if !target.is_file() {
        return Err(String::from("文件不存在或不是普通文件"));
    }

    let ext = target
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    let mime = mime_of(&ext).ok_or_else(|| format!("不支持预览该类型（{ext}）"))?;

    let root_real = root
        .canonicalize()
        .map_err(|err| format!("解析根目录失败: {err}"))?;
    let file_real = target
        .canonicalize()
        .map_err(|err| format!("解析文件路径失败: {err}"))?;
    if !file_real.starts_with(&root_real) {
        return Err(String::from("文件不在允许的素材目录内，已拒绝"));
    }
    let meta = fs::symlink_metadata(&file_real).map_err(|err| format!("读取文件信息失败: {err}"))?;
    if meta.file_type().is_symlink() {
        return Err(String::from("符号链接不允许预览"));
    }
    Ok((file_real, mime.to_string(), meta.len()))
}

/// 把本地绝对路径转成 Tauri asset 协议的 URL（Windows 走 <http://asset.localhost>/<encoded>）。
/// Windows `canonicalize()` 会附加 `\\?\UNC\` 或 `\\?\` 扩展前缀，先还原为标准路径再编码，
/// 既兼容 `assetProtocol` 的常规作用域，也避免 URL 中出现编码后的 `?`。
pub fn asset_url(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let normalized = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        std::borrow::Cow::Owned(format!(r"\\{rest}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        std::borrow::Cow::Borrowed(rest)
    } else {
        raw
    };
    let mut encoded = String::with_capacity(normalized.len() * 2);
    for byte in normalized.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(*byte as char);
            }
            b'/' => encoded.push('/'),
            other => {
                let _ = write!(encoded, "%{other:02X}");
            }
        }
    }
    format!("http://asset.localhost/{encoded}")
}
