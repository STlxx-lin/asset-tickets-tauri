// 本地回环流式媒体服务器（仅监听 127.0.0.1 随机空闲端口）。
//
// 解决 Windows WebView2 下 Tauri `asset://`（http://asset.localhost）在独立媒体管线中
// 无法稳定播放视频（尤其是 NAS UNC 路径大文件 Range 请求）的问题。
// 安全边界：仅绑定 127.0.0.1，且只提供已通过 `files::resolve_preview_path` 白名单校验、
// 并由后端颁发随机 token 的文件，按 64 KB 分块流式发送，不将整视频读入内存。

use std::collections::{HashMap, VecDeque};
use std::io::SeekFrom;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_REGISTERED_ENTRIES: usize = 256;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;
const MAX_REQUEST_HEADER_BYTES: usize = 16 * 1024;

#[derive(Clone)]
struct MediaEntry {
    path: PathBuf,
    mime: String,
}

#[derive(Default)]
struct Registry {
    entries: HashMap<String, MediaEntry>,
    by_path: HashMap<(PathBuf, String), String>,
    order: VecDeque<String>,
}

/// 进程内本地回环媒体流服务器句柄。
#[derive(Clone)]
pub struct MediaServer {
    port: u16,
    registry: Arc<Mutex<Registry>>,
    seq: Arc<AtomicU64>,
}

impl MediaServer {
    /// 启动只监听 `127.0.0.1:0` 的媒体流服务器。
    pub fn start() -> Result<Self, String> {
        let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
            .map_err(|err| format!("启动本地预览服务器失败: {err}"))?;
        std_listener
            .set_nonblocking(true)
            .map_err(|err| format!("设置本地预览服务器非阻塞失败: {err}"))?;
        let port = std_listener
            .local_addr()
            .map_err(|err| format!("获取本地预览服务器端口失败: {err}"))?
            .port();

        let registry = Arc::new(Mutex::new(Registry::default()));
        let server = Self {
            port,
            registry: Arc::clone(&registry),
            seq: Arc::new(AtomicU64::new(1)),
        };

        tauri::async_runtime::spawn(async move {
            let listener = match TcpListener::from_std(std_listener) {
                Ok(l) => l,
                Err(err) => {
                    log::error!("转换本地预览监听器失败: {err}");
                    return;
                }
            };
            serve_loop(listener, registry).await;
        });

        log::info!("本地流式媒体预览服务已启动: http://127.0.0.1:{port}");
        Ok(server)
    }

    /// 供单元测试直接传入已存在的 tokio runtime 使用。
    #[cfg(test)]
    async fn start_for_test() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let registry = Arc::new(Mutex::new(Registry::default()));
        let reg_clone = Arc::clone(&registry);
        tokio::spawn(async move {
            serve_loop(listener, reg_clone).await;
        });
        Self {
            port,
            registry,
            seq: Arc::new(AtomicU64::new(1)),
        }
    }

    /// 为已通过白名单校验的媒体文件颁发本地访问 URL。
    pub fn register(&self, path: PathBuf, mime: String) -> String {
        let mut reg = self.registry.lock().expect("media registry lock");
        let key = (path.clone(), mime.clone());
        if let Some(existing) = reg.by_path.get(&key) {
            if reg.entries.contains_key(existing) {
                return self.url_for(existing);
            }
        }

        let token = self.next_token(&path);
        reg.entries.insert(token.clone(), MediaEntry { path, mime });
        reg.by_path.insert(key, token.clone());
        reg.order.push_back(token.clone());

        while reg.order.len() > MAX_REGISTERED_ENTRIES {
            if let Some(old_token) = reg.order.pop_front() {
                if let Some(removed) = reg.entries.remove(&old_token) {
                    reg.by_path.remove(&(removed.path, removed.mime));
                }
            }
        }

        self.url_for(&token)
    }

    fn url_for(&self, token: &str) -> String {
        format!("http://127.0.0.1:{}/media/{token}", self.port)
    }

    fn next_token(&self, path: &Path) -> String {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut hasher = Sha256::new();
        hasher.update(std::process::id().to_le_bytes());
        hasher.update(seq.to_le_bytes());
        hasher.update(nanos.to_le_bytes());
        hasher.update(path.to_string_lossy().as_bytes());
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(32);
        for b in &digest[..16] {
            let _ = write!(hex, "{b:02x}");
        }
        hex
    }
}

async fn serve_loop(listener: TcpListener, registry: Arc<Mutex<Registry>>) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let reg = Arc::clone(&registry);
                tokio::spawn(async move {
                    if let Err(err) = handle_connection(stream, reg).await {
                        // 播放器拖拽或切换文件时会主动断开连接，属于正常行为
                        if err.kind() != std::io::ErrorKind::BrokenPipe
                            && err.kind() != std::io::ErrorKind::ConnectionReset
                            && err.kind() != std::io::ErrorKind::ConnectionAborted
                        {
                            log::debug!("媒体预览连接结束: {err}");
                        }
                    }
                });
            }
            Err(err) => {
                log::warn!("媒体预览 accept 失败: {err}");
            }
        }
    }
}

