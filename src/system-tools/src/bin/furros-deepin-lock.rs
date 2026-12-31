use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        io::AsRawFd,
    },
    path::Path,
};
use tempfile::NamedTempFile;
const LAUNCHER: &str = "usr/bin/dde-lock";
const FROM: &[u8] = b"REAL_BINARY=\"/usr/libexec/deepin/dde-lock\"";
const TO: &[u8] = b"REAL_BINARY=\"/usr/lib/deepin/dde-lock\"";
fn packaged(root: &Path, data: &[u8]) -> std::io::Result<bool> {
    let mut entries = Vec::new();
    match fs::read_dir(root.join("var/lib/pacman/local")) {
        Ok(dir) => {
            for e in dir.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name
                    .strip_prefix("deepin-session-shell-")
                    .is_some_and(|s| s.as_bytes().first().is_some_and(u8::is_ascii_digit))
                    && e.path().join("mtree").is_file()
                {
                    entries.push(e.path().join("mtree"));
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    if entries.len() != 1 {
        return Ok(false);
    }
    let checksum = format!("sha256digest={:x}", Sha256::digest(data));
    let mut bytes = Vec::new();
    GzDecoder::new(fs::File::open(&entries[0])?).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .find(|line| line.starts_with("./usr/bin/dde-lock "))
        .is_some_and(|line| line.split_whitespace().any(|s| s == checksum)))
}
fn repair(root: &Path) -> std::io::Result<bool> {
    let wrapper = root.join(LAUNCHER);
    let Ok(info) = fs::symlink_metadata(&wrapper) else {
        return Ok(false);
    };
    if !info.is_file() || fs::symlink_metadata(root.join("usr/libexec/deepin/dde-lock")).is_ok() {
        return Ok(false);
    }
    let uid = unsafe { libc::geteuid() };
    if info.uid() != uid || info.len() > 65536 || info.nlink() != 1 || info.mode() & 0o7022 != 0 {
        return Ok(false);
    }
    let data = fs::read(&wrapper)?;
    let count = data.windows(FROM.len()).filter(|w| *w == FROM).count();
    if count != 1
        || !data
            .split(|b| *b == b'\n')
            .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == FROM)
        || !packaged(root, &data)?
    {
        return Ok(false);
    }
    let binary = fs::symlink_metadata(root.join("usr/lib/deepin/dde-lock"));
    if !binary.is_ok_and(|binary| binary.is_file() && binary.mode() & 0o111 != 0) {
        return Err(std::io::Error::other(
            "Deepin lock executable is missing or not executable",
        ));
    }
    let mut temp = NamedTempFile::new_in(wrapper.parent().unwrap())?;
    let start = data.windows(FROM.len()).position(|w| w == FROM).unwrap();
    temp.write_all(&data[..start])?;
    temp.write_all(TO)?;
    temp.write_all(&data[start + FROM.len()..])?;
    temp.flush()?;
    if uid == 0 && unsafe { libc::fchown(temp.as_raw_fd(), info.uid(), info.gid()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(info.mode() & 0o7777))?;
    temp.as_file().sync_all()?;
    let current = fs::symlink_metadata(&wrapper)?;
    if current.dev() != info.dev() || current.ino() != info.ino() || fs::read(&wrapper)? != data {
        return Err(std::io::Error::other(
            "Deepin lock launcher changed during installation",
        ));
    }
    temp.persist(&wrapper).map_err(|e| e.error)?;
    Ok(true)
}
fn main() {
    furros_system_tools::show_version!();
    match repair(Path::new("/")) {
        Ok(true) => println!("Updated the Deepin lock launcher to use /usr/lib/deepin/dde-lock."),
        Ok(false) => (),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    fn fixture(root: &Path, data: &[u8]) -> std::path::PathBuf {
        let path = root.join(LAUNCHER);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let package = root.join("var/lib/pacman/local/deepin-session-shell-1/mtree");
        fs::create_dir_all(package.parent().unwrap()).unwrap();
        let mut gz = GzEncoder::new(fs::File::create(package).unwrap(), Compression::default());
        writeln!(
            gz,
            "./usr/bin/dde-lock sha256digest={:x}",
            Sha256::digest(data)
        )
        .unwrap();
        gz.finish().unwrap();
        path
    }

    #[test]
    fn ignore_missing_or_locally_modified_launchers() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        assert!(!repair(root).unwrap());
        for data in [
            [FROM, b"\n", FROM].concat(),
            [b"# " as &[u8], FROM].concat(),
            TO.to_vec(),
        ] {
            let path = fixture(root, &data);
            assert!(!repair(root).unwrap());
            assert_eq!(fs::read(path).unwrap(), data);
        }
        let wrapper = fixture(root, FROM);
        fs::write(&wrapper, [FROM, b"\n# edited"].concat()).unwrap();
        assert!(!repair(root).unwrap());
        let target = wrapper.with_extension("local");
        fs::rename(&wrapper, &target).unwrap();
        std::os::unix::fs::symlink(&target, &wrapper).unwrap();
        assert!(!repair(root).unwrap());
        assert!(wrapper.is_symlink());
    }

    #[test]
    fn reject_missing_target_and_reapply_after_upgrade() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let wrapper = fixture(root, FROM);
        let target = root.join("usr/lib/deepin/dde-lock");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        assert!(repair(root).is_err());
        fs::write(&target, b"dummy").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(repair(root).is_err());
        assert_eq!(fs::read(&wrapper).unwrap(), FROM);
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        for version in [b"v1", b"v2"] {
            fixture(root, &[FROM, b"\n#", version].concat());
            assert!(repair(root).unwrap());
            assert_eq!(fs::read(&wrapper).unwrap(), [TO, b"\n#", version].concat());
            assert_eq!(wrapper.metadata().unwrap().mode() & 0o777, 0o755);
            assert!(!repair(root).unwrap());
        }
        fixture(root, FROM);
        let original = root.join("usr/libexec/deepin/dde-lock");
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::write(original, b"dummy").unwrap();
        assert!(!repair(root).unwrap());
        assert_eq!(fs::read(&wrapper).unwrap(), FROM);
    }

    #[test]
    fn only_packaged() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let wrapper = root.join(LAUNCHER);
        fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
        let data = [FROM, b"\n"].concat();
        fs::write(&wrapper, &data).unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!repair(root).unwrap());
        let mtree = root.join("var/lib/pacman/local/deepin-session-shell-1/mtree");
        fs::create_dir_all(mtree.parent().unwrap()).unwrap();
        let mut gz = GzEncoder::new(fs::File::create(mtree).unwrap(), Compression::default());
        writeln!(
            gz,
            "./usr/bin/dde-lock sha256digest={:x}",
            Sha256::digest(&data)
        )
        .unwrap();
        gz.finish().unwrap();
        let binary = root.join("usr/lib/deepin/dde-lock");
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        fs::write(&binary, b"fixture").unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(repair(root).unwrap());
        assert_eq!(fs::read(&wrapper).unwrap(), [TO, b"\n"].concat());
        assert!(!repair(root).unwrap());
    }
}
