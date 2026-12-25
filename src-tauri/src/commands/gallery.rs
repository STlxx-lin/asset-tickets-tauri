//! 「已完成」模块：美工完成 / 剪辑完成工单卡片与大图快速预览。
//!
//! 全部只读：不改动数据库、不写入素材盘。
//! 部门范围与仪表盘一致，由服务端按本机 IP / 管理员令牌推导，不信前端传参。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use futures::StreamExt;
use tauri::{ipc::Channel, State};

use crate::commands::maintenance::media::{build_preview_file, PreviewFile};
use crate::db;
use crate::files::mime_of;
use crate::paths::{self, OrderKey};
use crate::progress::{calculate_art_status, calculate_edit_status, LogEvidence};

use super::state::AppState;

/// 「已完成」列表的加载进度事件（每次请求一条独立的 `Channel`，并发查询互不串台）。
///
/// 阶段顺序：
/// - `orders`：正在拉工单列表（数据库）
/// - `logs`：正在拉工单操作记录，用来算美工/剪辑进度（数据库，往往最慢的一步）
/// - `filter`：正在筛选当前页命中的已完成工单
/// - `scan`：正在扫 NAS 成品目录生成封面（每张卡片完成就推一张 `card`）
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GalleryProgress {
    Stage {
        stage: String,
        done: usize,
        total: usize,
        message: String,
        elapsed_ms: u64,
    },
    Card {
        done: usize,
        total: usize,
        card: Box<GalleryCard>,
    },
}

fn stage_event(stage: &str, done: usize, total: usize, message: String, started: std::time::Instant) -> GalleryProgress {
    GalleryProgress::Stage {
        stage: stage.to_string(),
        done,
        total,
        message,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }
}

