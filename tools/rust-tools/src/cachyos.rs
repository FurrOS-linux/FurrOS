//! Validate the two kernel package artifacts against the checked-in PKGBUILD.
use crate::{command_text, digest, regular};
use anyhow::{bail, Context, Result};
use regex::Regex;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
pub const PACKAGES: [&str; 2] = ["linux-cachyos", "linux-cachyos-headers"];
pub fn version(root: &Path) -> Result<String> {
    let s = fs::read_to_string(root.join("kernel/linux-cachyos/PKGBUILD"))?;
    let mut values = vec![];
    for (key, pat) in [
        ("_major", r"[0-9]+\.[0-9]+"),
        ("_minor", r"[0-9]+"),
        ("pkgrel", r"[0-9]+"),
    ] {
        let re = Regex::new(&format!(r"(?m)^{key}=({pat})$"))?;
        let v: Vec<_> = re.captures_iter(&s).map(|c| c[1].to_owned()).collect();
        if v.len() != 1 {
            bail!("Ambiguous CachyOS build version")
        };
        values.push(v[0].clone())
    }
    Ok(format!("{}.{}-{}", values[0], values[1], values[2]))
}
fn validate_with(
    root: &Path,
    dir: &Path,
    metadata: impl Fn(&Path, &str) -> Result<String>,
) -> Result<Vec<PathBuf>> {
    let v = version(root)?;
    let d = digest(&root.join("kernel/linux-cachyos/PKGBUILD"))?;
    let mut files = vec![];
    for name in PACKAGES {
        let filename = format!("{name}-{v}-x86_64.pkg.tar.zst");
        let path = dir.join(&filename);
        let re = Regex::new(&format!(
            r"^{}-[0-9].*\.pkg\.tar\.zst$",
            regex::escape(name)
        ))?;
        let mut matching = vec![];
        for x in fs::read_dir(dir)? {
            let x = x?;
            if re.is_match(&x.file_name().to_string_lossy()) {
                matching.push(x.path())
            }
        }
        if matching != vec![path.clone()] || regular(&path).is_err() {
            bail!("Expected just one {filename} in {}", dir.display())
        };
        let info = metadata(&path, ".PKGINFO")?;
        let build = metadata(&path, ".BUILDINFO")?;
        for (k, value) in [
            ("pkgname", name),
            ("pkgbase", PACKAGES[0]),
            ("arch", "x86_64"),
            ("pkgver", v.as_str()),
        ] {
            let line = format!("{k} = {value}");
            let prefix = format!("{k} = ");
            if info
                .lines()
                .filter(|l| l.starts_with(&prefix))
                .collect::<Vec<_>>()
                != vec![line.as_str()]
            {
                bail!("Wrong {k} for {filename}")
            }
        }
        let row = format!("pkgbuild_sha256sum = {d}");
        if build
            .lines()
            .filter(|l| l.starts_with("pkgbuild_sha256sum = "))
            .collect::<Vec<_>>()
            != vec![row.as_str()]
        {
            bail!("{filename} was built from a different CachyOS recipe")
        };
        if name == PACKAGES[1] && !info.lines().any(|l| l == "depend = linux-cachyos") {
            bail!("Missing CachyOS kernel dependency in headers")
        };
        files.push(path)
    }
    Ok(files)
}
fn metadata(path: &Path, member: &str) -> Result<String> {
    command_text(Command::new("bsdtar").arg("-xOqf").arg(path).arg(member))
}
pub fn stage(root: &Path, dir: &Path, target: &Path) -> Result<()> {
    let pair = validate_with(root, dir, metadata)?;
    for name in PACKAGES {
        let re = Regex::new(&format!(
            r"^{}-[0-9].*\.pkg\.tar\.zst.*$",
            regex::escape(name)
        ))?;
        for p in fs::read_dir(target)? {
            if re.is_match(&p?.file_name().to_string_lossy()) {
                bail!("Destination already contains {name} files")
            }
        }
    }
    let mut created = vec![];
    let result = (|| -> Result<()> {
        for p in pair {
            let output = target.join(p.file_name().context("missing package name")?);
            let mut source = fs::File::open(p)?;
            let mut dest = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)?;
            created.push(output);
            std::io::copy(&mut source, &mut dest)?;
        }
        validate_with(root, target, metadata)?;
        Ok(())
    })();
    if result.is_err() {
        for p in created {
            let _ = fs::remove_file(p);
        }
    }
    result
}

pub fn validate(root: &Path, dir: &Path) -> Result<()> {
    validate_with(root, dir, metadata).map(|_| ())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkout;
    #[test]
    fn fixtures() {
        let root = checkout();
        let v = version(&root).unwrap();
        let d = digest(&root.join("kernel/linux-cachyos/PKGBUILD")).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        for name in PACKAGES {
            fs::write(
                tmp.path().join(format!("{name}-{v}-x86_64.pkg.tar.zst")),
                name,
            )
            .unwrap()
        }
        let valid = |p: &Path, m: &str| {
            let name = fs::read_to_string(p)?;
            Ok(if m == ".PKGINFO" {
                format!("pkgname = {name}\npkgbase = linux-cachyos\narch = x86_64\npkgver = {v}\ndepend = linux-cachyos\n")
            } else {
                format!("pkgbuild_sha256sum = {d}\n")
            })
        };
        assert_eq!(validate_with(&root, tmp.path(), valid).unwrap().len(), 2);
        fs::write(
            tmp.path()
                .join("linux-cachyos-headers-0.1-1-x86_64.pkg.tar.zst"),
            "bad",
        )
        .unwrap();
        assert!(validate_with(&root, tmp.path(), valid).is_err());
    }
}
