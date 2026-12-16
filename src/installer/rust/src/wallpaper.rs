//! Fetch only a video listed by the signed wallpaper package. Publish it
//! atomically after checking the exact length and SHA-256 digest.
use crate::{
    bootstrap::{capture, Scratch},
    preflight::CATALOG,
    strings,
    transaction::ROOT,
    Value,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
pub fn player(p: &Value) -> Option<&'static str> {
    match p["desktop"].as_str()? {
        "kde" => Some("plasma6-wallpapers-smart-video-wallpaper-reborn"),
        "i3" | "bspwm" | "awesome" | "qtile" => Some("xwinwrap-git"),
        _ if CATALOG["video"].as_array()?.contains(&p["desktop"]) => Some("mpvpaper"),
        _ => None,
    }
}
fn valid(name: &str, row: &Value) -> bool {
    name.strip_prefix("anim-")
        .and_then(|n| n.strip_suffix(".mp4"))
        .is_some_and(|stem| {
            !stem.is_empty()
                && stem
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
        && row["size"].as_u64().is_some_and(|n| n > 0)
        && row["sha256"].as_str().is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        })
}
fn secure(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    !authority.is_empty()
        && !url.contains(['\\', '?', '#', '@'])
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
        && authority
            .split_once(':')
            .is_none_or(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok_and(|n| n > 0))
}
fn matches(path: &Path, row: &Value) -> bool {
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && Some(m.len()) == row["size"].as_u64())
    {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut sha = Sha256::new();
    std::io::copy(&mut file, &mut sha).is_ok() && format!("{:x}", sha.finalize()) == row["sha256"]
}
fn fetch(name: &str, manifest: &Path, destination: &Path) -> Option<()> {
    let data: Value = serde_json::from_slice(&fs::read(manifest).ok()?).ok()?;
    let row = &data["videos"][name];
    let urls = strings(&data["mirrors"]).ok()?;
    if !valid(name, row) || !urls.iter().all(|s| secure(s)) {
        return None;
    }
    if matches(destination, row) {
        return Some(());
    }
    let parent = destination.parent()?;
    fs::create_dir_all(parent).ok()?;
    let temp = Scratch::new(parent).ok()?;
    let file = temp.0.join("video.part");
    let end = Instant::now() + Duration::from_secs(240);
    for (i, url) in urls.iter().enumerate() {
        let timeout = (end.saturating_duration_since(Instant::now()).as_secs()
            / (urls.len() - i) as u64)
            .min(120);
        if timeout == 0 {
            break;
        }
        if capture(
            "/usr/bin/curl",
            &[
                "-q",
                "--fail",
                "--silent",
                "--globoff",
                "--location",
                "--max-redirs",
                "5",
                "--disallow-username-in-url",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "8",
                "--max-time",
                &timeout.to_string(),
                "--max-filesize",
                &row["size"].to_string(),
                "--output",
                file.to_str()?,
                "--",
                &format!("{}/{name}", url.trim_end_matches('/')),
            ],
        )
        .is_ok()
            && matches(&file, row)
        {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).ok()?;
            }
            return fs::rename(&file, destination).ok();
        }
    }
    None
}
pub fn video(p: &Value, report: &mut impl Write) -> String {
    let name = p["wallpaper_video"].as_str().unwrap_or("");
    if p["offline"] == true || name.is_empty() || player(p).is_none() {
        return String::new();
    }
    let root = Path::new(ROOT);
    let bundled = format!("/usr/share/backgrounds/furros/animated/{name}");
    let file = root.join(&bundled[1..]);
    if file.is_file() {
        return bundled;
    }
    let path = format!("/var/lib/furros/wallpapers/{name}");
    let _ = writeln!(
        report,
        "@@P 71.0 {}",
        if p["ui_lang"] == "en" {
            "Downloading wallpaper"
        } else {
            "Скачиваю живые обои"
        }
    );
    if fetch(
        name,
        &file.with_file_name("video-manifest.json"),
        &root.join(&path[1..]),
    )
    .is_some()
    {
        return path;
    }
    let _ = writeln!(report, "@@W Wallpaper download failed. Using still image.");
    String::new()
}
#[test]
fn validate_assets() {
    use crate::json;
    let row = json!({"sha256":"a".repeat(64),"size":123});
    assert!(valid("anim-sky-2.mp4", &row));
    assert!(!valid("anim-../x.mp4", &row));
    for url in [
        "https://user@a",
        "https://x:0",
        "http://x",
        "https://x?redirect=1",
    ] {
        assert!(!secure(url))
    }
    assert!(secure("https://x:8443/wallpapers"));
    assert_eq!(player(&json!({"desktop":"cosmic"})), Some("mpvpaper"));
    assert!(player(&json!({"desktop":"xfce"})).is_none());
}
