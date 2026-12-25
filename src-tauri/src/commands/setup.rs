//! 关键配置页：安装包不再带 `.env`，数据库地址 / 端口 / 选库 / 密码 / 管理员密码 / Token
//! 都由这里写进本机配置文件。
//!
//! 两条路：
//!   - `setup_fetch`：只填一个内网配置地址，把那里的 `.env` 文本拉回来写进本机（首选）。
//!   - `setup_save`：手动逐项填（配置地址拉不到时的兜底）。
//!
//! 写完只做「能不能连上」的探测，**不改进程内状态**：生效方式是重启（`app_restart`），
//! 让配置加载、连接池、媒体服务器都走同一条启动路径，不会出现半新半旧的组合。
//!
//! 只回「有没有配置 / 收到哪些键」，绝不回配置值本身——密码写进去之后就不再出 Rust 侧。

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use url::Url;

use crate::config::{self, AppConfig, DbTarget, DB_TARGETS};
use crate::db;

/// 允许从配置地址拉回来写进本机 `.env` 的键。
///
/// 白名单而不是「原样全写」：远端返回什么就往本机配置里塞什么，等于把本机配置面交给对方，
/// 只认这几个键，其余一律忽略。
const FETCHABLE_KEYS: [&str; 8] = [
    "DB_HOST",
    "DB_PORT",
    "DB_SWITCH",
    "DB1_PASSWORD",
    "DB2_PASSWORD",
    "ADMIN_PASSWORD",
    "API_TOKEN",
    "WMS_CONFIG_URL",
];

/// 拉配置的超时：内网地址应该秒回，10 秒还连不上就是地址错了。
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// 一个可填密码的库（配置页渲染用，不含任何密码值）。
#[derive(Debug, Serialize)]
pub struct SetupTargetView {
    /// 稳定标识，保存时回传这个值。
    pub switch: String,
    pub label: String,
    pub name: String,
    pub user: String,
    /// 是否生产库：前端据此给出显式警告。
    pub prod: bool,
    /// 该库密码对应的 `.env` 键名（`DB1_PASSWORD` / `DB2_PASSWORD`）。
    pub pw_key: String,
    pub password_configured: bool,
}

/// 配置页初始状态。
///
/// 四个 bool 是四件互不相关的事（缺不缺配置、文件在不在、两个密钥各配没配），
/// 硬塞成枚举只会让前端多一层映射，所以这里显式放行 clippy 的「布尔过多」。
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Serialize)]
pub struct SetupStatus {
    /// 当前库没有密码时为 true：启动页直接进配置页，不让用户先撞一次连接失败。
    pub needs_setup: bool,
    /// 缺哪些关键项（给人看的文案）。
    pub missing: Vec<String>,
    /// 配置会写到哪个文件（已有 `.env` 就地改写，否则落到用户目录）。
    pub env_path: String,
    pub env_exists: bool,
    /// 本机配置文件是否已加密（明文 .env 为 false，配置页保存后变 true）。
    pub env_encrypted: bool,
    pub db_host: String,
    pub db_port: u16,
    pub db_switch: String,
    pub admin_password_set: bool,
    pub api_token_set: bool,
    /// 上次用过的配置地址（`WMS_CONFIG_URL`），配置页直接带出来，不用重敲。
    pub config_url: Option<String>,
    pub targets: Vec<SetupTargetView>,
}

