// 系统设置：角色 / 部门 / 用户 / 产线通知 / 功能开关 / API Token（全部仅管理员）。
//
// 从 `commands.rs` 拆出：这一组命令共用同一个入口形态（`require_admin` 闸门 +
// 库读写 + 审计日志），与工单流转、素材搬运无关，独立成模块后
// `commands.rs` 只剩数据入口与办理链路，便于按职责阅读。
//
// 错误文案与判定顺序与拆分前逐字一致：管理员闸门、必填校验、库错误原样抛出。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::AppState;
use crate::commands::maintenance::AdminTokenArgs;
use crate::db::{self, UserFilter, UserRecord};
use crate::notify;
use crate::orders;

/// 系统设置：角色/部门/用户（仅管理员）。
#[derive(Debug, Deserialize)]
pub struct SettingsQueryArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    #[serde(default)]
    pub filter: UserFilter,
}

#[derive(Debug, Serialize)]
pub struct SettingsSnapshot {
    pub roles: Vec<String>,
    pub departments: Vec<String>,
    pub users: Vec<UserRecord>,
    pub notifications: Vec<db::LineNotificationView>,
    pub features: db::FeatureSettingsView,
}

#[tauri::command]
pub async fn settings_snapshot(
    state: State<'_, Arc<AppState>>,
    args: SettingsQueryArgs,
) -> Result<SettingsSnapshot, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    Ok(SettingsSnapshot {
        roles: db::get_roles(pool).await?,
        departments: db::get_departments(pool).await?,
        users: db::find_users(pool, &args.filter).await?,
        notifications: db::get_all_notification_settings(pool).await?,
        features: db::get_feature_settings(pool).await?,
    })
}

#[derive(Debug, Deserialize)]
pub struct SaveNotificationArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    pub line_name: String,
    pub notification_type: String,
    #[serde(default)]
    pub dingtalk_webhook: String,
    #[serde(default)]
    pub dingtalk_secret: Option<String>,
    #[serde(default)]
    pub clear_dingtalk_secret: bool,
    #[serde(default)]
    pub wechat_work_webhook: String,
}

fn validate_notification_args(
    line_name: &str,
    notification_type: &str,
    dingtalk_webhook: &str,
    wechat_work_webhook: &str,
) -> Result<(), String> {
    if line_name.trim().is_empty() {
        return Err(String::from("请先选择产线（部门）"));
    }
    if !matches!(notification_type, "dingtalk" | "wechat_work" | "both") {
        return Err(format!("不支持的通知类型: {notification_type}"));
    }
    notify::validate_webhook_url(dingtalk_webhook, "dingtalk")?;
    notify::validate_webhook_url(wechat_work_webhook, "wechat_work")?;
    Ok(())
}

/// 保存单条产线通知配置（Webhook 仅允许官方 HTTPS 域名；Secret 支持留空保留或显式清空）。
#[tauri::command]
pub async fn settings_save_notification(
    state: State<'_, Arc<AppState>>,
    args: SaveNotificationArgs,
) -> Result<db::LineNotificationView, String> {
    state.require_admin(args.admin_token)?;
    let line_name = args.line_name.trim();
    let kind = args.notification_type.trim();
    let dingtalk_webhook = args.dingtalk_webhook.trim();
    let wechat_work_webhook = args.wechat_work_webhook.trim();
    validate_notification_args(line_name, kind, dingtalk_webhook, wechat_work_webhook)?;

    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let saved = db::upsert_notification_setting(
        pool,
        line_name,
        kind,
        dingtalk_webhook,
        args.dingtalk_secret.as_deref(),
        args.clear_dingtalk_secret,
        wechat_work_webhook,
    )
    .await?;
    db::audit(
        pool,
        "settings_save_notification",
        &format!(
            "更新产线 [{line_name}] 通知配置（类型={kind}，钉钉={}, 企业微信={}）",
            if dingtalk_webhook.is_empty() { "未设" } else { "已设" },
            if wechat_work_webhook.is_empty() { "未设" } else { "已设" }
        ),
        "",
    )
    .await;
    Ok(saved)
}

/// 测试发送通知：表单留空 Secret 且未勾选清空时自动补用库内已存 Secret。
#[tauri::command]
pub async fn settings_test_notification(
    state: State<'_, Arc<AppState>>,
    args: SaveNotificationArgs,
) -> Result<String, String> {
    state.require_admin(args.admin_token)?;
    let line_name = args.line_name.trim();
    let kind = args.notification_type.trim();
    let dingtalk_webhook = args.dingtalk_webhook.trim();
    let wechat_work_webhook = args.wechat_work_webhook.trim();
    validate_notification_args(line_name, kind, dingtalk_webhook, wechat_work_webhook)?;

    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let secret = if args.clear_dingtalk_secret {
        String::new()
    } else if let Some(input) = args
        .dingtalk_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        input.to_string()
    } else {
        orders::line_notification(pool, line_name)
            .await
            .map(|c| c.dingtalk_secret)
            .unwrap_or_default()
    };

    let cfg = orders::LineNotification {
        notification_type: kind.to_string(),
        dingtalk_webhook: dingtalk_webhook.to_string(),
        dingtalk_secret: secret,
        wechat_work_webhook: wechat_work_webhook.to_string(),
    };
    notify::send_test(&cfg, line_name).await
}