#[derive(Debug, Deserialize)]
pub struct GalleryArgs {
    /// "art"（美工完成）/ "edit"（剪辑完成）
    pub kind: String,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub department: Option<String>,
    #[serde(default, rename = "adminToken")]
    pub admin_token: Option<u64>,
    #[serde(default)]
    pub page: Option<usize>,
    #[serde(default, rename = "pageSize")]
    pub page_size: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GalleryCard {
    pub id: String,
    pub department: String,
    pub model: String,
    pub name: String,
    pub status: String,
    pub creator: String,
    pub requester: String,
    pub updated_at: String,
    pub art_progress: String,
    pub edit_progress: String,
    /// 卡片封面地址（本地流式媒体服务器 URL，可直接 <img src>）
    pub cover_url: Option<String>,
    pub cover_name: Option<String>,
    pub image_count: usize,
    pub video_count: usize,
    pub has_files: bool,
}

#[derive(Debug, Serialize)]
pub struct GalleryResponse {
    pub kind: String,
    pub cards: Vec<GalleryCard>,
    pub total: usize,
    pub page: usize,
    #[serde(rename = "pageSize")]
    pub page_size: usize,
}

/// 单个工单的成品预览项（大图弹窗左右切换）。
#[derive(Debug, Clone, Serialize)]
pub struct GalleryItem {
    pub name: String,
    pub rel_path: String,
    pub mime: String,
    pub size: u64,
    pub kind: String,
    /// 后端解析的真实绝对路径，前端仅用于显示与「系统播放器打开」，不能反向传给预览接口
    pub full_path: String,
}

#[derive(Debug, Deserialize)]
pub struct GalleryPreviewArgs {
    pub kind: String,
    #[serde(rename = "orderId")]
    pub order_id: String,
    #[serde(default, rename = "adminToken")]
    pub admin_token: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct GalleryPreviewList {
    pub items: Vec<GalleryItem>,
}

#[derive(Debug, Deserialize)]
pub struct GalleryPreviewFileArgs {
    pub kind: String,
    #[serde(rename = "orderId")]
    pub order_id: String,
    /// `completed_gallery_items` 返回的文件名（仅文件名，后端会在白名单目录内匹配）
    #[serde(rename = "fileName")]
    pub file_name: String,
    #[serde(default, rename = "forceTranscode")]
    pub force_transcode: bool,
    #[serde(default, rename = "adminToken")]
    pub admin_token: Option<u64>,
}

/// 判定是否属于「美工完成」：美工已完成，或已进入后续上架链。
pub fn is_art_completed(art_progress: &str) -> bool {
    matches!(art_progress, "美工已完成" | "待上架" | "已上架")
}

/// 判定是否属于「剪辑完成」：剪辑已完成、后期审完，或已进入上架链。
pub fn is_edit_completed(edit_progress: &str) -> bool {
    matches!(edit_progress, "剪辑已完成" | "后期审完" | "待上架" | "已上架")
}

fn leaf_of(key: &OrderKey) -> String {
    format!("{} {} {}", key.id, key.model, key.name)
}

fn dist_roots(key: &OrderKey, sub: &str) -> Vec<PathBuf> {
    let v = paths::volumes();
    let leaf = leaf_of(key);
    vec![
        v.join("03素材中心").join("01运营部").join(&key.department).join(&leaf).join(sub),
        v.join("03素材中心").join("02销售部").join(&key.department).join(&leaf).join(sub),
    ]
}

/// 美工完成时的候选图片目录：优先素材中心分发目录，回退美工部目录与美工待处理目录。
fn art_candidate_roots(key: &OrderKey) -> Vec<PathBuf> {
    let mut out = dist_roots(key, "01普通图片");
    let v = paths::volumes();
    let leaf = leaf_of(key);
    out.push(v.join("02图像部").join("01美工部").join(&key.department).join(&leaf).join("01普通图片"));
    out.push(paths::art_dest_img(key));
    out.push(paths::art_post_transit(key));
    out
}

/// 剪辑完成时的候选视频目录：优先素材中心分发目录，回退 `edit_product_path` 与待审核目录。
fn edit_candidate_roots(key: &OrderKey, edit_product_path: Option<&str>) -> Vec<PathBuf> {
    let mut out = dist_roots(key, "02视频");
    if let Some(raw) = edit_product_path.map(str::trim).filter(|s| !s.is_empty()) {
        out.push(normalize_nas_path_local(raw));
    }
    out.push(paths::edit_post_transit(key));
    out
}

fn normalize_nas_path_local(raw: &str) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(rest) = raw.strip_prefix("/Volumes/") {
            return PathBuf::from(format!("{}\\{}", paths::volumes_str(), rest.replace('/', "\\")));
        }
    }
    PathBuf::from(raw)
}

#[derive(Clone)]
struct FoundFiles {
    images: Vec<GalleryItem>,
    videos: Vec<GalleryItem>,
}

fn scan_dirs(roots: &[PathBuf]) -> FoundFiles {
    let mut images = Vec::new();
    let mut videos = Vec::new();
    let mut seen_images = std::collections::HashSet::new();
    let mut seen_videos = std::collections::HashSet::new();
    for dir in roots {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut batch: Vec<_> = entries.flatten().collect();
        batch.sort_by_key(std::fs::DirEntry::file_name);
        for entry in batch {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let fname = entry.file_name().to_string_lossy().to_string();
            if fname.starts_with('.') || fname.eq_ignore_ascii_case("Thumbs.db") {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| format!(".{}", s.to_ascii_lowercase()))
                .unwrap_or_default();
            let mime = mime_of(&ext);
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let mime_str = mime.unwrap_or("application/octet-stream").to_string();
            let kind = if mime_str.starts_with("image/") {
                "image"
            } else if mime_str.starts_with("video/") {
                "video"
            } else {
                "other"
            };
            if kind == "image" && seen_images.insert(fname.clone()) {
                images.push(GalleryItem {
                    name: fname.clone(),
                    rel_path: fname,
                    mime: mime_str,
                    size: meta.len(),
                    kind: kind.to_string(),
                    full_path: p.to_string_lossy().into_owned(),
                });
            } else if kind == "video" && seen_videos.insert(fname.clone()) {
                videos.push(GalleryItem {
                    name: fname.clone(),
                    rel_path: fname,
                    mime: mime_str,
                    size: meta.len(),
                    kind: kind.to_string(),
                    full_path: p.to_string_lossy().into_owned(),
                });
            }
        }
    }
    FoundFiles { images, videos }
}

