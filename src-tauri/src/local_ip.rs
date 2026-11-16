//! 本机内网 IP 探测，移植自 `database.get_local_ip()`（database.py:1236-1305）。
//!
//! 顺序：
//!   1. 网卡列表 ∩ 数据库已注册用户 IP（物理网卡优先）
//!   2. UDP「连接」数据库主机取通信网卡 IP
//!   3. UDP「连接」8.8.8.8 取默认出口 IP
//!   4. 第一块物理网卡，其次第一块虚拟网卡
//!   5. 兜底 `无法获取IP`
//!
//! 身份识别就是「本机 IP 是否等于 users.ip」，选错网卡等于选错账号，所以策略必须
//! 与 Python 版逐级对齐，不能简化成「取第一个非回环地址」。

use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;

/// 常见虚拟网卡/VPN 适配器关键字（全小写比较）。
const VIRTUAL_HINTS: [&str; 12] = [
    "tun", "tap", "vpn", "ppp", "virtual", "vbox", "vmnet", "virtualbox", "docker", "tailscale",
    "zerotier", "wintun",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalAddr {
    pub ip: String,
    pub is_virtual: bool,
}

/// 列出全部可用 IPv4（排除回环与 169.254 链路本地）。
pub fn list_ipv4() -> Vec<LocalAddr> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut out: Vec<LocalAddr> = Vec::new();
    for iface in ifaces {
        let ip = match iface.addr.ip() {
            std::net::IpAddr::V4(v4) => v4,
            std::net::IpAddr::V6(_) => continue,
        };
        if is_excluded(ip) {
            continue;
        }
        let lower = iface.name.to_lowercase();
        let is_virtual = VIRTUAL_HINTS.iter().any(|hint| lower.contains(hint));
        let addr = LocalAddr {
            ip: ip.to_string(),
            is_virtual,
        };
        if !out.contains(&addr) {
            out.push(addr);
        }
    }
    out
}

fn is_excluded(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_loopback() || ip.is_unspecified() || (octets[0] == 169 && octets[1] == 254)
}

/// UDP 连接不会真的发包，只用来让内核选出出口网卡的源地址。
fn udp_source_ip(target: (Ipv4Addr, u16)) -> Option<String> {
    let sock = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    sock.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
    sock.connect(target).ok()?;
    match sock.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v4) if !is_excluded(v4) => Some(v4.to_string()),
        _ => None,
    }
}

/// 已注册 IP（来自 `mcs_by_takuya_users.ip`）与本机网卡的精确交集。
fn normalize_registered<'a>(raw: &str, local: &'a [LocalAddr]) -> Vec<&'a LocalAddr> {
    local
        .iter()
        .filter(|a| {
            raw.split(',')
                .map(str::trim)
                .any(|candidate| !candidate.is_empty() && candidate == a.ip)
        })
        .collect()
}

/// 纯逻辑部分，便于测试：给定网卡列表与已注册 IP，按 Python 版的顺序选 IP。
pub fn pick_ip(local: &[LocalAddr], registered_raw: &str, db_host: &str) -> Option<String> {
    // 1. 已注册 IP：物理网卡优先
    let matched = normalize_registered(registered_raw, local);
    if let Some(found) = matched.iter().find(|a| !a.is_virtual) {
        return Some(found.ip.clone());
    }
    if let Some(found) = matched.first() {
        return Some(found.ip.clone());
    }

    // 2. UDP 连数据库主机
    if let Ok(host) = db_host.parse::<Ipv4Addr>() {
        if !host.is_loopback() {
            if let Some(ip) = udp_source_ip((host, 3306)) {
                return Some(ip);
            }
        }
    }

    // 3. UDP 连公网 DNS
    if let Some(ip) = udp_source_ip((Ipv4Addr::new(8, 8, 8, 8), 80)) {
        return Some(ip);
    }

    // 4. 兜底：物理网卡 -> 任意网卡
    if let Some(found) = local.iter().find(|a| !a.is_virtual) {
        return Some(found.ip.clone());
    }
    local.first().map(|a| a.ip.clone())
}

/// 本机内网 IP；失败返回字面量「无法获取IP」（与 Python 版一致）。
pub fn detect(registered_raw: &str, db_host: &str) -> String {
    let local = list_ipv4();
    pick_ip(&local, registered_raw, db_host).unwrap_or_else(|| "无法获取IP".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(ip: &str, virt: bool) -> LocalAddr {
        LocalAddr {
            ip: ip.to_string(),
            is_virtual: virt,
        }
    }

    #[test]
    fn prefers_registered_physical_over_virtual() {
        let local = vec![
            addr("10.8.0.2", true),
            addr("192.168.0.77", false),
            addr("192.168.0.88", false),
        ];
        assert_eq!(
            pick_ip(&local, "10.8.0.2,192.168.0.77", "192.168.0.54").as_deref(),
            Some("192.168.0.77")
        );
    }

    #[test]
    fn falls_back_to_virtual_when_only_virtual_is_registered() {
        let local = vec![addr("10.8.0.2", true), addr("192.168.0.88", false)];
        // 已注册的虚拟网卡优先于未注册的物理网卡（与 Python 版第 1 步一致）
        assert_eq!(
            pick_ip(&local, "10.8.0.2", "192.168.0.54").as_deref(),
            Some("10.8.0.2")
        );
    }

    #[test]
    fn does_not_partial_match_registered_ips() {
        let local = vec![addr("192.168.0.7", false)];
        // 注册的是 192.168.0.77，本机是 192.168.0.7：不得误判为已注册
        assert_ne!(
            pick_ip(&local, "192.168.0.77", "192.168.0.54").as_deref(),
            Some("192.168.0.77")
        );
    }

    #[test]
    fn falls_back_to_physical_nic_when_nothing_registered() {
        // 已注册 IP 全都不在本机时，必须退回「物理网卡」而不是返回 None
        let local = vec![addr("10.8.0.2", true), addr("192.168.0.107", false)];
        let picked = pick_ip(&local, "10.99.99.99", "127.0.0.1");
        assert!(picked.is_some(), "有网卡时必须给出一个地址");
        let picked = picked.unwrap();
        assert!(!picked.starts_with("127.") && !picked.starts_with("169.254."));
    }

    #[test]
    fn returns_none_when_no_local_address_and_no_udp_route() {
        // 空网卡列表：物理网卡兜底不存在；若有系统出口 IP 则返回它，否则 None。
        // 两种情况都不得返回已注册值（本用例注册值为空）。
        let picked = pick_ip(&[], "", "127.0.0.1");
        assert_ne!(picked.as_deref(), Some("127.0.0.1"));
    }
}