/// 一次 HTTP 请求的请求行与关心的请求头（目前只有 `Range`）。
struct RequestHead {
    method: String,
    /// 去掉查询串后的路径，例如 `/media/abc123`。
    path: String,
    range: Option<String>,
}

impl RequestHead {
    fn parse(text: &str) -> Self {
        let mut lines = text.split("\r\n");
        let request_line = lines.next().unwrap_or("");
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let raw_target = parts.next().unwrap_or("");
        let path = raw_target.split('?').next().unwrap_or("").to_string();

        let mut range: Option<String> = None;
        for line in lines {
            if let Some((name, val)) = line.split_once(':') {
                if name.trim().eq_ignore_ascii_case("range") {
                    range = Some(val.trim().to_string());
                    break;
                }
            }
        }
        Self { method, path, range }
    }
}

/// 读请求头的结果。
enum HeadOutcome {
    /// 读到了完整的 `\r\n\r\n`，附请求头字节数。
    Ready(usize),
    /// 超过 `MAX_REQUEST_HEADER_BYTES`，调用方回应 431。
    TooLarge,
    /// 对端在发完请求头之前就关掉了连接。
    Closed,
}

/// 一直读到 `\r\n\r\n` 出现为止，原始字节留在 `buf` 里。
async fn read_request_head(
    stream: &mut TcpStream,
    buf: &mut Vec<u8>,
) -> std::io::Result<HeadOutcome> {
    let mut tmp = [0_u8; 1024];
    loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(HeadOutcome::Closed);
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Ok(HeadOutcome::Ready(pos));
        }
        if buf.len() > MAX_REQUEST_HEADER_BYTES {
            return Ok(HeadOutcome::TooLarge);
        }
    }
}

/// `Range` 头的解析结果。
enum RangeOutcome {
    /// 正常响应：状态行、闭区间 `(start, end)` 与可选的 `Content-Range` 值。
    Serve {
        status: &'static str,
        start: u64,
        end: u64,
        content_range: Option<String>,
    },
    /// 请求的区间越界，调用方回 416。
    Unsatisfiable,
}

/// 没有 `Range` 就是整段 200；有 `Range` 走 206，越界走 416。
fn resolve_range(range_header: Option<&str>, total_len: u64) -> RangeOutcome {
    match range_header {
        Some(raw_range) => match parse_single_range(raw_range, total_len) {
            Some((start, end)) => RangeOutcome::Serve {
                status: "206 Partial Content",
                start,
                end,
                content_range: Some(format!("bytes {start}-{end}/{total_len}")),
            },
            None => RangeOutcome::Unsatisfiable,
        },
        None => RangeOutcome::Serve {
            status: "200 OK",
            start: 0,
            end: total_len.saturating_sub(1),
            content_range: None,
        },
    }
}

/// 416：区间越界时只回头部，不读文件。
async fn write_unsatisfiable(stream: &mut TcpStream, total_len: u64) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 416 Range Not Satisfiable\r\n\
         Content-Range: bytes */{total_len}\r\n\
         Content-Length: 0\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n"
    );
    stream.write_all(header.as_bytes()).await
}

/// 写响应头。`content_range` 只在该请求是 206 时才存在。
async fn write_response_head(
    stream: &mut TcpStream,
    status: &str,
    mime: &str,
    content_len: u64,
    content_range: Option<&str>,
) -> std::io::Result<()> {
    let mut header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {mime}\r\n\
         Content-Length: {content_len}\r\n\
         Accept-Ranges: bytes\r\n\
         Cache-Control: no-store\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n"
    );
    if let Some(cr) = content_range {
        let _ = write!(header, "Content-Range: {cr}\r\n");
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes()).await
}

/// 按 64 KB 分块把 `[start, start + content_len)` 发给客户端。
async fn stream_body(
    file: &mut tokio::fs::File,
    stream: &mut TcpStream,
    start: u64,
    content_len: u64,
) -> std::io::Result<()> {
    if start > 0 {
        file.seek(SeekFrom::Start(start)).await?;
    }
    let mut remaining = content_len;
    let mut chunk = vec![0_u8; STREAM_CHUNK_BYTES];
    while remaining > 0 {
        let to_read = usize::try_from(remaining).unwrap_or(usize::MAX).min(chunk.len());
        let n = file.read(&mut chunk[..to_read]).await?;
        if n == 0 {
            break;
        }
        stream.write_all(&chunk[..n]).await?;
        remaining -= n as u64;
    }
    stream.flush().await
}

