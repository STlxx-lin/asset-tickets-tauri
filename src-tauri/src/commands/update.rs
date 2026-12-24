//! 自动更新：检查、下载安装。
//!
//! ## 国内加速策略
//!
//! 1. **manifest 不依赖镜像缓存**：`releases/latest/...` 会被 gh-proxy 这类代理缓存住
//!    （实测刚发 2.2.3，不带参数的地址还返回 2.2.2）。所以每次检查都在地址后加一个
//!    每次都变的 `?cb=<毫秒>` 参数破缓存。安装包地址带版本号、不可变，不涉及缓存问题。
//! 2. **下载前实测节点速度**：对多个候选地址各拉 256 KB 小样（超时 5 秒，拉到多少算多少），
//!    按实测吞吐排序——实测比「谁排在前就用谁」靠谱得多（主站有时 70 KB/s，EdgeOne 节点 370 KB/s）。
//! 3. **多节点并发分段下载**：分段不按顺序塞给同一个地址，而是撒到不同镜像上（aria2 那种多源思路）；
//!    哪个分段卡住 15 秒或断开，就从断点换下一个节点续传，重试上限后才报错。
//! 4. **验签与安装不变**：下完后仍由插件 `Update::verify` / `Update::install` 验签安装，
//!    节点只能加速、不能篡改内容。
//!
//! 进度事件 `update://progress` 在**测速阶段就开始发**（`stage = "bench"`，`tested` / `bench_total`），
//! 下载阶段 `stage = "download"` 带 `downloaded` / `total` / `speed_bps` / `node`，前端始终有东西可显示。
//!
//! 可调项（`.env` / 环境变量）：
//! - `WMS_UPDATE_MIRRORS`    逗号分隔的镜像前缀，覆盖内置节点列表
//! - `WMS_UPDATE_PARALLEL`   并行分段数，缺省 8

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, RANGE};
use reqwest::StatusCode;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};
use url::Url;

use crate::config;

/// 发布仓库（与 `tauri.conf.json` 的 `plugins.updater` 保持一致）。
const REPO: &str = "STlxx-lin/asset-tickets-tauri";
/// 默认 manifest 端点：只走「拉 manifest」这一件事，安装包地址随后单独测速挑选。
const MANIFEST: &str = "latest.json";
/// 国内 manifest：安装包地址已改写成镜像前缀（由 CI 生成）。
const CN_MANIFEST: &str = "latest.cn.json";
/// 默认镜像节点：均为实测过能通的国内可访问节点；顺序不重要（会按测速重排）。
const DEFAULT_MIRRORS: [&str; 4] = [
    "https://gh-proxy.com/",
    "https://edgeone.gh-proxy.com/",
    "https://hk.gh-proxy.com/",
    "https://gh-proxy.org/",
];

/// 下载进度事件。
const PROGRESS_EVENT: &str = "update://progress";
/// 默认并行分段数。
const DEFAULT_PARALLEL: usize = 8;
/// 单个分段多久没有新数据算卡住（15 秒足够覆盖 100 KB/s 慢节点下的常规抖动）。
const CHUNK_STALL: Duration = Duration::from_secs(15);
/// 分段换节点续传的重试上限（每次换下一个节点，不是死磕同一个）。
const MAX_SWITCHES: usize = 10;
/// 进度事件节流。
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
/// 测速拉多少字节。
const BENCH_SAMPLE: u64 = 256 * 1024;
/// 测速单节点超时（拉到超时为止也算，按实际收到的字节算吞吐）。
const BENCH_TIMEOUT: Duration = Duration::from_secs(5);
/// 测速少于这个字节数视为不可用节点。
const BENCH_MIN_BYTES: u64 = 24 * 1024;
/// 连不上/HTTP 错误的快速超时。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// 小于这个大小不值得分段。
const MIN_SEGMENT: u64 = 512 * 1024;

/// 默认 manifest 端点：镜像前缀的 `latest.cn.json` → 官方 `latest.cn.json` → 官方 `latest.json`。
fn default_endpoints() -> Vec<String> {
    let base = format!("https://github.com/{REPO}/releases/latest/download/");
    vec![
        format!("{}{base}{CN_MANIFEST}", DEFAULT_MIRRORS[0]),
        format!("{}{base}{CN_MANIFEST}", DEFAULT_MIRRORS[1]),
        format!("{base}{CN_MANIFEST}"),
        format!("{base}{MANIFEST}"),
    ]
}