/// 「已完成」列表的进程内缓存：数据库层与 NAS 扫描层分开，各有 TTL。
///
/// 为什么分两层：
/// - 数据库层（工单 + 操作记录 → 进度）随工单变化，TTL 短（30 秒）
/// - NAS 扫描层（每个工单的成品目录）很少变，TTL 长（5 分钟），也最省时间
///
/// 任何会改工单 / 进度 / 成品目录的写操作都会调 [`invalidate_cache`] 立刻作废；
/// 缓存只在本进程内有效，重启即空，不会把旧数据带进新会话。
const DB_TTL: Duration = Duration::from_secs(30);
const SCAN_TTL: Duration = Duration::from_secs(300);
/// 扫描结果条数上限：超了整体清空（931 个工单 × 2 类约 1900 条，留一倍余量）。
const MAX_SCAN_ENTRIES: usize = 4000;

/// 数据库层缓存值：（工单列表, 操作记录）。
type DbSnapshot = (Arc<Vec<serde_json::Value>>, Arc<Vec<LogEvidence>>);

struct DbCacheEntry {
    orders: Arc<Vec<serde_json::Value>>,
    logs: Arc<Vec<LogEvidence>>,
    at: Instant,
}

struct ScanCacheEntry {
    found: FoundFiles,
    at: Instant,
}

#[derive(Default)]
struct GalleryCache {
    /// key：部门范围（管理员是全部部门），同一范围共用一份工单与日志。
    db: HashMap<String, DbCacheEntry>,
    /// key：`分类|部门|工单号|型号|名称`。
    scans: HashMap<String, ScanCacheEntry>,
}

fn cache() -> &'static Mutex<GalleryCache> {
    static CACHE: OnceLock<Mutex<GalleryCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(GalleryCache::default()))
}

/// 作废全部缓存：写操作成功后调用，下一次加载重新查库、重新扫盘。
pub fn invalidate_cache() {
    let mut guard = cache().lock().unwrap_or_else(PoisonError::into_inner);
    guard.db.clear();
    guard.scans.clear();
}

fn db_cache_get(scope: &str) -> Option<DbSnapshot> {
    let mut guard = cache().lock().unwrap_or_else(PoisonError::into_inner);
    match guard.db.get(scope) {
        Some(entry) if entry.at.elapsed() < DB_TTL => {
            Some((Arc::clone(&entry.orders), Arc::clone(&entry.logs)))
        }
        Some(_) => {
            guard.db.remove(scope);
            None
        }
        None => None,
    }
}

fn db_cache_put(
    scope: String,
    orders: Arc<Vec<serde_json::Value>>,
    logs: Arc<Vec<LogEvidence>>,
) {
    let mut guard = cache().lock().unwrap_or_else(PoisonError::into_inner);
    guard.db.insert(
        scope,
        DbCacheEntry {
            orders,
            logs,
            at: Instant::now(),
        },
    );
}

fn scan_cache_key(kind: &str, key: &OrderKey) -> String {
    format!("{kind}|{}|{}|{}|{}", key.department, key.id, key.model, key.name)
}

fn scan_cache_get(cache_key: &str) -> Option<FoundFiles> {
    let mut guard = cache().lock().unwrap_or_else(PoisonError::into_inner);
    match guard.scans.get(cache_key) {
        Some(entry) if entry.at.elapsed() < SCAN_TTL => Some(entry.found.clone()),
        Some(_) => {
            guard.scans.remove(cache_key);
            None
        }
        None => None,
    }
}

fn scan_cache_put(cache_key: String, found: FoundFiles) {
    let mut guard = cache().lock().unwrap_or_else(PoisonError::into_inner);
    if guard.scans.len() >= MAX_SCAN_ENTRIES {
        guard.scans.clear();
    }
    guard.scans.insert(
        cache_key,
        ScanCacheEntry {
            found,
            at: Instant::now(),
        },
    );
}

