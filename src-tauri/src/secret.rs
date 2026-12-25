//! 本机配置文件（`.env`）的加密落盘与自动解密。
//!
//! 落盘格式：`WMSENC1:<base64(DPAPI 密文)>`；读取时看到标记就自动解密，没标记（明文
//! `.env`）原样使用——开发期与运维手工放的明文文件继续可用。
//!
//! Windows 用 DPAPI：密钥由系统按「当前用户 + 本机」派生，不落盘、不需要应用自己管，
//! 换用户或换机器都解不开。再加一段应用专属的附加熵，别的程序即使拿到密文也解不开。
//!
//! 其它平台没有 DPAPI：[`protect`] 返回 `None`，调用方写明文（读取两端都兼容），
//! 日志里会说明当前平台未加密。

/// 密文标记：文件以它开头就按加密处理。
const MARKER: &str = "WMSENC1:";

/// 附加熵：与应用绑定，密文被别的程序拷走也解不开。
const ENTROPY: &[u8] = b"wms-config-v1";

/// 文本是否是我们写出的加密配置。
pub fn is_encrypted(text: &str) -> bool {
    text.trim_start().starts_with(MARKER)
}

/// 加密：成功返回带标记的密文文本；当前平台不支持时返回 `None`（调用方写明文）。
pub fn protect(plain: &str) -> Option<String> {
    imp::protect(plain).ok()
}

/// 解密：明文原样返回；带标记的密文解成明文；解不开返回错误（调用方按「配置不可用」处理）。
pub fn unprotect(text: &str) -> Result<String, String> {
    if !is_encrypted(text) {
        return Ok(text.to_string());
    }
    imp::unprotect(text)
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

    pub fn unprotect(text: &str) -> Result<String, String> {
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

    pub fn unprotect(text: &str) -> Result<String, String> {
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

    #[test]
    fn plain_text_passes_through() {
        let plain = "DB2_PASSWORD=pw\n# 注释\n";
        assert!(!is_encrypted(plain));
        assert_eq!(unprotect(plain).expect("明文应原样返回"), plain);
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
        assert_eq!(unprotect(&cipher).expect("应能解密"), plain);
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
        assert!(unprotect(&broken).is_err(), "被篡改的密文必须解不开");
    }
}
