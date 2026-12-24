//! 自动更新：检查、下载安装。
//!
//! 端点按顺序试，先返回有效 release 的胜出。国内直连 GitHub 慢，所以默认把
//! `gh-proxy.com` 前缀的镜像地址放第一位；镜像不可用时自动退到 GitHub 官方地址。
//! 端点可用 `.env` / 环境变量的 `WMS_UPDATE_ENDPOINTS`（逗号分隔）整体覆盖。
//!
//! ## 下载为什么不用插件自带的
//!
//! 插件的 `download_and_install` 是单连接、一次到底：国内镜像普遍只有 100–200 KB/s，
//! 中途卡住就永远停在 0%。这里改成自己下：
//!
//! - 先探测候选地址（manifest 给的、各镜像前缀变体、官方），只留能通的
//! - 支持 Range 的地址走多路分段并行；每个分段卡住或断开会**从断点续传**，重试上限后换下一个地址
//! - 不支持 Range 的地址退化成单连接
//!
//! 验签与安装仍然交给插件（`Update::verify` / `Update::install`）：签名来自 manifest，
//! 公钥来自 `tauri.conf.json`，镜像只能加速、不能篡改内容。
//!
//! 可调项（`.env` / 环境变量）：
//! - `WMS_UPDATE_MIRRORS`   逗号分隔的镜像前缀，缺省 `https://gh-proxy.com/`
//! - `WMS_UPDATE_PARALLEL`  并行分段数，缺省 6

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::StreamExt;
use reqwest::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, RANGE};
use reqwest::StatusCode;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};
use url::Url;

use crate::config;

/// 发布仓库（与 `tauri.conf.json` 的 `plugins.updater` 保持一致）。
const REPO: &str = "STlxx-lin/asset-tickets-tauri";
/// 国内镜像前缀：把完整 GitHub 地址接在后面即可。
const MIRROR: &str = "https://gh-proxy.com/";
/// 官方 manifest：安装包地址指向 GitHub Release。
const MANIFEST: &str = "latest.json";
/// 国内 manifest：安装包地址已改写成镜像前缀（由 CI 生成）。
const CN_MANIFEST: &str = "latest.cn.json";
/// 下载进度事件（前端用 `listen` 订阅）。
const PROGRESS_EVENT: &str = "update://progress";

/// 默认并行分段数：实测镜像单连接约 110–170 KB/s，6 路能明显抬上去又不会把对方打挂。
const DEFAULT_PARALLEL: usize = 6;
/// 单个分段多久没有新数据就算卡住。
const CHUNK_STALL: Duration = Duration::from_secs(20);
/// 单个分段的重试上限，超过就整体换下一个候选地址。
const MAX_RETRIES: usize = 4;
/// 进度事件节流：每个分段每个 chunk 都发会把前端淹掉。
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
/// 探测超时：连不上就换下一个候选，不在这里耗。
const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
/// 小于这个大小的包不值得分段。
const MIN_SEGMENT: u64 = 512 * 1024;

/// 默认端点：镜像版 manifest → 官方直连的镜像版 manifest → 官方 manifest。
///
/// 第二档存在的意义：镜像只用于下安装包时，manifest 本身仍能从 GitHub 拿到；
/// 第三档是兜底：镜像全挂、manifest 也直连 GitHub。
fn default_endpoints() -> Vec<String> {
    let base = format!("https://github.com/{REPO}/releases/latest/download/");
    vec![
        format!("{MIRROR}{base}{CN_MANIFEST}"),
        format!("{base}{CN_MANIFEST}"),
        format!("{base}{MANIFEST}"),
    ]
}

/// 解析端点：`WMS_UPDATE_ENDPOINTS` 优先，否则用内置三级回退。
fn endpoints() -> Result<Vec<Url>, String> {
    let list: Vec<String> = match config::setting("WMS_UPDATE_ENDPOINTS") {
        Some(text) => text
            .split([',', '\n', ' '])
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect(),
        None => default_endpoints(),
    };
    if list.is_empty() {
        return Err(String::from("未配置更新地址（WMS_UPDATE_ENDPOINTS 为空）"));
    }
    list.iter()
        .map(|item| Url::parse(item).map_err(|err| format!("更新地址无效（{item}）：{err}")))
        .collect()
}

