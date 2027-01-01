//! Verify a Live filesystem against its package set, source tree and release pins.
//! The installer separately authenticates the signed repository before staging.
mod archive;
mod files;
mod layout;
mod live;
mod mirrors;
mod native;
use self::archive::Archive;
use self::files::*;
use self::layout::Layout;
use crate::{cachyos, digest, extract, regular, repo_index, staged};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repository {
    Any,
    Signed,
    Source,
}
pub struct Options {
    pub version: String,
    pub repository_version: Option<String>,
    pub repository: Repository,
    pub checkout: PathBuf,
    pub against_checkout: bool,
    pub require_furrboot: bool,
    pub expected_efi: Option<PathBuf>,
    pub local_furrboot: bool,
    pub published: bool,
}
impl Options {
    fn repo_version(&self) -> &str {
        self.repository_version.as_deref().unwrap_or(&self.version)
    }

    fn allow_local_efi(&self, signer: &str, servers: &[String]) -> bool {
        self.local_furrboot
            && !self.published
            && self.repo_version() == self.version
            && self.repository == Repository::Signed
            && self.expected_efi.is_some()
            && !signer.eq_ignore_ascii_case(crate::arch::SIGNER)
            && servers.is_empty()
    }
}
fn read_nonempty(path: &Path) -> Result<Vec<u8>> {
    ensure!(path.is_file(), "Missing file {}", path.display());
    let data = fs::read(path).with_context(|| format!("Reading {}", path.display()))?;
    ensure!(!data.is_empty(), "Empty file {}", path.display());
    Ok(data)
}
fn normalized(path: &Path) -> Result<Vec<u8>> {
    let bytes = read_nonempty(path)?;
    Ok(String::from_utf8(bytes)?.replace("\r\n", "\n").into_bytes())
}

fn entries(repo: &Path) -> Result<Vec<String>> {
    match fs::read_dir(repo) {
        Ok(list) => list
            .map(|item| {
                item?
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("Invalid package filename"))
            })
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}

fn install_set(repo: &Path) -> Result<BTreeMap<String, String>> {
    let mut list = BTreeMap::new();
    for file in entries(repo)? {
        if INSTALL_ARCHIVES.into_iter().any(|pattern| {
            let (prefix, suffix) = pattern.trim_end_matches('*').split_once('*').unwrap();
            file.strip_prefix(prefix)
                .is_some_and(|s| s.contains(suffix))
        }) {
            regular(&repo.join(&file))?;
            list.insert(file.clone(), digest(&repo.join(&file))?);
        }
    }
    Ok(list)
}
fn against_staging(root: &Path, stage: &Path) -> Result<()> {
    for name in [BACKEND.to_owned(), REVOKED.to_owned()]
        .into_iter()
        .chain(REPO_METADATA.map(|s| format!("{REPO}/{s}")))
    {
        regular(&root.join(&name))?;
        regular(&stage.join(&name))?;
        ensure!(
            digest(&root.join(&name))? == digest(&stage.join(&name))?,
            "Staged file changed in ISO: {name}"
        );
    }
    ensure!(
        install_set(&root.join(REPO))? == install_set(&stage.join(REPO))?,
        "Embedded packages or signatures differ from staging"
    );
    Ok(())
}