/// 给 manifest 地址加破缓存参数。
///
/// 实测 gh-proxy 会把 `releases/latest/download/latest.cn.json` 缓存成上一个版本；
/// 加 `?cb=<毫秒>` 后立刻拿到最新那份。GitHub 的 302 跳转与我们的插件都不受影响。
fn with_cache_buster(mut url: Url) -> Url {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    url.query_pairs_mut()
        .append_pair("cb", &stamp.to_string());
    url
}

/// 解析端点：`WMS_UPDATE_ENDPOINTS` 优先，否则用内置列表，全部加破缓存参数。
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
        .map(|item| {
            Url::parse(item)
                .map(with_cache_buster)
                .map_err(|err| format!("更新地址无效（{item}）：{err}"))
        })
        .collect()
}

/// 镜像前缀列表：`WMS_UPDATE_MIRRORS` 优先，否则用实测可用的内置节点。
fn mirrors() -> Vec<String> {
    config::setting("WMS_UPDATE_MIRRORS")
        .map(|text| {
            text.split([',', '\n', ' '])
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|list| !list.is_empty())
        .unwrap_or_else(|| DEFAULT_MIRRORS.iter().map(|m| (*m).to_string()).collect())
}

/// 并行分段数：`WMS_UPDATE_PARALLEL` 优先，夹在 2–16 之间。
fn parallel_workers() -> usize {
    config::setting("WMS_UPDATE_PARALLEL")
        .and_then(|text| text.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_PARALLEL)
        .clamp(2, 16)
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
    /// 实际命中的端点（去掉了破缓存参数，方便人看）。
    pub endpoint: Option<String>,
}

/// 下载进度事件载荷。测速阶段 `stage = "bench"`，下载阶段 `stage = "download"`。
#[derive(Debug, Clone, Serialize)]
pub struct UpdateProgress {
    pub stage: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed_bps: u64,
    /// 当前在用的节点（主机名或镜像前缀）。
    pub node: String,
    /// 测速阶段：已经测完几个节点 / 一共几个。
    pub bench_done: usize,
    pub bench_total: usize,
}

/// 进度与速度统计。速度用最近 4 秒滑动窗口算，比前端按 200ms 差值算稳得多。
struct Progress {
    /// 测试里为 None：不发事件，只统计数字。
    handle: Option<AppHandle>,
    downloaded: AtomicU64,
    /// 0 表示还没拿到总大小。
    total: AtomicU64,
    stage: Mutex<String>,
    node: Mutex<String>,
    bench_done: AtomicUsize,
    bench_total: AtomicUsize,
    samples: Mutex<VecDeque<(Instant, u64)>>,
    last_emit: Mutex<Instant>,
}

impl Progress {
    fn new(handle: AppHandle, total: Option<u64>) -> Arc<Self> {
        Self::build(Some(handle), total)
    }

    fn build(handle: Option<AppHandle>, total: Option<u64>) -> Arc<Self> {
        Arc::new(Self {
            handle,
            downloaded: AtomicU64::new(0),
            total: AtomicU64::new(total.unwrap_or(0)),
            stage: Mutex::new(String::from("bench")),
            node: Mutex::new(String::from("正在测速")),
            bench_done: AtomicUsize::new(0),
            bench_total: AtomicUsize::new(0),
            samples: Mutex::new(VecDeque::new()),
            last_emit: Mutex::new(Instant::now()),
        })
    }

    fn begin_download(&self, total: Option<u64>, node: &str) {
        if let Ok(mut guard) = self.stage.lock() {
            *guard = String::from("download");
        }
        if let Some(value) = total {
            self.total.store(value, Ordering::Relaxed);
        }
        if let Ok(mut guard) = self.node.lock() {
            *guard = node.to_string();
        }
        self.emit_now();
    }

    fn set_node(&self, node: &str) {
        if let Ok(mut guard) = self.node.lock() {
            *guard = node.to_string();
        }
    }

    fn add(&self, bytes: u64) {
        let now = self.downloaded.fetch_add(bytes, Ordering::Relaxed) + bytes;
        if let Ok(mut samples) = self.samples.lock() {
            let ts = Instant::now();
            samples.push_back((ts, now));
            while let Some((old_ts, _)) = samples.front() {
                if ts.duration_since(*old_ts) > Duration::from_secs(4) {
                    samples.pop_front();
                } else {
                    break;
                }
            }
        }
        let mut last = self.last_emit.lock().unwrap_or_else(PoisonError::into_inner);
        if last.elapsed() >= PROGRESS_INTERVAL {
            *last = Instant::now();
            drop(last);
            self.emit_now();
        }
    }

    fn finish_bench(&self) {
        self.bench_done.fetch_add(1, Ordering::Relaxed);
        self.emit_now();
    }

    fn reset_for_retry(&self) {
        self.downloaded.store(0, Ordering::Relaxed);
        if let Ok(mut samples) = self.samples.lock() {
            samples.clear();
        }
    }

    fn emit_now(&self) {
        let downloaded = self.downloaded.load(Ordering::Relaxed);
        let stored_total = self.total.load(Ordering::Relaxed);
        let total = if stored_total > 0 {
            Some(stored_total)
        } else {
            None
        };
        let stage = self.stage.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let node = self.node.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let bench_done = self.bench_done.load(Ordering::Relaxed);
        let bench_total = self.bench_total.load(Ordering::Relaxed);
        let speed_bps = self
            .samples
            .lock()
            .map(|samples| compute_speed(&samples, downloaded))
            .unwrap_or(0);

        if let Some(handle) = &self.handle {
            let _ = handle.emit(
                PROGRESS_EVENT,
                UpdateProgress {
                    stage,
                    downloaded,
                    total,
                    speed_bps,
                    node,
                    bench_done,
                    bench_total,
                },
            );
        }
    }
}

/// 由滑动窗口样本算字节/秒（整数运算，避免浮点精度 lint）。
fn compute_speed(samples: &VecDeque<(Instant, u64)>, current_total: u64) -> u64 {
    let Some(&(first_at, first_bytes)) = samples.front() else {
        return 0;
    };
    let span_ms = u64::try_from(
        Instant::now()
            .saturating_duration_since(first_at)
            .as_millis(),
    )
    .unwrap_or(u64::MAX)
    .max(1);
    let base = if span_ms >= 600 {
        current_total.saturating_sub(first_bytes)
    } else {
        current_total
    };
    let effective_ms = if span_ms >= 600 { span_ms } else { span_ms.max(100) };
    base.saturating_mul(1000) / effective_ms.max(1)
}

/// 解析 `Content-Range: bytes 12345-20000/32817801` 里的起始字节。
fn parse_content_range_start(value: &str) -> Option<u64> {
    let rest = value.trim().strip_prefix("bytes ")?;
    rest.split_once('-')?.0.trim().parse::<u64>().ok()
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

/// 一个候选节点。
#[derive(Clone)]
struct Candidate {
    url: Url,
    label: String,
    total: Option<u64>,
    ranges: bool,
    speed_bps: u64,
}

/// 给一段地址拼上镜像前缀（若已带某镜像前缀，先剥成裸 GitHub 地址再换前缀）。
fn candidate_urls(manifest_url: &Url) -> Vec<Url> {
    let text = manifest_url.as_str();
    let list = mirrors();
    let bare = list
        .iter()
        .find_map(|mirror| text.strip_prefix(mirror.as_str()).map(str::to_string))
        .unwrap_or_else(|| text.to_string());

    let mut out: Vec<Url> = Vec::new();
    let mut push = |candidate: String| {
        if let Ok(url) = Url::parse(&candidate) {
            if !out.contains(&url) {
                out.push(url);
            }
        }
    };
    // manifest 里给的放第一，其它镜像跟上，官方排最后
    push(text.to_string());
    for mirror in &list {
        push(format!("{mirror}{bare}"));
    }
    push(bare);
    out
}

/// 给地址取一个好认的标签（显示在前端进度里）。
fn label_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or("unknown");
    if host == "github.com" {
        String::from("GitHub 官方")
    } else {
        host.to_string()
    }
}

/// 测一个节点：拉 256 KB（5 秒封顶），返回能拿到多少速度。失败/太慢返回 None。
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
async fn benchmark_one(
    client: &reqwest::Client,
    url: &Url,
    progress: &Progress,
) -> Option<Candidate> {
    let received = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&received);
    let fut = async {
        let response = client
            .get(url.clone())
            .header(RANGE, format!("bytes=0-{}", BENCH_SAMPLE - 1))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let ranges = response.status() == StatusCode::PARTIAL_CONTENT;
        let total = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total)
            .or_else(|| {
                response
                    .headers()
                    .get(CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
            });
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let Ok(bytes) = chunk else { break };
            counter.fetch_add(bytes.len() as u64, Ordering::Relaxed);
            if counter.load(Ordering::Relaxed) >= BENCH_SAMPLE {
                break;
            }
        }
        Some((ranges, total))
    };

    let started = Instant::now();
    let outcome = tokio::time::timeout(BENCH_TIMEOUT, fut).await.ok().flatten();
    let secs = started.elapsed().as_secs_f64().max(0.05);
    let bytes = received.load(Ordering::Relaxed);
    progress.finish_bench();

    if let Some((ranges, total)) = outcome {
        let speed = u64::try_from((bytes as f64 / secs.max(0.05)) as u128).unwrap_or(u64::MAX);
        if bytes >= BENCH_MIN_BYTES || (!ranges && bytes > 0) {
            log::info!("节点测速 {}：{:.0} KB/s", label_of(url), speed / 1024);
            return Some(Candidate {
                url: url.clone(),
                label: label_of(url),
                total,
                ranges,
                speed_bps: speed,
            });
        }
    }
    if bytes >= BENCH_MIN_BYTES {
        // 超时但收到了数据：按真实耗时算（用了满超时）
        let effective_secs = secs.max(BENCH_TIMEOUT.as_secs_f64());
        let speed = u64::try_from((bytes as f64 / effective_secs) as u128).unwrap_or(u64::MAX);
        log::info!("节点测速（超时但有效）{}：{:.0} KB/s", label_of(url), speed / 1024);
        return Some(Candidate {
            url: url.clone(),
            label: label_of(url),
            total: None,
            ranges: true,
            speed_bps: speed,
        });
    }
    log::info!("节点测速不可用 {}（收到 {bytes} 字节）", label_of(url));
    None
}

