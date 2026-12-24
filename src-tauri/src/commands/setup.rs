//! 关键配置页：安装包不再带 `.env`，数据库地址 / 端口 / 选库 / 密码 / 管理员密码 / Token
//! 都由这里写进本机配置文件。
//!
//! 写完只做「能不能连上」的探测，**不改进程内状态**：生效方式是重启（`app_restart`），
//! 让配置加载、连接池、媒体服务器都走同一条启动路径，不会出现半新半旧的组合。
//!
//! 只回「有没有配置」，绝不回配置值本身——密码写进去之后就不再出 Rust 侧。

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::config::{self, AppConfig, DbTarget, DB_TARGETS};
use crate::db;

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
    pub db_host: String,
    pub db_port: u16,
    pub db_switch: String,
    pub admin_password_set: bool,
    pub api_token_set: bool,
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
        db_host: cfg.db_host,
        db_port: cfg.db_port,
        db_switch: cfg.db_switch,
        admin_password_set: !cfg.pw.trim().is_empty(),
        api_token_set: !cfg.api_token.trim().is_empty(),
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
    let cfg = AppConfig::load();
    if cfg.db_pw.trim().is_empty() {
        return Ok(SetupOutcome {
            ok: false,
            message: format!(
                "配置已写入 {env_path}，但当前库 {} 还没有密码",
                cfg.db_name
            ),
            env_path,
            connect_error: Some(format!("未配置数据库密码（{}）", cfg.db_pw_key)),
        });
    }

    match probe(&cfg).await {
        Ok(()) => Ok(SetupOutcome {
            ok: true,
            message: format!("配置已写入 {env_path}，数据库连接正常"),
            env_path,
            connect_error: None,
        }),
        Err(err) => Ok(SetupOutcome {
            ok: false,
            message: format!("配置已写入 {env_path}，但数据库连不上"),
            env_path,
            connect_error: Some(err),
        }),
    }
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