/// 读当前配置面（每次都重新读文件，写完保存后立刻能看到新状态）。
#[tauri::command]
pub fn setup_status() -> SetupStatus {
    let cfg = AppConfig::load();
    let path = config::effective_env_path();
    let targets = DB_TARGETS
        .iter()
        .map(|target| SetupTargetView {
            switch: target.switch.to_string(),
            label: target.label.to_string(),
            name: target.name.to_string(),
            user: target.user.to_string(),
            prod: target.prod,
            pw_key: target.pw_key.to_string(),
            password_configured: config::setting(target.pw_key).is_some(),
        })
        .collect();

    let mut missing = Vec::new();
    if cfg.db_pw.trim().is_empty() {
        missing.push(format!("数据库密码（{}）", cfg.db_pw_key));
    }
    if cfg.pw.trim().is_empty() {
        missing.push(String::from("管理员密码（ADMIN_PASSWORD）"));
    }

    SetupStatus {
        needs_setup: cfg.db_pw.trim().is_empty(),
        missing,
        env_path: path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        env_exists: path.as_ref().is_some_and(|p| p.is_file()),
        env_encrypted: path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .is_some_and(|raw| crate::secret::is_encrypted(&raw)),
        db_host: cfg.db_host,
        db_port: cfg.db_port,
        db_switch: cfg.db_switch,
        admin_password_set: !cfg.pw.trim().is_empty(),
        api_token_set: !cfg.api_token.trim().is_empty(),
        config_url: config::setting("WMS_CONFIG_URL"),
        targets,
    }
}

/// 保存请求。密码类字段为 `None` 或空串时表示「保持原样」——
/// 配置页不回显旧值，留空就是不改。
#[derive(Debug, Deserialize)]
pub struct SetupArgs {
    pub db_host: String,
    pub db_port: u16,
    pub db_switch: String,
    #[serde(default)]
    pub db1_password: Option<String>,
    #[serde(default)]
    pub db2_password: Option<String>,
    #[serde(default)]
    pub admin_password: Option<String>,
    #[serde(default)]
    pub api_token: Option<String>,
}

/// 保存结果。`ok=false` 时配置**已经写进去了**，只是数据库连不上：
/// 前端据此提示「保存成功但连不上」并让用户改完再重启。
#[derive(Debug, Serialize)]
pub struct SetupOutcome {
    pub ok: bool,
    pub message: String,
    pub env_path: String,
    pub connect_error: Option<String>,
    /// 本次写进了哪些键（只有键名，没有值）。手动保存时为空。
    pub received: Vec<String>,
}

/// 探测配置能不能连上库（连接 + 必需表齐全）。
async fn probe(cfg: &AppConfig) -> Result<(), String> {
    let pool = db::connect(&cfg.database_url()).await?;
    let missing = db::missing_required_tables(&pool).await?;
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("缺少必需表：{}", missing.join("、")))
    }
}

/// 写完配置后的统一收尾：读回配置、缺密码就报缺、能连就探测。
///
/// 手动保存与拉取配置共用这一段，两条路的成功/失败口径必须一致。
async fn finish(env_path: String, received: Vec<String>) -> SetupOutcome {
    let cfg = AppConfig::load();
    if cfg.db_pw.trim().is_empty() {
        return SetupOutcome {
            ok: false,
            message: format!(
                "配置已写入 {env_path}，但当前库 {} 还没有密码",
                cfg.db_name
            ),
            env_path,
            connect_error: Some(format!("未配置数据库密码（{}）", cfg.db_pw_key)),
            received,
        };
    }
    match probe(&cfg).await {
        Ok(()) => SetupOutcome {
            ok: true,
            message: format!("配置已写入 {env_path}，数据库连接正常"),
            env_path,
            connect_error: None,
            received,
        },
        Err(err) => SetupOutcome {
            ok: false,
            message: format!("配置已写入 {env_path}，但数据库连不上"),
            env_path,
            connect_error: Some(err),
            received,
        },
    }
}

