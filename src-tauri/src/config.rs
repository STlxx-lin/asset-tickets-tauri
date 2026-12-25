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
pub const APP_VERSION: &str = "v2.4.2";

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
/// 默认库名 / 账号：cs1（与 Python 版 `config.DB_SWITCH = 'db2'` 对齐）。
/// 运行期由 `AppConfig::load` 按 `DB_SWITCH` 决定；这两个常量供测试与文档核对。
#[allow(dead_code)]
pub const DB_NAME: &str = "cs1";
#[allow(dead_code)]
pub const DB_USER: &str = "cs1";

/// 默认启用的数据库：与 Python 版 `config.DB_SWITCH = 'db2'` 对齐（db2 = cs1 = 测试库）。
/// 可用 `.env` 的 `DB_SWITCH` 覆盖（'db1' = `mcs_by_takuya` 生产库，'db2' = cs1 测试库）。
/// 默认落在测试库，是为了让「装上就点」不会直接写生产数据。
pub const DB_SWITCH: &str = "db2";

/// 一个可切换的数据库目标：库名、账号、密码所在的环境变量键名。
///
/// `switch` 是持久化用的稳定标识（写进 `.env` 的 `DB_SWITCH`），`label` 是给人看的名字。
/// 目前只有两个目标，但用结构体而不是 if/else，新增库时不用改判定逻辑。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DbTarget {
    pub switch: &'static str,
    pub name: &'static str,
    pub user: &'static str,
    pub pw_key: &'static str,
    pub label: &'static str,
    /// 是否生产库。前端据此在选择生产库时给出显式警告，
    /// 后端也可以据此决定写操作是否需要二次确认——不让「误切生产」全凭人眼看标签。
    pub prod: bool,
}

/// 全部可切换的数据库。顺序即前端下拉的展示顺序：
/// 第一项 = 测试库（`cs1`），第二项 = 生产库（`mcs_by_takuya`）。
///
/// 两个库结构相同，但用途不同：测试库随便折腾、生产库是真数据。
/// 标签即用户看到的唯一提示，所以这里刻意把「测试 / 生产」写进 label，
/// 不写成「当前生产线 / 旧库」那种会看错的措辞（有测试锁住这一点）。
pub const DB_TARGETS: [DbTarget; 2] = [
    DbTarget {
        switch: "db2",
        name: "cs1",
        user: "cs1",
        pw_key: "DB2_PASSWORD",
        label: "cs1（测试库）",
        prod: false,
    },
    DbTarget {
        switch: "db1",
        name: "mcs_by_takuya",
        user: "mcs_by_takuya",
        pw_key: "DB1_PASSWORD",
        label: "mcs_by_takuya（生产库）",
        prod: true,
    },
];

impl DbTarget {
    /// 按 switch 标识查找；未知标识返回 None（调用方决定回退到默认库）。
    pub fn find(switch: &str) -> Option<Self> {
        DB_TARGETS.iter().copied().find(|t| t.switch == switch)
    }

    /// 默认库（`DB_SWITCH` 常量指向的那个）。
    pub fn default_target() -> Self {
        Self::find(DB_SWITCH).unwrap_or(DB_TARGETS[0])
    }
}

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
    /// 当前库的 switch 标识（`db1` / `db2`），用于持久化与状态回参。
    pub db_switch: String,
    /// 实际命中的 `.env` 路径（仅用于诊断，不打印任何值）。
    pub env_source: Option<PathBuf>,
}

impl AppConfig {
    pub fn load() -> Self {
        Self::load_with_target(None)
    }

