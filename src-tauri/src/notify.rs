//! 钉钉 / 企业微信机器人通知，移植 `src/core/notification.py` 的发送部分。
//!
//! 与 Python 版一致：通知失败只记日志，**永远不阻塞办理流程**。
//! 与 Python 版不同：webhook 只允许官方域名（不按解析后 IP 判断，避免代理 fake-ip 误伤），
//! 且不跟随重定向。

use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::fmt::Write as _;

use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::orders::LineNotification;

const DINGTALK_HOST: &str = "oapi.dingtalk.com";
const WECHAT_HOST: &str = "qyapi.weixin.qq.com";
const TIMEOUT: Duration = Duration::from_secs(3);

fn url_is_official(url: &str) -> bool {
    match url::Url::parse(url) {
        Ok(parsed) => {
            parsed.scheme() == "https"
                && matches!(parsed.host_str(), Some(DINGTALK_HOST | WECHAT_HOST))
        }
        Err(_) => false,
    }
}

/// 校验通知 Webhook：仅允许官方域名（`oapi.dingtalk.com` / `qyapi.weixin.qq.com`）的 HTTPS 地址。
pub fn validate_webhook_url(url: &str, kind: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| String::from("Webhook 不是合法的 URL"))?;
    if parsed.scheme() != "https" {
        return Err(String::from("Webhook 必须使用 HTTPS 协议"));
    }
    let expected = match kind {
        "dingtalk" => DINGTALK_HOST,
        "wechat_work" => WECHAT_HOST,
        _ => return Err(String::from("未知的通知通道类型")),
    };
    if parsed.host_str() != Some(expected) {
        return Err(format!("Webhook 仅允许官方域名 {expected}"));
    }
    Ok(())
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// 钉钉加签：`{timestamp}\n{secret}` 做 HMAC-SHA256 → base64 → URL 编码。
pub fn dingtalk_sign(secret: &str, timestamp: i64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key");
    mac.update(format!("{timestamp}\n{secret}").as_bytes());
    let digest = mac.finalize().into_bytes();
    let encoded = base64::engine::general_purpose::STANDARD.encode(digest);
    urlencoding(&encoded)
}

/// 与 Python `urllib.parse.quote_plus` 等价的表单编码（空格转 `%20` 时也已足够）。
fn urlencoding(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 3);
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            other => {
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

async fn post_webhook(url: &str, body: &serde_json::Value, label: &str) {
    if !url_is_official(url) {
        log::warn!("{label} - 已拒绝非官方域名 webhook");
        return;
    }
    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            log::warn!("{label} - 创建客户端失败: {err}");
            return;
        }
    };
    match client.post(url).json(body).send().await {
        Ok(response) if response.status().is_success() => {
            log::info!("{label} - 已发送");
        }
        Ok(response) => log::warn!("{label} - 状态码 {}", response.status()),
        Err(err) => log::warn!("{label} - 发送失败: {err}"),
    }
}

async fn send_dingtalk(config: &LineNotification, title: &str, text: &str, department: &str) {
    if config.dingtalk_webhook.is_empty() {
        log::info!("钉钉推送已跳过 - 产线: {department}, 原因: 未配置Webhook");
        return;
    }
    let mut url = config.dingtalk_webhook.clone();
    if !config.dingtalk_secret.is_empty() {
        let timestamp = now_millis();
        let sign = dingtalk_sign(&config.dingtalk_secret, timestamp);
        url = format!("{url}&timestamp={timestamp}&sign={sign}");
    }
    let body = serde_json::json!({
        "msgtype": "markdown",
        "markdown": { "title": title, "text": text }
    });
    post_webhook(&url, &body, &format!("钉钉推送 - 产线: {department}")).await;
}

async fn send_wechat(config: &LineNotification, title: &str, text: &str, department: &str) {
    if config.wechat_work_webhook.is_empty() {
        log::info!("企业微信推送已跳过 - 产线: {department}, 原因: 未配置Webhook");
        return;
    }
    let body = serde_json::json!({
        "msgtype": "markdown",
        "markdown": { "content": format!("{title}\n\n{text}") }
    });
    post_webhook(
        &config.wechat_work_webhook,
        &body,
        &format!("企业微信推送 - 产线: {department}"),
    )
    .await;
}

/// 统一通知入口：按产线配置路由到钉钉 / 企业微信 / 两者。
/// `config` 为该产线的通知设置；`None` 表示该产线未配置任何机器人（直接跳过）。
pub async fn send(title: &str, text: &str, department: Option<&str>, config: Option<&LineNotification>) {
    let Some(config) = config else {
        log::info!("通知已跳过 - 产线 {} 未配置机器人", department.unwrap_or("default"));
        return;
    };
    let department = department.unwrap_or("default");
    match config.notification_type.as_str() {
        "dingtalk" => send_dingtalk(config, title, text, department).await,
        "wechat_work" => send_wechat(config, title, text, department).await,
        "both" => {
            send_dingtalk(config, title, text, department).await;
            send_wechat(config, title, text, department).await;
        }
        other => log::info!("通知已跳过 - 产线 {department} 通知类型为 {other:?}"),
    }
}

