//! 配置加载：对齐 `src/core/config.py` 的 `.env` 查找顺序与数据库常量。
//!
//! 查找顺序（先命中者胜）：
//!   1. 可执行文件所在目录（打包后 `.env` 与 exe 同目录）
//!   2. macOS `Contents/Resources`
//!   3. 用户配置目录 `%APPDATA%/素材工单系统/`（per-user 安装后 exe 目录写不进去时的落点）
//!   4. 编译期 desktop/ 目录（开发期 `.env.example` 指引进制）
//!   5. 编译期仓库根（开发期）
//!   6. 当前工作目录
//!
//! 环境变量优先于 `.env` 文件（与 Python 版一致）。

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Tauri 版独立版本线（v2.x，高于 Python 老版 v1.x，共用同一张版本表时不会被误判过期）。
/// 发布新 Tauri 版时同步升这里 + package.json + tauri.conf.json + Cargo.toml。
pub const APP_VERSION: &str = "v2.1.0";

/// 默认角色：唯一来源，与 `database.DEFAULT_ROLES` 保持一致。
pub const DEFAULT_ROLES: [&str; 9] = [
    "采购",
    "摄影",
    "美工",
    "剪辑",
    "运营",
    "销售",
    "视频审核",
    "视频后期审核",
    "美工后期审批",
];

pub const DB_HOST: &str = "192.168.0.54";
pub const DB_PORT: u16 = 3306;
/// 当前库名 / 账号：cs1（与 Python 版 `config.DB_SWITCH = 'db2'` 对齐）。
/// 运行期由 `AppConfig::load` 按 `DB_SWITCH` 决定；这两个常量供测试与文档核对。
#[allow(dead_code)]
pub const DB_NAME: &str = "cs1";
#[allow(dead_code)]
pub const DB_USER: &str = "cs1";

/// 当前启用的数据库：与 Python 版 `config.DB_SWITCH = 'db2'` 对齐（db2 = cs1）。
/// 可用 `.env` 的 `DB_SWITCH` 覆盖（'db1' = `mcs_by_takuya`，'db2' = cs1）。
pub const DB_SWITCH: &str = "db2";

#[derive(Debug, Clone)]
pub struct AppConfig {
    /// 当前库的密码：db2 取 `DB2_PASSWORD`，db1 取 `DB1_PASSWORD`；为空时连接必然失败，启动页会显示明确的原因。
    pub db_pw: String,
    /// 读取密码所用的环境变量键名，用于启动页提示应检查哪一项。
    pub db_pw_key: String,
    /// 管理员登录密码，来自 `.env` 的 `ADMIN_PASSWORD`；为空时拒绝一切管理员登录。
    pub pw: String,
    /// 外部工单系统 API Token（`API_TOKEN`）。本期只读不推送，保留读取以对齐配置面；
    /// 下一期迁移推送时由 `status_sync` 等价层使用。
    #[allow(dead_code)]
    pub api_token: String,
    pub db_host: String,
    pub db_port: u16,
    pub db_name: String,
    pub db_user: String,
    /// 实际命中的 `.env` 路径（仅用于诊断，不打印任何值）。
    pub env_source: Option<PathBuf>,
}

impl AppConfig {
    pub fn load() -> Self {
        let (env_values, env_source) = locate_env();
        // 取值顺序：环境变量 > Windows 凭据管理器（DPAPI）> .env 文件。
        // 运维可用 `wms secrets set ADMIN_PASSWORD xxx`（见 scripts/secrets.ps1）把密钥
        // 写进凭据管理器，.env 里就不再需要明文。
        let get = |key: &str| -> String {
            std::env::var(key)
                .ok()
                .filter(|v| !v.is_empty())
                .or_else(|| credential_get(key))
                .or_else(|| env_values.get(key).cloned())
                .unwrap_or_default()
        };
        // 数据库选库：DB_SWITCH 环境变量 > 编译期默认（db2 = cs1）
        let switch = std::env::var("DB_SWITCH")
            .ok()
            .filter(|v| v == "db1" || v == "db2")
            .unwrap_or_else(|| DB_SWITCH.to_string());
        let (db_name, db_user, db_pw_key) = if switch == "db1" {
            ("mcs_by_takuya", "mcs_by_takuya", "DB1_PASSWORD")
        } else {
            ("cs1", "cs1", "DB2_PASSWORD")
        };
        Self {
            db_pw: get(db_pw_key),
            db_pw_key: db_pw_key.to_string(),
            pw: get("ADMIN_PASSWORD"),
            api_token: get("API_TOKEN"),
            // 仅允许通过 DB_HOST/DB_PORT 覆盖（联调测试库用），默认仍是内网地址。
            db_host: std::env::var("DB_HOST")
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| DB_HOST.to_string()),
            db_port: std::env::var("DB_PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(DB_PORT),
            db_name: db_name.to_string(),
            db_user: db_user.to_string(),
            env_source,
        }
    }

