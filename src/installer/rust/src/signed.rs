//! Validate the ISO trust anchor, revocations and detached signatures before
//! extracting metadata. A temporary keyring never inherits user configuration.
use crate::{
    bootstrap::{capture, Scratch},
    json, repository, Result, Value,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const REPO: &str = "/usr/share/furros/repo";
pub fn names(boot: bool, dkms: bool) -> Result<Vec<&'static str>> {
    names_at(Path::new(REPO), boot, dkms)
}
pub(crate) fn names_at(repo: &Path, boot: bool, dkms: bool) -> Result<Vec<&'static str>> {
    let mut names = vec![
        "furros-keyring",
        "furros-mirrorlist",
        "furros-core",
        "furros-update",
        "furros-control-center",
        "furros-report",
        "furros-desktop",
        "furros-branding",
        "furros-wallpapers",
        "furros-staya",
        "furros-academy",
        "furros-drivers",
        crate::kernels::CACHY,
    ];
    if dkms {
        names.push(crate::kernels::CACHY_HEADERS);
    }
    if boot && !entries(repo, "furrboot", true)?.is_empty() {
        names.push("furrboot")
    }
    Ok(names)
}
fn matches(file: &str, name: &str, sig: bool) -> bool {
    let file = if sig {
        file.strip_suffix(".sig").unwrap_or(file)
    } else {
        file
    };
    file.strip_prefix(name)
        .and_then(|v| v.strip_prefix('-'))
        .and_then(|v| v.strip_suffix(".pkg.tar.zst"))
        .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit() || c == 'r'))
}
pub(super) fn entries(repo: &Path, name: &str, sig: bool) -> Result<Vec<PathBuf>> {
    let mut list = Vec::new();
    for file in fs::read_dir(repo).map_err(|_| "missing FurrOS repository")? {
        let file = file.map_err(|_| "cannot inspect repository")?;
        if matches(&file.file_name().to_string_lossy(), name, sig) {
            list.push(file.path())
        }
    }
    Ok(list)
}
pub fn archive(repo: &Path, name: &str) -> Result<PathBuf> {
    let files = entries(repo, name, true)?;
    let regular = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_file());
    let packages: Vec<_> = files
        .iter()
        .filter(|p| p.extension().is_some_and(|ext| ext == "zst"))
        .collect();
    if files.len() != 2
        || packages.len() != 1
        || !regular(packages[0])
        || !regular(&packages[0].with_extension("zst.sig"))
    {
        return Err("missing or ambiguous FurrOS archive or signature");
    }
    Ok(packages[0].clone())
}
pub struct Trust {
    home: Scratch,
    key: Value,
}

// Check the small local files before starting any mirror or disk work. Read
// them again when opening the keyring, after the system clock can synchronize.
pub fn media_key(repo: &Path) -> Result<Value> {
    let pin = repo.join("furros.fingerprint");
    let fingerprint = fs::read_to_string(&pin).map_err(|e| {
        eprintln!("Cannot read {}: {e}", pin.display());
        "missing pinned fingerprint"
    })?;
    let revoked = fs::read_to_string(
        repo.parent()
            .ok_or("missing share directory")?
            .join("revoked-signers"),
    )
    .map_err(|_| "missing revocation list")?;
    let mut key = json!({"fingerprint":fingerprint,"revoked":revoked.lines().collect::<Vec<_>>()});
    key["fingerprint"] = repository::key(&key)?;
    if !repo.join("furros.gpg").is_file() {
        return Err("missing FurrOS certificate");
    }
    Ok(key)
}