/// 带缓存的目录扫描：命中就跳过 SMB 目录遍历（这是整页加载里最慢的一步）。
fn collect_for_kind_cached(kind: &str, key: &OrderKey) -> FoundFiles {
    let cache_key = scan_cache_key(kind, key);
    if let Some(found) = scan_cache_get(&cache_key) {
        return found;
    }
    let found = collect_for_kind(kind, key);
    scan_cache_put(cache_key, found.clone());
    found
}

/// 高优先级前 2 个目录（运营部 + 销售部分发目录）合并扫描；若为空再依次回退。
fn collect_priority(roots: &[PathBuf], kind: &str) -> FoundFiles {
    let want_img = kind == "art";
    let high = scan_dirs(&roots[..roots.len().min(2)]);
    let nonempty_high = if want_img { !high.images.is_empty() } else { !high.videos.is_empty() };
    if nonempty_high || roots.len() <= 2 {
        return high;
    }
    for root in &roots[2..] {
        let found = scan_dirs(std::slice::from_ref(root));
        let ok = if want_img { !found.images.is_empty() } else { !found.videos.is_empty() };
        if ok {
            return found;
        }
    }
    high
}

/// 让卡片封面尽量选中「图片优先」的成品图（美工链），视频链取视频。
fn collect_for_kind(kind: &str, key: &OrderKey) -> FoundFiles {
    if kind == "art" {
        let mut found = collect_priority(&art_candidate_roots(key), "art");
        if found.images.is_empty() {
            found = collect_priority(&edit_candidate_roots(key, None), "edit");
        }
        found
    } else {
        collect_priority(&edit_candidate_roots(key, None), "edit")
    }
}

fn text_field(row: &serde_json::Value, k: &str) -> String {
    row.get(k)
        .and_then(|v| match v {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Null => None,
            other => Some(other.to_string()),
        })
        .unwrap_or_default()
}

#[derive(Clone)]
struct PendingCard {
    id: String,
    department: String,
    model: String,
    name: String,
    status: String,
    creator: String,
    requester: String,
    updated_at: String,
    art_progress: String,
    edit_progress: String,
    key: OrderKey,
}

fn select_completed_orders(
    orders: &[serde_json::Value],
    logs: &[LogEvidence],
    kind: &str,
    search: &str,
    dept_filter: &str,
) -> Vec<PendingCard> {
    let mut by_order: HashMap<&str, Vec<LogEvidence>> = HashMap::new();
    for log in logs {
        if let Some(oid) = log.order_id.as_deref() {
            by_order.entry(oid).or_default().push(log.clone());
        }
    }
    let search_lc = search.to_lowercase();
    let mut out = Vec::new();
    for order in orders {
        let input = db::to_progress_input(order);
        let own_logs: &[LogEvidence] = by_order.get(input.id.as_str()).map(Vec::as_slice).unwrap_or_default();
        let art_progress = calculate_art_status(&input, own_logs);
        let edit_progress = calculate_edit_status(&input, own_logs);
        let completed = if kind == "art" { is_art_completed(&art_progress) } else { is_edit_completed(&edit_progress) };
        if !completed {
            continue;
        }
        let department = text_field(order, "department");
        if !dept_filter.is_empty() && department != dept_filter {
            continue;
        }
        let model = text_field(order, "model");
        let name = text_field(order, "name");
        if !search_lc.is_empty() && !format!("{} {model} {name} {department}", input.id).to_lowercase().contains(&search_lc) {
            continue;
        }
        let key = OrderKey { department: department.clone(), id: input.id.clone(), model: model.clone(), name: name.clone() };
        out.push(PendingCard {
            id: input.id,
            department,
            model,
            name,
            status: text_field(order, "status"),
            creator: text_field(order, "creator"),
            requester: text_field(order, "requester"),
            updated_at: text_field(order, "updated_at"),
            art_progress,
            edit_progress,
            key,
        });
    }
    out
}

