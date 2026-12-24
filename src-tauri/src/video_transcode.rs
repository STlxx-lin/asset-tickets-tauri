//! 视频预览编码兼容：索尼 XAVC（10-bit 4:2:2 H.264 / HEVC）自动转码为 H.264 yuv420p。
//!
//! 背景：摄影机原片常为 Sony XAVC（MP4 封装，ftyp=XAVC，H.264 High 4:2:2 10-bit），
//! Windows `WebView2` 内置播放器不支持解码（`HTMLMediaElement.error.code = 4`）。
//! 同时 NAS 某些目录 ACL 只允许 `FILE_READ_DATA`（不允许 `GENERIC_READ`），普通 `File::open` 报 5。
//!
//! 策略：
//! 1. 用 `nas_file::open_std`（带 ACL 回退）读取 MP4 box 头判断 `ftyp` 与 codec；
//! 2. 需要转码时，启动随包附带的 `ffmpeg.exe` 从本地流式媒体服务器的 HTTP URL 读取原片
//!    （ffmpeg 走 Range 边拉边解，不必先把 300 MB 原片拷进本地），转码到 `%TEMP%/wms_preview_cache/<hash>.mp4`；
//! 3. 转码完成后把缓存 MP4 注册进本地流式媒体服务器，返回带 Range 支持的 URL 供 `<video>` 播放；
//! 4. 支持轮询进度（`video_transcode_status`）与取消旧任务，重复打开同一文件命中缓存秒开。

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use sha2::{Digest, Sha256};
use tauri::Manager;

use crate::media_server::MediaServer;

const FFMPEG_RELATIVE: &str = "ffmpeg/ffmpeg.exe";
const MAX_CACHED_FILES: usize = 24;

#[derive(Clone, Debug)]
pub struct JobStatus {
    pub state: String,
    pub _progress: f64,
    pub error: Option<String>,
    pub _out_path: Option<PathBuf>,
    pub started_at: std::time::Instant,
}

static JOBS: OnceLock<Mutex<HashMap<String, JobStatus>>> = OnceLock::new();

fn jobs() -> &'static Mutex<HashMap<String, JobStatus>> {
    JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 定位随包附带的 ffmpeg.exe。
pub fn locate_ffmpeg(app: &tauri::AppHandle) -> PathBuf {
    // 1. 打包后：exe 同级 resources/ffmpeg/ffmpeg.exe（NSIS 释放到 $INSTDIR/resources/ffmpeg/ffmpeg.exe）
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("resources").join(FFMPEG_RELATIVE);
            if p.is_file() {
                return p;
            }
        }
    }
    // 2. Tauri resource_dir
    if let Ok(rd) = app.path().resource_dir() {
        for candidate in [rd.join(FFMPEG_RELATIVE), rd.join("ffmpeg.exe")] {
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    // 3. 开发期 src-tauri/resources/ffmpeg/ffmpeg.exe
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join(FFMPEG_RELATIVE);
    if dev.is_file() {
        return dev;
    }
    // 4. 环境变量或 PATH 上的 ffmpeg
    if let Ok(custom) = std::env::var("WMS_FFMPEG") {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from("ffmpeg")
}

fn cache_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("wms_preview_cache");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// 转码产物缓存 key：源路径 + 文件大小（源文件更新后自动重转）。
pub fn cache_key_for(path: &Path) -> String {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().to_lowercase().as_bytes());
    hasher.update(size.to_le_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for b in &digest[..16] {
        let _ = std::fmt::write(&mut hex, format_args!("{b:02x}"));
    }
    hex
}

fn cached_mp4_path(key: &str) -> PathBuf {
    cache_dir().join(format!("{key}.mp4"))
}

/// 清理过多的旧缓存，保留最新若干份。
fn prune_cache(keep: &Path) {
    let Ok(entries) = std::fs::read_dir(cache_dir()) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("mp4") || p == keep {
                return None;
            }
            let modified = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            Some((modified, p))
        })
        .collect();
    if files.len() < MAX_CACHED_FILES {
        return;
    }
    files.sort_by_key(|(t, _)| *t);
    let remove_count = files.len() - MAX_CACHED_FILES + 1;
    for (_, p) in files.into_iter().take(remove_count) {
        let _ = std::fs::remove_file(p);
    }
}