    /// 载入配置；`override_switch` 为 Some 时用它代替 `DB_SWITCH` 环境变量/默认值。
    /// 切换数据库时由 `commands::database` 传入目标 switch 重建配置，其余键照常读取。
    pub fn load_with_target(override_switch: Option<&str>) -> Self {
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
        // 数据库选库：显式指定 > DB_SWITCH 环境变量 > .env 里的 DB_SWITCH > 编译期默认（db2 = cs1）
        let switch = override_switch
            .map(str::to_string)
            .or_else(|| {
                std::env::var("DB_SWITCH")
                    .ok()
                    .filter(|v| DbTarget::find(v).is_some())
            })
            .or_else(|| {
                env_values
                    .get("DB_SWITCH")
                    .filter(|v| DbTarget::find(v).is_some())
                    .cloned()
            })
            .unwrap_or_else(|| DB_SWITCH.to_string());
        let target = DbTarget::find(&switch).unwrap_or_else(DbTarget::default_target);
        Self {
            db_pw: get(target.pw_key),
            db_pw_key: target.pw_key.to_string(),
            pw: get("ADMIN_PASSWORD"),
            api_token: get("API_TOKEN"),
            // 地址与端口允许从 .env 覆盖（安装包不再带 .env，首次启动由配置页写入）。
            db_host: {
                let host = get("DB_HOST");
                if host.trim().is_empty() {
                    DB_HOST.to_string()
                } else {
                    host.trim().to_string()
                }
            },
            db_port: get("DB_PORT").trim().parse().ok().unwrap_or(DB_PORT),
            db_name: target.name.to_string(),
            db_user: target.user.to_string(),
            db_switch: target.switch.to_string(),
            env_source,
        }
    }

    /// 换到另一个库：保留主机/端口/管理员密码/Token，只替换库名、账号、密码与 switch。
    pub fn switched_to(&self, switch: &str) -> Option<Self> {
        let target = DbTarget::find(switch)?;
        let mut next = self.clone();
        next.db_pw = read_secret(target.pw_key);
        next.db_pw_key = target.pw_key.to_string();
        next.db_name = target.name.to_string();
        next.db_user = target.user.to_string();
        next.db_switch = target.switch.to_string();
        Some(next)
    }

    /// 当前连的是不是生产库。启动页标签与切换提示都用它，避免各处自己比字符串。
    pub fn is_prod_db(&self) -> bool {
        DbTarget::find(&self.db_switch).is_some_and(|t| t.prod)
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

/// 读一个密钥：环境变量 > 凭据管理器 > `.env`。
///
/// 与 `AppConfig::load_with_target` 内的 `get` 同序，抽出来是为了让 `switched_to`
/// 在同一进程内切库时也能拿到最新值（不依赖启动时的那份 `.env` 快照）。
fn read_secret(key: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| credential_get(key))
        .or_else(|| locate_env().0.get(key).cloned())
        .unwrap_or_default()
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

/// 读配置文件文本：可能是明文、DPAPI 密文（`WMSENC1:`）或内置密钥密文（`WMSENC2:`），这里自动解码。
///
/// 解不开（换用户 / 换机器 / 被篡改）时返回错误，由调用方决定跳过还是报错——
/// 绝不把密文当明文解析，那会得到一份「看起来配了、其实全空」的配置。
fn read_env_text(path: &Path) -> Result<String, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|err| format!("读取配置失败（{}）：{err}", path.display()))?;
    crate::secret::decode(&raw).map_err(|err| format!("{}（{}）", err, path.display()))
}

fn locate_env() -> (HashMap<String, String>, Option<PathBuf>) {
    for path in candidate_paths() {
        if !path.is_file() {
            continue;
        }
        match read_env_text(&path) {
            Ok(text) => return (parse_env_text(&text), Some(path)),
            Err(err) => log::warn!("{err}，跳过这份配置"),
        }
    }
    (HashMap::new(), None)
}

/// 解析 `KEY=VALUE`：跳过空行与 `#` 注释，去掉包裹引号，忽略不含 `=` 的行。
/// 读一个 `.env` 文件（自动解密）并解析成键值表。
///
/// 生产路径走 `locate_env`（要区分「解不开」与「没配」）；这个函数只给测试与
/// 一次性读取用，读不到/解不开时返回空表。
#[allow(dead_code)]
pub fn parse_env_file(path: &Path) -> HashMap<String, String> {
    read_env_text(path)
        .map(|text| parse_env_text(&text))
        .unwrap_or_default()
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

/// 读一个普通设置项：环境变量 > 凭据管理器 > `.env`；空值视为未配置。
pub fn setting(key: &str) -> Option<String> {
    let value = read_secret(key);
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// 用户级配置落点：`%APPDATA%/素材工单系统/.env`。
///
/// 安装包不再带 `.env`，首次启动由配置页写这里：per-user 安装后 exe 目录可能写不进去，
/// 而用户目录既可写，又不会被后续更新覆盖。
pub fn user_env_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|appdata| Path::new(&appdata).join("素材工单系统").join(".env"))
}