fn build_one_card(item: PendingCard, kind: &str, media_server: Option<&crate::media_server::MediaServer>) -> GalleryCard {
    let PendingCard { id, department, model, name, status, creator, requester, updated_at, art_progress, edit_progress, key } = item;
    let found = collect_for_kind_cached(kind, &key);
    let cover = found.images.first().or_else(|| found.videos.first()).cloned();
    let (cover_url, cover_name) = match cover {
        Some(c) => {
            let url = media_server.map_or_else(
                || crate::files::asset_url(&PathBuf::from(&c.full_path)),
                |srv| srv.register(PathBuf::from(&c.full_path), c.mime.clone()),
            );
            (Some(url), Some(c.name))
        }
        None => (None, None),
    };
    let (image_count, video_count) = (found.images.len(), found.videos.len());
    GalleryCard {
        id, department, model, name, status, creator, requester, updated_at, art_progress, edit_progress,
        cover_url, cover_name, image_count, video_count, has_files: image_count + video_count > 0,
    }
}

/// 并发扫 NAS 生成当前页卡片：扫好一张就通过 channel 推一张，返回按原顺序排好的卡片。
///
/// 4 路并发（每张卡片内部再按目录回退串行扫描），不会把 SMB 打爆；
/// 前端拿到 `Card` 事件就能立刻渲染，不必等整页扫完。
async fn scan_page_cards(
    page_items: Vec<PendingCard>,
    kind: String,
    media_server: Option<crate::media_server::MediaServer>,
    progress: Channel<GalleryProgress>,
) -> Result<Vec<GalleryCard>, String> {
    let page_count = page_items.len();
    let scanned = std::sync::atomic::AtomicUsize::new(0);

    let stream = futures::stream::iter(page_items.into_iter().enumerate())
        .map(|(index, item)| {
            let kind = kind.clone();
            let ms = media_server.clone();
            async move {
                tauri::async_runtime::spawn_blocking(move || build_one_card(item, &kind, ms.as_ref()))
                    .await
                    .map(|card| (index, card))
            }
        })
        .buffer_unordered(4);

    let mut ordered: Vec<Option<GalleryCard>> =
        std::iter::repeat_with(|| None).take(page_count).collect();
    futures::pin_mut!(stream);
    while let Some(done_item) = stream.next().await {
        let (index, card) =
            done_item.map_err(|err| format!("已完成目录扫描线程异常: {err}"))?;
        let finished = scanned.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let _ = progress.send(GalleryProgress::Card {
            done: finished,
            total: page_count,
            card: Box::new(card.clone()),
        });
        ordered[index] = Some(card);
    }
    Ok(ordered.into_iter().flatten().collect())
}

