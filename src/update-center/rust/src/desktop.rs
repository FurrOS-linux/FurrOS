use crate::{checked, executable, root, Result};
use percent_encoding::percent_decode_str;
use regex::Regex;
use serde_json::Value;
use std::{fs, path::Path, sync::OnceLock};
pub const UPDATER: &str = "/usr/local/bin/furros-update";
pub const NATIVE: &str = "/usr/local/bin/furros-control-center";
pub const SNAPPER: &str = "/usr/bin/snapper";
pub fn lang() -> &'static str {
    furros_locale::desktop()
}
pub fn tr(key: &str) -> String {
    static DICT: OnceLock<Value> = OnceLock::new();
    let d = DICT.get_or_init(|| {
        serde_json::from_str(include_str!("copy.json")).expect("embedded translations")
    });
    d[key][usize::from(lang() == "ru")]
        .as_str()
        .unwrap_or(key)
        .to_owned()
}
pub fn stock_legacy_mirror(server: &str) -> bool {
    let Ok(url) = url::Url::parse(server) else {
        return false;
    };
    let path = percent_decode_str(url.path())
        .decode_utf8_lossy()
        .to_lowercase();
    let p = if matches!(
        url.host_str(),
        Some("furros.xyz" | "furros.online" | "furros.ru")
    ) {
        r"^/repo/1\.0-beta\.(?:4\.2|4\.3(?:\.2)?)(?:/|$)"
    } else if url.host_str() == Some("github.com") {
        r"^/furros-linux/furros/releases/download/v1\.0-beta\.(?:4\.2|4\.3(?:\.2)?)(?:/|$)"
    } else {
        return false;
    };
    Regex::new(p).unwrap().is_match(&path)
}
pub fn probe() -> Result<&'static str> {
    if root() {
        return Ok("root");
    }
    if Path::new("/run/archiso").is_dir() || Path::new("/usr/share/furros/ubuntu-live").is_file() {
        return Ok("live");
    }
    if fs::read_to_string("/proc/cmdline")?
        .split_whitespace()
        .any(|s| s == "systemd.volatile=overlay")
    {
        return Ok("snapshot");
    }
    let release = fs::read_to_string("/etc/os-release")?;
    let field = |k: &str| {
        release
            .lines()
            .find_map(|s| {
                s.split_once('=')
                    .filter(|(key, _)| *key == k)
                    .map(|(_, v)| v.trim_matches(['"', '\'']))
            })
            .unwrap_or("")
    };
    if field("ID") != "furros" {
        return Ok("unknown");
    }
    let base = field("ID_LIKE");
    if base.split_whitespace().any(|x| x == "ubuntu") {
        return Ok(if executable(UPDATER) {
            "ubuntu"
        } else {
            "missing"
        });
    }
    if !base.split_whitespace().any(|x| x == "arch") {
        return Ok("unknown");
    }
    let repositories = checked(&["/usr/bin/pacman-conf", "--repo-list"], 8)?;
    if !repositories.lines().any(|s| s == "furros") {
        return Ok("no_repo");
    }
    let mirrors = checked(&["/usr/bin/pacman-conf", "--repo", "furros", "Server"], 8)?;
    if mirrors.is_empty() {
        return Ok("no_repo");
    }
    if mirrors.lines().any(stock_legacy_mirror)
        || Regex::new(r"^1\.0-beta\.(?:[1-3](?:\.\d+)*|4(?:\.[012](?:\.\d+)*|\.3(?:\.2)?)?)$")?
            .is_match(field("VERSION_ID"))
    {
        return Ok("migration");
    }
    let mut sig = checked(&["/usr/bin/pacman-conf", "--repo", "furros", "SigLevel"], 8)?;
    if sig.is_empty() {
        sig = checked(&["/usr/bin/pacman-conf", "SigLevel"], 8)?
    }
    if ![
        "PackageRequired",
        "PackageTrustedOnly",
        "DatabaseRequired",
        "DatabaseTrustedOnly",
    ]
    .iter()
    .all(|v| sig.lines().any(|l| l == *v))
    {
        return Ok("signatures");
    }
    let trust = fs::read_to_string("/usr/share/pacman/keyrings/furros-trusted")?;
    let fingerprints: Vec<_> = trust
        .lines()
        .filter_map(|s| s.split(':').next())
        .filter(|v| v.len() == 40 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .collect();
    let p = Path::new("/usr/share/furros/revoked-signers");
    if p.is_file() {
        let revoked = fs::read_to_string(p)?.to_ascii_lowercase();
        if revoked.lines().any(|v| fingerprints.iter().any(|f| f == v)) {
            return Ok("migration");
        }
    }
    if fingerprints.is_empty() {
        return Ok("signatures");
    }
    Ok(if executable(UPDATER) {
        "arch"
    } else {
        "missing"
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirrors() {
        assert!(stock_legacy_mirror(
            "https://furros.xyz/repo/1.0-beta.4.3.2/x86_64"
        ));
        assert!(!stock_legacy_mirror(
            "https://furros.xyz/repo/1.0-beta.4.7/x86_64"
        ));
        assert!(!stock_legacy_mirror(
            "https://furros.xyz.evil.test/repo/1.0-beta.4.3.2/x86_64"
        ));
    }
}