/// 用 `nas_file` 打开并读取 MP4/MOV 的编码信息，判断内置播放器是否可能不支持。
pub fn probe_needs_transcode(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext != "mp4" && ext != "mov" && ext != "m4v" {
        return false;
    }
    let Ok(mut f) = crate::nas_file::open_std(path) else {
        return false;
    };
    // 读 ftyp 判断 XAVC
    let mut head = [0_u8; 64];
    if f.read_exact(&mut head).is_ok() {
        let ftyp = String::from_utf8_lossy(&head[4..32]).to_uppercase();
        if ftyp.contains("XAVC") {
            return true;
        }
    }
    // 扫顶层 atom 找 moov，检查视频编码是否 hvc1/hev1 或 avcC 高 profile（>66 baseline / >100 high? 仅拦 0x7a 等 10-bit profile）
    let Ok(size) = f.seek(SeekFrom::End(0)) else {
        return false;
    };
    let mut pos = 0_u64;
    let mut guard = 0;
    while pos < size && guard < 64 {
        guard += 1;
        if f.seek(SeekFrom::Start(pos)).is_err() {
            return false;
        }
        let mut hdr = [0_u8; 16];
        if f.read_exact(&mut hdr).is_err() {
            break;
        }
        let mut box_len = u64::from(u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]));
        let kind = &hdr[4..8];
        let mut hdr_len = 8_u64;
        if box_len == 1 {
            box_len = u64::from_be_bytes(hdr[8..16].try_into().unwrap_or([0; 8]));
            hdr_len = 16;
        } else if box_len == 0 {
            box_len = size - pos;
        }
        if kind == b"moov" && box_len > hdr_len {
            let read_len = usize::try_from((box_len - hdr_len).min(16 * 1024 * 1024)).unwrap_or(0);
            if read_len > 0 && f.seek(SeekFrom::Start(pos + hdr_len)).is_ok() {
                let mut buf = vec![0_u8; read_len];
                if f.read_exact(&mut buf).is_ok() {
                    return moov_needs_transcode(&buf);
                }
            }
            break;
        }
        if box_len < hdr_len {
            break;
        }
        pos = pos.saturating_add(box_len);
    }
    false
}

fn moov_needs_transcode(moov: &[u8]) -> bool {
    // HEVC 编码 WebView2 不支持（Windows 未装 HEVC 扩展时必失败）
    for tag in [b"hvc1", b"hev1", b"hvcC"] {
        if find_subslice(moov, tag).is_some() {
            return true;
        }
    }
    // 检查 avcC：第 1 字节 version(1)，第 2 字节 profile_idc，第 3 字节 compatibility，第 4 字节 level
    if let Some(idx) = find_subslice(moov, b"avcC") {
        if idx + 5 < moov.len() {
            let profile = moov[idx + 5];
            // High 4:2:2 = 122 (0x7A), High 10 = 110 (0x6E), High 4:2:2 Intra 等 10-bit 专业编码均不可播
            if matches!(profile, 110 | 122 | 134 | 135 | 244 | 44) {
                return true;
            }
        }
    }
    false
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// 启动（或加入已有）转码任务，返回任务 key。
pub fn start_job(app: tauri::AppHandle, source_url: String, key: String) {
    // 已有产物直接返回（前端状态接口会看到 ready）
    let out_path = cached_mp4_path(&key);
    if out_path.is_file() {
        return;
    }
    {
        let guard = jobs().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = guard.get(&key) {
            if existing.state == "running" {
                return;
            }
        }
    }
    {
        let mut guard = jobs().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.insert(
            key.clone(),
            JobStatus {
                state: "running".to_string(),
                _progress: 0.0,
                error: None,
                _out_path: None,
                started_at: std::time::Instant::now(),
            },
        );
    }

    tauri::async_runtime::spawn(async move {
        let result = run_ffmpeg(&app, &source_url, &out_path, &key).await;
        let mut guard = jobs().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match result {
            Ok(()) => {
                prune_cache(&out_path);
                guard.insert(
                    key,
                    JobStatus {
                        state: "ready".to_string(),
                        _progress: 1.0,
                        error: None,
                        _out_path: Some(out_path),
                        started_at: std::time::Instant::now(),
                    },
                );
            }
            Err(err) => {
                log::warn!("视频转码失败 {key}: {err}");
                guard.insert(
                    key,
                    JobStatus {
                        state: "failed".to_string(),
                        _progress: 0.0,
                        error: Some(err),
                        _out_path: None,
                        started_at: std::time::Instant::now(),
                    },
                );
            }
        }
    });
}

async fn run_ffmpeg(
    app: &tauri::AppHandle,
    input_url: &str,
    out_path: &Path,
    key: &str,
) -> Result<(), String> {
    let ffmpeg = locate_ffmpeg(app);
    let part_path = cache_dir().join(format!("{key}.part.mp4"));
    if part_path.exists() {
        let _ = std::fs::remove_file(&part_path);
    }

    let mut cmd = tokio::process::Command::new(&ffmpeg);
    cmd.arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-nostdin")
        .arg("-i")
        .arg(input_url)
        .arg("-map")
        .arg("0:v:0")
        .arg("-map")
        .arg("0:a?")
        .arg("-vf")
        .arg("scale='min(1280,iw)':-2,format=yuv420p")
        .arg("-c:v")
        .arg("libx264")
        .arg("-preset")
        .arg("veryfast")
        .arg("-crf")
        .arg("25")
        .arg("-g")
        .arg("48")
        .arg("-threads")
        .arg("8")
        .arg("-c:a")
        .arg("aac")
        .arg("-b:a")
        .arg("96k")
        .arg("-movflags")
        .arg("+faststart")
        .arg("-f")
        .arg("mp4")
        .arg(&part_path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
        // 避免弹出黑色控制台窗口
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|err| format!("启动 ffmpeg 失败: {err}"))?;
    let stderr = child.stderr.take();
    let key_owned = key.to_string();
    let started = std::time::Instant::now();

    let progress_task = tokio::spawn(async move {
        if let Some(err_pipe) = stderr {
            use tokio::io::AsyncReadExt;
            let mut reader = tokio::io::BufReader::new(err_pipe);
            let mut buf = [0_u8; 4096];
            loop {
                match reader.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let text = String::from_utf8_lossy(&buf[..n]);
                        log::info!("ffmpeg: {}", text.trim());
                    }
                }
            }
        }
    });

    // 超时上限 15 分钟
    let status = tokio::time::timeout(std::time::Duration::from_secs(15 * 60), child.wait())
        .await
        .map_err(|_| {
            let _ = child.start_kill();
            "转码超时（超过 15 分钟）".to_string()
        })?
        .map_err(|err| format!("等待 ffmpeg 结束失败: {err}"))?;

    progress_task.abort();
    log::info!("ffmpeg 任务 {key_owned} 结束，耗时 {:.1}s，exit={status}", started.elapsed().as_secs_f64());

    if !status.success() {
        let _ = std::fs::remove_file(&part_path);
        return Err(format!("ffmpeg 转码失败（退出码 {:?}）", status.code()));
    }

    std::fs::rename(&part_path, out_path)
        .or_else(|_| -> std::io::Result<()> {
            std::fs::copy(&part_path, out_path)?;
            let _ = std::fs::remove_file(&part_path);
            Ok(())
        })
        .map_err(|err| format!("保存转码产物失败: {err}"))?;

    Ok(())
}

