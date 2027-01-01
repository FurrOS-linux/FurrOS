//! Compare package files using libarchive without installing the packages.
use super::{files::*, normalized, read_nonempty};
use crate::{digest, regular, repo_index, staged};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn owner<'a>(
    path: &str,
    defs: &'a BTreeMap<String, staged::Package>,
) -> Result<&'a str> {
    // A package can own an entire directory or one selected file.
    let mut rules = BTreeSet::new();
    for ancestor in Path::new(path)
        .ancestors()
        .filter(|p| !p.as_os_str().is_empty())
    {
        rules.extend(staged::owners_for(
            ancestor.to_str().context("Expected UTF-8 name")?,
            defs,
        ));
    }
    if rules.is_empty() {
        if let Some(new) = replacement(path) {
            return owner(new, defs);
        }
    }
    ensure!(rules.len() == 1, "Expected one staged owner for {path}");
    Ok(rules.first().unwrap().0.as_str())
}

pub(super) struct Archive {
    path: PathBuf,
    filename: String,
}
impl Archive {
    pub fn select(repo: &Path, entries: &[String], pkg: &str) -> Result<Option<Self>> {
        let prefix = format!("{pkg}-");
        let matches = |file: &&String| {
            file.strip_prefix(&prefix)
                .is_some_and(|s| matches!(s.as_bytes().first(), Some(b'0'..=b'9' | b'r')))
        };
        let matching = entries.iter().filter(matches);
        let files = matching
            .clone()
            .filter(|f| f.ends_with(".pkg.tar.zst"))
            .collect::<Vec<_>>();
        let sigs = matching
            .filter(|f| f.ends_with(".pkg.tar.zst.sig"))
            .collect::<Vec<_>>();
        if pkg == "furrboot" && files.is_empty() && sigs.is_empty() {
            return Ok(None);
        }
        ensure!(
            files.len() == 1 && sigs.len() == 1 && *sigs[0] == format!("{}.sig", files[0]),
            "Expected one {pkg} archive and its corresponding signature"
        );
        let path = repo.join(files[0]);
        regular(&path)?;
        regular(&repo.join(sigs[0]))?;
        Ok(Some(Self {
            filename: files[0].to_owned(),
            path,
        }))
    }
    pub fn is_x86_64(&self) -> bool {
        self.filename.ends_with("-x86_64.pkg.tar.zst")
    }
    pub fn indexed(&self, pkg: &str, index: &repo_index::Index) -> Result<Value> {
        let name = &self.filename;
        let fields = index
            .0
            .get(name)
            .with_context(|| format!("Repository lacks {name}"))?;
        let sha = digest(&self.path)?;
        ensure!(
            fields.get("%NAME%").is_some_and(|n| n == pkg)
                && fields.get("%SHA256SUM%") == Some(&sha),
            "Embedded repository index does not match {name}"
        );
        let bytes = STANDARD.decode(
            fields
                .get("%PGPSIG%")
                .context("Missing index signature data")?,
        )?;
        let sig = read_nonempty(&self.path.with_file_name(format!("{name}.sig")))?;
        ensure!(
            bytes == sig,
            "Embedded index has a different signature for {name}"
        );
        Ok(json!({"artifact":name,"sha256":sha}))
    }
    fn get(&self, member: &str) -> Result<Option<Vec<u8>>> {
        let out = Command::new("bsdtar")
            .arg("-xOf")
            .arg(&self.path)
            .arg(member)
            .output()?;
        Ok((out.status.success() && !out.stdout.is_empty()).then_some(out.stdout))
    }
    pub fn read(&self, member: &str) -> Result<Vec<u8>> {
        self.get(member)?
            .with_context(|| format!("{} has no readable {member}", self.filename))
    }
    pub fn matches(&self, member: &str, sha: &str, compat: bool) -> Result<bool> {
        let Some(data) = self.get(member)? else {
            ensure!(compat, "{} has no readable {member}", self.filename);
            return Ok(false);
        };
        Ok(format!("{:x}", Sha256::digest(data)) == sha)
    }
    pub fn link(&self, member: &str, target: &str) -> Result<bool> {
        let out = Command::new("bsdtar")
            .arg("-tvf")
            .arg(&self.path)
            .arg(member)
            .output()?;
        let text = std::str::from_utf8(&out.stdout)?;
        Ok(out.status.success()
            && text.lines().count() == 1
            && text.starts_with('l')
            && text
                .trim_end_matches('\n')
                .ends_with(&format!(" {member} -> {target}")))
    }

