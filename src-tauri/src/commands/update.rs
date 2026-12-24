//! 自动更新：检查、下载安装。
//!
//! 端点按顺序试，先返回有效 release 的胜出。国内直连 GitHub 慢，所以默认把
//! `gh-proxy.com` 前缀的镜像地址放第一位；镜像不可用时自动退到 GitHub 官方地址。
//!
//! 端点可用 `.env` / 环境变量的 `WMS_UPDATE_ENDPOINTS`（逗号分隔）整体覆盖，
//! 镜像域名换了不用重新打包。
//!
//! 安全性不依赖镜像：下载的安装包用 `tauri.conf.json` 里的公钥验签，
//! 镜像只能加速、不能篡改内容。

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
        .map(|item| {
            Url::parse(item).map_err(|err| format!("更新地址无效（{item}）：{err}"))
        })
        .collect()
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

/// 检查是否有新版本。所有端点都失败才算失败。
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<UpdateCheck, String> {
    let current = app.package_info().version.to_string();
    let mut errors: Vec<String> = Vec::new();
    for endpoint in endpoints()? {
        match check_from(&app, &endpoint).await {
            Ok(Some(update)) => {
                return Ok(UpdateCheck {
                    available: true,
                    current_version: current,
                    version: Some(update.version),
                    notes: update.body,
                    endpoint: Some(endpoint.to_string()),
                });
            }
            Ok(None) => {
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

    let handle = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                let progress = UpdateProgress {
                    downloaded: u64::try_from(chunk).unwrap_or(u64::MAX),
                    total,
                };
                let _ = handle.emit(PROGRESS_EVENT, progress);
            },
            || log::info!("更新包下载完成，开始安装"),
        )
        .await
        .map_err(|err| format!("下载安装失败：{err}"))?;

    log::info!("更新安装完成，重启应用");
    app.restart();
}