pub fn inspect(root: &Path, opts: &Options, iso: bool) -> Result<Value> {
    let live::Live {
        hashes,
        aliases,
        mut report,
    } = live::inspect(root, opts, iso)?;
    let version = opts.repo_version();
    let repo = root.join(REPO);
    let list = entries(&repo)?;
    let has_repo = list.iter().any(|f| f.ends_with(".pkg.tar.zst"))
        || repo.join("furros.fingerprint").is_file();
    if !has_repo {
        ensure!(
            opts.repository != Repository::Signed
                && !opts.require_furrboot
                && !opts.local_furrboot
                && opts.expected_efi.is_none()
                && !opts.published,
            "The ISO does not embed a signed FurrOS package repository"
        );
        report["repository"] = json!("source");
        return Ok(report);
    }
    ensure!(
        opts.repository != Repository::Source,
        "The ISO unexpectedly embeds a FurrOS package repository"
    );
    let signer = live::text(&repo, "furros.fingerprint")?
        .trim()
        .to_ascii_uppercase();
    ensure!(
        signer.len() == 40 && signer.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid FurrOS repository fingerprint"
    );
    report["repository_signer"] = json!(signer);
    for file in ["furros.gpg", "furros.db.sig", "furros.files.sig"] {
        read_nonempty(&repo.join(file))?;
    }
    let index = repo_index::describe(&repo, "furros.db")?;
    ensure!(
        index == repo_index::describe(&repo, "furros.files")?,
        "Embedded repository indexes disagree"
    );
    let mode = Layout::from(version);
    let split = mode >= Layout::Split;
    let defs = if split {
        staged::manifests(&opts.checkout.join("packages/staged"))?
    } else {
        BTreeMap::new()
    };
    let inputs = if split {
        defs.keys()
            .map(String::as_str)
            .chain(["furrboot"])
            .chain(cachyos::PACKAGES)
            .collect::<Vec<_>>()
    } else {
        PACKAGE_INPUTS.to_vec()
    };
    let mut selected = BTreeMap::new();
    let mut packages = json!({});
    for name in inputs {
        if let Some(archive) = Archive::select(&repo, &list, name)? {
            packages[name] = archive.indexed(name, &index)?;
            selected.insert(name, archive);
        } else {
            ensure!(
                !index.1.contains(name),
                "Embedded repository lists {name} without its archive"
            );
        }
    }
    let package = |name: &str| {
        selected
            .get(name)
            .with_context(|| format!("Missing {name} archive"))
    };
    let owner = |path: &str| -> Result<&Archive> {
        package(if split {
            archive::owner(path, &defs)?
        } else {
            "furros-branding"
        })
    };
    if mode >= Layout::Center {
        ensure!(
            owner(CENTER_EXE)?.is_x86_64(),
            "The package containing Control Center must target x86_64"
        );
    }
    if mode == Layout::Native {
        for name in binaries() {
            ensure!(
                owner(name)?.is_x86_64(),
                "Expected x86_64 package for {name}"
            );
        }
    }
    let installed = String::from_utf8(owner(VERSION)?.read(VERSION)?)?
        .trim()
        .to_owned();
    ensure!(
        installed == version,
        "Stale branding package installs {installed}. Expected {version}"
    );
    let compatibility = version != opts.version;
    let mut changes = vec![];
    for (name, sha) in hashes {
        if !owner(&name)?.matches(&name, &sha, compatibility)? {
            changes.push(name);
        }
    }
    for (name, target) in aliases {
        if !owner(name)?.link(name, target)? {
            changes.push(name.into());
        }
    }
    if !changes.is_empty() && (!compatibility || opts.published) {
        bail!(
            "Live payload and installed packages differ in {}",
            changes.join(", ")
        )
    }
    if split {
        cachyos::validate(&opts.checkout, &repo)?;
        let version = cachyos::version(&opts.checkout)?;
        for name in cachyos::PACKAGES {
            packages[name]["version"] = json!(version);
        }
    }
    let config =
        String::from_utf8(package("furros-mirrorlist")?.read("etc/pacman.d/furros-mirrorlist")?)?;
    let servers = mirrors::servers(
        &config,
        version,
        opts.against_checkout && Layout::from(&opts.version) >= Layout::Center,
        opts.published,
    )?;
    if opts.local_furrboot {
        ensure!(
            opts.allow_local_efi(&signer, &servers),
            "Local FurrBoot requires a disposable offline repository and the original EFI"
        );
        report["local_furrboot"] = json!(true);
    }
    if let Some(boot) = selected.get("furrboot") {
        boot.furrboot(
            &opts.checkout,
            opts.expected_efi.as_deref(),
            opts.local_furrboot,
            &mut packages["furrboot"],
        )?;
    } else {
        ensure!(
            !opts.require_furrboot && opts.expected_efi.is_none(),
            "The signed repository does not contain FurrBoot"
        );
    }
    if opts.published {
        ensure!(
            !compatibility,
            "The ISO explicitly uses an older repository version for compatibility testing"
        );
        if let Some(stable) = mirrors::published(&repo, &opts.checkout, version, &servers)? {
            report["unchanged_stable_mirrors"] = json!(stable);
        }
        report["published_indexes_match"] = json!(true);
    }
    report["repository"] = json!("signed");
    report["packages"] = packages;
    report["update_mirrors"] = json!(servers);
    report["installed_version"] = json!(installed);
    report["compatibility_differences"] = json!(changes);
    Ok(report)
}

