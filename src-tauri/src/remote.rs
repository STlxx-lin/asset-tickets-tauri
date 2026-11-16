//! 外部工单系统同步，移植 `src/core/api_manager.py` 的 update 部分。
//!
//! 安全边界（与 Python 版一致，且更严格）：
//!   - 只允许 http/https 且主机必须在白名单内，主机名写死为 IP 字面量，不做 DNS 解析；
//!   - 跟随重定向直接拒绝；
//!   - 所有调用带超时，失败回调由调用方负责本地回滚。

use std::time::Duration;
use std::fmt::Write as _;

/// 外部工单系统只允许访问这一个内网主机。
pub const ALLOWED_HOST: &str = "192.168.0.54";
const BASE_URL: &str = "http://192.168.0.54:13000";
const TABLE_PATH: &str = "/api/t_d5n8vtsnrwv:update";
const CREATE_PATH: &str = "/api/t_d5n8vtsnrwv:create";
const TIMEOUT: Duration = Duration::from_secs(10);

/// 一次同步的结果。`Ok(())` 表示外部系统已接受；`Err(原因)` 表示需要回滚本地。
pub type SyncResult = Result<(), String>;

fn url_is_allowed(url: &str) -> bool {
    match url::Url::parse(url) {
        Ok(parsed) => {
            matches!(parsed.scheme(), "http" | "https")
                && parsed.host_str() == Some(ALLOWED_HOST)
                && parsed.fragment().is_none()
        }
        Err(_) => false,
    }
}

fn build_url(order_id: &str) -> String {
    format!("{BASE_URL}{TABLE_PATH}?filterByTk={}", encode(order_id))
}

/// 最小百分号编码：只保留 RFC 3986 的非保留字符。
fn encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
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

async fn post_json(url: &str, token: &str, body: &serde_json::Value) -> SyncResult {
    if !url_is_allowed(url) {
        return Err(String::from("API 地址不在允许列表，已拒绝请求"));
    }
    if token.is_empty() {
        return Err(String::from(
            "API Token 未配置（数据库 api_token 或环境变量 API_TOKEN）",
        ));
    }
    let client = reqwest::Client::builder()
        // 外部系统不应重定向；跟随会绕过白名单校验
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
        .map_err(|err| format!("创建 API 客户端失败: {err}"))?;

    let response = client
        .post(url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(body)
        .send()
        .await
        .map_err(|err| format!("请求外部工单系统失败: {err}"))?;

    if response.status() == reqwest::StatusCode::OK {
        return Ok(());
    }
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let excerpt: String = text.chars().take(300).collect();
    Err(format!("状态码{status}, 响应内容{excerpt}"))
}

/// 同步工单状态到外部系统（字段 `f_utqw1679w43`）。
pub async fn update_status(order_id: &str, status: &str, token: &str) -> SyncResult {
    let mut body = serde_json::Map::new();
    body.insert("f_utqw1679w43".into(), serde_json::Value::from(status));
    post_json(
        &build_url(order_id),
        token,
        &serde_json::Value::Object(body),
    )
    .await
    .map_err(|err| format!("API更新工单{order_id}状态为{status}失败: {err}"))
}

/// 新建工单时推送到外部系统的字段（对齐 `api_manager.create_work_order` 的 payload）。
#[derive(Debug, Clone, Default)]
pub struct CreatePayload {
    pub id: String,
    pub model: String,
    pub name: String,
    pub requester: String,
    pub status: String,
    pub project_type: String,
    pub project_content: String,
}

/// 创建工单：与 update 同一白名单主机、同样禁重定向。
pub async fn create_order(payload: &CreatePayload, token: &str) -> SyncResult {
    let url = format!("{BASE_URL}{CREATE_PATH}");
    let now = chrono::Local::now().timestamp();
    let body = serde_json::json!({
        "id": payload.id,
        "f_emd69kip4gk": payload.model,
        "f_ifa9xxyrmft": payload.name,
        "f_jxzzjg7egqm": payload.requester,
        "f_utqw1679w43": payload.status,
        "f_iis2qlzmmko": now,
        "f_ay6dm3j0pfz": payload.project_type,
        "f_a9q7rpf5paj": payload.project_content,
    });
    post_json(&url, token, &body)
        .await
        .map_err(|err| format!("创建工单{}失败: {err}", payload.id))
}

/// 同步工单时间到外部系统（时间字段码来自 `orders::TIME_FIELD_CODES`）。
pub async fn update_time(
    order_id: &str,
    api_code: &str,
    unix_seconds: i64,
    token: &str,
) -> SyncResult {
    let mut body = serde_json::Map::new();
    body.insert(api_code.to_string(), serde_json::Value::from(unix_seconds));
    post_json(
        &build_url(order_id),
        token,
        &serde_json::Value::Object(body),
    )
    .await
    .map_err(|err| format!("API更新工单{order_id}时间({api_code})失败: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whitelisted_host_and_scheme_are_allowed() {
        assert!(url_is_allowed(
            "http://192.168.0.54:13000/api/t_d5n8vtsnrwv:update"
        ));
        assert!(!url_is_allowed("http://10.0.0.1:13000/api/x"));
        assert!(!url_is_allowed("http://192.168.0.54.evil.com/api/x"));
        assert!(!url_is_allowed("file:///etc/passwd"));
        assert!(!url_is_allowed("ftp://192.168.0.54/x"));
        assert!(!url_is_allowed("not a url"));
    }

    #[test]
    fn order_id_is_percent_encoded() {
        assert_eq!(encode("1001"), "1001");
        assert_eq!(encode("1 001"), "1%20001");
        assert_eq!(encode("a&b=c"), "a%26b%3Dc");
        let url = build_url("工单 1");
        assert!(url.contains("filterByTk=%E5%B7%A5%E5%8D%95%201"));
    }

    #[tokio::test]
    async fn non_whitelisted_url_is_rejected_without_network() {
        let err = post_json("http://127.0.0.1:1/x", "t", &serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(err.contains("不在允许列表"));
    }
}