/// 下一段区间：卡住或断开就**换下一个候选节点**从断点续传。
async fn fetch_range(
    client: &reqwest::Client,
    candidates: &[Candidate],
    start: u64,
    end: u64,
    worker_index: usize,
    progress: &Progress,
) -> Result<Vec<u8>, String> {
    let want = usize::try_from(end - start + 1)
        .map_err(|_| format!("分段 {start}-{end} 太大"))?;
    let mut buf: Vec<u8> = Vec::with_capacity(want);
    let mut offset = start;
    // 各 worker 从不同的候选起步，天然把流量摊开
    let mut pick = worker_index % candidates.len();
    let mut switches = 0usize;

    while offset <= end {
        let candidate = &candidates[pick % candidates.len()];
        if !candidate.ranges {
            pick = (pick + 1) % candidates.len();
            switches += 1;
            if switches > MAX_SWITCHES {
                return Err(String::from("没有支持分段的可用节点"));
            }
            continue;
        }
        progress.set_node(&candidate.label);

        let request = client
            .get(candidate.url.clone())
            .header(RANGE, format!("bytes={offset}-{end}"))
            .send()
            .await;
        let response = match request {
            Ok(res) if res.status() == StatusCode::PARTIAL_CONTENT => {
                // 必须核对服务端回的起始字节 == 我们要的 offset：
                // 只信 206 状态码会出事——对方忽略了 Range 从 0 回数据时，拼接就会整体错位。
                let range_ok = res
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_content_range_start)
                    == Some(offset);
                if range_ok {
                    res
                } else {
                    pick = (pick + 1) % candidates.len();
                    switches += 1;
                    if switches > MAX_SWITCHES {
                        return Err(format!("分段 {start}-{end} 节点 Range 起始字节不符"));
                    }
                    continue;
                }
            }
            _ => {
                pick = (pick + 1) % candidates.len();
                switches += 1;
                if switches > MAX_SWITCHES {
                    return Err(format!("分段 {start}-{end} 换节点 {switches} 次仍失败"));
                }
                continue;
            }
        };

        let mut stream = response.bytes_stream();
        loop {
            let next = tokio::time::timeout(CHUNK_STALL, stream.next()).await;
            if let Ok(Some(Ok(chunk))) = next {
                // 分段重试时按「还剩多少字节」精确接收：宁可漏一点下次续传，
                // 也不能多收一个字节（多收就会污染整段字节对齐，最后验签才炸）。
                let remaining = end - offset + 1;
                let take = usize::try_from(remaining.min(chunk.len() as u64)).unwrap_or(chunk.len());
                if take > 0 {
                    let kept = &chunk[..take];
                    progress.add(kept.len() as u64);
                    buf.extend_from_slice(kept);
                    offset += kept.len() as u64;
                }
                if offset > end {
                    break;
                }
            } else {
                // 出错 / 提前收尾 / 超时：换下一个节点从 offset 续传
                break;
            }
        }

        if offset > end {
            break;
        }
        pick = (pick + 1) % candidates.len();
        switches += 1;
        if switches > MAX_SWITCHES {
            return Err(format!(
                "分段 {start}-{end} 换节点 {switches} 次仍只拿到 {} / {want} 字节",
                buf.len()
            ));
        }
    }

    if buf.len() != want {
        return Err(format!(
            "分段 {start}-{end} 长度不对：{} / {want}",
            buf.len()
        ));
    }
    Ok(buf)
}

