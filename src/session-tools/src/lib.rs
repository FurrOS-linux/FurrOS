use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

pub fn dde_labels() -> [String; 5] {
    let mut all: std::collections::BTreeMap<String, [String; 5]> =
        serde_json::from_str(include_str!("../resources/dde.json")).expect("DDE translations");
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|s| !s.is_empty())
        .and_then(|v| furros_locale::supported(&v))
        .unwrap_or("en");
    all.remove(lang)
        .unwrap_or_else(|| all.remove("en").unwrap())
}

include!("../../native_version.rs");

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}
pub fn read_value(path: &Path) -> String {
    std::fs::read(path)
        .map(|v| String::from_utf8_lossy(&v).trim().to_owned())
        .unwrap_or_default()
}
pub fn executable(name: &str) -> bool {
    fn check(p: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            p.metadata()
                .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            p.is_file()
        }
    }
    if name.is_empty() || name.contains('\0') {
        return false;
    }
    if name.contains('/') {
        return name.starts_with('/') && check(Path::new(name));
    }
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|p| check(&p.join(name))))
        .unwrap_or(false)
}
/// Run a fixed diagnostic command without a shell; limit captured output and wait time.
/// Never run desktop entry Exec strings, nor pass them to a shell.
pub fn command(program: &str, args: &[&str], timeout: u64, cap: usize) -> Option<(bool, String)> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut b = [0u8; 8192];
        loop {
            match pipe.read(&mut b) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let left = cap.saturating_sub(out.len());
                    out.extend_from_slice(&b[..n.min(left)]);
                }
            }
        }
        out
    });
    let status = match child.wait_timeout(Duration::from_secs(timeout)) {
        Ok(Some(s)) => s,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    let out = reader.join().ok()?;
    Some((status.success(), String::from_utf8_lossy(&out).into_owned()))
}