/// 写配置时用哪个文件：已有 `.env` 就地改写（尊重运维原来的落点），否则写到用户目录。
pub fn effective_env_path() -> Option<PathBuf> {
    locate_env().1.or_else(user_env_path)
}

/// 把若干键写进 `.env`：命中的键就地替换，其余行（含注释）原样保留，缺的键追加到末尾。
///
/// 值里带换行或双引号时直接拒绝：`parse_env_text` 只剥外层引号、不做转义，
/// 写进去也读不回来，与其埋一个「改了不生效」的坑，不如当场报错。
pub fn write_env_values(path: &Path, updates: &[(String, String)]) -> Result<(), String> {
    // 旧内容可能是密文：先解密再合并，否则会把密文整段当成「其它行」原样留着。
    let existing = read_env_text(path).unwrap_or_default();
    let mut written: Vec<bool> = vec![false; updates.len()];
    let mut lines: Vec<String> = Vec::new();
    for line in existing.lines() {
        let trimmed = line.trim();
        let hit = updates.iter().enumerate().find(|(_, (key, _))| {
            trimmed
                .split_once('=')
                .is_some_and(|(name, _)| name.trim() == key.as_str())
        });
        match hit {
            Some((index, (key, value))) => {
                lines.push(format!("{key}={}", format_env_value(value)?));
                written[index] = true;
            }
            None => lines.push(line.to_string()),
        }
    }
    for (index, (key, value)) in updates.iter().enumerate() {
        if !written[index] {
            lines.push(format!("{key}={}", format_env_value(value)?));
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("创建配置目录失败（{}）：{err}", parent.display()))?;
    }
    // 落盘一律加密（Windows DPAPI）；平台不支持时才写明文，并在日志里说明。
    let payload = if let Some(cipher) = crate::secret::protect(&text) {
        cipher
    } else {
        log::warn!("当前平台不支持 DPAPI，配置以明文保存（{}）", path.display());
        text
    };
    std::fs::write(path, payload)
        .map_err(|err| format!("写入配置失败（{}）：{err}", path.display()))
}

