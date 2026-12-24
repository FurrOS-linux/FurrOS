//! Optional data-only import of the upstream Linux release. No scripts or executables.
use super::*;
const URL: &str =
    "https://github.com/alexmoondev/furrfx/releases/download/pre-release/FurrFX-linux-amd64.tar.gz";
const DIGEST: &str = "5cc32eeacde32441d457d947bed4b8685935813ebcea55df10519a90ac52ad6f";
pub(super) fn path() -> PathBuf {
    personal::home("XDG_DATA_HOME", ".local/share")
        .join("furros/FurrFX")
        .join(DIGEST)
        .join("FurrFX/bin/chibis")
}
fn extract(archive: &Path, tmp: &Path) -> io::Result<()> {
    let sum = Command::new("/usr/bin/sha256sum")
        .stdin(fs::File::open(archive)?)
        .output()?;
    if !sum.status.success()
        || String::from_utf8_lossy(&sum.stdout)
            .split_whitespace()
            .next()
            != Some(DIGEST)
    {
        return Err(io::Error::other("FurrFX · SHA-256"));
    }
    let result = Command::new("/usr/bin/tar")
        .env_remove("TAR_OPTIONS")
        .current_dir(tmp)
        .args([
            "-xzf",
            "bundle.tar.gz",
            "--no-same-owner",
            "--no-same-permissions",
            "--wildcards",
            "FurrFX/bin/chibis/*",
            "FurrFX/LICENSE*",
            "FurrFX/CHIBIS.md",
        ])
        .output()?;
    if !result.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&result.stderr).to_string(),
        ));
    }
    if packs(&tmp.join("FurrFX/bin/chibis")).is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}
pub(super) fn fraction() -> Option<f32> {
    // Exact length of the SHA-256 pinned archive. Reserve completion for verification.
    let tmp = path()
        .ancestors()
        .nth(4)?
        .join(format!(".import-{}/bundle.tar.gz", std::process::id()));
    let downloaded = fs::metadata(tmp).ok()?.len();
    Some((downloaded as f32 / 3_896_955.).min(0.99))
}
pub(super) fn fetch() -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let root = personal::home("XDG_DATA_HOME", ".local/share").join("furros/FurrFX");
    fs::create_dir_all(&root)?;
    let tmp = root.join(format!(".import-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&tmp)?;
    let result = (|| {
        let archive = tmp.join("bundle.tar.gz");
        let output = Command::new("/usr/bin/curl")
            .args([
                "-q",
                "-fsSL",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "10",
                "--max-time",
                "90",
                "--max-filesize",
                "4000000",
                "-o",
            ])
            .arg(&archive)
            .arg(URL)
            .output()?;
        if !output.status.success() {
            return Err(io::Error::other(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }
        extract(&archive, &tmp)?;
        fs::remove_file(archive)?;
        fs::rename(&tmp, root.join(DIGEST))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    result
}
#[test]
fn rejects_changed_release() {
    let dir = env::temp_dir().join(format!("furros-invalid-bundle-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let archive = dir.join("bundle.tar.gz");
    fs::write(&archive, b"broken").unwrap();
    assert!(extract(&archive, &dir)
        .unwrap_err()
        .to_string()
        .contains("SHA-256"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "Downloads the pinned FurrFX release into a fresh XDG_DATA_HOME"]
fn upstream_release() {
    let root = env::var_os("XDG_DATA_HOME").unwrap();
    assert!(Path::new(&root).ends_with("release-test"));
    fetch().unwrap();
    let found = packs(&path());
    assert_eq!(found.len(), 4);
    assert!(!path().parent().unwrap().join("furrfx-linux-amd64").exists());
    for (_, pack) in found {
        let data = frames(&pack, 64).unwrap();
        assert_eq!(data.len(), 12);
        assert!(data.iter().all(|f| f.dimensions() == (64, 64)));
    }
}
