//! One live-session write barrier for installation and Windows resizing.
use super::Result;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const PATH: &str = "/run/furros-storage-transaction";
const DOWNLOADING: &[u8] = b"downloading-after-partitioning\n";
const AUDITED: &[u8] = b"installation-audited\n";
const FINAL: &[u8] = b"installation-verified-and-released\n";

fn classify(data: &[u8]) -> &'static str {
    match data {
        DOWNLOADING => "downloading",
        FINAL => "verified",
        AUDITED => "audited",
        b"windows-resize\n" => "windows-resize",
        _ => "interrupted",
    }
}

fn read(path: &Path) -> Result<Option<&'static str>> {
    let meta = match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Err("untrusted storage journal"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("cannot inspect storage journal"),
    };
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err("untrusted storage journal");
        }
    }
    if meta.len() > 128 {
        return Err("invalid storage journal");
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(129).read_to_end(&mut bytes))
        .map_err(|_| "cannot read storage journal")?;
    Ok(Some(classify(&bytes)))
}

pub fn status() -> Result<Option<&'static str>> {
    read(Path::new(PATH))
}

pub fn require_clear() -> Result<()> {
    match status()? {
        None => Ok(()),
        Some("verified" | "audited") => {
            Err("previous installation passed verification; use --finish-recovery")
        }
        _ => {
            Err("interrupted storage transaction; inspect the disk before attempting installation")
        }
    }
}

fn create(path: &Path, phase: &[u8]) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o644);
    }
    options
        .open(path)
        .and_then(|mut file| file.write_all(phase).and_then(|_| file.sync_all()))
        .map_err(|_| "cannot record storage transaction")
}

pub fn begin(resize: bool) -> Result<()> {
    let phase: &[u8] = if resize {
        b"windows-resize\n"
    } else {
        b"installation\n"
    };
    create(Path::new(PATH), phase)
}

fn checkpoint(contents: &[u8]) -> Result<()> {
    // A partial update still leaves a barrier and is classified as interrupted.
    fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(PATH)
        .and_then(|mut file| file.write_all(contents).and_then(|_| file.sync_all()))
        .map_err(|_| "cannot record verified installation")
}

pub fn downloading() -> Result<()> {
    checkpoint(DOWNLOADING)
}

pub fn installing() -> Result<()> {
    checkpoint(b"installation\n")
}

pub fn audited() -> Result<()> {
    checkpoint(AUDITED)
}

pub fn verified() -> Result<()> {
    checkpoint(FINAL)
}

pub fn clear() -> Result<()> {
    fs::remove_file(PATH).map_err(|_| "cannot retire storage transaction")
}

pub fn finish() -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        let _lock = super::workflow::lock()?;
        let phase = status()?;
        if !matches!(phase, Some("audited" | "verified")) {
            return Err("no verified installation to finish");
        }
        check_detached()?;
        if phase == Some("audited") && Path::new("/dev/mapper/cryptroot").exists() {
            return Err("active cryptroot needs inspection");
        }
        clear()
    }
    #[cfg(not(target_os = "linux"))]
    Err("Linux required")
}

fn no_target_mounts(mounts: &str) -> bool {
    if mounts.is_empty() {
        return false;
    }
    let root = super::transaction::ROOT;
    mounts.lines().all(|line| {
        line.split_ascii_whitespace().nth(4).is_some_and(|path| {
            path != root
                && !path
                    .strip_prefix(root)
                    .is_some_and(|tail| tail.starts_with('/'))
        })
    })
}

pub fn check_detached() -> Result<()> {
    let mounts = fs::read_to_string("/proc/self/mountinfo")
        .map_err(|_| "cannot inspect installation mounts")?;
    if !no_target_mounts(&mounts) {
        return Err("existing installation mounts need inspection");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_target_and_nested_mounts_even_without_a_root_mount() {
        let line = |target| format!("18 17 8:1 / {target} rw - ext4 /dev/vda1 rw");
        assert!(no_target_mounts(&line("/mnt/furros-other")));
        assert!(!no_target_mounts(&line("/mnt/furros")));
        assert!(!no_target_mounts(&line("/mnt/furros/boot/efi")));
        assert!(!no_target_mounts(""));
        assert!(!no_target_mounts("malformed"));
    }

    #[test]
    fn refuses_to_overwrite_an_unfinished_record() {
        let path = std::env::temp_dir().join(format!("furros-recovery-{}", std::process::id()));
        create(&path, b"installation\n").unwrap();
        assert!(create(&path, FINAL).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"installation\n");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn only_a_complete_verified_record_allows_finish() {
        assert_eq!(classify(DOWNLOADING), "downloading");
        assert_eq!(classify(FINAL), "verified");
        assert_eq!(classify(AUDITED), "audited");
        for i in 0..FINAL.len() {
            assert_eq!(classify(&FINAL[..i]), "interrupted");
        }
        assert_eq!(classify(b"windows-resize\n"), "windows-resize");
        assert_eq!(classify(b"installation\n"), "interrupted");
    }
}