    pub fn furrboot(
        &self,
        tree: &Path,
        expected: Option<&Path>,
        local: bool,
        report: &mut Value,
    ) -> Result<()> {
        let sources = tree.join("bootloader/furros");
        let build = fs::read_to_string(sources.join("PKGBUILD"))?.replace("\r\n", "\n");
        let field = |key: &str| -> Result<String> {
            let pattern = Regex::new(&format!(r"(?m)^{key}=([0-9][0-9.]*)$"))?;
            let mut rows = pattern.captures_iter(&build);
            let value = rows.next().context("Missing FurrBoot revision")?[1].to_owned();
            ensure!(rows.next().is_none(), "Ambiguous FurrBoot {key}");
            Ok(value)
        };
        let version = format!("{}-{}", field("pkgver")?, field("pkgrel")?);
        let info = String::from_utf8(self.read(".PKGINFO")?)?;
        for (key, wanted) in [("pkgver", version.as_str()), ("arch", "x86_64")] {
            let prefix = format!("{key} = ");
            ensure!(
                info.lines()
                    .filter_map(|row| row.strip_prefix(&prefix))
                    .eq([wanted]),
                "FurrBoot package version/architecture is stale. Expected {version} for x86_64"
            );
        }
        for (member, source) in FURRBOOT_FILES {
            let file = sources.join(source);
            let wanted = if matches!(source, "btrfs_x64.efi" | "limine-furros.png") {
                read_nonempty(&file)?
            } else {
                normalized(&file)?
            };
            ensure!(
                self.read(member)? == wanted,
                "FurrBoot package has stale {member}"
            );
        }
        let bytes = self.read(FURRBOOT_EFI)?;
        ensure!(
            bytes.starts_with(b"MZ"),
            "FurrBoot package does not contain a PE/COFF EFI image"
        );
        let pins = fs::read_to_string(tree.join("src/downloader/assets/furrboot.sha256"))?;
        let sha = verify_efi_bytes(&bytes, expected, local, &pins)?;
        report["package_version"] = json!(version);
        report["efi_sha256"] = json!(sha);
        Ok(())
    }
}

// Disposable builds contain a fresh PE timestamp. The original build output
// is the reference for that job only. Never add its hash to Windows repair.
fn verify_efi_bytes(
    bytes: &[u8],
    expected: Option<&Path>,
    local: bool,
    pins: &str,
) -> Result<String> {
    ensure!(!local || expected.is_some(), "Missing local EFI reference");
    if let Some(efi) = expected {
        ensure!(
            bytes == read_nonempty(efi)?,
            "FurrBoot package contains a different EFI file from the tested build"
        );
    }
    let sha = format!("{:x}", Sha256::digest(bytes));
    let pattern = Regex::new("^[a-f0-9]{64}$")?;
    let mut listed = BTreeSet::new();
    ensure!(
        pins.lines().all(|l| pattern.is_match(l) && listed.insert(l))
            && !listed.is_empty()
            && (local || listed.contains(sha.as_str())),
        "Check the signed FurrBoot file against the Windows repair list before release"
    );
    Ok(sha)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disposable_efi_requires_exact_bytes_and_cannot_authorize_a_release() {
        let f = tempfile::NamedTempFile::new().unwrap();
        let reference = Some(f.path());
        let bytes = b"MZ-local";
        fs::write(f.path(), bytes).unwrap();
        let pins = format!("{:x}", Sha256::digest(b"MZ-official"));
        let hash = verify_efi_bytes(bytes, reference, true, &pins).unwrap();
        assert!(verify_efi_bytes(b"MZ-other", reference, true, &pins).is_err());
        assert!(verify_efi_bytes(bytes, None, true, &pins).is_err());
        assert!(verify_efi_bytes(bytes, reference, false, &pins).is_err());
        assert!(verify_efi_bytes(bytes, reference, true, "").is_err());
        assert!(verify_efi_bytes(bytes, reference, false, &hash).is_ok());
    }
    #[test]
    fn directory_and_renamed_files() {
        let defs = staged::manifests(&crate::checkout().join("packages/staged")).unwrap();
        for path in binaries()
            .chain(SPLIT_SOURCES.map(|(p, _)| p))
            .chain(CENTER_ALIASES.map(|(p, _)| p))
        {
            owner(path, &defs).unwrap();
        }
        assert_eq!(
            owner("usr/lib/furros/deepin_lock.py", &defs).unwrap(),
            "furros-core"
        );
        assert_eq!(
            owner("usr/lib/furros/drivers/repair_x11.py", &defs).unwrap(),
            "furros-drivers"
        );
        assert_eq!(
            owner("usr/lib/furros/academy/refresh_tray.py", &defs).unwrap(),
            "furros-control-center"
        );
        assert!(owner("usr/lib/furros/academy/missing.py", &defs).is_err());
    }
    #[test]
    fn orphan_or_duplicate_archives_are_rejected() {
        let root = tempfile::tempdir().unwrap();
        let sig = "furrboot-1.0-x86_64.pkg.tar.zst.sig";
        assert!(Archive::select(root.path(), &[], "furrboot")
            .unwrap()
            .is_none());
        assert!(Archive::select(root.path(), &[sig.into()], "furrboot").is_err());
        let file = sig.strip_suffix(".sig").unwrap();
        for name in [file, sig] {
            fs::write(root.path().join(name), "test").unwrap();
        }
        let mut entries = vec![file.to_owned(), sig.to_owned()];
        assert!(Archive::select(root.path(), &entries, "furrboot")
            .unwrap()
            .unwrap()
            .is_x86_64());
        entries.push("furrboot-2.0-x86_64.pkg.tar.zst".into());
        assert!(Archive::select(root.path(), &entries, "furrboot").is_err());
    }
}