/// 处理一条连接：读头 → 校验方法与 token → 打开文件 → 写头 → 流式发体。
async fn handle_connection(
    mut stream: TcpStream,
    registry: Arc<Mutex<Registry>>,
) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(2048);
    let header_end = match read_request_head(&mut stream, &mut buf).await? {
        HeadOutcome::Ready(pos) => pos,
        HeadOutcome::TooLarge => {
            return write_simple_response(&mut stream, "431 Request Header Fields Too Large", &[]).await;
        }
        HeadOutcome::Closed => return Ok(()),
    };

    let head = RequestHead::parse(&String::from_utf8_lossy(&buf[..header_end]));
    let RequestHead { method, path, range } = head;

    if method != "GET" && method != "HEAD" {
        return write_simple_response(&mut stream, "405 Method Not Allowed", &[]).await;
    }

    let Some(token) = path.strip_prefix("/media/") else {
        return write_simple_response(&mut stream, "404 Not Found", &[]).await;
    };

    let entry = {
        let reg = registry.lock().expect("media registry lock");
        reg.entries.get(token).cloned()
    };
    let Some(entry) = entry else {
        log::warn!("媒体预览未知 token: {method} {path}");
        return write_simple_response(&mut stream, "404 Not Found", &[]).await;
    };

    let mut file = match crate::nas_file::open_async(&entry.path).await {
        Ok(f) => f,
        Err(err) => {
            log::warn!("媒体预览打开文件失败 {}: {err}", entry.path.display());
            return write_simple_response(&mut stream, "404 Not Found", &[]).await;
        }
    };
    let total_len = file.metadata().await?.len();

    let (status, start, end, content_range) = match resolve_range(range.as_deref(), total_len) {
        RangeOutcome::Serve { status, start, end, content_range } => (status, start, end, content_range),
        RangeOutcome::Unsatisfiable => {
            log::warn!(
                "媒体预览 Range 越界: {}, total_len={total_len}, path={}",
                range.as_deref().unwrap_or(""),
                entry.path.display()
            );
            return write_unsatisfiable(&mut stream, total_len).await;
        }
    };

    log::info!(
        "媒体预览响应: {method} {path} range={range:?} -> {status} ({start}-{end}/{total_len})"
    );

    let content_len = if total_len == 0 { 0 } else { end - start + 1 };
    write_response_head(
        &mut stream,
        status,
        &entry.mime,
        content_len,
        content_range.as_deref(),
    ).await?;

    if method == "HEAD" || content_len == 0 {
        return Ok(());
    }

    stream_body(&mut file, &mut stream, start, content_len).await
}

async fn write_simple_response(
    stream: &mut TcpStream,
    status: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    Ok(())
}

/// 解析单个 HTTP `Range: bytes=...` 请求头，返回闭区间 `(start, end)`。
pub fn parse_single_range(header: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    // 仅处理单段 Range；若出现多段，取第一段
    let first = spec.split(',').next()?.trim();
    let (raw_start, raw_end) = first.split_once('-')?;

    if raw_start.is_empty() {
        // 后缀范围：`bytes=-500`
        let suffix: u64 = raw_end.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }

    let start: u64 = raw_start.parse().ok()?;
    if start >= total_len {
        return None;
    }

    let end = if raw_end.is_empty() {
        total_len - 1
    } else {
        let parsed_end: u64 = raw_end.parse().ok()?;
        parsed_end.min(total_len - 1)
    };

    if end < start {
        None
    } else {
        Some((start, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_open_and_suffix_ranges() {
        assert_eq!(parse_single_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_single_range("bytes=100-", 1000), Some((100, 999)));
        assert_eq!(parse_single_range("bytes=-250", 1000), Some((750, 999)));
        assert_eq!(parse_single_range("bytes=500-5000", 1000), Some((500, 999)));
        assert_eq!(parse_single_range("bytes=1000-", 1000), None);
        assert_eq!(parse_single_range("bytes=200-100", 1000), None);
        assert_eq!(parse_single_range("bytes=0-0", 0), None);
    }

    #[tokio::test]
    async fn streams_full_and_partial_range_responses() {
        let dir = std::env::temp_dir().join(format!("wms-media-srv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file_path = dir.join("demo.mp4");
        std::fs::write(&file_path, b"0123456789ABCDEF").unwrap();

        let srv = MediaServer::start_for_test().await;
        let url = srv.register(file_path, String::from("video/mp4"));
        let path_part = url
            .strip_prefix(&format!("http://127.0.0.1:{}", srv.port))
            .unwrap()
            .to_string();

        // 1. Range 请求返回 206 及精确切片
        let mut conn = TcpStream::connect(("127.0.0.1", srv.port)).await.unwrap();
        let req = format!(
            "GET {path_part} HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=4-9\r\n\r\n"
        );
        conn.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        conn.read_to_end(&mut resp).await.unwrap();
        let text = String::from_utf8_lossy(&resp);
        assert!(text.starts_with("HTTP/1.1 206 Partial Content\r\n"), "{text}");
        assert!(text.contains("Content-Range: bytes 4-9/16\r\n"), "{text}");
        assert!(text.ends_with("\r\n\r\n456789"), "{text}");

        // 2. 未知 token 返回 404
        let mut conn404 = TcpStream::connect(("127.0.0.1", srv.port)).await.unwrap();
        conn404
            .write_all(b"GET /media/nonexistent HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .unwrap();
        let mut resp404 = Vec::new();
        conn404.read_to_end(&mut resp404).await.unwrap();
        assert!(String::from_utf8_lossy(&resp404).starts_with("HTTP/1.1 404 Not Found"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