/// 写配置并探测连接。不动进程内状态，重启后生效。
#[tauri::command]
pub async fn setup_save(args: SetupArgs) -> Result<SetupOutcome, String> {
    let host = args.db_host.trim();
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(String::from("数据库地址不能为空，也不能包含空格"));
    }
    if args.db_port == 0 {
        return Err(String::from("数据库端口无效"));
    }
    let switch = args.db_switch.trim();
    if DbTarget::find(switch).is_none() {
        return Err(format!("不支持的数据库：{switch}"));
    }

    let Some(path) = config::effective_env_path() else {
        return Err(String::from("无法确定配置路径（缺少 APPDATA 环境变量）"));
    };

    let mut updates: Vec<(String, String)> = vec![
        (String::from("DB_HOST"), host.to_string()),
        (String::from("DB_PORT"), args.db_port.to_string()),
        (String::from("DB_SWITCH"), switch.to_string()),
    ];
    // 密钥原样写入（不 trim）：密码里的空格是密码的一部分。
    for (key, value) in [
        ("DB1_PASSWORD", args.db1_password),
        ("DB2_PASSWORD", args.db2_password),
        ("ADMIN_PASSWORD", args.admin_password),
        ("API_TOKEN", args.api_token),
    ] {
        if let Some(value) = value {
            if !value.is_empty() {
                updates.push((key.to_string(), value));
            }
        }
    }
    config::write_env_values(&path, &updates)?;

    let env_path = path.display().to_string();
    Ok(finish(env_path, Vec::new()).await)
}

/// 拉取请求：只给一个内网配置地址。
#[derive(Debug, Deserialize)]
pub struct SetupFetchArgs {
    pub url: String,
}

