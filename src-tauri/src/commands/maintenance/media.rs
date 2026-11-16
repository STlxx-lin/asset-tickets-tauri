//! 素材列举与预览（只读）：前端只能给「工单 + 环节 + 相对路径」，
//! 根目录一律由后端按白名单推导，避免把任意目录交给扫描或 aria 读取。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use crate::commands::AppState;
use crate::orders;
use crate::paths;

/// 只带管理员令牌的入参（用于不需要其它参数的只读命令）。
#[derive(Debug, Deserialize)]
pub struct AdminTokenArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
}

/// 审批用的素材清单入参：只接受「工单 + 环节」，路径由后端拼，前端无法指定任意目录。
#[derive(Debug, Deserialize)]
pub struct ReviewFilesArgs {
    #[serde(rename = "orderId")]
    pub order_id: String,
    /// video（视频源）/ image（美工成品）/ photo（摄影上传）/ ops（运营待领取）/ sales（销售待领取）
    pub stage: String,
    /// 摄影环节用到：指定某位摄影师的目录
    #[serde(default)]
    pub photographer: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ReviewFiles {
    /// 实际扫描到的目录（一个都不存在时为空）
    pub dirs: Vec<String>,
    pub files: Vec<crate::files::MediaFile>,
    /// 是否因数量过多被截断
    pub truncated: bool,
}

/// 列出某工单在某环节的素材文件（只读，供审批人核对后再决定通过/退回）。
#[tauri::command]
pub async fn review_media_files(
    state: State<'_, Arc<AppState>>,
    args: ReviewFilesArgs,
) -> Result<ReviewFiles, String> {
    const LIMIT: usize = 500;
    let pool = state.require_pool()?;
    let order = orders::get_order_brief(pool, &args.order_id)
        .await?
        .ok_or_else(|| format!("工单{}不存在（可能已被删除）", args.order_id))?;
    let key = paths::OrderKey {
        department: order.department.clone(),
        id: order.id.clone(),
        model: order.model.clone(),
        name: order.name.clone(),
    };

    // 只接受白名单环节：路径由后端拼，避免把任意目录交给扫描
    let roots = review_roots(
        &key,
        &args.stage,
        args.photographer.as_deref(),
        order.edit_product_path.as_deref(),
    )?;

    // 递归列举最多 500 个文件（含 metadata 读取）是同步 IO，整体移到阻塞线程池
    let (dirs, mut collected) = tauri::async_runtime::spawn_blocking(move || {
        let mut dirs = Vec::new();
        let mut collected = Vec::new();
        for root in roots {
            if !root.is_dir() {
                continue;
            }
            dirs.push(root.to_string_lossy().to_string());
            collected.extend(crate::files::list_media(&root, LIMIT));
            if collected.len() >= LIMIT {
                break;
            }
        }
        (dirs, collected)
    })
    .await
    .map_err(|err| format!("素材列举线程异常: {err}"))?;
    let truncated = collected.len() >= LIMIT;
    collected.truncate(LIMIT);
    Ok(ReviewFiles {
        dirs,
        files: collected,
        truncated,
    })
}

#[derive(Debug, Deserialize)]
pub struct PreviewFileArgs {
    #[serde(rename = "orderId")]
    pub order_id: String,
    /// video（视频源）/ image（美工成品）/ photo（摄影上传）/ ops（运营待领取）/ sales（销售待领取）
    pub stage: String,
    #[serde(default)]
    pub photographer: Option<String>,
    /// 相对素材根的路径，来自 `review_media_files` 返回的 `rel_path`
    #[serde(rename = "relPath")]
    pub rel_path: String,
}

#[derive(Debug, Serialize)]
pub struct PreviewFile {
    /// Tauri asset 协议的 URL：浏览器按 Range 请求边下边播，不用整段读进内存
    pub url: String,
    pub mime: String,
    pub name: String,
    pub size: u64,
}

/// 获取素材文件的预览地址（只读）。
///
/// 返回 `asset://` 协议的 URL，由 Tauri 内置的 asset 协议直接读取磁盘并支持 Range 请求，
/// 因此大视频可以边下边播、拖动进度条，不需要先读进内存。
///
/// 路径安全：前端只给「工单 + 环节 + 相对路径」，根目录完全由后端按环节推导，
/// 与 `review_media_files` 同一套白名单；`files::resolve_preview_path` 再做
/// 穿越 / 符号链接 / 扩展名三重校验。asset 协议本身也配置了 scope，只放行素材盘。
#[tauri::command]
pub async fn preview_media_file(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    args: PreviewFileArgs,
) -> Result<PreviewFile, String> {
    let pool = state.require_pool()?;
    let order = orders::get_order_brief(pool, &args.order_id)
        .await?
        .ok_or_else(|| format!("工单{}不存在（可能已被删除）", args.order_id))?;
    let key = paths::OrderKey {
        department: order.department.clone(),
        id: order.id.clone(),
        model: order.model.clone(),
        name: order.name.clone(),
    };
    let roots = review_roots(
        &key,
        &args.stage,
        args.photographer.as_deref(),
        order.edit_product_path.as_deref(),
    )?;

    // 白名单内的 canonicalize + 扩展名三重校验都是同步 IO：整段判定放进阻塞线程池，
    // 命中后再回到异步侧做 asset scope 放行与媒体服务器登记。
    let rel_path = args.rel_path.clone();
    let resolved = tauri::async_runtime::spawn_blocking(move || {
        let mut last_err = String::from("文件不存在");
        for root in roots {
            if !root.is_dir() {
                continue;
            }
            match crate::files::resolve_preview_path(&root, &rel_path) {
                Ok(hit) => return Ok(hit),
                Err(err) => last_err = err,
            }
        }
        Err(last_err)
    })
    .await
    .map_err(|err| format!("预览解析线程异常: {err}"))?;
    let (real_path, mime, size) = resolved?;
    // Tauri 2 在 Windows 上校验 asset scope 时会对路径做 canonicalize() 得到 `\\?\UNC\...`，
    // 而静态 glob `\\dabadoc\**` 无法匹配 `\\?\UNC\`；此处在通过白名单校验后精确放行该文件。
    if let Err(err) = app.asset_protocol_scope().allow_file(&real_path) {
        log::warn!("动态放行预览文件失败 {}: {err}", real_path.display());
    }
    let name = real_path
        .file_name()
        .map_or_else(|| args.rel_path.clone(), |n| n.to_string_lossy().to_string());
    let url = if mime.starts_with("video/") {
        match &state.media_server {
            Some(srv) => srv.register(real_path, mime.clone()),
            None => crate::files::asset_url(&real_path),
        }
    } else {
        crate::files::asset_url(&real_path)
    };
    log::info!("preview_media_file: mime={mime}, url={url}");
    Ok(PreviewFile {
        url,
        mime,
        name,
        size,
    })
}

/// 某环节允许读取的根目录（与 Python 版各办理弹窗保持一致，`review_media_files` 与 `preview_media_file` 共用）。
pub(crate) fn review_roots(
    key: &paths::OrderKey,
    stage: &str,
    photographer: Option<&str>,
    edit_product_path: Option<&str>,
) -> Result<Vec<std::path::PathBuf>, String> {
    match stage {
        // 视频审核（初审，video_review.py）：所有摄影师上传目录
        "video_review" => Ok(paths::PHOTOGRAPHERS
            .iter()
            .map(|pg| paths::photography_upload(pg, key))
            .collect()),
        // 视频后期审核（video_post_review.py）：剪辑提交的成品路径（edit_product_path）
        "video_post_review" => {
            let trimmed = edit_product_path.unwrap_or_default().trim();
            if trimmed.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![normalize_nas_path(trimmed)])
            }
        }
        // 美工后期审批（art_post_review.py）：待审批中转目录（含 01运营 / 02销售）
        "art_post_review" => Ok(vec![paths::art_post_transit(key)]),
        // 剪辑：视频源素材目录
        "video" => Ok(paths::edit_source_roots(key).to_vec()),
        // 美工：美工成品目录 + 待领取原图目录
        "image" => Ok(vec![paths::art_dest_img(key), paths::art_src_img(key)]),
        // 运营 / 销售领取素材前要先看内容：各自待领取目录
        "ops" => Ok(vec![paths::ops_src(key)]),
        "sales" => Ok(vec![paths::sales_src(key)]),
        // 摄影 / 采购：当前选中摄影师上传目录
        "photo" => {
            let name = photographer.unwrap_or_default();
            if name.trim().is_empty() {
                return Err(String::from("查看摄影素材需要先选择摄影师"));
            }
            Ok(vec![paths::photography_upload(name.trim(), key)])
        }
        other => Err(format!("未知的素材环节: {other}")),
    }
}

/// 将数据库里可能带有的跨平台 NAS 前缀统一转为当前系统的本地挂载/UNC 路径。
pub(crate) fn normalize_nas_path(raw: &str) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        if let Some(rest) = raw.strip_prefix("/Volumes/") {
            return std::path::PathBuf::from(format!(
                "{}\\{}",
                paths::volumes_str(),
                rest.replace('/', "\\")
            ));
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(rest) = raw
            .strip_prefix(r"\\dabadoc\")
            .or_else(|| raw.strip_prefix(r"\\DabaDoc\"))
        {
            return std::path::PathBuf::from(format!(
                "{}/{}",
                paths::volumes_str(),
                rest.replace('\\', "/")
            ));
        }
    }
    std::path::PathBuf::from(raw)
}
