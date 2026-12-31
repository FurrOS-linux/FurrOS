use furros_system_tools::{
    status,
    wallpaper_manifest::{load_manifest, matches, mirror_base, video_entry},
};
use serde_json::Value;
use std::{
    env, fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::Builder;

fn fetch_video(manifest: &Value, filename: &str, destination: &Path) -> bool {
    let Some(entry) = manifest["videos"].get(filename) else {
        return false;
    };
    if !video_entry(filename, entry) {
        return false;
    }
    if matches(destination, entry) {
        return true;
    }
    let bases: Vec<_> = manifest["mirrors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| mirror_base(s))
        .collect();
    if bases.is_empty() {
        return false;
    }
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    let Ok(tmp) = Builder::new()
        .prefix(".furros-video-")
        .suffix(".part")
        .tempfile_in(parent)
    else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(240);
    for (i, base) in bases.iter().enumerate() {
        let timeout = (deadline
            .saturating_duration_since(Instant::now())
            .as_secs_f64()
            / (bases.len() - i) as f64)
            .min(120.0);
        if timeout < 0.01 {
            break;
        }
        let mut cmd = Command::new("curl");
        cmd.args([
            "--disable",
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
            &format!("{timeout:.2}"),
            "--max-filesize",
            &entry["size"].to_string(),
            "--output",
        ])
        .arg(tmp.path())
        .args(["--", &format!("{}/{filename}", base.trim_end_matches('/'))])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        if status(&mut cmd, timeout + 2.0) && matches(tmp.path(), entry) {
            use std::os::unix::fs::PermissionsExt;
            if fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644)).is_err() {
                return false;
            }
            return tmp.persist(destination).is_ok();
        }
    }
    false
}
const USAGE: &str = "usage: furros-wallpaper-assets [-h] manifest filename destination";

fn argument_error(message: &str) -> ! {
    eprintln!("{USAGE}\nfurros-wallpaper-assets: error: {message}");
    std::process::exit(2)
}

// Plasma stores VideoUrls as a string containing JSON, passed through JS.
fn plasma_urls(path: &Path) -> Option<String> {
    use std::{fmt::Write, os::unix::ffi::OsStrExt};
    if !path.is_absolute() {
        return None;
    }
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            write!(uri, "%{byte:02X}").ok()?;
        }
    }
    let json = format!(r#"[{{"filename": "{uri}", "enabled": true, "loop": true}}]"#);
    serde_json::to_string(&json).ok()
}

fn main() {
    furros_system_tools::show_version!();
    let raw: Vec<_> = env::args_os().skip(1).collect();
    if let [mode, value] = raw.as_slice() {
        if mode == "--json-string" || mode == "--plasma-video" {
            let text = if mode == "--json-string" {
                value.to_str().and_then(|s| serde_json::to_string(s).ok())
            } else {
                plasma_urls(Path::new(value))
            };
            let Some(text) = text else {
                std::process::exit(1);
            };
            println!("{text}");
            return;
        }
    }
    let mut args = Vec::new();
    let mut extra = Vec::new();
    let mut options = true;
    for arg in raw {
        if options && arg == "--" {
            options = false;
            continue;
        }
        if options && (arg == "--help" || arg == "-h") {
            println!("{USAGE}\n\nFetch one wallpaper video from the mirrors pinned by the FurrOS image.\n\npositional arguments:\n  manifest\n  filename\n  destination\n\noptions:\n  -h, --help   show this help message and exit");
            return;
        }
        if args.len() == 3 || options && arg.as_encoded_bytes().starts_with(b"-") && arg != "-" {
            extra.push(arg.to_string_lossy().into_owned());
        } else {
            args.push(arg);
        }
    }
    if args.len() != 3 {
        argument_error(&format!(
            "the following arguments are required: {}",
            ["manifest", "filename", "destination"][args.len()..].join(", ")
        ));
    }
    if !extra.is_empty() {
        argument_error(&format!("unrecognized arguments: {}", extra.join(" ")));
    }
    let Some(name) = args[1].to_str() else {
        std::process::exit(1)
    };
    std::process::exit(
        if fetch_video(
            &load_manifest(Path::new(&args[0])),
            name,
            Path::new(&args[2]),
        ) {
            0
        } else {
            1
        },
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    #[test]
    fn validates() {
        assert!(mirror_base("https://example.org/a"));
        assert!(!mirror_base("http://x"));
        assert!(!mirror_base("https://a:b@x"));
        assert!(!mirror_base("https://x?y"));
        assert!(!mirror_base("https://x:0"));
        assert!(mirror_base("HTTPS://example.org/a/"));
        assert!(!mirror_base("https:///example.org"));
        assert!(!mirror_base("https://@example.org"));
        assert!(!mirror_base("https://example.org/ü #"));
        assert!(plasma_urls(Path::new("/x y/ф+?.mp4"))
            .unwrap()
            .contains("file:///x%20y/%D1%84%2B%3F.mp4"));
        assert!(!video_entry(
            "../anim-x.mp4",
            &json!({"sha256":"a".repeat(64),"size":1})
        ));
    }
    #[test]
    fn cache() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("anim-a.mp4");
        fs::write(&file, b"x").unwrap();
        let v = json!({"mirrors":[],"videos":{"anim-a.mp4":{"size":1,"sha256":format!("{:x}",Sha256::digest(b"x"))}}});
        assert!(fetch_video(&v, "anim-a.mp4", &file));
        assert!(!fetch_video(&v, "anim-b.mp4", &file));
    }
}
