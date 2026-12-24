//! NAS 文件打开助手。
//!
//! 内网 NAS 上部分目录的 ACL 只授予 `FILE_READ_DATA`（0x1）而不授予 `GENERIC_READ`
//! （`0x8000_0000` 附带 `READ_CONTROL` / EA 权限）。Rust 标准库 `File::open` 默认用
//! `GENERIC_READ` 打开，会被 SMB 服务器拒绝并报「拒绝访问 (os error 5)」。
//!
//! 这里在普通打开遇到 `ERROR_ACCESS_DENIED`（错误码 5）时，回退到仅请求
//! `FILE_READ_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE` 的方式打开，权限完全只读。

use std::io;
use std::path::Path;

/// 打开同步文件：先常规只读打开；Windows 上若因 ACL 缺少 `GENERIC_READ` 被拒（`os error 5`），
/// 回退为仅数据读取权限位打开。
pub fn open_std(path: &Path) -> io::Result<std::fs::File> {
    match std::fs::OpenOptions::new().read(true).open(path) {
        Ok(file) => Ok(file),
        Err(err) => open_fallback_std(path, &err),
    }
}

// FILE_READ_DATA (0x1) | FILE_READ_ATTRIBUTES (0x80) | SYNCHRONIZE (0x0010_0000)
const NAS_READ_ACCESS: u32 = 0x1 | 0x80 | 0x0010_0000;
// FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
const NAS_SHARE_MODE: u32 = 0x1 | 0x2 | 0x4;

#[cfg(windows)]
fn open_fallback_std(path: &Path, first_err: &io::Error) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    if first_err.raw_os_error() != Some(5) {
        return Err(io::Error::new(first_err.kind(), first_err.to_string()));
    }
    std::fs::OpenOptions::new()
        .read(true)
        .access_mode(NAS_READ_ACCESS)
        .share_mode(NAS_SHARE_MODE)
        .open(path)
}

#[cfg(not(windows))]
fn open_fallback_std(_path: &Path, first_err: &io::Error) -> io::Result<std::fs::File> {
    Err(io::Error::new(first_err.kind(), first_err.to_string()))
}

/// 打开 tokio 异步文件（用于本地流式媒体服务器），同样带 ACL 回退。
pub async fn open_async(path: &Path) -> io::Result<tokio::fs::File> {
    match tokio::fs::File::open(path).await {
        Ok(file) => Ok(file),
        Err(err) => open_fallback_async(path, &err).await,
    }
}

#[cfg(windows)]
async fn open_fallback_async(path: &Path, first_err: &io::Error) -> io::Result<tokio::fs::File> {
    if first_err.raw_os_error() != Some(5) {
        return Err(io::Error::new(first_err.kind(), first_err.to_string()));
    }
    let path = path.to_path_buf();
    let std_file = tokio::task::spawn_blocking(move || open_fallback_std(&path, &io::Error::from_raw_os_error(5)))
        .await
        .map_err(|err| io::Error::other(format!("打开 NAS 文件任务失败: {err}")))??;
    Ok(tokio::fs::File::from_std(std_file))
}

#[cfg(not(windows))]
async fn open_fallback_async(_path: &Path, first_err: &io::Error) -> io::Result<tokio::fs::File> {
    Err(io::Error::new(first_err.kind(), first_err.to_string()))
}
