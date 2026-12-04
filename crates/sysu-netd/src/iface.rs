//! Network-interface discovery that works without shelling out to `ip`.

use std::collections::BTreeMap;
use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;

use sysu_net_common::InterfaceInfo;

pub struct Detail {
    pub mac: String,
    pub carrier: bool,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub gateway: Option<String>,
}

fn read(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn is_virtual(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "lo", "docker", "veth", "br-", "virbr", "tun", "tap", "wg", "tailscale", "vmnet",
        "p2p", "vboxnet", "cni", "flannel", "kube", "dummy", "ifb",
    ];
    PREFIXES.iter().any(|p| name == *p || name.starts_with(p))
}

fn is_wireless(name: &str) -> bool {
    Path::new(&format!("/sys/class/net/{name}/wireless")).exists()
        || Path::new(&format!("/sys/class/net/{name}/phy80211")).exists()
}

fn is_wired(name: &str) -> bool {
    if is_virtual(name) || is_wireless(name) {
        return false;
    }
    let ty = read(&format!("/sys/class/net/{name}/type")).unwrap_or_default();
    if ty != "1" {
        return false;
    }
    // Bridges also report ARPHRD_ETHER; they have a `bridge` subdirectory.
    if Path::new(&format!("/sys/class/net/{name}/bridge")).exists() {
        return false;
    }
    true
}

fn carrier(name: &str) -> bool {
    match read(&format!("/sys/class/net/{name}/carrier")) {
        Some(v) => v == "1",
        None => read(&format!("/sys/class/net/{name}/operstate"))
            .map(|s| s == "up")
            .unwrap_or(false),
    }
}

pub fn mac(name: &str) -> String {
    read(&format!("/sys/class/net/{name}/address")).unwrap_or_else(|| "00:00:00:00:00:00".into())
}

pub fn list() -> Vec<InterfaceInfo> {
    let mut map: BTreeMap<String, InterfaceInfo> = BTreeMap::new();

    if let Ok(entries) = if_addrs::get_if_addrs() {
        for entry in entries {
            let name = entry.name.clone();
            if name == "lo" || is_virtual(&name) {
                continue;
            }
            let wired = is_wired(&name);
            if !wired {
                continue;
            }
            map.entry(name.clone()).or_insert_with(|| InterfaceInfo {
                id: mac(&name),
                name: name.clone(),
                mac: mac(&name),
                carrier: carrier(&name),
                wired,
            });
        }
    }

    // Also include wired interfaces that currently have no address at all.
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_wired(&name) {
                continue;
            }
            map.entry(name.clone()).or_insert_with(|| InterfaceInfo {
                id: mac(&name),
                name: name.clone(),
                mac: mac(&name),
                carrier: carrier(&name),
                wired: true,
            });
        }
    }

    let mut out: Vec<_> = map.into_values().collect();
    out.sort_by(|a, b| {
        b.carrier
            .cmp(&a.carrier)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub fn detail(name: &str) -> Detail {
    let mut ipv4_candidates = Vec::new();
    let mut ipv6_candidates = Vec::new();
    if let Ok(entries) = if_addrs::get_if_addrs() {
        for entry in entries {
            if entry.name != name {
                continue;
            }
            match entry.ip() {
                std::net::IpAddr::V4(v4) => ipv4_candidates.push(v4),
                std::net::IpAddr::V6(v6) => ipv6_candidates.push(v6),
            }
        }
    }

    Detail {
        mac: mac(name),
        carrier: carrier(name),
        ipv4: pick_ipv4(&ipv4_candidates).map(|ip| ip.to_string()),
        ipv6: pick_ipv6(&ipv6_candidates).map(|ip| ip.to_string()),
        gateway: gateway_for(name),
    }
}

/// Returns true if an IPv4 address is routable (not link-local 169.254/16 or unspecified).
pub fn is_usable_ipv4(addr: &str) -> bool {
    addr.parse::<Ipv4Addr>()
        .map(|ip| !ip.is_link_local() && !ip.is_unspecified() && !ip.is_loopback())
        .unwrap_or(false)
}

fn pick_ipv4(addrs: &[Ipv4Addr]) -> Option<Ipv4Addr> {
    addrs
        .iter()
        .copied()
        .find(|ip| !ip.is_link_local() && !ip.is_unspecified())
        .or_else(|| addrs.first().copied())
}

fn pick_ipv6(addrs: &[std::net::Ipv6Addr]) -> Option<std::net::Ipv6Addr> {
    addrs
        .iter()
        .copied()
        .find(|ip| !ip.is_unicast_link_local() && !ip.is_unspecified())
        .or_else(|| addrs.first().copied())
}

/// Parse the default gateway for an interface from `/proc/net/route`.
pub fn gateway_for(iface: &str) -> Option<String> {
    let text = fs::read_to_string("/proc/net/route").ok()?;
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 || cols[0] != iface {
            continue;
        }
        if cols[1] != "00000000" {
            continue;
        }
        let raw = u32::from_str_radix(cols[2], 16).ok()?;
        let addr = Ipv4Addr::from(raw.to_le_bytes());
        if !addr.is_unspecified() {
            return Some(addr.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv6Addr;

    #[test]
    fn prefers_non_link_local_v4() {
        let ll: Ipv4Addr = "169.254.10.2".parse().unwrap();
        let campus: Ipv4Addr = "172.18.42.10".parse().unwrap();
        assert_eq!(pick_ipv4(&[ll, campus]), Some(campus));
        assert_eq!(pick_ipv4(&[ll]), Some(ll));
        assert!(!is_usable_ipv4("169.254.10.2"));
        assert!(is_usable_ipv4("172.18.42.10"));
    }

    #[test]
    fn prefers_global_v6_over_link_local() {
        let ll: Ipv6Addr = "fe80::1".parse().unwrap();
        let global: Ipv6Addr = "2001:da8:2001::42".parse().unwrap();
        assert_eq!(pick_ipv6(&[ll, global]), Some(global));
        assert_eq!(pick_ipv6(&[ll]), Some(ll));
    }
}