#[derive(Debug, Deserialize)]
pub struct SaveFeaturesArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    pub video_review_enabled: bool,
    pub video_post_review_enabled: bool,
    pub art_post_review_enabled: bool,
    #[serde(default)]
    pub product_dir_blocked_keywords: String,
}

/// 保存工作流功能开关与成品目录管控关键字。
#[tauri::command]
pub async fn settings_save_features(
    state: State<'_, Arc<AppState>>,
    args: SaveFeaturesArgs,
) -> Result<db::FeatureSettingsView, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let saved = db::save_feature_settings(
        pool,
        args.video_review_enabled,
        args.video_post_review_enabled,
        args.art_post_review_enabled,
        &args.product_dir_blocked_keywords,
    )
    .await?;
    db::audit(
        pool,
        "settings_save_features",
        &format!(
            "保存功能设置（视频审核={}, 视频后期审核={}, 美工后期审批={}, 禁止目录关键字={}）",
            args.video_review_enabled,
            args.video_post_review_enabled,
            args.art_post_review_enabled,
            args.product_dir_blocked_keywords.trim()
        ),
        "",
    )
    .await;
    Ok(saved)
}

#[derive(Debug, Deserialize)]
pub struct SaveApiTokenArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    pub api_token: String,
}

/// 更新外部工单系统 API Token（仅在传入非空值时覆盖，审计日志仅记录脱敏提示）。
#[tauri::command]
pub async fn settings_save_api_token(
    state: State<'_, Arc<AppState>>,
    args: SaveApiTokenArgs,
) -> Result<db::FeatureSettingsView, String> {
    state.require_admin(args.admin_token)?;
    let token = args.api_token.trim();
    if token.is_empty() {
        return Err(String::from("API Token 不能为空"));
    }
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let saved = db::save_api_token(pool, token).await?;
    let hint = saved.api_token_hint.as_deref().unwrap_or("****");
    db::audit(
        pool,
        "settings_save_api_token",
        &format!("更新外部工单系统 API Token（{hint}）"),
        "",
    )
    .await;
    Ok(saved)
}

/// 管理员密码在数据库里的状态（设置页展示用；绝不返回密码或摘要本身）。
#[derive(Debug, Serialize)]
pub struct AdminPasswordView {
    /// 库里是否已存摘要
    pub stored_in_db: bool,
    /// `.env` / 环境变量 / 凭据管理器里是否还有 `ADMIN_PASSWORD`
    pub env_configured: bool,
    /// 两处任一有值 → 可登录
    pub configured: bool,
    /// 当前实际生效的来源：`database` / `env` / `none`
    pub source: String,
}

fn admin_password_view(stored_in_db: bool, env_configured: bool) -> AdminPasswordView {
    let source = if stored_in_db {
        "database"
    } else if env_configured {
        "env"
    } else {
        "none"
    };
    AdminPasswordView {
        stored_in_db,
        env_configured,
        configured: stored_in_db || env_configured,
        source: source.to_string(),
    }
}

/// 查询管理员密码状态（仅管理员）。
#[tauri::command]
pub async fn settings_admin_password_status(
    state: State<'_, Arc<AppState>>,
    args: AdminTokenArgs,
) -> Result<AdminPasswordView, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let stored = db::load_admin_password_hash(pool).await.is_some();
    Ok(admin_password_view(stored, !state.config().pw.trim().is_empty()))
}

#[derive(Debug, Deserialize)]
pub struct SetAdminPasswordArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    /// 新密码明文（只在本次调用内存在，落库前即转摘要）
    pub new_password: String,
    /// 二次确认，必须与新密码一致
    #[serde(default)]
    pub confirm_password: String,
}

/// 最小可用密码长度。库内密码由管理员自定，这里只挡住空密码与单字符。
const MIN_ADMIN_PASSWORD_LEN: usize = 6;

fn validate_new_password(new_password: &str, confirm_password: &str) -> Result<(), String> {
    let password = new_password.trim();
    if password.is_empty() {
        return Err(String::from("新密码不能为空"));
    }
    if password.chars().count() < MIN_ADMIN_PASSWORD_LEN {
        return Err(format!("新密码至少 {MIN_ADMIN_PASSWORD_LEN} 位"));
    }
    // confirm 为空视为前端未提供二次确认（兼容只有单输入框的调用）
    if !confirm_password.is_empty() && confirm_password != new_password {
        return Err(String::from("两次输入的密码不一致"));
    }
    Ok(())
}