/// 镜像前缀列表：`WMS_UPDATE_MIRRORS` 优先，否则只带内置那一个。
fn mirrors() -> Vec<String> {
    config::setting("WMS_UPDATE_MIRRORS")
        .map(|text| {
            text.split([',', '\n', ' '])
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect()
        })
        .filter(|list: &Vec<String>| !list.is_empty())
        .unwrap_or_else(|| vec![MIRROR.to_string()])
}

/// 并行分段数：`WMS_UPDATE_PARALLEL` 优先，夹在 1–16 之间。
fn parallel_workers() -> usize {
    config::setting("WMS_UPDATE_PARALLEL")
        .and_then(|text| text.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_PARALLEL)
        .clamp(1, 16)
}

/// 用单个端点查一次更新。
async fn check_from(app: &AppHandle, endpoint: &Url) -> Result<Option<Update>, String> {
    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint.clone()])
        .map_err(|err| err.to_string())?
        .build()
        .map_err(|err| err.to_string())?;
    updater.check().await.map_err(|err| err.to_string())
}

/// 检查结果（前端展示用）。
#[derive(Debug, Serialize)]
pub struct UpdateCheck {
    pub available: bool,
    pub current_version: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    /// 实际命中的端点：排查「到底走的哪个镜像」时很有用。
    pub endpoint: Option<String>,
}

/// 下载进度。
#[derive(Debug, Clone, Serialize)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// 进度往哪送：正式路径是 Tauri 事件，测试里换成空实现。
type ProgressSink = Box<dyn Fn(UpdateProgress) + Send + Sync>;

/// 进度累加器：多路分段并发往里加，按节流往前端发事件。
struct Progress {
    sink: ProgressSink,
    downloaded: AtomicU64,
    total: Option<u64>,
    last_emit: Mutex<Instant>,
}

impl Progress {
    fn new(handle: AppHandle, total: Option<u64>) -> Arc<Self> {
        Self::with_sink(
            total,
            Box::new(move |progress| {
                let _ = handle.emit(PROGRESS_EVENT, progress);
            }),
        )
    }

    fn with_sink(total: Option<u64>, sink: ProgressSink) -> Arc<Self> {
        Arc::new(Self {
            sink,
            downloaded: AtomicU64::new(0),
            total,
            last_emit: Mutex::new(Instant::now()),
        })
    }

    fn add(&self, bytes: u64) {
        let now = self.downloaded.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let mut last = self.last_emit.lock().unwrap_or_else(PoisonError::into_inner);
        if last.elapsed() >= PROGRESS_INTERVAL {
            *last = Instant::now();
            self.emit(now);
        }
    }

    /// 收尾时补一发，保证前端看到的是最终值而不是节流前的。
    fn flush(&self) {
        let now = self.downloaded.load(Ordering::Relaxed);
        self.emit(now);
    }

    fn emit(&self, downloaded: u64) {
        (self.sink)(UpdateProgress {
            downloaded,
            total: self.total,
        });
    }
}

/// 候选下载地址：manifest 给的那个 → 各镜像前缀的变体 → 官方地址。
///
/// manifest 里的地址优先：那是端点自己说的「用这个下」。官方排最后：国内通常连不上，
/// 排在前面只会白等一次超时。
fn candidate_urls(manifest_url: &Url) -> Vec<Url> {
    let text = manifest_url.as_str();
    let list = mirrors();
    let bare = list
        .iter()
        .find_map(|mirror| text.strip_prefix(mirror.as_str()).map(str::to_string))
        .unwrap_or_else(|| text.to_string());

    let mut out: Vec<Url> = vec![manifest_url.clone()];
    let mut push = |candidate: String| {
        if let Ok(url) = Url::parse(&candidate) {
            if !out.contains(&url) {
                out.push(url);
            }
        }
    };
    for mirror in &list {
        push(format!("{mirror}{bare}"));
    }
    push(bare);
    out
}

/// 解析 `Content-Range: bytes 0-0/32817801` 里的总长度。
fn parse_content_range_total(value: &str) -> Option<u64> {
    value
        .rsplit('/')
        .next()?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|total| *total > 0)
}

/// 一个探测过的候选地址。
struct Candidate {
    url: Url,
    /// 总长度（探测拿不到就下载时再看）。
    total: Option<u64>,
    /// 服务端是否支持 Range（不支持就只能单连接下）。
    ranges: bool,
    /// 首字节耗时：拿来排序。
    ttfb: Duration,
}