impl Trust {
    pub fn fingerprint(&self) -> Result<&str> {
        self.key["fingerprint"]
            .as_str()
            .ok_or("missing fingerprint")
    }
    fn gpg(&self, flags: &[&str]) -> Result<String> {
        // Reading a compressed driver archive from the Live medium can take
        // much longer than small keyring operations, particularly under TCG.
        let timeout = if flags.contains(&"--verify") {
            let path = flags.last().ok_or("missing verification target")?;
            let bytes = fs::metadata(path)
                .map_err(|_| "missing verification target")?
                .len();
            format!("{}s", 30 + bytes.div_ceil(1 << 20).min(570))
        } else {
            "20s".to_owned()
        };
        let pre = [
            timeout.as_str(),
            "/usr/bin/gpg",
            "--no-options",
            "--homedir",
            self.home.0.to_str().ok_or("invalid keyring path")?,
            "--batch",
            "--no-autostart",
            "--no-auto-key-retrieve",
        ];
        capture("/usr/bin/timeout", &[&pre[..], flags].concat())
    }
    pub fn new() -> Result<Self> {
        Self::at(Path::new(REPO))
    }
    pub fn at(repo: &Path) -> Result<Self> {
        let mut trust = Self {
            key: media_key(repo)?,
            home: Scratch::new(Path::new("/tmp"))?,
        };
        let cert = repo.join("furros.gpg");
        let cert = cert.to_str().ok_or("invalid certificate path")?;
        trust.key["records"] = json!(trust.gpg(&["--with-colons", "--show-keys", "--", cert])?);
        repository::certificate(&trust.key)?;
        trust.gpg(&["--import", "--", cert])?;
        Ok(trust)
    }
    pub fn install_dependencies(&self, repo: &Path, boot: bool, dkms: bool) -> Result<Value> {
        self.verify(&repo.join("furros.db"))?;
        self.dependencies_at(repo, &names_at(repo, boot, dkms)?)
    }
    pub fn verify(&self, path: &Path) -> Result<()> {
        let file = path.to_str().ok_or("invalid signed path")?;
        let mut key = self.key.clone();
        let fingerprint = key["fingerprint"].as_str().ok_or("missing fingerprint")?;
        key["status"] = json!(self
            .gpg(&[
                "--assert-signer",
                fingerprint,
                "--status-fd",
                "1",
                "--verify",
                &format!("{file}.sig"),
                file
            ])
            .map_err(|e| {
                eprintln!("Signature verification failed: {file} ({e})");
                "FurrOS signature verification failed"
            })?);
        repository::signature(&key)?;
        Ok(())
    }
    pub fn dependencies(&self, names: &[&str]) -> Result<Value> {
        self.dependencies_at(Path::new(REPO), names)
    }
    pub fn dependencies_at(&self, repo: &Path, names: &[&str]) -> Result<Value> {
        verified_dependencies(
            repo,
            names,
            |path| self.verify(path),
            |path| {
                capture(
                    "/usr/bin/bsdtar",
                    &[
                        "-xOf",
                        path.to_str().ok_or("invalid package filename")?,
                        ".PKGINFO",
                    ],
                )
            },
        )
    }
}
fn verified_dependencies(
    repo: &Path,
    names: &[&str],
    verify: impl Fn(&Path) -> Result<()>,
    read: impl Fn(&Path) -> Result<String>,
) -> Result<Value> {
    let mut meta = Vec::new();
    let mut kernel_version = None;
    for name in names {
        let path = archive(repo, name)?;
        verify(&path)?;
        let rows = read(&path)?;
        if !rows
            .lines()
            .filter_map(|line| line.strip_prefix("pkgname = "))
            .eq([*name])
        {
            return Err("signed package name mismatch");
        }
        if matches!(*name, crate::kernels::CACHY | crate::kernels::CACHY_HEADERS) {
            let mut versions = rows.lines().filter_map(|s| s.strip_prefix("pkgver = "));
            let version = versions
                .next()
                .filter(|v| !v.is_empty())
                .ok_or("missing CachyOS version")?;
            if versions.next().is_some() || kernel_version.as_deref().is_some_and(|v| v != version)
            {
                return Err("CachyOS kernel and headers do not match");
            }
            kernel_version = Some(version.to_owned());
        }
        meta.push(rows);
    }
    let mut dependencies = repository::dependencies(&json!(meta))?;
    // Pacstrap and the installed-package check need a concrete provider.
    if let Some(items) = dependencies.as_array_mut() {
        for dep in items {
            if dep == "initramfs" {
                *dep = json!("mkinitcpio");
            }
        }
    }
    Ok(dependencies)
}
#[test]
fn incomplete_or_revoked_pins_fail_before_gpg() {
    let share = std::env::temp_dir().join(format!("furros-pin-test-{}", std::process::id()));
    let repo = share.join("repo");
    let pin = repo.join("furros.fingerprint");
    let revoked = share.join("revoked-signers");
    fs::create_dir(&share).unwrap();
    assert_eq!(Trust::at(&repo).err(), Some("missing pinned fingerprint"));
    fs::create_dir(&repo).unwrap();
    fs::write(&pin, "not a fingerprint").unwrap();
    assert_eq!(Trust::at(&repo).err(), Some("missing revocation list"));
    fs::write(&revoked, "A".repeat(40)).unwrap();
    assert_eq!(
        Trust::at(&repo).err(),
        Some("invalid signing key fingerprint")
    );
    fs::write(&pin, "a".repeat(40)).unwrap();
    assert_eq!(Trust::at(&repo).err(), Some("revoked signing key"));
    fs::write(&pin, "b".repeat(40)).unwrap();
    assert_eq!(Trust::at(&repo).err(), Some("missing FurrOS certificate"));
    fs::remove_file(pin).unwrap();
    fs::remove_file(revoked).unwrap();
    fs::remove_dir(repo).unwrap();
    fs::remove_dir(share).unwrap();
}