/// 设置管理员密码：摘要写进 `app_system_settings`，之后登录按库里的摘要校验。
#[tauri::command]
pub async fn settings_set_admin_password(
    state: State<'_, Arc<AppState>>,
    args: SetAdminPasswordArgs,
) -> Result<AdminPasswordView, String> {
    state.require_admin(args.admin_token)?;
    validate_new_password(&args.new_password, &args.confirm_password)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let hash = db::hash_password(args.new_password.trim());
    db::save_admin_password_hash(pool, &hash).await?;
    // 审计只记动作，不记密码、不记摘要
    db::audit(
        pool,
        "settings_set_admin_password",
        "设置管理员密码（存数据库）",
        "",
    )
    .await;
    Ok(admin_password_view(true, !state.config().pw.trim().is_empty()))
}

/// 清除数据库里的管理员密码，回退到 `.env` 的 `ADMIN_PASSWORD`。
/// 若 `.env` 也没有密码，则之后无人能登录管理员——调用方需自行确认。
#[tauri::command]
pub async fn settings_clear_admin_password(
    state: State<'_, Arc<AppState>>,
    args: AdminTokenArgs,
) -> Result<AdminPasswordView, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    db::clear_admin_password_hash(pool).await?;
    db::audit(
        pool,
        "settings_clear_admin_password",
        "清除数据库管理员密码（回退到 .env）",
        "",
    )
    .await;
    Ok(admin_password_view(false, !state.config().pw.trim().is_empty()))
}

#[derive(Debug, Deserialize)]
pub struct NamedArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    /// `role` 或 `department`
    pub kind: String,
    pub name: String,
}

pub(crate) fn named_table(kind: &str) -> Result<db::NamedTable, String> {
    match kind {
        "role" => Ok(db::NamedTable::Roles),
        "department" => Ok(db::NamedTable::Departments),
        other => Err(format!("不支持的配置类型: {other}")),
    }
}

/// 新增角色 / 部门。
#[tauri::command]
pub async fn settings_add_named(
    state: State<'_, Arc<AppState>>,
    args: NamedArgs,
) -> Result<(), String> {
    state.require_admin(args.admin_token)?;
    let table = named_table(&args.kind)?;
    let name = args.name.trim();
    if name.is_empty() {
        return Err(String::from("名称不能为空"));
    }
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    db::add_named(pool, table, &name.to_string()).await?;
    db::audit(pool, "settings_add_named", &format!("{} 新增 {}", args.kind, name), "").await;
    crate::commands::gallery::invalidate_cache();
    Ok(())
}

/// 删除角色 / 部门。
#[tauri::command]
pub async fn settings_remove_named(
    state: State<'_, Arc<AppState>>,
    args: NamedArgs,
) -> Result<bool, String> {
    state.require_admin(args.admin_token)?;
    let table = named_table(&args.kind)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let removed = db::remove_named(pool, table, &args.name).await?;
    if removed {
        db::audit(pool, "settings_remove_named", &format!("{} 删除 {}", args.kind, args.name), "").await;
    }
    crate::commands::gallery::invalidate_cache();
    Ok(removed)
}

#[derive(Debug, Deserialize)]
pub struct SaveUserArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    pub id: Option<i64>,
    pub ip: String,
    pub name: String,
    /// 逗号分隔
    pub role: String,
    /// 逗号分隔
    pub department: String,
}

/// 新增 / 编辑用户。
#[tauri::command]
pub async fn settings_save_user(
    state: State<'_, Arc<AppState>>,
    args: SaveUserArgs,
) -> Result<bool, String> {
    state.require_admin(args.admin_token)?;
    let ip = args.ip.trim();
    let name = args.name.trim();
    if ip.is_empty() || name.is_empty() {
        return Err(String::from("内网 IP 与姓名均为必填"));
    }
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let saved = db::save_user(
        pool,
        args.id,
        &ip.to_string(),
        &name.to_string(),
        &args.role.trim().to_string(),
        &args.department.trim().to_string(),
    )
    .await?;
    let verb = if args.id.is_some() { "编辑" } else { "新增" };
    db::audit(
        pool,
        "settings_save_user",
        &format!("{verb}用户 {name}（IP={ip}，角色={}）", args.role.trim()),
        "",
    )
    .await;
    crate::commands::gallery::invalidate_cache();
    Ok(saved)
}

#[derive(Debug, Deserialize)]
pub struct DeleteUserArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    pub id: i64,
}

/// 删除用户。
#[tauri::command]
pub async fn settings_delete_user(
    state: State<'_, Arc<AppState>>,
    args: DeleteUserArgs,
) -> Result<bool, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let deleted = db::delete_user(pool, args.id).await?;
    if deleted {
        db::audit(pool, "settings_delete_user", &format!("删除用户 id={}", args.id), "").await;
    }
    crate::commands::gallery::invalidate_cache();
    Ok(deleted)
}
