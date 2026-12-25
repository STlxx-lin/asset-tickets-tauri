//! 配置文本的两种加密形态与统一解码入口。
//!
//! ## `WMSENC1:` —— 本机落盘（DPAPI）
//!
//! 配置页写进本机的 `.env` 用 Windows DPAPI 加密：密钥由系统按「当前用户 + 本机」派生，
//! 不落盘、不需要应用自己管；再加一段应用专属附加熵。**换用户或换机器解不开**，
//! 所以它只能本机用，不能拿来分发给别的设备。
//!
//! ## `WMSENC2:` —— 内网分发（内置密钥）
//!
//! 内网配置地址可以返回这种格式：AES-256-GCM，密钥固定写在应用里，**所有设备都能解**，
//! 设备侧零操作。代价是密钥随安装包与仓库公开——它防的是抓包、代理日志、缓存、误传这类
//! 被动泄密，拿到安装包或仓库的人能解出来。要更强就改用口令派生密钥。
//!
//! ## 统一入口
//!
//! [`decode`] 按标记自动分派：明文原样返回，`WMSENC1:` 走 DPAPI，`WMSENC2:` 走内置密钥。
//! 本机读文件、拉内网配置都走它，所以三种来源对上层没有区别。

/// 本机落盘格式标记（DPAPI）。
const MARKER: &str = "WMSENC1:";
/// 内网分发格式标记（内置密钥）。
const SHARED_MARKER: &str = "WMSENC2:";
/// DPAPI 附加熵：与应用绑定，密文被别的程序拷走也解不开。
const ENTROPY: &[u8] = b"wms-config-v1";

/// 内置密钥（32 字节，hex）。**公开在仓库里**：只防被动泄密，不防拿到安装包的人。
/// 换密钥后，旧的分发文件会解不开——需要重新生成并替换配置地址上的文件。
const SHARED_KEY_HEX: &str = "15b180f7a63d9ea22ef82e257f30fef00bb95d9bba0188a2fcf45d63272a06ac";

/// AES-GCM 的 nonce 长度（字节）。
const SHARED_NONCE_LEN: usize = 12;

/// 文本是否是我们写出的加密配置（两种格式都算）。
pub fn is_encrypted(text: &str) -> bool {
    let head = text.trim_start();
    head.starts_with(MARKER) || head.starts_with(SHARED_MARKER)
}

/// 本机落盘加密：成功返回 `WMSENC1:` 密文；当前平台不支持 DPAPI 时返回 `None`。
pub fn protect(plain: &str) -> Option<String> {
    imp::protect(plain).ok()
}

/// 统一解码：明文原样返回；`WMSENC1:` 走 DPAPI；`WMSENC2:` 走内置密钥。
///
/// 解不开时返回错误，调用方按「配置不可用」处理——绝不把密文当明文解析。
pub fn decode(text: &str) -> Result<String, String> {
    let head = text.trim_start();
    if head.starts_with(MARKER) {
        return imp::decode(text);
    }
    if head.starts_with(SHARED_MARKER) {
        return shared::decode(text);
    }
    Ok(text.to_string())
}

/// 用内置密钥加密（生成 `WMSENC2:` 文本）。运维侧用 `scripts/encrypt-env-shared.mjs` 产出，
/// 这里保留一份给测试与自检用，两边密钥必须一致。
#[allow(dead_code)]
pub fn protect_shared(plain: &str) -> Result<String, String> {
    shared::protect(plain)
}

mod shared {
    use base64::Engine as _;
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
    use ring::rand::{SecureRandom, SystemRandom};

    use super::{SHARED_KEY_HEX, SHARED_MARKER, SHARED_NONCE_LEN};

    fn key() -> Result<LessSafeKey, String> {
        let bytes = hex_decode(SHARED_KEY_HEX)?;
        let unbound = UnboundKey::new(&AES_256_GCM, &bytes)
            .map_err(|_| String::from("内置密钥长度不对（应为 32 字节）"))?;
        Ok(LessSafeKey::new(unbound))
    }