/// `.env` 的值：首尾带空格时用双引号包住（读回来不会被 trim 掉），其余原样写。
fn format_env_value(value: &str) -> Result<String, String> {
    if value.contains(['\n', '\r', '"']) {
        return Err(String::from("配置值不能包含换行或双引号"));
    }
    if value.is_empty() || value.trim() != value {
        Ok(format!("\"{value}\""))
    } else {
        Ok(value.to_string())
    }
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

    /// 下拉框第一项必须是测试库、第二项是生产库，且标签里写清「测试 / 生产」。
    /// 两个库结构相同、只差数据，标签看错的代价是直接改生产数据，所以用测试钉住。
    #[test]
    fn targets_are_ordered_test_then_prod() {
        let test = DB_TARGETS[0];
        let prod = DB_TARGETS[1];
        assert_eq!(test.name, "cs1");
        assert_eq!(test.switch, DB_SWITCH);
        assert!(!test.prod, "cs1 是测试库，不能标成生产");
        assert!(test.label.contains("测试"), "测试库标签要写明用途：{}", test.label);

        assert_eq!(prod.name, "mcs_by_takuya");
        assert!(prod.prod, "mcs_by_takuya 是生产库");
        assert!(prod.label.contains("生产"), "生产库标签要写明用途：{}", prod.label);
    }

    /// 生产库的密码键不能和测试库串（切库时只换这一个键）。
    #[test]
    fn each_target_reads_its_own_password_key() {
        let keys: Vec<&str> = DB_TARGETS.iter().map(|t| t.pw_key).collect();
        assert_eq!(keys, vec!["DB2_PASSWORD", "DB1_PASSWORD"]);
    }

    #[test]
    fn percent_encodes_credentials() {
        assert_eq!(percent_encode("a@b:c/d"), "a%40b%3Ac%2Fd");
        assert_eq!(percent_encode("simple-Pass_1.~"), "simple-Pass_1.~");
    }

    /// 写配置：命中的键就地替换，其余行（含注释）原样保留，缺的键追加到末尾。
    #[test]
    fn writes_env_values_in_place_and_appends_missing() {
        let path = std::env::temp_dir().join(format!("wms-env-test-{}.env", std::process::id()));
        std::fs::write(&path, "# 注释要留着
DB_HOST=old
DB2_PASSWORD=old-pw
").unwrap();
        let updates = vec![
            (String::from("DB_HOST"), String::from("192.168.0.54")),
            (String::from("ADMIN_PASSWORD"), String::from("new-pw")),
        ];
        write_env_values(&path, &updates).expect("写入应成功");
        // 落盘是密文：必须经解密读取（明文平台下 read_env_text 就是原文）
        let text = read_env_text(&path).expect("应能读回配置");
        assert!(text.contains("# 注释要留着"), "注释不能被抹掉：{text}");
        assert!(text.contains("DB_HOST=192.168.0.54"), "已有键应就地替换：{text}");
        assert!(!text.contains("DB_HOST=old"), "旧值不能残留：{text}");
        assert!(text.contains("DB2_PASSWORD=old-pw"), "没提到的键不能动：{text}");
        assert!(text.contains("ADMIN_PASSWORD=new-pw"), "缺的键应追加：{text}");
        let _ = std::fs::remove_file(&path);
    }

    /// 首尾带空格的值要加引号，否则读回来会被 trim 掉（密码里的空格是密码的一部分）。
    #[test]
    fn quotes_values_with_surrounding_spaces() {
        let path = std::env::temp_dir().join(format!("wms-env-quote-{}.env", std::process::id()));
        let updates = vec![(String::from("DB2_PASSWORD"), String::from(" pw "))];
        write_env_values(&path, &updates).expect("写入应成功");
        let parsed = parse_env_file(&path);
        assert_eq!(parsed.get("DB2_PASSWORD").map(String::as_str), Some(" pw "));
        let _ = std::fs::remove_file(&path);
    }

    /// 带换行或双引号的值直接拒绝：读不回来的值写进去只会变成一个查不出的坑。
    #[test]
    fn rejects_values_that_cannot_round_trip() {
        let path = std::env::temp_dir().join(format!("wms-env-bad-{}.env", std::process::id()));
        let updates = vec![(String::from("DB2_PASSWORD"), String::from("a\"b"))];
        assert!(write_env_values(&path, &updates).is_err());
        let updates = vec![(String::from("DB2_PASSWORD"), String::from("a
b"))];
        assert!(write_env_values(&path, &updates).is_err());
        let _ = std::fs::remove_file(&path);
    }

    /// 落盘文件里不能出现明文口令：这是「.env 必须加密」的硬性要求。
    #[test]
    fn written_file_never_contains_plaintext_secrets() {
        let path = std::env::temp_dir().join(format!("wms-env-secret-{}.env", std::process::id()));
        let updates = vec![(String::from("DB2_PASSWORD"), String::from("sup3r-secret-value"))];
        write_env_values(&path, &updates).expect("写入应成功");
        let raw = std::fs::read_to_string(&path).unwrap();
        if crate::secret::is_encrypted(&raw) {
            assert!(
                !raw.contains("sup3r-secret-value"),
                "加密落盘的文件里不能出现明文口令：{raw}"
            );
        }
        // 无论加不加密，读回来都必须拿到原值（自动解密）
        let parsed = parse_env_file(&path);
        assert_eq!(
            parsed.get("DB2_PASSWORD").map(String::as_str),
            Some("sup3r-secret-value")
        );
        let _ = std::fs::remove_file(&path);
    }

    /// 加密文件再写：旧密文要先解密再合并，不能把密文整段当普通行留着。
    #[test]
    fn rewrites_merge_into_existing_content() {
        let path = std::env::temp_dir().join(format!("wms-env-merge-{}.env", std::process::id()));
        write_env_values(
            &path,
            &[
                (String::from("DB_HOST"), String::from("192.168.0.54")),
                (String::from("DB2_PASSWORD"), String::from("old-pw")),
            ],
        )
        .expect("首次写入应成功");
        write_env_values(&path, &[(String::from("DB2_PASSWORD"), String::from("new-pw"))])
            .expect("二次写入应成功");
        let parsed = parse_env_file(&path);
        assert_eq!(parsed.get("DB2_PASSWORD").map(String::as_str), Some("new-pw"));
        assert_eq!(parsed.get("DB_HOST").map(String::as_str), Some("192.168.0.54"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn constant_time_eq_behaves_like_equality() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
    }
}