/// 查询转码状态；如果已完成，把缓存文件注册进媒体服务器返回可直接播放的 URL。
pub fn query_status(key: &str, media_server: &MediaServer, original_name: &str) -> serde_json::Value {
    let out_path = cached_mp4_path(key);
    let snapshot = {
        let guard = jobs().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.get(key).cloned()
    };

    if let Some(ref s) = snapshot {
        match s.state.as_str() {
            "ready" => {
                if out_path.is_file() {
                    let url = media_server.register(out_path, "video/mp4".to_string());
                    return serde_json::json!({
                        "state": "ready",
                        "url": url,
                        "name": format!("{original_name}（兼容预览）"),
                        "mime": "video/mp4",
                        "size": std::fs::metadata(cached_mp4_path(key)).map(|m| m.len()).unwrap_or(0),
                        "elapsed": 0.0,
                    });
                }
            }
            "failed" => {
                return serde_json::json!({
                    "state": "failed",
                    "error": s.error.clone().unwrap_or_else(|| "转码失败".to_string()),
                    "elapsed": s.started_at.elapsed().as_secs_f64(),
                });
            }
            _ => {}
        }
    }

    if let Some(s) = snapshot {
        return serde_json::json!({
            "state": "running",
            "elapsed": s.started_at.elapsed().as_secs_f64(),
        });
    }

    serde_json::json!({ "state": "none" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_10bit_high422_profile_and_hevc() {
        // avcC box content: version=1, profile=0x7A (122 High 4:2:2), compat=0, level=52
        let mut buf = vec![0_u8; 32];
        buf[20..24].copy_from_slice(b"avcC");
        buf[24] = 1;
        buf[25] = 0x7A;
        assert!(moov_needs_transcode(&buf), "10-bit 4:2:2 XAVC 必须转码");

        let mut h264_std = vec![0_u8; 32];
        h264_std[20..24].copy_from_slice(b"avcC");
        h264_std[24] = 1;
        h264_std[25] = 100; // High profile 8-bit
        assert!(!moov_needs_transcode(&h264_std), "8-bit High profile 直接可播");

        let mut hevc = vec![0_u8; 32];
        hevc[10..14].copy_from_slice(b"hvc1");
        assert!(moov_needs_transcode(&hevc), "HEVC 默认转码");
    }
}