fn workspace(iso: &Path) -> PathBuf {
    #[cfg(not(target_os = "linux"))]
    let _ = iso;
    // Honor the build workspace even if it is smaller than /var/tmp.
    for name in ["TMPDIR", "TMP", "TEMP"] {
        if let Some(dir) = std::env::var_os(name).filter(|s| !s.is_empty()) {
            return dir.into();
        }
    }
    let dir = std::env::temp_dir();
    #[cfg(target_os = "linux")]
    if dir == Path::new("/tmp") {
        use rustix::fs::{access, statvfs, Access};
        let free = |path: &Path| {
            statvfs(path)
                .ok()
                .map(|s| s.f_bavail.saturating_mul(s.f_frsize))
        };
        let disk = Path::new("/var/tmp");
        if let (Ok(meta), Some(ram), Some(available)) = (iso.metadata(), free(&dir), free(disk)) {
            if ram < meta.len().saturating_add(512 << 20)
                && available > ram
                && disk.is_dir()
                && access(disk, Access::WRITE_OK | Access::EXEC_OK).is_ok()
            {
                return disk.into();
            }
        }
    }
    dir
}

pub fn inspect_iso(
    iso: &Path,
    opts: &Options,
    stage: Option<&Path>,
    extractor: Option<&Path>,
) -> Result<Value> {
    let work = tempfile::Builder::new()
        .prefix("furros-iso-payload-")
        .tempdir_in(workspace(iso))?;
    let paths = layout::extract_paths(&opts.checkout)?;
    if let Some(program) = extractor {
        let status = Command::new(program.canonicalize()?)
            .arg(iso.canonicalize()?)
            .arg(work.path())
            .args(&paths)
            .stdout(Stdio::null())
            .status()?;
        ensure!(status.success(), "Reading ISO with native extractor failed");
    } else {
        extract::inspect(iso, work.path(), &paths)?;
    }
    let root = work.path().join("root");
    if let Some(air) = stage {
        against_staging(&root, air)?;
    }
    inspect(&root, opts, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn development_efi_never_applies_to_official_or_online_packages() {
        let mut opts = Options {
            version: crate::arch::BETA.into(),
            repository_version: None,
            repository: Repository::Signed,
            checkout: PathBuf::new(),
            against_checkout: true,
            require_furrboot: true,
            expected_efi: Some("fresh.efi".into()),
            local_furrboot: true,
            published: false,
        };
        let disposable = "A".repeat(40);
        assert!(opts.allow_local_efi(&disposable, &[]));
        assert!(!opts.allow_local_efi(crate::arch::SIGNER, &[]));
        assert!(!opts.allow_local_efi(&disposable, &["https://example.test/".into()]));
        opts.published = true;
        assert!(!opts.allow_local_efi(&disposable, &[]));
        opts.published = false;
        opts.repository_version = Some(crate::arch::STABLE.into());
        assert!(!opts.allow_local_efi(&disposable, &[]));
        opts.repository_version = None;
        opts.expected_efi = None;
        assert!(!opts.allow_local_efi(&disposable, &[]));
    }

    #[test]
    fn stage_equality_includes_signatures_and_optional_archives() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        for path in [a.path(), b.path()] {
            fs::create_dir_all(path.join(REPO)).unwrap();
            fs::create_dir_all(path.join(BACKEND).parent().unwrap()).unwrap();
            for name in [BACKEND.to_owned(), REVOKED.to_owned()]
                .into_iter()
                .chain(REPO_METADATA.map(|s| format!("{REPO}/{s}")))
                .chain([format!("{REPO}/linux-cachyos-1.pkg.tar.zst.sig")])
            {
                fs::write(path.join(&name), &name).unwrap();
            }
        }
        against_staging(a.path(), b.path()).unwrap();
        fs::write(
            a.path().join(REPO).join("linux-cachyos-1.pkg.tar.zst.sig"),
            "changed",
        )
        .unwrap();
        assert!(against_staging(a.path(), b.path()).is_err());
    }
}
