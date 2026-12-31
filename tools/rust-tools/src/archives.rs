//! Inspect already verified pacman package archives.
use crate::{command_text, digest, regular};
use anyhow::{bail, Result};
use regex::Regex;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
pub type Archives = BTreeMap<String, (String, PathBuf)>;
pub fn archives(root: &Path) -> Result<Archives> {
    let root = root.canonicalize()?;
    let mut result = BTreeMap::new();
    let re = Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9_.+:-]*$")?;
    for p in fs::read_dir(&root)? {
        let p = p?.path();
        if !p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .ends_with(".pkg.tar.zst")
        {
            continue;
        };
        regular(&p)?;
        let text = command_text(Command::new("pacman").args(["-Qp", "--"]).arg(&p))?;
        let v: Vec<_> = text.split_whitespace().collect();
        if v.len() != 2 || v.iter().any(|x| !re.is_match(x)) {
            bail!("Cannot identify package archive {}", p.display())
        };
        if result
            .insert(v[0].to_owned(), (v[1].to_owned(), p))
            .is_some()
        {
            bail!("Multiple archives for package {}", v[0])
        }
    }
    if result.is_empty() {
        bail!("No package archives in {}", root.display())
    };
    Ok(result)
}
pub fn verify_revisions(old: &Path, new: &Path) -> Result<()> {
    compare_revisions(&archives(old)?, &archives(new)?)
}
pub fn compare_revisions(old: &Archives, new: &Archives) -> Result<()> {
    for (name, (version, path)) in new {
        if let Some((old_version, old_path)) = old.get(name) {
            let r: i32 = command_text(Command::new("vercmp").args([version, old_version]))?
                .trim()
                .parse()?;
            if r < 0 {
                bail!("{name} would downgrade from {old_version} to {version}")
            };
            if r == 0 && digest(path)? != digest(old_path)? {
                bail!("{name} reuses {old_version} for different archive bytes. Bump pkgver or pkgrel.")
            }
        }
    }
    Ok(())
}
