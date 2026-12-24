//! 审核反馈、线路通知设置与系统功能开关。
//!
//! 三张表都在首次使用时 `CREATE TABLE IF NOT EXISTS` 自建，所以老库不用先跑迁移。

use serde::{Deserialize, Serialize};
use sqlx::{MySqlPool, Row};

use crate::orders::{feature_enabled, system_setting};

use super::Str;


/// 退回返修意见记录（对应 `mcs_by_takuya_review_feedback`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewFeedback {
    pub file_name: Str,
    pub directory: Str,
    pub reason: Str,
    pub created_at: Str,
}

async fn ensure_review_feedback_table(pool: &MySqlPool) -> Result<(), Str> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS mcs_by_takuya_review_feedback ( \
            id INT AUTO_INCREMENT PRIMARY KEY, \
            work_order_id VARCHAR(20) NOT NULL, \
            file_name VARCHAR(255) NOT NULL, \
            directory VARCHAR(500) NOT NULL, \
            reason TEXT, \
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP, \
            INDEX idx_work_order_id (work_order_id) \
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .execute(pool)
    .await
    .map_err(|err| format!("确保审核反馈表失败: {err}"))?;
    Ok(())
}

/// 查询工单的审核退回意见列表（按创建时间倒序）。
pub async fn get_review_feedback(
    pool: &MySqlPool,
    order_id: &str,
) -> Result<Vec<ReviewFeedback>, Str> {
    ensure_review_feedback_table(pool).await?;
    let rows = sqlx::query(
        "SELECT file_name, directory, COALESCE(reason, '') AS reason, created_at \
         FROM mcs_by_takuya_review_feedback \
         WHERE work_order_id = ? \
         ORDER BY created_at DESC, id DESC",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(|err| format!("查询工单 {order_id} 审核反馈失败: {err}"))?;

    Ok(rows
        .iter()
        .map(|row| {
            let ts = row
                .try_get_unchecked::<Option<chrono::NaiveDateTime>, _>("created_at")
                .ok()
                .flatten()
                .map(|stamp| stamp.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_default();
            ReviewFeedback {
                file_name: row.get::<Option<Str>, _>("file_name").unwrap_or_default(),
                directory: row.get::<Option<Str>, _>("directory").unwrap_or_default(),
                reason: row.get::<Option<Str>, _>("reason").unwrap_or_default(),
                created_at: ts,
            }
        })
        .collect())
}

/// 写入一条退回返修意见（失败仅打日志，避免阻断主流程）。
pub async fn add_review_feedback(
    pool: &MySqlPool,
    order_id: &str,
    file_name: &str,
    directory: &str,
    reason: &str,
) -> Result<(), Str> {
    ensure_review_feedback_table(pool).await?;
    sqlx::query(
        "INSERT INTO mcs_by_takuya_review_feedback \
         (work_order_id, file_name, directory, reason) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(order_id)
    .bind(file_name)
    .bind(directory)
    .bind(reason)
    .execute(pool)
    .await
    .map_err(|err| format!("写入审核反馈失败: {err}"))?;
    Ok(())
}

/// 审核通过或重新上传后清空旧退回意见。
pub async fn delete_review_feedback(pool: &MySqlPool, order_id: &str) -> Result<(), Str> {
    ensure_review_feedback_table(pool).await?;
    sqlx::query("DELETE FROM mcs_by_takuya_review_feedback WHERE work_order_id = ?")
        .bind(order_id)
        .execute(pool)
        .await
        .map_err(|err| format!("清理审核反馈失败: {err}"))?;
    Ok(())
}

/// 将敏感串脱敏为提示串（例如 `abcd****wxyz`），永不暴露完整明文。
pub fn mask_secret_hint(value: &str) -> Option<Str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        Some(String::from("****"))
    } else {
        let prefix: String = chars.iter().take(4).collect();
        let suffix: String = chars.iter().skip(chars.len() - 4).collect();
        Some(format!("{prefix}****{suffix}"))
    }
}

/// 前端展示的产线通知配置（`dingtalk_secret` 仅返回是否已设置及脱敏提示）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineNotificationView {
    pub line_name: Str,
    pub notification_type: Str,
    pub dingtalk_webhook: Str,
    pub dingtalk_secret_set: bool,
    pub dingtalk_secret_hint: Option<Str>,
    pub wechat_work_webhook: Str,
}