async fn post_webhook_checked(
    url: &str,
    body: &serde_json::Value,
    label: &str,
) -> Result<String, String> {
    if !url_is_official(url) {
        return Err(format!("{label}: 非官方域名或非 HTTPS Webhook"));
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
        .map_err(|err| format!("{label}: 创建 HTTP 客户端失败: {err}"))?;
    let response = client
        .post(url)
        .json(body)
        .send()
        .await
        .map_err(|err| format!("{label}: 请求发送失败: {err}"))?;
    if !response.status().is_success() {
        return Err(format!("{label}: HTTP {}", response.status()));
    }
    let text = response.text().await.unwrap_or_default();
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
        if let Some(code) = json.get("errcode").and_then(serde_json::Value::as_i64) {
            if code != 0 {
                let msg = json
                    .get("errmsg")
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知错误");
                return Err(format!("{label}: 接口返回错误 ({code}) {msg}"));
            }
        }
    }
    Ok(format!("{label} 发送成功"))
}

/// 管理员手动触发「发送测试通知」：明确校验并回传每个启用的通道结果。
pub async fn send_test(config: &LineNotification, department: &str) -> Result<String, String> {
    let title = "物料工单系统 · 通知配置测试";
    let body_text = format!(
        "### 测试通知\n- 产线：{department}\n- 状态：Webhook 连接正常\n- 时间：{}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    );
    let mut results = Vec::new();

    if matches!(config.notification_type.as_str(), "dingtalk" | "both") {
        let raw = config.dingtalk_webhook.trim();
        if raw.is_empty() {
            return Err(String::from("钉钉 Webhook 不能为空"));
        }
        validate_webhook_url(raw, "dingtalk")?;
        let mut url = raw.to_string();
        if !config.dingtalk_secret.trim().is_empty() {
            let timestamp = now_millis();
            let sign = dingtalk_sign(config.dingtalk_secret.trim(), timestamp);
            url = format!("{url}&timestamp={timestamp}&sign={sign}");
        }
        let body = serde_json::json!({
            "msgtype": "markdown",
            "markdown": { "title": title, "text": body_text }
        });
        results.push(post_webhook_checked(&url, &body, "钉钉").await?);
    }

    if matches!(config.notification_type.as_str(), "wechat_work" | "both") {
        let raw = config.wechat_work_webhook.trim();
        if raw.is_empty() {
            return Err(String::from("企业微信 Webhook 不能为空"));
        }
        validate_webhook_url(raw, "wechat_work")?;
        let body = serde_json::json!({
            "msgtype": "markdown",
            "markdown": { "content": format!("{title}\n\n{body_text}") }
        });
        results.push(post_webhook_checked(raw, &body, "企业微信").await?);
    }

    if results.is_empty() {
        return Err(format!(
            "不支持的通知类型：{}",
            config.notification_type
        ));
    }
    Ok(results.join("；"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_official_webhook_hosts_are_allowed() {
        assert!(url_is_official(
            "https://oapi.dingtalk.com/robot/send?access_token=x"
        ));
        assert!(url_is_official(
            "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=x"
        ));
        assert!(!url_is_official("http://oapi.dingtalk.com/robot/send"));
        assert!(!url_is_official(
            "https://oapi.dingtalk.com.evil.com/robot/send"
        ));
        assert!(!url_is_official("https://127.0.0.1/hook"));
    }

    #[test]
    fn dingtalk_signature_is_stable_and_encoded() {
        let sign = dingtalk_sign("SECtest", 1_700_000_000_000);
        // base64(padding) 里的 + / = 必须被百分号编码
        assert!(!sign.contains('+') && !sign.contains('/') && !sign.contains('='));
        assert!(!sign.is_empty());
        assert_eq!(sign, dingtalk_sign("SECtest", 1_700_000_000_000));
        assert_ne!(sign, dingtalk_sign("SECtest", 1_700_000_000_001));
    }

    #[test]
    fn validate_webhook_url_enforces_https_and_official_domain() {
        assert!(validate_webhook_url("", "dingtalk").is_ok());
        assert!(validate_webhook_url(
            "https://oapi.dingtalk.com/robot/send?access_token=abc",
            "dingtalk"
        )
        .is_ok());
        assert!(validate_webhook_url(
            "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=abc",
            "wechat_work"
        )
        .is_ok());
        assert!(validate_webhook_url(
            "http://oapi.dingtalk.com/robot/send?access_token=abc",
            "dingtalk"
        )
        .is_err());
        assert!(validate_webhook_url(
            "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=abc",
            "dingtalk"
        )
        .is_err());
        assert!(validate_webhook_url("https://evil.example.com/hook", "wechat_work").is_err());
    }
}
