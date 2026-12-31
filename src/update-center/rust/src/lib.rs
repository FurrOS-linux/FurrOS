include!("../../../native_version.rs");
pub mod channel_sources;
pub mod desktop;

use std::os::unix::fs::PermissionsExt;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};
// Keep the public JSON on one line with the existing separators. In particular,
// a stage description may itself contain a comma or a colon.
pub fn record_json(value: &serde_json::Value) -> Result<String> {
    use serde::Serialize;
    use serde_json::ser::{Formatter, Serializer};

    struct Line;
    impl Formatter for Line {
        fn begin_array_value<W: ?Sized + Write>(
            &mut self,
            w: &mut W,
            first: bool,
        ) -> std::io::Result<()> {
            if !first {
                w.write_all(b", ")?;
            }
            Ok(())
        }
        fn begin_object_key<W: ?Sized + Write>(
            &mut self,
            w: &mut W,
            first: bool,
        ) -> std::io::Result<()> {
            self.begin_array_value(w, first)
        }
        fn begin_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
            w.write_all(b": ")
        }
    }

    let mut buffer = vec![];
    value.serialize(&mut Serializer::with_formatter(&mut buffer, Line))?;
    Ok(String::from_utf8(buffer)?)
}

#[test]
fn journal_layout_keeps_metadata_and_unicode() {
    use serde_json::json;
    let v = json!({"stages": [{"name": "канал: x,y", "details": ["a,b", 3]}], "result": "running"});
    assert_eq!(
        record_json(&v).unwrap(),
        r#"{"stages": [{"name": "канал: x,y", "details": ["a,b", 3]}], "result": "running"}"#
    );
}

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub fn err(s: impl Into<String>) -> Box<dyn std::error::Error + Send + Sync> {
    s.into().into()
}
pub fn root() -> bool {
    unsafe { libc::geteuid() == 0 }
}
pub fn executable(path: impl AsRef<Path>) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}
pub fn run(args: &[&str], timeout: u32) -> Result<Output> {
    Ok(Command::new("/usr/bin/timeout")
        .args(["-k", "3", &timeout.to_string()])
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()?)
}
pub fn checked(args: &[&str], timeout: u32) -> Result<String> {
    let output = run(args, timeout)?;
    if !output.status.success() {
        return Err(err(format!(
            "{}: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}
pub fn atomic(path: &Path, content: &[u8], mode: u32) -> Result<()> {
    let parent = path.parent().ok_or_else(|| err("missing parent"))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(content)?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
pub fn checked_read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        Ok(m) if !m.is_file() => Err(err(format!("Expected a regular file: {}", path.display()))),
        Ok(_) => Ok(Some(fs::read(path)?)),
    }
}