async fn ensure_notification_settings_table(pool: &MySqlPool) -> Result<(), Str> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS app_notification_line_settings ( \
            line_name VARCHAR(100) PRIMARY KEY, \
            notification_type VARCHAR(20) NOT NULL DEFAULT 'wechat_work', \
            dingtalk_webhook TEXT, \
            dingtalk_secret VARCHAR(255), \
            wechat_work_webhook TEXT, \
            updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP \
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    )
    .execute(pool)
    .await
    .map_err(|err| format!("确保通知配置表失败: {err}"))?;
    Ok(())
}

/// 读取所有产线的通知配置（Secret 自动脱敏）。
pub async fn get_all_notification_settings(
    pool: &MySqlPool,
) -> Result<Vec<LineNotificationView>, Str> {
    ensure_notification_settings_table(pool).await?;
    let rows = sqlx::query_as::<_, (Str, Str, Option<Str>, Option<Str>, Option<Str>)>(
        "SELECT line_name, notification_type, dingtalk_webhook, dingtalk_secret, wechat_work_webhook \
         FROM app_notification_line_settings ORDER BY line_name",
    )
    .fetch_all(pool)
    .await
    .map_err(|err| format!("读取通知配置失败: {err}"))?;

    Ok(rows
        .into_iter()
        .map(
            |(line_name, notification_type, dingtalk_webhook, dingtalk_secret, wechat_work_webhook)| {
                let secret = dingtalk_secret.unwrap_or_default();
                let hint = mask_secret_hint(&secret);
                LineNotificationView {
                    line_name,
                    notification_type: if notification_type.trim().is_empty() {
                        String::from("wechat_work")
                    } else {
                        notification_type
                    },
                    dingtalk_webhook: dingtalk_webhook.unwrap_or_default(),
                    dingtalk_secret_set: hint.is_some(),
                    dingtalk_secret_hint: hint,
                    wechat_work_webhook: wechat_work_webhook.unwrap_or_default(),
                }
            },
        )
        .collect())
}

/// 保存单条产线的通知配置；`dingtalk_secret` 为 None 或空串时默认保留旧值，仅当 `clear_dingtalk_secret` 为 true 时清空。
pub async fn upsert_notification_setting(
    pool: &MySqlPool,
    line_name: &str,
    notification_type: &str,
    dingtalk_webhook: &str,
    dingtalk_secret: Option<&str>,
    clear_dingtalk_secret: bool,
    wechat_work_webhook: &str,
) -> Result<LineNotificationView, Str> {
    ensure_notification_settings_table(pool).await?;

    let final_secret: Str = if clear_dingtalk_secret {
        Str::new()
    } else if let Some(new_sec) = dingtalk_secret.map(str::trim).filter(|s| !s.is_empty()) {
        new_sec.to_string()
    } else {
        sqlx::query_scalar::<_, Option<Str>>(
            "SELECT dingtalk_secret FROM app_notification_line_settings WHERE line_name = ?",
        )
        .bind(line_name)
        .fetch_optional(pool)
        .await
        .map_err(|err| format!("读取旧钉钉 Secret 失败: {err}"))?
        .flatten()
        .unwrap_or_default()
    };

    sqlx::query(
        "INSERT INTO app_notification_line_settings \
         (line_name, notification_type, dingtalk_webhook, dingtalk_secret, wechat_work_webhook) \
         VALUES (?, ?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE \
           notification_type = VALUES(notification_type), \
           dingtalk_webhook = VALUES(dingtalk_webhook), \
           dingtalk_secret = VALUES(dingtalk_secret), \
           wechat_work_webhook = VALUES(wechat_work_webhook)",
    )
    .bind(line_name)
    .bind(notification_type)
    .bind(dingtalk_webhook)
    .bind(&final_secret)
    .bind(wechat_work_webhook)
    .execute(pool)
    .await
    .map_err(|err| format!("保存通知配置失败: {err}"))?;

    let hint = mask_secret_hint(&final_secret);
    Ok(LineNotificationView {
        line_name: line_name.to_string(),
        notification_type: notification_type.to_string(),
        dingtalk_webhook: dingtalk_webhook.to_string(),
        dingtalk_secret_set: hint.is_some(),
        dingtalk_secret_hint: hint,
        wechat_work_webhook: wechat_work_webhook.to_string(),
    })
}