/// 探测一个地址：发 `Range: bytes=0-0`，看能不能通、支不支持分段、多快。
async fn probe(client: &reqwest::Client, url: &Url) -> Option<Candidate> {
    let started = Instant::now();
    let response = client
        .get(url.clone())
        .header(RANGE, "bytes=0-0")
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
        .ok()?;
    let ttfb = started.elapsed();
    if !response.status().is_success() {
        return None;
    }
    let ranges = response.status() == StatusCode::PARTIAL_CONTENT
        || response
            .headers()
            .get(ACCEPT_RANGES)
            .is_some_and(|value| value == "bytes");
    let total = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_content_range_total)
        .or_else(|| {
            response
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok())
        });
    Some(Candidate {
        url: url.clone(),
        total,
        ranges,
        ttfb,
    })
}

/// 下指定区间：卡住或断开就从断点续传，重试上限后报错（由调用方换地址）。
async fn fetch_range(
    client: &reqwest::Client,
    url: &Url,
    start: u64,
    end: u64,
    progress: &Progress,
) -> Result<Vec<u8>, String> {
    let want = usize::try_from(end - start + 1)
        .map_err(|_| format!("分段 {start}-{end} 太大，无法在内存里拼装"))?;
    let mut buf: Vec<u8> = Vec::with_capacity(want);
    let mut offset = start;
    let mut retries = 0usize;

    while offset <= end {
        let response = client
            .get(url.clone())
            .header(RANGE, format!("bytes={offset}-{end}"))
            .send()
            .await;
        let response = match response {
            // 必须真的按区间回：回 200（整文件）说明对方不认 Range，交给单连接兜底
            Ok(res) if res.status() == StatusCode::PARTIAL_CONTENT => res,
            Ok(res) => {
                retries += 1;
                if retries > MAX_RETRIES {
                    return Err(format!("{url} 不支持分段下载（HTTP {}）", res.status()));
                }
                continue;
            }
            Err(err) => {
                retries += 1;
                if retries > MAX_RETRIES {
                    return Err(format!("{url} 请求失败：{err}"));
                }
                continue;
            }
        };

        // 出错、服务端提前收尾、卡住超时：都跳出内层循环，落到下面的续传判断
        let mut stream = response.bytes_stream();
        loop {
            let next = tokio::time::timeout(CHUNK_STALL, stream.next()).await;
            if let Ok(Some(Ok(chunk))) = next {
                progress.add(chunk.len() as u64);
                buf.extend_from_slice(&chunk);
                offset += chunk.len() as u64;
                if offset > end {
                    break;
                }
            } else {
                break;
            }
        }

        if offset > end {
            break;
        }
        // 还没拿够：从当前 offset 续传，重试上限后整体换地址
        retries += 1;
        if retries > MAX_RETRIES {
            return Err(format!(
                "{url} 分段 {start}-{end} 重试 {MAX_RETRIES} 次仍只拿到 {} / {want} 字节",
                buf.len()
            ));
        }
    }

    if buf.len() != want {
        return Err(format!(
            "{url} 分段 {start}-{end} 长度不对：{} / {want}",
            buf.len()
        ));
    }
    Ok(buf)
}

/// 多路分段并行下载。分段之间互不影响，一路卡住只重试那一段。
async fn download_parallel(
    client: &reqwest::Client,
    url: &Url,
    total: u64,
    progress: &Arc<Progress>,
) -> Result<Vec<u8>, String> {
    let workers = parallel_workers()
        .min(usize::try_from((total / MIN_SEGMENT).max(1)).unwrap_or(1))
        .max(1);
    let segment = total.div_ceil(workers as u64);

    let mut tasks = Vec::with_capacity(workers);
    for index in 0..workers {
        let start = index as u64 * segment;
        if start >= total {
            break;
        }
        let end = (start + segment).min(total) - 1;
        let client = client.clone();
        let url = url.clone();
        let progress = Arc::clone(progress);
        tasks.push(tokio::spawn(async move {
            fetch_range(&client, &url, start, end, &progress).await
        }));
    }

    let capacity = usize::try_from(total)
        .map_err(|_| format!("更新包 {total} 字节太大，无法在内存里拼装"))?;
    let mut bytes: Vec<u8> = Vec::with_capacity(capacity);
    for task in tasks {
        let part = task
            .await
            .map_err(|err| format!("下载任务异常退出：{err}"))??;
        bytes.extend_from_slice(&part);
    }
    if bytes.len() as u64 != total {
        return Err(format!(
            "{url} 拼装后长度不对：{} / {total}",
            bytes.len()
        ));
    }
    Ok(bytes)
}