#[test]
fn detect_orphan_signature_and_reject_prefix_collision() {
    assert!(matches(
        "furrboot-1-2-any.pkg.tar.zst.sig",
        "furrboot",
        true
    ));
    assert!(!matches(
        "furrboot-1-2-any.pkg.tar.zst.sig",
        "furrboot",
        false
    ));
    assert!(!matches(
        "furrboot-tools-1-any.pkg.tar.zst",
        "furrboot",
        false
    ));
    assert!(matches(
        "xwinwrap-git-r2-any.pkg.tar.zst",
        "xwinwrap-git",
        false
    ));
}

#[test]
fn optional_boot_archive_is_unambiguous_and_verified_before_read() {
    let repo = std::env::temp_dir().join(format!("furros-boot-test-{}", std::process::id()));
    fs::create_dir(&repo).unwrap();
    let pkg = repo.join("furrboot-1.0-1-x86_64.pkg.tar.zst");
    let sig = pkg.with_extension("zst.sig");
    let other = repo.join("furrboot-1.1-1-x86_64.pkg.tar.zst");
    assert!(!names_at(&repo, true, false).unwrap().contains(&"furrboot"));
    fs::write(&sig, "fixture").unwrap();
    assert!(names_at(&repo, true, false).unwrap().contains(&"furrboot"));
    assert!(!names_at(&repo, false, false).unwrap().contains(&"furrboot"));
    assert!(archive(&repo, "furrboot").is_err());
    fs::write(&pkg, "fixture").unwrap();
    assert_eq!(archive(&repo, "furrboot").unwrap(), pkg);
    let list = &["furrboot"];
    assert_eq!(
        verified_dependencies(&repo, list, |_| Err("invalid signature"), |_| panic!()),
        Err("invalid signature")
    );
    assert!(
        verified_dependencies(&repo, list, |_| Ok(()), |_| Ok("pkgname = wrong".into())).is_err()
    );
    assert_eq!(
        verified_dependencies(
            &repo,
            list,
            |_| Ok(()),
            |_| Ok("pkgname = furrboot\ndepend = limine\n".into())
        )
        .unwrap(),
        json!(["limine"])
    );
    fs::write(&other, "second").unwrap();
    assert!(archive(&repo, "furrboot").is_err());
    fs::remove_file(other).unwrap();
    fs::remove_file(sig).unwrap();
    assert!(archive(&repo, "furrboot").is_err());
    fs::remove_file(pkg).unwrap();
    fs::remove_dir(repo).unwrap();
}

#[test]
fn signed_kernel_and_headers_must_match() {
    use crate::kernels::{CACHY, CACHY_HEADERS};
    let temp = Scratch::new(Path::new("/tmp")).unwrap();
    let repo = &temp.0;
    for dkms in [false, true] {
        let list = names_at(repo, false, dkms).unwrap();
        assert!(list.contains(&CACHY));
        assert_eq!(list.contains(&CACHY_HEADERS), dkms);
    }
    let pair = [CACHY, CACHY_HEADERS];
    for name in pair {
        for suffix in ["", ".sig"] {
            fs::write(
                repo.join(format!("{name}-7.3.10-3-x86_64.pkg.tar.zst{suffix}")),
                "fixture",
            )
            .unwrap();
        }
    }
    let resolve = |version: &str| {
        verified_dependencies(
            repo,
            &pair,
            |_| Ok(()),
            |path| {
                if path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .contains("-headers-")
                {
                    Ok(format!("pkgname = {CACHY_HEADERS}\npkgver = {version}\ndepend = {CACHY}\ndepend = pahole\n"))
                } else {
                    Ok(format!(
                        "pkgname = {CACHY}\npkgver = 7.3.10-3\ndepend = initramfs\n"
                    ))
                }
            },
        )
    };
    assert_eq!(
        resolve("7.3.10-3").unwrap(),
        json!(["mkinitcpio", "pahole"])
    );
    assert!(resolve("7.3.9-1").is_err());
}