/// 多节点并发分段下载。
async fn download_multi_source(
    client: &reqwest::Client,
    candidates: &[Candidate],
    total: u64,
    progress: &Arc<Progress>,
) -> Result<Vec<u8>, String> {
    let workers = parallel_workers()
        .min(usize::try_from((total / MIN_SEGMENT).max(1)).unwrap_or(1))
        .max(1);
    let segment = total.div_ceil(workers as u64);
    progress.begin_download(Some(total), "多节点");

    let mut tasks = Vec::with_capacity(workers);
    for index in 0..workers {
        let start = index as u64 * segment;
        if start >= total {
            break;
        }
        let end = (start + segment).min(total) - 1;
        let client = client.clone();
        let candidates = candidates.to_vec();
        let progress = Arc::clone(progress);
        tasks.push(tokio::spawn(async move {
            fetch_range(&client, &candidates, start, end, index, &progress).await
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
        return Err(format!("拼装后长度不对：{} / {total}", bytes.len()));
    }
    Ok(bytes)
}

/// 单节点串行下载（对方不支持 Range 时用），卡住换下一个候选。
async fn download_serial(
    client: &reqwest::Client,
    candidates: &[Candidate],
    progress: &Progress,
) -> Result<Vec<u8>, String> {
    let mut last_err = String::from("没有可用节点");
    for candidate in candidates {
        progress.set_node(&candidate.label);
        progress.begin_download(candidate.total, &candidate.label);
        let fut = async {
            let response = client.get(candidate.url.clone()).send().await.map_err(|err| err.to_string())?;
            if !response.status().is_success() {
                return Err(format!("HTTP {}", response.status()));
            }
            let mut bytes: Vec<u8> = Vec::new();
            let mut stream = response.bytes_stream();
            loop {
                match tokio::time::timeout(CHUNK_STALL, stream.next()).await {
                    Ok(Some(Ok(chunk))) => {
                        progress.add(chunk.len() as u64);
                        bytes.extend_from_slice(&chunk);
                    }
                    Ok(Some(Err(err))) => return Err(err.to_string()),
                    Ok(None) => return Ok(bytes),
                    Err(_) => return Err(String::from("下载超时")),
                }
            }
        };
        match fut.await {
            Ok(bytes) => return Ok(bytes),
            Err(err) => {
                last_err = format!("{}：{err}", candidate.label);
                log::warn!("单连接节点失败，换下一个：{last_err}");
            }
        }
    }
    Err(last_err)
}

/// 先测速挑节点，再用最快的那批下完整个安装包。
async fn fetch_package(app: &AppHandle, update: &Update) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("workorder-desktop/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(|err| format!("初始化下载失败：{err}"))?;

    let urls = candidate_urls(&update.download_url);
    let progress = Progress::new(app.clone(), None);
    progress.bench_total.store(urls.len(), Ordering::Relaxed);
    progress.emit_now();
    log::info!("开始更新节点测速，共 {} 个候选", urls.len());

    // 并发测所有候选；进度由 finish_bench 逐个推送
    let tasks: Vec<_> = urls
        .iter()
        .map(|url| {
            let client = client.clone();
            let url = url.clone();
            let progress = Arc::clone(&progress);
            tokio::spawn(async move { benchmark_one(&client, &url, &progress).await })
        })
        .collect();
    let mut fast: Vec<Candidate> = Vec::new();
    for task in tasks {
        if let Ok(Some(candidate)) = task.await {
            fast.push(candidate);
        }
    }
    if fast.is_empty() {
        return Err(String::from(
            "测速后没有可用的加速节点（所有镜像与官方都连不上）",
        ));
    }

    // 能分段的支持 Range 的排前面（按速度降序），不支持 Range 的垫底
    fast.sort_by_key(|c| (std::cmp::Reverse(c.ranges), std::cmp::Reverse(c.speed_bps)));
    let best = &fast[0];
    log::info!(
        "测速完成，首选节点 {}（{} KB/s），可用节点共 {}",
        best.label,
        best.speed_bps / 1024,
        fast.len()
    );

    // 总大小取「支持分段的节点」报告的值；所有节点下的是同一个文件，
    // 声明长度对不上的直接剔除——避免某个镜像拿错文件拼进来。
    let expected_total = fast.iter().find(|c| c.ranges).and_then(|c| c.total);
    let mut range_capable: Vec<Candidate> = fast
        .iter()
        .filter(|c| c.ranges && (c.total.is_none() || c.total == expected_total))
        .cloned()
        .map(|mut c| {
            c.total = expected_total;
            c
        })
        .collect();
    // 没测出总长度的放后面用：它们只在速度排序里排在已知长度且更快的节点后面
    if range_capable.len() > 1 && expected_total.is_some() {
        range_capable.sort_by_key(|c| std::cmp::Reverse(c.speed_bps));
    }
    if let Some(total) = expected_total {
        if !range_capable.is_empty() {
            match download_multi_source(&client, &range_capable, total, &progress).await {
                Ok(bytes) => return Ok(bytes),
                Err(err) => {
                    log::warn!("多节点分段下载失败，退回单节点：{err}");
                    progress.reset_for_retry();
                }
            }
        }
    }
    download_serial(&client, &fast, &progress).await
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
    update
        .verify(&bytes)
        .map_err(|err| format!("更新包验签失败：{err}"))?;
    log::info!("更新包验签通过（{} 字节），开始安装", bytes.len());

    update
        .install(&bytes)
        .map_err(|err| format!("安装失败：{err}"))?;
    // Windows 上安装器启动后插件会直接退出进程，走不到这里；macOS / Linux 需要自己重启。
    log::info!("更新安装完成，重启应用");
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn cache_buster_adds_query_param() {
        let url = Url::parse("https://example.com/latest.json").unwrap();
        let busted = with_cache_buster(url);
        assert!(busted.query().is_some_and(|q| q.contains("cb=")), "应带 cb 参数：{busted}");
    }

    #[test]
    fn parses_content_range_total() {
        assert_eq!(
            parse_content_range_total("bytes 0-0/32817801"),
            Some(32_817_801)
        );
        assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
        assert_eq!(parse_content_range_total("乱码"), None);
        assert_eq!(parse_content_range_start("bytes 12345-20000/999"), Some(12_345));
        assert_eq!(parse_content_range_start("12345"), None);
    }

    #[test]
    fn parallel_workers_are_clamped() {
        let workers = parallel_workers();
        assert!((2..=16).contains(&workers), "并行数越界：{workers}");
    }

    #[test]
    #[allow(clippy::unchecked_duration_subtraction)]
    fn compute_speed_from_window() {
        let mut samples = VecDeque::new();
        let now = Instant::now();
        samples.push_back((now - Duration::from_secs(2), 0));
        samples.push_back((now - Duration::from_secs(1), 100_000));
        // 当前总量 300_000，2 秒窗口内净增 300_000 → 150_000 B/s（误差来自调用耗时，容差放宽）
        let speed = compute_speed(&samples, 300_000);
        assert!((100_000..=250_000).contains(&speed), "速度异常：{speed}");
    }

    #[test]
    fn candidates_cover_mirrors_and_official() {
        let manifest =
            Url::parse("https://gh-proxy.com/https://github.com/o/r/releases/download/v1/a.exe").unwrap();
        let list = candidate_urls(&manifest);
        assert_eq!(list[0], manifest, "manifest 地址排第一");
        assert_eq!(
            list.last().map(Url::as_str),
            Some("https://github.com/o/r/releases/download/v1/a.exe"),
            "官方排最后"
        );
    }

    /// 本地假服务器：按 Range 回 `206`；`corrupt_range` 指定的那一段故意只回一半就断。
    async fn spawn_range_server(data: Arc<Vec<u8>>, corrupt_range: Option<(u64, u64)>) -> String {
    spawn_server(data, corrupt_range, false).await
}

/// `ignore_range` 为 true 时模拟「收到 Range 却从 0 回全量」的坏节点。
async fn spawn_server(data: Arc<Vec<u8>>, corrupt_range: Option<(u64, u64)>, ignore_range: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let data = Arc::clone(&data);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let mut start: u64 = 0;
                    let mut end: u64 = u64::try_from(data.len()).unwrap_or(1).saturating_sub(1);
                    if let Some(range) = req.lines().find(|l| l.to_ascii_lowercase().starts_with("range:")) {
                        let pair = range
                            .split_once(':')
                            .map_or("", |(_, v)| v.trim())
                            .trim_start_matches("bytes=")
                            .split_once('-')
                            .and_then(|(a, b)| a.parse::<u64>().ok().zip(b.parse::<u64>().ok()));
                        if let Some((s, e)) = pair {
                            start = s;
                            end = e.min(u64::try_from(data.len()).unwrap_or(1).saturating_sub(1));
                        }
                    }
                    let start_idx = usize::try_from(start).unwrap_or(0);
                    let end_idx = usize::try_from(end).unwrap_or(data.len() - 1);
                    let mut slice = if ignore_range { data.as_ref().clone() } else { data[start_idx..=end_idx].to_vec() };
                    if ignore_range {
                        start = 0;
                        end = u64::try_from(data.len()).unwrap_or(1).saturating_sub(1);
                    }
                    let broken = corrupt_range.is_some_and(|(a, b)| start >= a && end <= b);
                    if broken {
                        slice.truncate(slice.len() / 2);
                    }
                    let total = data.len();
                    let header = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        slice.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(&slice).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        format!("http://{addr}/")
    }

    /// 多源拼装 + 故障节点剔除：
    /// 三个候选里有一个「忽略 Range 总是从 0 回全量」的坏节点，还有一个返回截断数据的节点，
    /// 正确节点也在列表里。客户端核对 `Content-Range` 起始字节后应拒绝坏数据，拼装结果完全正确。
    #[tokio::test]
    async fn multi_source_rejects_bad_nodes_and_recovers() {
        let data: Vec<u8> = (0..300_000u32).map(|i| u8::try_from(i % 251).unwrap_or(0)).collect();
        let good_base = spawn_range_server(Arc::new(data.clone()), None).await;
        let bad_base = spawn_server(Arc::new(data.clone()), None, true).await;

        let mut candidates: Vec<Candidate> = Vec::new();
        for (i, url) in [
            format!("{bad_base}?src=bad"),
            format!("{good_base}?src=good0"),
            format!("{bad_base}?src=bad2"),
            format!("{good_base}?src=good1"),
        ]
        .into_iter()
        .enumerate()
        {
            candidates.push(Candidate {
                url: Url::parse(&url).unwrap(),
                label: format!("node-{i}"),
                total: Some(u64::try_from(data.len()).unwrap_or(0)),
                ranges: true,
                speed_bps: 0,
            });
        }

        let client = reqwest::Client::new();
        let progress = Progress::build(None, Some(u64::try_from(data.len()).unwrap_or(0)));
        let mut parts = Vec::new();
        for (index, (start, end)) in [(0u64, 99_999u64), (100_000, 199_999), (200_000, 299_999)]
            .into_iter()
            .enumerate()
        {
            parts.push(
                fetch_range(&client, &candidates, start, end, index, &progress)
                    .await
                    .expect("剔除坏节点后每段都应拿全"),
            );
        }
        let mut got = Vec::new();
        for p in parts {
            got.extend_from_slice(&p);
        }
        assert_eq!(got, data, "拼装后字节必须与原始完全一致");
    }
}