/// 单连接兜底：对方不支持 Range 时用。卡住就报错，交给调用方换地址。
async fn download_serial(
    client: &reqwest::Client,
    url: &Url,
    progress: &Progress,
) -> Result<Vec<u8>, String> {
    let response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|err| format!("{url} 请求失败：{err}"))?;
    if !response.status().is_success() {
        return Err(format!("{url} 返回 HTTP {}", response.status()));
    }
    let mut bytes: Vec<u8> = Vec::new();
    let mut stream = response.bytes_stream();
    loop {
        match tokio::time::timeout(CHUNK_STALL, stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                progress.add(chunk.len() as u64);
                bytes.extend_from_slice(&chunk);
            }
            Ok(Some(Err(err))) => return Err(format!("{url} 下载中断：{err}")),
            Ok(None) => break,
            Err(_) => {
                return Err(format!(
                    "{url} 超过 {} 秒没有新数据",
                    CHUNK_STALL.as_secs()
                ))
            }
        }
    }
    Ok(bytes)
}

/// 把更新包下回来：先探测候选，按「支持分段 → 首字节快」排序，逐个试。
async fn fetch_package(app: &AppHandle, update: &Update) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("workorder-desktop/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(PROBE_TIMEOUT)
        .build()
        .map_err(|err| format!("初始化下载失败：{err}"))?;

    let urls = candidate_urls(&update.download_url);
    let mut candidates: Vec<Candidate> = Vec::new();
    for url in &urls {
        if let Some(found) = probe(&client, url).await {
            log::info!(
                "更新地址可用：{}（{}，首字节 {} ms）",
                found.url,
                if found.ranges { "支持分段" } else { "单连接" },
                found.ttfb.as_millis()
            );
            candidates.push(found);
        }
    }
    if candidates.is_empty() {
        return Err(format!(
            "所有下载地址都连不上（{}）",
            urls.iter()
                .map(Url::as_str)
                .collect::<Vec<_>>()
                .join("、")
        ));
    }
    candidates.sort_by_key(|item| (std::cmp::Reverse(item.ranges), item.ttfb));

    let mut errors: Vec<String> = Vec::new();
    for candidate in &candidates {
        let progress = Progress::new(app.clone(), candidate.total);
        let result = match (candidate.ranges, candidate.total) {
            (true, Some(total)) => download_parallel(&client, &candidate.url, total, &progress).await,
            _ => download_serial(&client, &candidate.url, &progress).await,
        };
        progress.flush();
        match result {
            Ok(bytes) => {
                log::info!(
                    "更新包下载完成：{}（{} 字节）",
                    candidate.url,
                    bytes.len()
                );
                return Ok(bytes);
            }
            Err(err) => {
                log::warn!("更新包下载失败，换下一个地址：{err}");
                errors.push(err);
            }
        }
    }
    Err(format!("下载失败：{}", errors.join("；")))
}

/// 检查是否有新版本。所有端点都失败才算失败。
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<UpdateCheck, String> {
    let current = app.package_info().version.to_string();
    let mut errors: Vec<String> = Vec::new();
    for endpoint in endpoints()? {
        match check_from(&app, &endpoint).await {
            Ok(Some(update)) => {
                log::info!("更新检查命中端点：{endpoint}");
                return Ok(UpdateCheck {
                    available: true,
                    current_version: current,
                    version: Some(update.version),
                    notes: update.body,
                    endpoint: Some(endpoint.to_string()),
                });
            }
            Ok(None) => {
                log::info!("已是最新版本（端点 {endpoint}）");
                return Ok(UpdateCheck {
                    available: false,
                    current_version: current,
                    version: None,
                    notes: None,
                    endpoint: Some(endpoint.to_string()),
                });
            }
            Err(err) => errors.push(format!("{endpoint} → {err}")),
        }
    }
    Err(format!("所有更新地址都失败：{}", errors.join("；")))
}

