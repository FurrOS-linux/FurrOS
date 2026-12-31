//! Strict input validation for the local administrator's SSH setup wizard.
//! The parser is shared with the local PolicyKit helper. It performs no I/O.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
pub const MAX_INPUT: usize = 32768;
pub const KEY_TYPES: &[&str] = &[
    "ssh-ed25519",
    "ssh-rsa",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub key: String,
    pub network: String,
}
pub fn public_key(value: &str) -> Result<String, &'static str> {
    if value.chars().count() > 16000 {
        return Err("key");
    }
    let mut lines = value.trim().lines();
    let line = lines.next().ok_or("key")?;
    if lines.next().is_some()
        || line.contains([
            '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
        ])
    {
        return Err("key");
    }
    let mut parts = line.split_whitespace();
    let kind = parts.next().ok_or("key")?;
    let encoded = parts.next().ok_or("key")?;
    if !KEY_TYPES.contains(&kind) {
        return Err("key");
    }
    let blob = STANDARD.decode(encoded).map_err(|_| "key")?;
    let tag = kind.as_bytes();
    if blob.get(..4) != Some(&(tag.len() as u32).to_be_bytes())
        || blob.get(4..4 + tag.len()) != Some(tag)
    {
        return Err("key");
    }
    Ok(format!("{kind} {encoded}\n"))
}
fn v4_local(addr: Ipv4Addr, prefix: u8) -> bool {
    let v = u32::from(addr);
    [
        (0x0a000000, 8),
        (0xac100000, 12),
        (0xc0a80000, 16),
        (0x64400000, 10),
    ]
    .into_iter()
    .any(|(net, bits)| prefix >= bits && (v >> (32 - bits)) == (net >> (32 - bits)))
}
fn v6_local(addr: Ipv6Addr, prefix: u8) -> bool {
    prefix >= 7 && (u128::from(addr) >> 121) == 0b1111110
}
fn v4_single(addr: Ipv4Addr) -> bool {
    let [a, b, _, _] = addr.octets();
    !(addr.is_multicast()
        || addr.is_loopback()
        || addr.is_unspecified()
        || addr.is_link_local()
        || a >= 240
        || (a == 0 && b == 0))
}
fn v6_single(addr: Ipv6Addr) -> bool {
    // Match conservatively: allow global unicast and ULA, not unspecified,
    // loopback, link-local, multicast, IPv4 mapped, or reserved ranges.
    let bits = u128::from(addr);
    !addr.is_unspecified()
        && !addr.is_loopback()
        && !addr.is_multicast()
        && ((bits >> 125) == 0b001 || (bits >> 121) == 0b1111110)
}
pub fn permitted_network(value: &str) -> Result<String, &'static str> {
    if value.chars().count() > 64 || value.contains('%') {
        return Err("network");
    }
    let (a, p) = value
        .trim()
        .split_once('/')
        .map_or((value.trim(), None), |(a, p)| (a, Some(p)));
    let addr = a.parse::<IpAddr>().map_err(|_| "network")?;
    let max = if addr.is_ipv4() { 32 } else { 128 };
    let prefix = match p {
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => {
            p.parse::<u8>().map_err(|_| "network")?
        }
        Some(_) => return Err("network"),
        None => max,
    };
    if prefix > max {
        return Err("network");
    }
    let valid = match addr {
        IpAddr::V4(a) => {
            let hostmask = if prefix == 0 {
                u32::MAX
            } else {
                u32::MAX.checked_shr(prefix as u32).unwrap_or(0)
            };
            u32::from(a) & hostmask == 0
                && if prefix == 32 {
                    v4_single(a)
                } else {
                    v4_local(a, prefix)
                }
        }
        IpAddr::V6(a) => {
            let hostmask = if prefix == 0 {
                u128::MAX
            } else {
                u128::MAX.checked_shr(prefix as u32).unwrap_or(0)
            };
            u128::from(a) & hostmask == 0
                && if prefix == 128 {
                    v6_single(a)
                } else {
                    v6_local(a, prefix)
                }
        }
    };
    if valid {
        Ok(format!("{addr}/{prefix}"))
    } else {
        Err("network")
    }
}
pub fn parse_request(raw: &[u8]) -> Result<Request, &'static str> {
    if raw.len() > MAX_INPUT {
        return Err("key");
    }
    let v: Value = serde_json::from_slice(raw).map_err(|_| "request")?;
    if !v.is_object() {
        return Err("request");
    }
    let key = public_key(v.get("key").and_then(Value::as_str).ok_or("key")?)?;
    let network = permitted_network(v.get("network").and_then(Value::as_str).ok_or("network")?)?;
    Ok(Request { key, network })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allow_scoped_addresses() {
        for value in [
            "192.168.1.20",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "100.64.0.0/10",
            "fc00::/7",
            "2001:4860::1",
        ] {
            assert!(permitted_network(value).is_ok(), "{value}");
        }
        for value in [
            "0.0.0.0/0",
            "192.168.1.20/24",
            "8.8.8.0/24",
            "127.0.0.1",
            "224.0.0.1",
            "::",
            "::1",
            "ff02::1",
            "fe80::1%eth0",
            "::/0",
        ] {
            assert_eq!(permitted_network(value), Err("network"), "{value}");
        }
    }
    #[test]
    fn key_is_canonicalized() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&11u32.to_be_bytes());
        bytes.extend_from_slice(b"ssh-ed25519");
        bytes.extend_from_slice(&32u32.to_be_bytes());
        bytes.extend_from_slice(&[0; 32]);
        let encoded = STANDARD.encode(bytes);
        assert_eq!(
            public_key(&format!("ssh-ed25519 {encoded} example comment")).unwrap(),
            format!("ssh-ed25519 {encoded}\n")
        );
        assert!(public_key(&format!("ssh-rsa {encoded}")).is_err());
        assert!(public_key(&format!("ssh-ed25519 {encoded}\nssh-ed25519 {encoded}")).is_err());
    }
}