    fn hex_decode(hex: &str) -> Result<Vec<u8>, String> {
        if !hex.len().is_multiple_of(2) {
            return Err(String::from("内置密钥不是合法的 hex"));
        }
        (0..hex.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&hex[i..i + 2], 16).map_err(|err| format!("内置密钥不是合法的 hex：{err}"))
            })
            .collect()
    }

    #[allow(dead_code)]
    pub fn protect(plain: &str) -> Result<String, String> {
        let key = key()?;
        let mut nonce_bytes = [0u8; SHARED_NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce_bytes)
            .map_err(|_| String::from("生成随机 nonce 失败"))?;
        let nonce = Nonce::assume_unique_for_key(nonce_bytes);

        let mut buf = plain.as_bytes().to_vec();
        let tag = key
            .seal_in_place_separate_tag(nonce, Aad::empty(), &mut buf)
            .map_err(|_| String::from("加密失败"))?;

        // 格式：nonce(12) || ciphertext || tag(16)
        let mut out = Vec::with_capacity(SHARED_NONCE_LEN + buf.len() + tag.as_ref().len());
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&buf);
        out.extend_from_slice(tag.as_ref());
        Ok(format!(
            "{SHARED_MARKER}{}",
            base64::engine::general_purpose::STANDARD.encode(out)
        ))
    }

    pub fn decode(text: &str) -> Result<String, String> {
        let encoded = text
            .trim_start()
            .strip_prefix(SHARED_MARKER)
            .ok_or_else(|| String::from("不是内置密钥加密的配置"))?
            .trim();
        let raw = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|err| format!("加密配置格式不对（base64 解码失败）：{err}"))?;
        if raw.len() <= SHARED_NONCE_LEN + 16 {
            return Err(String::from("加密配置内容过短"));
        }
        let (nonce_bytes, rest) = raw.split_at(SHARED_NONCE_LEN);
        let mut nonce_arr = [0u8; SHARED_NONCE_LEN];
        nonce_arr.copy_from_slice(nonce_bytes);

        let key = key()?;
        let mut buf = rest.to_vec();
        // open_in_place 校验通过后把明文写回 buf 开头，返回明文切片
        let plain = key
            .open_in_place(Nonce::assume_unique_for_key(nonce_arr), Aad::empty(), &mut buf)
            .map_err(|_| String::from("解密失败：内容被篡改，或不是用当前内置密钥加密的"))?;
        String::from_utf8(plain.to_vec()).map_err(|err| format!("解密结果不是合法文本：{err}"))
    }
}

#[cfg(windows)]
mod imp {
    use base64::Engine as _;

    use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    use super::{ENTROPY, MARKER};