/// 从配置地址拉 `.env` 文本回来，写进本机配置并探测连接。
///
/// 约定：地址返回的是 `.env` 文本（`KEY=VALUE`，可带 `#` 注释），
/// 与本机 `.env` 同一格式——运维把现成的 `.env` 挂到内网 web 上就行，不用再维护第二套格式。
///
/// 只认 [`FETCHABLE_KEYS`] 里的键，其余忽略；值原样写入，不回显给前端。
/// 传输是内网明文 http：安全性靠网络隔离，见 README 第十节。
#[tauri::command]
pub async fn setup_fetch(args: SetupFetchArgs) -> Result<SetupOutcome, String> {
    let raw = args.url.trim();
    if raw.is_empty() || raw.contains(char::is_whitespace) {
        return Err(String::from("配置地址不能为空，也不能包含空格"));
    }
    let parsed = Url::parse(raw).map_err(|err| format!("配置地址无效：{err}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(String::from("配置地址必须是 http 或 https"));
    }
    if parsed.host_str().is_none() {
        return Err(String::from("配置地址缺少主机名"));
    }

    let client = reqwest::Client::builder()
        .timeout(FETCH_TIMEOUT)
        .build()
        .map_err(|err| format!("初始化请求失败：{err}"))?;
    let response = client
        .get(parsed.clone())
        .send()
        .await
        .map_err(|err| format!("拉取配置失败（{raw}）：{err}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("配置地址返回 HTTP {}（{raw}）", status.as_u16()));
    }
    let body = response
        .text()
        .await
        .map_err(|err| format!("读取配置内容失败：{err}"))?;

    // 配置地址可以返回明文 .env，也可以返回加密文件（内置密钥 WMSENC2 / 本机 DPAPI WMSENC1）：
    // 统一走 decode 解码后再解析，设备侧不需要区分。
    let decoded = crate::secret::decode(&body)
        .map_err(|err| format!("配置地址返回的内容解不开：{err}"))?;
    let fetched = config::parse_env_text(&decoded);
    let mut updates = collect_fetchable(&fetched)?;
    let received: Vec<String> = updates.iter().map(|(key, _)| key.clone()).collect();
    // 记住地址：下次打开配置页直接带出来，换机器也不用重敲。
    if !updates.iter().any(|(key, _)| key == "WMS_CONFIG_URL") {
        updates.push((String::from("WMS_CONFIG_URL"), raw.to_string()));
    }

    let Some(path) = config::effective_env_path() else {
        return Err(String::from("无法确定配置路径（缺少 APPDATA 环境变量）"));
    };
    config::write_env_values(&path, &updates)?;

    // 只记主机与键名：日志里不出现任何值。
    log::info!(
        "已从配置地址 {} 拉取配置，写入 {} 个键：{}",
        parsed.host_str().unwrap_or("?"),
        received.len(),
        received.join(",")
    );

    let env_path = path.display().to_string();
    Ok(finish(env_path, received).await)
}

/// 从拉回来的文本里挑出允许写入的键，并逐个校验值。
///
/// 抽成纯函数是为了能脱离网络单测：这段决定了「远端能往本机配置里写什么」，
/// 值得用测试钉死。
fn collect_fetchable(
    fetched: &std::collections::HashMap<String, String>,
) -> Result<Vec<(String, String)>, String> {
    let mut updates: Vec<(String, String)> = Vec::new();
    for key in FETCHABLE_KEYS {
        let Some(value) = fetched.get(key).filter(|value| !value.is_empty()) else {
            continue;
        };
        // 值写进去之前先验一遍：写错的总比不写更难查。
        if key == "DB_SWITCH" && DbTarget::find(value).is_none() {
            return Err(format!("配置里的 DB_SWITCH={value} 不是已知数据库"));
        }
        if key == "DB_PORT" && value.parse::<u16>().is_err() {
            return Err(format!("配置里的 DB_PORT={value} 不是有效端口"));
        }
        updates.push((key.to_string(), value.clone()));
    }
    if updates.is_empty() {
        return Err(String::from(
            "配置地址返回的内容里没有可用配置项（需要 .env 文本格式的 KEY=VALUE）",
        ));
    }
    Ok(updates)
}

/// 重启应用让新配置生效。`AppHandle::restart` 不会返回。
///
/// `AppHandle` 按值接收是 Tauri 命令的约定（与 `State` 一样），不是这里的选择。
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn app_restart(app: AppHandle) {
    log::info!("配置变更，重启应用");
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fetched(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// 白名单之外的键一律不写：远端不该能往本机 `.env` 里塞任意内容。
    #[test]
    fn only_whitelisted_keys_are_taken() {
        let remote = fetched(&[
            ("DB_HOST", "192.168.0.54"),
            ("DB2_PASSWORD", "pw2"),
            ("ADMIN_PASSWORD", "admin"),
            ("PATH", r"C:\evil"),
            ("SOMETHING_ELSE", "x"),
        ]);
        let updates = collect_fetchable(&remote).expect("应能挑出可写键");
        let keys: Vec<&str> = updates.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, vec!["DB_HOST", "DB2_PASSWORD", "ADMIN_PASSWORD"]);
        assert!(!keys.contains(&"PATH"), "白名单外的键不能写进本机配置");
    }

    /// 空值等于没给：写一个空密码进去只会让启动页报「未配置密码」，不如直接跳过。
    #[test]
    fn empty_values_are_skipped() {
        let remote = fetched(&[("DB_HOST", ""), ("DB2_PASSWORD", "pw2")]);
        let updates = collect_fetchable(&remote).expect("应能挑出可写键");
        assert_eq!(updates, vec![(String::from("DB2_PASSWORD"), String::from("pw2"))]);
    }

    #[test]
    fn unknown_db_switch_is_rejected() {
        let remote = fetched(&[("DB_SWITCH", "db9")]);
        let err = collect_fetchable(&remote).expect_err("未知库标识必须报错");
        assert!(err.contains("DB_SWITCH"), "错误文案要指明是哪一项：{err}");
    }

    #[test]
    fn bad_port_is_rejected() {
        let remote = fetched(&[("DB_PORT", "not-a-port")]);
        let err = collect_fetchable(&remote).expect_err("非法端口必须报错");
        assert!(err.contains("DB_PORT"), "错误文案要指明是哪一项：{err}");
    }

    #[test]
    fn text_without_known_keys_is_an_error() {
        let remote = fetched(&[("HELLO", "world")]);
        let err = collect_fetchable(&remote).expect_err("没有可用键必须报错");
        assert!(err.contains("KEY=VALUE"), "错误文案要说明期望格式：{err}");
    }
}