/// 取工单与操作记录：命中缓存直接返回，否则查库并写入缓存。
///
/// 拆出来是为了让 `completed_gallery` 只剩「筛选 + 扫描 + 组装」三件事可读。
async fn load_orders_and_logs<F>(
    pool: &sqlx::MySqlPool,
    departments: &[String],
    scope: String,
    send_stage: &F,
    started: Instant,
) -> Result<DbSnapshot, String>
where
    F: Fn(&str, usize, usize, String),
{
    if let Some(hit) = db_cache_get(&scope) {
        send_stage(
            "orders",
            hit.0.len(),
            hit.0.len(),
            format!("命中缓存（{} 张工单），跳过数据库查询…", hit.0.len()),
        );
        return Ok(hit);
    }

    let orders = Arc::new(db::get_work_orders(pool, departments).await?);
    let total_orders = orders.len();
    send_stage(
        "logs",
        0,
        total_orders,
        format!("已读取 {total_orders} 张工单，正在查询操作记录…"),
    );
    if orders.is_empty() {
        return Ok((orders, Arc::new(Vec::new())));
    }

    let ids: Vec<String> = orders
        .iter()
        .map(|o| text_field(o, "id"))
        .filter(|s| !s.is_empty())
        .collect();
    // 日志查询放后台任务，用 700ms 心跳往前端报「还在查、已花多少秒」，避免界面像卡死。
    let pool_for_logs = pool.clone();
    let mut logs_handle =
        tauri::async_runtime::spawn(async move { db::get_logs_by_order_ids(&pool_for_logs, &ids).await });
    let logs = loop {
        tokio::select! {
            res = &mut logs_handle => {
                break res.map_err(|err| format!("查询操作记录任务异常: {err}"))??;
            }
            () = tokio::time::sleep(std::time::Duration::from_millis(700)) => {
                let secs = started.elapsed().as_secs();
                send_stage(
                    "logs",
                    0,
                    total_orders,
                    format!("正在查询 {total_orders} 张工单的操作记录（已用 {secs} 秒）…"),
                );
            }
        }
    };
    let logs = Arc::new(logs);
    db_cache_put(scope, Arc::clone(&orders), Arc::clone(&logs));
    Ok((orders, logs))
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub async fn completed_gallery(
    state: State<'_, Arc<AppState>>,
    args: GalleryArgs,
    on_progress: Channel<GalleryProgress>,
) -> Result<GalleryResponse, String> {
    let started = Instant::now();
    let send_stage = |stage: &str, done: usize, total: usize, message: String| {
        let _ = on_progress.send(stage_event(stage, done, total, message, started));
    };

    send_stage("orders", 0, 0, "正在从数据库读取工单列表…".to_string());

    if !matches!(args.kind.as_str(), "art" | "edit") {
        return Err("非法的已完成分类（只支持 art / edit）".to_string());
    }
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let departments = state.resolve_departments(pool, args.admin_token).await?;
    let scope = departments.join("\u{1}");
    let (orders, logs) = load_orders_and_logs(pool, &departments, scope, &send_stage, started).await?;
    if orders.is_empty() {
        return Ok(GalleryResponse {
            kind: args.kind,
            cards: Vec::new(),
            total: 0,
            page: 1,
            page_size: 48,
        });
    }

    let search = args.search.unwrap_or_default().trim().to_string();
    let dept_filter = args.department.unwrap_or_default().trim().to_string();
    let filtered = select_completed_orders(&orders, &logs, &args.kind, &search, &dept_filter);
    let total = filtered.len();
    let page_size = args.page_size.unwrap_or(48).clamp(1, 100);
    let page = args.page.unwrap_or(1).max(1);
    let start = (page - 1).saturating_mul(page_size).min(total);
    let end = (start + page_size).min(total);
    let page_items = filtered[start..end].to_vec();
    let page_count = page_items.len();

    send_stage(
        "scan",
        0,
        page_count,
        format!("命中 {total} 个已完成工单，本页 {page_count} 张，正在扫描成品目录…"),
    );

    if page_items.is_empty() {
        return Ok(GalleryResponse {
            kind: args.kind,
            cards: Vec::new(),
            total,
            page,
            page_size,
        });
    }

    let kind = args.kind.clone();
    let cards = scan_page_cards(page_items, kind.clone(), state.media_server.clone(), on_progress.clone()).await?;

    send_stage(
        "done",
        total,
        total,
        format!("加载完成，共 {total} 个已完成工单"),
    );

    Ok(GalleryResponse {
        kind,
        cards,
        total,
        page,
        page_size,
    })
}

/// 校验工单在当前用户可见部门范围内，并返回其 `OrderKey`。
async fn key_for_scoped_order(
    state: &AppState,
    kind: &str,
    order_id: &str,
    admin_token: Option<u64>,
) -> Result<OrderKey, String> {
    if !matches!(kind, "art" | "edit") {
        return Err("非法的已完成分类".to_string());
    }
    if order_id.is_empty() || order_id.contains('/') || order_id.contains('\\') {
        return Err("非法工单号".to_string());
    }
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let departments = state.resolve_departments(pool, admin_token).await?;
    let order = db::get_work_order_by_id(pool, order_id)
        .await?
        .ok_or_else(|| format!("工单{order_id}不存在"))?;
    let department = text_field(&order, "department");
    if !departments.iter().any(|d| d == &department) {
        return Err("该工单不在你的部门范围内".to_string());
    }
    Ok(OrderKey {
        department,
        id: text_field(&order, "id"),
        model: text_field(&order, "model"),
        name: text_field(&order, "name"),
    })
}



/// 返回某已完成工单的全部成品文件列表（用于大图弹窗切换）。
#[tauri::command]
pub async fn completed_gallery_items(
    state: State<'_, Arc<AppState>>,
    args: GalleryPreviewArgs,
) -> Result<GalleryPreviewList, String> {
    let key = key_for_scoped_order(&state, &args.kind, &args.order_id, args.admin_token).await?;
    let kind = args.kind.clone();
    let mut found = tauri::async_runtime::spawn_blocking(move || {
        collect_for_kind_cached(&kind, &key)
    })
    .await
    .map_err(|err| format!("成品目录扫描失败: {err}"))?;
    // 图片在前、视频在后，合并为统一列表
    let mut items = std::mem::take(&mut found.images);
    items.extend(std::mem::take(&mut found.videos));
    Ok(GalleryPreviewList { items })
}

/// 取某已完成工单下某个成品文件的预览载荷（大图、系统播放器路径、视频转码）。
#[tauri::command]
pub async fn completed_gallery_file(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    args: GalleryPreviewFileArgs,
) -> Result<PreviewFile, String> {
    if args.file_name.is_empty() || args.file_name.contains('/') || args.file_name.contains('\\') || args.file_name.contains("..") {
        return Err("非法文件名".to_string());
    }
    let key = key_for_scoped_order(&state, &args.kind, &args.order_id, args.admin_token).await?;
    let kind = args.kind.clone();
    let fname = args.file_name.clone();
    let found = tauri::async_runtime::spawn_blocking(move || collect_for_kind(&kind, &key))
        .await
        .map_err(|err| format!("成品查找线程异常: {err}"))?;
    let mut all = found.images;
    all.extend(found.videos);
    let hit = all.into_iter().find(|item| item.name == fname)
        .ok_or_else(|| format!("文件 {fname} 不在该工单的成品目录内"))?;

    build_preview_file(&app, &state, PathBuf::from(&hit.full_path), hit.mime, hit.size, hit.name, args.force_transcode).await
}

/// 用系统默认程序打开已完成工单下的指定成品文件（只读，白名单目录内）。
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub async fn completed_gallery_open_system(
    state: State<'_, Arc<AppState>>,
    args: GalleryPreviewFileArgs,
) -> Result<String, String> {
    if args.file_name.is_empty() || args.file_name.contains('/') || args.file_name.contains(char::from(92)) || args.file_name.contains("..") {
        return Err("非法文件名".to_string());
    }
    let key = key_for_scoped_order(&state, &args.kind, &args.order_id, args.admin_token).await?;
    let kind = args.kind.clone();
    let fname = args.file_name.clone();
    let found = tauri::async_runtime::spawn_blocking(move || collect_for_kind(&kind, &key))
        .await
        .map_err(|err| format!("成品查找线程异常: {err}"))?;
    let mut all = found.images;
    all.extend(found.videos);
    let hit = all
        .into_iter()
        .find(|item| item.name == fname)
        .ok_or_else(|| format!("文件 {fname} 不在该工单的成品目录内"))?;
    let target = PathBuf::from(&hit.full_path);
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        let res = std::process::Command::new("explorer").arg(&target).spawn().map(|_| ());
        #[cfg(target_os = "macos")]
        let res = std::process::Command::new("open").arg(&target).spawn().map(|_| ());
        #[cfg(all(not(windows), not(target_os = "macos")))]
        let res = std::process::Command::new("xdg-open").arg(&target).spawn().map(|_| ());
        res.map_err(|err| format!("打开系统程序失败: {err}"))
    })
    .await
    .map_err(|err| format!("打开系统程序任务异常: {err}"))??;
    Ok(hit.full_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_categories_match_progress_labels() {
        for label in ["美工已完成", "待上架", "已上架"] {
            assert!(is_art_completed(label));
        }
        for label in ["美工设计中", "美工待分发", "美工待审批", "美工重新制作", "美工未开始"] {
            assert!(!is_art_completed(label));
        }
        for label in ["剪辑已完成", "后期审完", "待上架", "已上架"] {
            assert!(is_edit_completed(label));
        }
        for label in ["后期审核中", "重新剪辑", "剪辑处理中", "剪辑待领取", "剪辑未开始"] {
            assert!(!is_edit_completed(label));
        }
    }
}