    /// 把字节切片包成 DPAPI 需要的 BLOB。
    fn blob_of(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(data.len()).unwrap_or(u32::MAX),
            pbData: data.as_ptr().cast_mut(),
        }
    }

    /// 把 DPAPI 吐出来的 BLOB 拷成 Vec 并释放系统内存。
    fn take_blob(blob: &CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if blob.pbData.is_null() || blob.cbData == 0 {
            return Vec::new();
        }
        // SAFETY: DPAPI 成功时保证 pbData 指向 cbData 字节的有效缓冲，用完必须 LocalFree。
        let bytes = unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize) }.to_vec();
        unsafe { LocalFree(blob.pbData.cast()) };
        bytes
    }

    pub fn protect(plain: &str) -> Result<String, String> {
        let data = plain.as_bytes();
        let input = blob_of(data);
        let entropy = blob_of(ENTROPY);
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: 指针全部来自上面仍然存活的 blob；output 由系统分配，take_blob 里释放。
        let ok = unsafe {
            CryptProtectData(
                &raw const input,
                std::ptr::null(),
                &raw const entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut output,
            )
        };
        if ok == 0 {
            // SAFETY: GetLastError 无前置条件。
            return Err(format!("DPAPI 加密失败（系统错误码 {}）", unsafe {
                GetLastError()
            }));
        }
        let bytes = take_blob(&output);
        Ok(format!(
            "{MARKER}{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    }

    pub fn decode(text: &str) -> Result<String, String> {
        let encoded = text
            .trim_start()
            .strip_prefix(MARKER)
            .ok_or_else(|| String::from("不是加密配置"))?
            .trim();
        let data = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|err| format!("加密配置格式不对（base64 解码失败）：{err}"))?;
        let input = blob_of(&data);
        let entropy = blob_of(ENTROPY);
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: 同 protect；ppszdatadescr 传空表示不需要描述串。
        let ok = unsafe {
            CryptUnprotectData(
                &raw const input,
                std::ptr::null_mut(),
                &raw const entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut output,
            )
        };
        if ok == 0 {
            // SAFETY: GetLastError 无前置条件。
            return Err(format!(
                "解密失败（系统错误码 {}）：这份配置可能是在别的用户/机器上加密的",
                unsafe { GetLastError() }
            ));
        }
        let bytes = take_blob(&output);
        String::from_utf8(bytes).map_err(|err| format!("解密结果不是合法文本：{err}"))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::MARKER;

    pub fn protect(_plain: &str) -> Result<String, String> {
        // 没有 DPAPI：不加密。调用方会写明文并记一条日志。
        Err(String::from("当前平台不支持 DPAPI，配置将以明文保存"))
    }

    pub fn decode(text: &str) -> Result<String, String> {
        if text.trim_start().starts_with(MARKER) {
            return Err(String::from(
                "这份配置是在 Windows 上用 DPAPI 加密的，当前平台无法解密",
            ));
        }
        Ok(text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 内置密钥格式：往返一致、密文里没有明文口令、篡改后解不开。
    #[test]
    fn shared_key_round_trip() {
        let plain = "DB2_PASSWORD=sup3r-secret\nADMIN_PASSWORD=admin-pw\n";
        let cipher = protect_shared(plain).expect("应能加密");
        assert!(cipher.starts_with(SHARED_MARKER), "应带 WMSENC2 标记：{cipher}");
        assert!(is_encrypted(&cipher));
        assert!(
            !cipher.contains("sup3r-secret") && !cipher.contains("admin-pw"),
            "密文里不能出现明文口令"
        );
        assert_eq!(decode(&cipher).expect("应能解密"), plain);
    }

    /// 每次加密的 nonce 不同：同一份明文两次密文不一样。
    #[test]
    fn shared_key_uses_fresh_nonce() {
        let a = protect_shared("K=V").expect("应能加密");
        let b = protect_shared("K=V").expect("应能加密");
        assert_ne!(a, b, "两次加密不应产出相同密文");
    }

    #[test]
    fn shared_key_rejects_tampered_ciphertext() {
        let cipher = protect_shared("DB2_PASSWORD=pw\n").expect("应能加密");
        let mut broken = cipher.clone();
        let at = cipher.len() - 6;
        let replacement = if cipher.as_bytes()[at] == b'A' { 'B' } else { 'A' };
        broken.replace_range(at..=at, &replacement.to_string());
        assert!(decode(&broken).is_err(), "被篡改的密文必须解不开");
    }

    #[test]
    fn plain_text_passes_through() {
        let plain = "DB2_PASSWORD=pw\n# 注释\n";
        assert!(!is_encrypted(plain));
        assert_eq!(decode(plain).expect("明文应原样返回"), plain);
    }

    #[test]
    fn detects_marker_even_with_leading_whitespace() {
        assert!(is_encrypted("  \nWMSENC1:AAAA"));
        assert!(!is_encrypted("DB_HOST=1"));
    }

    /// 加密落盘后文件里不能再出现明文口令——这是「必须加密」的硬性要求。
    #[cfg(windows)]
    #[test]
    fn round_trip_and_no_plaintext_on_disk() {
        let plain = "DB2_PASSWORD=sup3r-secret\nADMIN_PASSWORD=admin-pw\n";
        let Some(cipher) = protect(plain) else {
            panic!("Windows 上应能加密");
        };
        assert!(is_encrypted(&cipher), "密文应带标记：{cipher}");
        assert!(
            !cipher.contains("sup3r-secret") && !cipher.contains("admin-pw"),
            "密文里不能出现明文口令：{cipher}"
        );
        assert_eq!(decode(&cipher).expect("应能解密"), plain);
    }

    #[cfg(windows)]
    #[test]
    fn tampered_ciphertext_is_rejected() {
        let Some(cipher) = protect("DB2_PASSWORD=pw\n") else {
            panic!("Windows 上应能加密");
        };
        // 改掉密文中间几个字符：DPAPI 的完整性校验应当拒绝
        let mut broken = cipher.clone();
        let at = cipher.len() - 8;
        let replacement = if cipher.as_bytes()[at] == b'A' { 'B' } else { 'A' };
        broken.replace_range(at..=at, &replacement.to_string());
        assert!(decode(&broken).is_err(), "被篡改的密文必须解不开");
    }
}