    /// 生成 sqlx 连接串。密码里的特殊字符需要百分号编码。
    pub fn database_url(&self) -> String {
        format!(
            "mysql://{}:{}@{}:{}/{}?charset=utf8mb4",
            self.db_user,
            percent_encode(&self.db_pw),
            self.db_host,
            self.db_port,
            self.db_name
        )
    }
}

/// RFC 3986 的用户信息编码：只保留 unreserved 字符，其余全部 %XX。
fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char);
            }
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

/// 从 Windows 凭据管理器读密钥（target 名 `wms/<KEY>`）。
/// 任何失败（未登记、非 Windows、服务不可用）都返回 None，静默回退到 .env。
fn credential_get(key: &str) -> Option<String> {
    let entry = keyring::Entry::new(&format!("wms/{key}"), "wms").ok()?;
    entry.get_password().ok().filter(|v| !v.is_empty())
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join(".env"));
            if let Some(contents) = dir.parent() {
                paths.push(contents.join("Resources").join(".env"));
            }
        }
    }
    // 用户配置目录：per-user 安装到 %LOCALAPPDATA%\Programs 后，exe 同目录普通用户写不进去，
    // 运维可把 .env 放到 %APPDATA%\素材工单系统\.env 集中管理。
    if let Some(appdata) = std::env::var_os("APPDATA") {
        paths.push(Path::new(&appdata).join("素材工单系统").join(".env"));
    }
    // 编译期：desktop/src-tauri/ -> desktop/ -> 仓库根；desktop/.env 与 .env.example 指引一致
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    if let Some(desktop_dir) = manifest_dir.parent() {
        paths.push(desktop_dir.join(".env"));
        if let Some(project_root) = desktop_dir.parent() {
            paths.push(project_root.join(".env"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        paths.push(cwd.join(".env"));
    }
    paths
}

fn locate_env() -> (HashMap<String, String>, Option<PathBuf>) {
    for path in candidate_paths() {
        if path.is_file() {
            return (parse_env_file(&path), Some(path));
        }
    }
    (HashMap::new(), None)
}

/// 解析 `KEY=VALUE`：跳过空行与 `#` 注释，去掉包裹引号，忽略不含 `=` 的行。
pub fn parse_env_file(path: &Path) -> HashMap<String, String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    parse_env_text(&text)
}

pub fn parse_env_text(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let mut value = value.trim();
        if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            value = &value[1..value.len() - 1];
        }
        map.insert(key.to_string(), value.to_string());
    }
    map
}

/// 定时安全比较，等价于 Python 的 `hmac.compare_digest`。
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_with_comments_quotes_and_blanks() {
        let text = "# comment\n\nDB1_PASSWORD=\"p@ss=word\"\nADMIN_PASSWORD='abc'\nNOEQUALS\nAPI_TOKEN= \n";
        let map = parse_env_text(text);
        assert_eq!(map.get("DB1_PASSWORD").map(String::as_str), Some("p@ss=word"));
        assert_eq!(map.get("ADMIN_PASSWORD").map(String::as_str), Some("abc"));
        assert_eq!(map.get("API_TOKEN").map(String::as_str), Some(""));
        assert!(!map.contains_key("NOEQUALS"));
    }

    #[test]
    fn default_switch_points_to_cs1() {
        assert_eq!(DB_SWITCH, "db2");
        assert_eq!(DB_NAME, "cs1");
        assert_eq!(DB_USER, "cs1");
    }

    #[test]
    fn percent_encodes_credentials() {
        assert_eq!(percent_encode("a@b:c/d"), "a%40b%3Ac%2Fd");
        assert_eq!(percent_encode("simple-Pass_1.~"), "simple-Pass_1.~");
    }

    #[test]
    fn constant_time_eq_behaves_like_equality() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
    }
}
