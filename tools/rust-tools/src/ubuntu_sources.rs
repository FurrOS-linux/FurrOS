//! Configure APT in a disposable Ubuntu Live root, after debootstrap.
//! The Ubuntu system archives and the historical FurrOS 4.6 channel are independent.
use crate::{apt, arch, digest, fetch, legacy_feeds, regular};
use anyhow::{ensure, Context, Result};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

const UBUNTU: &str = "etc/apt/furros-ubuntu.mirrors";
const SECURITY: &str = "etc/apt/furros-security.mirrors";
const MAIN: &str = "etc/apt/sources.list";
const PROJECT: &str = "etc/apt/furros-46.mirrors";
const SUBSCRIPTION: &str = "etc/apt/sources.list.d/furros-46.list";
const KEY: &str = "usr/share/keyrings/furros-archive-keyring.gpg";
const KEYFILE: &str = "furros-archive-keyring.gpg";
const CACHE: &str = "var/lib/furros/apt-repo";
const MARKER: &str = "usr/share/furros/ubuntu-live";

fn checked(root: &Path, rel: &str) -> Result<PathBuf> {
    let file = root.join(rel);
    ensure!(file.canonicalize()? == file, "Unexpected symlink: {file:?}");
    Ok(file)
}

fn live_root(root: &Path, version: &str) -> Result<PathBuf> {
    let root = root.canonicalize()?;
    ensure!(
        root.parent().is_some() && root.is_dir(),
        "Expected a staged Live root"
    );
    let file = checked(&root, MARKER)?;
    regular(&file)?;
    ensure!(
        fs::read_to_string(file)?.trim() == version,
        "Expected Ubuntu Live {version}"
    );
    Ok(root)
}

