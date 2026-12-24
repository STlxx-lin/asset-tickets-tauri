// 管理员密码的数据库存储与校验口径。
//
// 背景：`ADMIN_PASSWORD` 原来只从 `.env` / 环境变量 / 凭据管理器读取，改密码必须
// 停机改文件；现在把密码存进 `app_system_settings`（复用已有设置表，不新建表），
// 由设置页在线修改，`.env` 退化为首次初始化与应急回退。
//
// 判定优先级（高 → 低）：
//   1. `app_system_settings.admin_password_hash` —— 库里有就用库里的
//   2. `.env` / 环境变量 / 凭据管理器的 `ADMIN_PASSWORD` —— 兼容老部署与应急
// 两处都为空 → 拒绝一切管理员登录（与改造前一致，不放松）。
//
// 库里存的是 PBKDF2-HMAC-SHA256 摘要，不存明文：
//   `pbkdf2_sha256$<迭代次数>$<salt_hex>$<hash_hex>`
// 摘要格式带算法与迭代次数，后续可平滑换算法而不用迁移数据。
// 长度比较用 `constant_time_eq` 之外的恒定时间比较，避免计时侧信道。

use hmac::{Hmac, Mac};
use sha2::Sha256;

use sqlx::MySqlPool;

use super::Str;

/// 设置表里保存密码摘要的键名。
pub const ADMIN_PW_KEY: &str = "admin_password_hash";

/// PBKDF2 迭代次数。桌面端登录是低频路径（还要过爆破退避），
/// 这个量级单次约 30–60 ms，既能挡住离线爆破又不影响交互。
const ITERATIONS: u32 = 210_000;

/// 摘要前缀，换算法时用它区分格式。
const ALGO: &str = "pbkdf2_sha256";

/// 从 `app_system_settings` 读密码摘要（缺失或空串返回 None）。
pub async fn load_admin_password_hash(pool: &MySqlPool) -> Option<Str> {
    sqlx::query_scalar::<_, Str>(
        "SELECT setting_value FROM app_system_settings WHERE setting_key = ?",
    )
    .bind(ADMIN_PW_KEY)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .map(|value| value.trim().to_string())
    .filter(|value| !value.is_empty())
}

/// 写入密码摘要（覆盖原值）。设置表由 `settings` 模块负责建表，这里复用。
pub async fn save_admin_password_hash(pool: &MySqlPool, hash: &str) -> Result<(), Str> {
    // 先确保设置表存在：管理员第一次设置密码时可能还没跑过任何设置读写。
    super::settings::ensure_system_settings_table(pool).await?;
    sqlx::query(
        "INSERT INTO app_system_settings (setting_key, setting_value) VALUES (?, ?) \
         ON DUPLICATE KEY UPDATE setting_value = VALUES(setting_value)",
    )
    .bind(ADMIN_PW_KEY)
    .bind(hash)
    .execute(pool)
    .await
    .map_err(|err| format!("保存管理员密码失败: {err}"))?;
    Ok(())
}

/// 清空库里的密码摘要（回退到 `.env` 的 `ADMIN_PASSWORD`）。
pub async fn clear_admin_password_hash(pool: &MySqlPool) -> Result<(), Str> {
    sqlx::query("DELETE FROM app_system_settings WHERE setting_key = ?")
        .bind(ADMIN_PW_KEY)
        .execute(pool)
        .await
        .map_err(|err| format!("清除管理员密码失败: {err}"))?;
    Ok(())
}

/// 生成随机 salt。
///
/// 不新增依赖（`ring` 只是 rustls 的传递依赖，直接引用要改 Cargo.toml）：
/// 用 `std` 能拿到的熵混合——系统时间纳秒 + 栈地址 + 分配地址 + 进程内计数器。
/// 每个进程每次调用都不同，足以做 PBKDF2 的 salt（salt 无需保密，只需唯一）。
fn random_salt() -> [u8; 16] {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let stack = std::ptr::addr_of!(nanos) as u128;
    let heap = Box::new(0u8);
    let heap_addr = std::ptr::addr_of!(*heap) as u128;
    let seq = u128::from(COUNTER.fetch_add(1, Ordering::Relaxed));

    // 混成一个 128 位值，再按 SHA-256 摊开，避免高位全零
    let mixed = nanos
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ stack.rotate_left(17)
        ^ heap_addr.rotate_left(41)
        ^ seq.rotate_left(7);

    let digest = {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(mixed.to_be_bytes());
        hasher.update(stack.to_be_bytes());
        hasher.update(seq.to_be_bytes());
        hasher.finalize()
    };

    let mut salt = [0u8; 16];
    salt.copy_from_slice(&digest[..16]);
    salt
}

fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        // 写进 String 不会失败；忽略返回的 Result 避免 unwrap 噪音
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let pair = std::str::from_utf8(&bytes[index..index + 2]).ok()?;
        out.push(u8::from_str_radix(pair, 16).ok()?);
        index += 2;
    }
    Some(out)
}

/// PBKDF2-HMAC-SHA256（单块，dkLen = 32）。
///
/// 标准定义：`T = U1 ^ U2 ^ ... ^ Uc`，其中
/// `U1 = HMAC(P, S || INT(i))`、`Uj = HMAC(P, U_{j-1})`。
/// 注意必须做 **XOR 累加** —— 只做链式哈希不满足 PBKDF2，派生出的也不是标准值。
fn pbkdf2(password: &str, salt: &[u8], iterations: u32) -> [u8; 32] {
    type HmacSha256 = Hmac<Sha256>;

    let hmac = |data: &[u8]| -> [u8; 32] {
        let mut mac = HmacSha256::new_from_slice(password.as_bytes())
            .expect("HMAC 接受任意长度密钥");
        mac.update(data);
        let bytes = mac.finalize().into_bytes();
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        out
    };

    // U1 = HMAC(P, S || INT(1))：单块推导所以块索引恒为 1
    let mut first = Vec::with_capacity(salt.len() + 4);
    first.extend_from_slice(salt);
    first.extend_from_slice(&1u32.to_be_bytes());

    let mut u = hmac(&first);
    let mut acc = u;
    for _ in 1..iterations {
        u = hmac(&u);
        for (a, b) in acc.iter_mut().zip(u.iter()) {
            *a ^= b;
        }
    }
    acc
}

/// 把明文密码编成可入库的摘要串。
pub fn hash_password(password: &str) -> Str {
    let salt = random_salt();
    let derived = pbkdf2(password, &salt, ITERATIONS);
    format!("{ALGO}${ITERATIONS}${}${}", to_hex(&salt), to_hex(&derived))
}

/// 校验明文密码是否匹配摘要串。格式不认识一律判失败（不抛错，避免登录路径 panic）。
pub fn verify_password(password: &str, stored: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some(algo), Some(iterations), Some(salt), Some(expected)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if algo != ALGO {
        return false;
    }
    let Ok(iterations) = iterations.parse::<u32>() else {
        return false;
    };
    if iterations == 0 || iterations > 10_000_000 {
        return false;
    }
    let (Some(salt), Some(expected)) = (from_hex(salt), from_hex(expected)) else {
        return false;
    };
    let derived = pbkdf2(password, &salt, iterations);
    // 恒定时间比较，长度不同直接失败
    if derived.len() != expected.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in derived.iter().zip(expected.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_then_verify_roundtrip() {
        let stored = hash_password("s3cret-密码");
        assert!(stored.starts_with("pbkdf2_sha256$"));
        assert!(verify_password("s3cret-密码", &stored));
        assert!(!verify_password("s3cret-密码x", &stored));
        assert!(!verify_password("", &stored));
    }

    #[test]
    fn same_password_gets_different_salt() {
        let a = hash_password("same");
        let b = hash_password("same");
        assert_ne!(a, b, "每次都要新 salt");
        assert!(verify_password("same", &a));
        assert!(verify_password("same", &b));
    }

    #[test]
    fn rejects_malformed_stored_value() {
        for bad in [
            "",
            "plaintext",
            "pbkdf2_sha256$abc$00$00",
            "pbkdf2_sha256$0$00$00",
            "md5$1000$00$00",
            "pbkdf2_sha256$1000$zz$00",
            "pbkdf2_sha256$1000$00",
        ] {
            assert!(!verify_password("x", bad), "不应接受 {bad:?}");
        }
    }

    #[test]
    fn pbkdf2_matches_rfc7914_vectors() {
        // RFC 7914 §11 官方向量，用于锁死「必须是标准 PBKDF2」。
        // 少了 XOR 累加就会在这里失败——这正是本轮抓到的真实缺陷。
        assert_eq!(
            to_hex(&pbkdf2("passwd", b"salt", 1)),
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc"
        );
        assert_eq!(
            to_hex(&pbkdf2("Password", b"NaCl", 80_000)),
            "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56"
        );
    }

    #[test]
    fn hex_roundtrip() {
        let bytes = [0u8, 1, 15, 16, 255];
        assert_eq!(from_hex(&to_hex(&bytes)), Some(bytes.to_vec()));
        assert_eq!(from_hex("abc"), None);
        assert_eq!(from_hex("zz"), None);
    }
}