/// 系统功能开关与配置视图（API Token 仅返回脱敏提示）。
#[derive(Debug, Clone, Serialize, Deserialize)]
// 前端契约结构：字段与 Python 版设置视图一一对应，拆成枚举会改变 JSON 形状
#[allow(clippy::struct_excessive_bools)]
pub struct FeatureSettingsView {
    pub video_review_enabled: bool,
    pub video_post_review_enabled: bool,
    pub art_post_review_enabled: bool,
    pub product_dir_blocked_keywords: Str,
    pub api_token_set: bool,
    pub api_token_hint: Option<Str>,
}

/// 确保系统设置表存在。`pub(crate)` 供 `admin_auth` 复用同一张表。
pub(crate) async fn ensure_system_settings_table(pool: &MySqlPool) -> Result<(), Str> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS app_system_settings ( \
            setting_key VARCHAR(100) PRIMARY KEY, \
            setting_value VARCHAR(1000) NOT NULL DEFAULT '', \
            updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP \
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    )
    .execute(pool)
    .await
    .map_err(|err| format!("确保系统设置表失败: {err}"))?;
    Ok(())
}

async fn set_system_setting(pool: &MySqlPool, key: &str, value: &str) -> Result<(), Str> {
    sqlx::query(
        "INSERT INTO app_system_settings (setting_key, setting_value) \
         VALUES (?, ?) \
         ON DUPLICATE KEY UPDATE setting_value = VALUES(setting_value)",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .map_err(|err| format!("保存系统设置 [{key}] 失败: {err}"))?;
    Ok(())
}

/// 读取系统功能设置（缺失默认全部开启）。
pub async fn get_feature_settings(pool: &MySqlPool) -> Result<FeatureSettingsView, Str> {
    ensure_system_settings_table(pool).await?;
    let video_review_enabled = feature_enabled(pool, "video_review_enabled", "1").await;
    let video_post_review_enabled = feature_enabled(pool, "video_post_review_enabled", "1").await;
    let art_post_review_enabled = feature_enabled(pool, "art_post_review_enabled", "1").await;
    let product_dir_blocked_keywords = system_setting(pool, "product_dir_blocked_keywords").await;
    let raw_token = system_setting(pool, "api_token").await;
    let api_token_hint = mask_secret_hint(&raw_token);

    Ok(FeatureSettingsView {
        video_review_enabled,
        video_post_review_enabled,
        art_post_review_enabled,
        product_dir_blocked_keywords,
        api_token_set: api_token_hint.is_some(),
        api_token_hint,
    })
}

/// 保存工作流开关与成品目录禁止关键字。
pub async fn save_feature_settings(
    pool: &MySqlPool,
    video_review_enabled: bool,
    video_post_review_enabled: bool,
    art_post_review_enabled: bool,
    product_dir_blocked_keywords: &str,
) -> Result<FeatureSettingsView, Str> {
    ensure_system_settings_table(pool).await?;
    set_system_setting(
        pool,
        "video_review_enabled",
        if video_review_enabled { "1" } else { "0" },
    )
    .await?;
    set_system_setting(
        pool,
        "video_post_review_enabled",
        if video_post_review_enabled { "1" } else { "0" },
    )
    .await?;
    set_system_setting(
        pool,
        "art_post_review_enabled",
        if art_post_review_enabled { "1" } else { "0" },
    )
    .await?;
    set_system_setting(
        pool,
        "product_dir_blocked_keywords",
        product_dir_blocked_keywords.trim(),
    )
    .await?;
    get_feature_settings(pool).await
}

/// 保存外部系统 API Token（独立写入，避免开关保存误覆写）。
pub async fn save_api_token(pool: &MySqlPool, api_token: &str) -> Result<FeatureSettingsView, Str> {
    ensure_system_settings_table(pool).await?;
    set_system_setting(pool, "api_token", api_token.trim()).await?;
    get_feature_settings(pool).await
}
