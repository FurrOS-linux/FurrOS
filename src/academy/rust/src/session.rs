use std::{
    env,
    path::{Path, PathBuf},
};
pub fn valid_sid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 24
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
pub fn sid() -> String {
    env::var("XDG_SESSION_ID")
        .ok()
        .filter(|s| valid_sid(s))
        .unwrap_or_default()
}
pub fn session_dir(runtime: &Path) -> PathBuf {
    let s = sid();
    if s.is_empty() {
        runtime.to_path_buf()
    } else {
        runtime.join(format!("furros-session-{s}"))
    }
}
