//! Compare-before-write source backup helpers, never invoked on real /etc by tests.
use super::{require, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub fn existing(path: &Path) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    require(
        !meta.file_type().is_symlink(),
        format!("Вместо файла обнаружена ссылка {}.", path.display()),
    )?;
    require(
        meta.is_file() && meta.len() < 65536,
        format!("Нестандартный файл {}.", path.display()),
    )?;
    let mut data = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(65536)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    require(data.len() < 65536, "Нестандартный файл.")?;
    Ok(Some(data))
}
static SERIAL: AtomicU64 = AtomicU64::new(0);
struct Staged(PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Revalidate contents before mutation and atomically replace using a private
/// staged file in the same directory. Parent directory cannot be a symbolic link.
pub fn atomic(path: &Path, before: Option<&[u8]>, after: Option<&[u8]>) -> Result<()> {
    let parent = path.parent().ok_or("Missing parent")?;
    let m = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
    require(
        m.is_dir() && !m.file_type().is_symlink(),
        "Invalid source directory",
    )?;
    let changed = || format!("Файл {} изменился во время проверки.", path.display());
    require(existing(path)?.as_deref() == before, changed())?;
    if before == after {
        return Ok(());
    }
    let Some(after) = after else {
        fs::remove_file(path).map_err(|e| e.to_string())?;
        sync_parent(parent)?;
        return Ok(());
    };
    require(after.len() < 65536, "Нестандартный файл.")?;
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut staged = None;
    for _ in 0..128 {
        let name = parent.join(format!(
            ".furros-migration-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        match opts.open(&name) {
            Ok(f) => {
                staged = Some((Staged(name), f));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let (stage, mut file) = staged.ok_or("Cannot allocate unique staging file")?;
    file.write_all(after).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    file.set_permissions(fs::Permissions::from_mode(0o644))
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    require(existing(path)?.as_deref() == before, changed())?;
    fs::rename(&stage.0, path).map_err(|e| e.to_string())?;
    sync_parent(parent)?;
    Ok(())
}
fn sync_parent(parent: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    #[cfg(not(unix))]
    let _ = parent;
    Ok(())
}

/// Preserve exact pre-4.7 source backup, never replace an existing conflicting backup.
pub fn backup_before_47(path: &Path, before: &[u8], after: &[u8]) -> Result<()> {
    if before == after {
        return Ok(());
    }
    require(
        existing(path)?.as_deref() == Some(before),
        "Список зеркал изменился во время проверки.",
    )?;
    let mut name = path.file_name().ok_or("Missing filename")?.to_os_string();
    name.push(".before-47");
    let backup = path.with_file_name(name);
    if let Some(saved) = existing(&backup)? {
        let set = |x: &[u8]| -> Result<std::collections::BTreeSet<String>> {
            Ok(std::str::from_utf8(x)
                .map_err(|e| e.to_string())?
                .lines()
                .map(str::to_owned)
                .collect())
        };
        require(
            saved == before || set(before)? == set(after)?,
            format!("Проверьте предыдущую копию {}.", backup.display()),
        )?;
    } else {
        atomic(&backup, None, Some(before))?;
    }
    Ok(())
}
