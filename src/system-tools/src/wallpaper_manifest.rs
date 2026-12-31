//! The image builder and the installed wallpaper helper use the same video format.
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};
use url::Url;

pub fn mirror_base(s: &str) -> bool {
    if s.chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
        || s.contains(['#', '?'])
    {
        return false;
    }
    let Ok(u) = Url::parse(s) else { return false };
    let Some(authority) = s.get(8..).and_then(|suffix| suffix.split('/').next()) else {
        return false;
    };
    s.get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        && !authority.is_empty()
        && !authority.contains('@')
        && u.host_str().is_some()
        && u.port() != Some(0)
        && u.username().is_empty()
        && u.password().is_none()
}
pub fn video_entry(name: &str, entry: &Value) -> bool {
    static NAME: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^anim-[a-z0-9-]+\.mp4\z").unwrap());
    NAME.is_match(name)
        && entry
            .get("sha256")
            .and_then(Value::as_str)
            .is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        && entry
            .get("size")
            .and_then(Value::as_u64)
            .is_some_and(|n| n > 0)
}

pub fn valid(v: &Value) -> bool {
    v["mirrors"]
        .as_array()
        .is_some_and(|a| a.iter().all(|u| u.as_str().is_some_and(mirror_base)))
        && v["videos"]
            .as_object()
            .is_some_and(|m| m.iter().all(|(k, v)| video_entry(k, v)))
}

pub fn load_manifest(path: &Path) -> Value {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(valid)
        .map(|v| json!({"mirrors":v["mirrors"],"videos":v["videos"]}))
        .unwrap_or_else(|| json!({"mirrors":[],"videos":{}}))
}

pub fn video_metadata(path: &Path) -> io::Result<Value> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut len = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        len += n as u64;
    }
    Ok(json!({"size":len, "sha256":format!("{:x}",h.finalize())}))
}

pub fn matches(path: &Path, entry: &Value) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != entry["size"].as_u64().unwrap_or(0) {
        return false;
    }
    video_metadata(path).is_ok_and(|v| v["size"] == entry["size"] && v["sha256"] == entry["sha256"])
}