fn ubuntu_mirrors(hosts: [&str; 3]) -> String {
    hosts
        .into_iter()
        .map(|name| format!("https://{name}/ubuntu/\n"))
        .collect()
}
fn system_files() -> [(&'static str, String); 3] {
    let archives = ubuntu_mirrors([
        "archive.ubuntu.com",
        "mirror.selectel.ru",
        "mirrors.edge.kernel.org",
    ]);
    let updates = ubuntu_mirrors([
        "security.ubuntu.com",
        "archive.ubuntu.com",
        "mirror.selectel.ru",
    ]);
    let list = [
        "resolute",
        "resolute-updates",
        "resolute-backports",
        "resolute-security",
    ]
    .into_iter()
    .map(|suite| {
        let file = if suite.ends_with("-security") {
            SECURITY
        } else {
            UBUNTU
        };
        format!("deb mirror+file:/{file} {suite} main restricted universe multiverse\n")
    })
    .collect();
    [(UBUNTU, archives), (SECURITY, updates), (MAIN, list)]
}

fn legacy_files() -> Result<[(&'static str, String); 2]> {
    let mut list = String::new();
    for host in fetch::HOSTS {
        list.push_str(&format!(
            "https://{host}/repo/{}/apt/amd64/\n",
            legacy_feeds::TARGET
        ));
    }
    list.push_str(&format!(
        "{}/{}/\n",
        fetch::RELEASES,
        legacy_feeds::preview_tag()?
    ));
    Ok([
        (PROJECT, list),
        (
            SUBSCRIPTION,
            format!("deb [signed-by=/{KEY}] mirror+file:/{PROJECT} ./\n"),
        ),
    ])
}

fn save_temp(parent: &Path, bytes: &[u8], mode: Option<fs::Permissions>) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    if let Some(perms) = mode {
        file.as_file().set_permissions(perms)?;
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o644))?;
        }
    }
    file.as_file().sync_all()?;
    Ok(file)
}
struct Prepared {
    path: PathBuf,
    file: NamedTempFile,
    backup: Option<NamedTempFile>,
}
impl Prepared {
    fn new(root: &Path, rel: &str, body: String, replace: bool) -> Result<Self> {
        let path = root.join(rel);
        let parent = path.parent().context("Missing APT parent")?;
        ensure!(
            parent.canonicalize()? == parent,
            "Unexpected symlink: {parent:?}"
        );
        let backup = match fs::symlink_metadata(&path) {
            Ok(meta) => {
                ensure!(
                    replace && meta.is_file(),
                    "Unexpected existing APT source: {path:?}"
                );
                Some(save_temp(
                    parent,
                    &fs::read(&path)?,
                    Some(meta.permissions()),
                )?)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let file = save_temp(parent, body.as_bytes(), None)?;
        Ok(Self { path, file, backup })
    }
}
fn apply(changes: impl IntoIterator<Item = Prepared>) -> Result<()> {
    let mut done = vec![];
    for Prepared { path, file, backup } in changes {
        let change = || -> Result<()> {
            if let Some(old) = &backup {
                regular(&path)?;
                ensure!(
                    fs::read(&path)? == fs::read(old.path())?,
                    "APT source changed: {path:?}"
                );
                file.persist(&path)?;
            } else {
                file.persist_noclobber(&path)?;
            }
            Ok(())
        };
        if let Err(failure) = change() {
            for (file, old) in done.into_iter().rev() {
                match old {
                    Some(original) => {
                        NamedTempFile::persist(original, file)?;
                    }
                    None => fs::remove_file(file)?,
                }
            }
            return Err(failure);
        }
        done.push((path, backup));
    }
    Ok(())
}
fn install<const N: usize>(root: &Path, files: [(&str, String); N], replace: bool) -> Result<()> {
    let changes = files
        .into_iter()
        .map(|(rel, body)| Prepared::new(root, rel, body, replace))
        .collect::<Result<Vec<_>>>()?;
    apply(changes)
}
pub fn system(root: &Path) -> Result<()> {
    let root = live_root(root, arch::version()?)?;
    install(&root, system_files(), true)
}

fn subscribe(root: &Path, pin: &str) -> Result<()> {
    let root = live_root(root, legacy_feeds::TARGET)?;
    let installed = checked(&root, KEY)?;
    let repo = checked(&root, CACHE)?;
    regular(&installed)?;
    apt::verify_pinned(&repo, legacy_feeds::TARGET, pin)?;
    ensure!(
        digest(&installed)? == digest(&repo.join(KEYFILE))?,
        "Installed APT keyring differs from verified repository"
    );
    install(&root, legacy_files()?, false)
}
pub fn legacy(root: &Path) -> Result<()> {
    subscribe(root, arch::SIGNER)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use tempfile::TempDir;
    fn tree(version: &str) -> TempDir {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        for path in [MARKER, KEY, PROJECT, SUBSCRIPTION] {
            fs::create_dir_all(p.join(path).parent().unwrap()).unwrap();
        }
        fs::write(p.join(MARKER), version).unwrap();
        d
    }
    #[test]
    fn system_lists_never_enable_the_project_channel() {
        let d = tree(arch::version().unwrap());
        let root = d.path();
        fs::write(root.join(MAIN), "bootstrap").unwrap();
        for _ in 0..2 {
            system(root).unwrap();
            for (file, data) in system_files() {
                assert_eq!(fs::read_to_string(root.join(file)).unwrap(), data);
                assert_eq!(
                    fs::metadata(root.join(file)).unwrap().permissions().mode() & 0o777,
                    0o644
                );
            }
            assert!(!root.join(PROJECT).exists());
            assert!(!root.join(SUBSCRIPTION).exists());
        }
        let text = fs::read_to_string(root.join(MAIN)).unwrap();
        assert_eq!(text.lines().count(), 4);
        assert!(text.contains("furros-security.mirrors resolute-security"));
        assert!(fs::read_to_string(root.join(SECURITY))
            .unwrap()
            .starts_with("https://security.ubuntu.com/ubuntu/\n"));
        assert!(legacy(root).is_err());
    }
    #[test]
    fn wrong_target_or_link_leaves_files_alone() {
        let d = tree("wrong");
        let p = d.path();
        assert!(system(p).is_err());
        fs::write(p.join(MARKER), arch::version().unwrap()).unwrap();
        fs::write(p.join(UBUNTU), "saved").unwrap();
        symlink(p.join(UBUNTU), p.join(MAIN)).unwrap();
        assert!(system(p).is_err());
        assert_eq!(fs::read_to_string(p.join(UBUNTU)).unwrap(), "saved");
        assert!(!p.join(SECURITY).exists());
        assert!(system(Path::new("/")).is_err());
    }
    #[test]
    fn concurrent_creation_rolls_back_earlier_replacements() {
        let d = tree(arch::version().unwrap());
        let p = d.path();
        fs::write(p.join(UBUNTU), "original").unwrap();
        let prepared = system_files()
            .into_iter()
            .map(|(f, b)| Prepared::new(p, f, b, true).unwrap())
            .collect::<Vec<_>>();
        fs::write(p.join(MAIN), "new settings").unwrap();
        assert!(apply(prepared).is_err());
        assert_eq!(fs::read_to_string(p.join(UBUNTU)).unwrap(), "original");
        assert_eq!(fs::read_to_string(p.join(MAIN)).unwrap(), "new settings");
        assert!(!p.join(SECURITY).exists());
    }
    #[test]
    #[ignore = "requires signed-repositories.sh"]
    fn signed_subscription() {
        let d = tree(legacy_feeds::TARGET);
        let p = d.path();
        let base = std::env::var_os("FURROS_TEST_REPOS").unwrap();
        let base = Path::new(&base);
        let pin = fs::read_to_string(base.join("arch46/furros.fingerprint")).unwrap();
        assert_ne!(pin.trim(), arch::SIGNER);
        fs::create_dir_all(p.join(CACHE)).unwrap();
        for file in fs::read_dir(base.join("apt46")).unwrap() {
            let file = file.unwrap();
            fs::copy(file.path(), p.join(CACHE).join(file.file_name())).unwrap();
        }
        fs::write(p.join(KEY), "unrelated").unwrap();
        assert!(subscribe(p, pin.trim()).is_err());
        fs::copy(p.join(CACHE).join(KEYFILE), p.join(KEY)).unwrap();
        assert!(legacy(p).is_err());
        assert!(!p.join(PROJECT).exists());
        assert!(!p.join(SUBSCRIPTION).exists());
        subscribe(p, pin.trim()).unwrap();
        assert!(subscribe(p, pin.trim()).is_err());
        for (rel, wanted) in legacy_files().unwrap() {
            assert_eq!(fs::read_to_string(p.join(rel)).unwrap(), wanted);
        }
        assert_eq!(
            fs::read_to_string(p.join(PROJECT)).unwrap().lines().count(),
            4
        );
        assert!(!p.join(MAIN).exists());
    }
}
