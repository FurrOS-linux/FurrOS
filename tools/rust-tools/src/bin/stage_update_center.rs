//! Install launcher metadata and update helpers into the Live/installed tree.
use anyhow::{bail, ensure, Context, Result};
use furros_build_tools::{checkout, regular};
use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

const PIXMAP: &str = "usr/share/pixmaps/furros-control-center.png";
const APPS: &str = "usr/share/applications";
const HELPERS: &str = "usr/lib/furros/update-center";
struct Asset {
    path: PathBuf,
    bytes: Vec<u8>,
    mode: u32,
}

fn sources() -> Result<Vec<Asset>> {
    let base = checkout();
    let dir = base.join("src/update-center");
    let icon = base.join("profile/airootfs/usr/share/icons/hicolor/256x256/apps/furros.png");
    regular(&icon)?;
    let mut files = vec![Asset {
        path: PIXMAP.into(),
        bytes: fs::read(icon)?,
        mode: 0o644,
    }];
    let mut shortcuts = vec![];
    for e in fs::read_dir(&dir)? {
        let name = e?
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Expected UTF-8 filenames"))?;
        if name.starts_with("furros-section-") && name.ends_with(".desktop") {
            shortcuts.push(name);
        }
    }
    ensure!(!shortcuts.is_empty(), "Missing Control Center shortcuts");
    shortcuts.sort();
    let mut add = |src: &str, folder: &str, dst: &str, mode| -> Result<()> {
        let source = dir.join(src);
        regular(&source)?;
        let text = fs::read_to_string(source)?
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        ensure!(!text.is_empty(), "Empty asset: {src}");
        files.push(Asset {
            path: Path::new(folder).join(dst),
            bytes: text.into_bytes(),
            mode,
        });
        Ok(())
    };
    for name in &shortcuts {
        add(name, APPS, name, 0o644)?;
    }
    for name in [
        "furros-control-center.desktop",
        "furros-update-center.desktop",
    ] {
        add(name, APPS, name, 0o644)?;
    }
    for name in ["update_safety.sh", "03-furros-xorg.hook"] {
        add(name, HELPERS, name, 0o644)?;
    }
    // An update started on the previous release can still request this entry point.
    add("legacy_journal.py", HELPERS, "update_journal.py", 0o755)?;
    Ok(files)
}

fn destination(root: &Path, rel: &Path) -> Result<PathBuf> {
    let out = root.join(rel);
    let mut curr = root.to_path_buf();
    for component in rel.components() {
        curr.push(component);
        match fs::symlink_metadata(&curr) {
            Ok(m) => ensure!(
                if curr == out { m.is_file() } else { m.is_dir() },
                "Invalid staged path: {}",
                curr.display()
            ),
            Err(e) if e.kind() == ErrorKind::NotFound => break,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(out)
}

fn stage(dir: &Path) -> Result<()> {
    let root = dir.canonicalize()?;
    ensure!(
        root.is_dir() && root.parent().is_some(),
        "Specify a staged ISO root directory"
    );
    let files = sources()?;
    let mut pending = Vec::new();
    for file in files {
        let out = destination(&root, &file.path)?;
        let parent = out.parent().context("missing parent")?;
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(&file.bytes)?;
        temp.flush()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(file.mode))?;
        }
        pending.push((temp, out));
    }
    for (tmp, out) in pending {
        tmp.persist(out)?;
    }
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [a] if a == "--help" || a == "-h" => println!("Usage: stage_update_center ISO_ROOT"),
        [a] => stage(Path::new(a))?,
        _ => bail!("Expected a staged ISO root directory"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_and_repeatable() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        for _ in 0..2 {
            stage(root).unwrap();
            for entry in sources().unwrap() {
                let p = root.join(entry.path);
                assert_eq!(fs::read(&p).unwrap(), entry.bytes);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    assert_eq!(
                        p.metadata().unwrap().permissions().mode() & 0o777,
                        entry.mode
                    );
                }
            }
        }
        assert!(stage(&root.join(PIXMAP)).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn refuses_redirected_paths_before_updating_launchers() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let icon = root.join(PIXMAP);
        fs::create_dir_all(icon.parent().unwrap()).unwrap();
        fs::write(&icon, "old").unwrap();
        let parent = root.join("usr/lib");
        let extra = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(extra.path(), &parent).unwrap();
        assert!(stage(root).is_err());
        assert_eq!(fs::read(&icon).unwrap(), b"old");
        assert_eq!(fs::read_dir(extra.path()).unwrap().count(), 0);
        fs::remove_file(parent).unwrap();
        let nested = root.join(HELPERS).join("update_journal.py");
        fs::create_dir_all(nested.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&icon, &nested).unwrap();
        assert!(stage(root).is_err());
        assert_eq!(fs::read(&icon).unwrap(), b"old");
        assert!(stage(Path::new("/")).is_err());
    }
}