/// 下载并安装更新，装完重启。进度通过 `update://progress` 事件推送。
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let mut found: Option<Update> = None;
    let mut errors: Vec<String> = Vec::new();
    for endpoint in endpoints()? {
        match check_from(&app, &endpoint).await {
            Ok(Some(update)) => {
                found = Some(update);
                break;
            }
            Ok(None) => return Err(String::from("已经是最新版本，无需安装")),
            Err(err) => errors.push(format!("{endpoint} → {err}")),
        }
    }
    let Some(update) = found else {
        return Err(format!("所有更新地址都失败：{}", errors.join("；")));
    };

    let bytes = fetch_package(&app, &update).await?;
    // 验签在安装前单独走一遍：失败时能给出明确原因，而不是「安装失败」。
    update
        .verify(&bytes)
        .map_err(|err| format!("更新包验签失败：{err}"))?;
    log::info!("更新包验签通过（{} 字节），开始安装", bytes.len());

    update
        .install(&bytes)
        .map_err(|err| format!("安装失败：{err}"))?;
    // Windows 上安装器启动后插件会直接退出进程，走不到这里；
    // macOS / Linux 需要自己重启。
    log::info!("更新安装完成，重启应用");
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_keep_manifest_url_first_and_official_last() {
        let manifest = Url::parse(
            "https://gh-proxy.com/https://github.com/o/r/releases/download/v1/app.exe",
        )
        .unwrap();
        let list = candidate_urls(&manifest);
        assert_eq!(list[0], manifest, "manifest 给的地址排第一");
        assert_eq!(
            list.last().map(Url::as_str),
            Some("https://github.com/o/r/releases/download/v1/app.exe"),
            "官方地址排最后"
        );
        assert!(list.len() >= 2);
    }

    #[test]
    fn candidates_dedup_when_manifest_is_already_official() {
        let manifest =
            Url::parse("https://github.com/o/r/releases/download/v1/app.exe").unwrap();
        let list = candidate_urls(&manifest);
        let official = list
            .iter()
            .filter(|url| url.as_str() == manifest.as_str())
            .count();
        assert_eq!(official, 1, "同一个地址不该出现两次：{list:?}");
    }

    #[test]
    fn parses_content_range_total() {
        assert_eq!(
            parse_content_range_total("bytes 0-0/32817801"),
            Some(32_817_801)
        );
        assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
        assert_eq!(parse_content_range_total("乱码"), None);
    }

    /// 真网络验收：把 v2.2.1 的安装包按分段并行下回来，长度必须对得上。
    ///
    /// 默认忽略（跑一次几十秒，还依赖镜像可用）：
    /// `cargo test --lib commands::update -- --ignored`
    #[tokio::test]
    #[ignore = "需要网络与镜像可用"]
    async fn downloads_real_asset_in_parallel() {
        let url = Url::parse(
            "https://gh-proxy.com/https://github.com/STlxx-lin/asset-tickets-tauri/releases/download/v2.2.1/asset-tickets_2.2.1_x64-setup.exe",
        )
        .expect("地址应合法");
        let client = reqwest::Client::builder().build().expect("应能建客户端");
        let candidate = probe(&client, &url).await.expect("镜像应可探测");
        assert!(candidate.ranges, "gh-proxy 应支持分段下载");
        let total = candidate.total.expect("探测应拿到总长度");

        let started = Instant::now();
        let progress = Progress::with_sink(Some(total), Box::new(|_| {}));
        let bytes = download_parallel(&client, &url, total, &progress)
            .await
            .expect("并行下载应成功");
        assert_eq!(
            u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            total,
            "拼装后的长度必须等于总长度"
        );
        let seconds = started.elapsed().as_secs_f64();
        let total_kib = f64::from(u32::try_from(total).unwrap_or(u32::MAX)) / 1024.0;
        println!(
            "并行下载 {total} 字节，用时 {seconds:.1}s，平均 {:.0} KB/s",
            total_kib / seconds
        );
    }

    #[test]
    fn parallel_workers_are_clamped() {
        // 不设环境变量时走默认；这里只验证夹取逻辑不 panic、落在合法区间。
        let workers = parallel_workers();
        assert!((1..=16).contains(&workers), "并行数越界：{workers}");
    }
}
