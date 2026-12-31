//! Build in a private directory on the destination filesystem. The signing
//! program only receives finished artifacts, never a build command.
use crate::{
    archives::{archives, compare_revisions, Archives},
    checkout, copy_new, repo_index,
};
use anyhow::{bail, Context, Result};
use regex::Regex;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn new_destination(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().context("missing output name")?;
    let parent = path.parent().context("missing parent directory")?;
    let base = if parent.as_os_str().is_empty() {
        env::current_dir()?
    } else {
        parent.canonicalize()?
    };
    let output = base.join(name);
    match fs::symlink_metadata(&output) {
        Ok(_) => bail!("Choose a new destination"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(output),
        Err(e) => Err(e.into()),
    }
}

pub fn publish(candidate: &Path, output: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        renameat_with(CWD, candidate, CWD, output, RenameFlags::NOREPLACE)?;
    }
    #[cfg(not(target_os = "linux"))]
    fs::rename(candidate, new_destination(output)?)?;
    Ok(())
}

pub fn verify_and_stage(input: &Path, pin: &str, staged: &Path) -> Result<()> {
    run("stage", input, pin, Some(staged))
}
pub fn verify(
    input: &Path,
    pin: &str,
    names: impl IntoIterator<Item = String>,
) -> Result<std::collections::BTreeMap<String, repo_index::Fields>> {
    run("verify-signatures", input, pin, None)?;
    repo_index::verify(input, names)
}

fn run(mode: &str, input: &Path, pin: &str, output: Option<&Path>) -> Result<()> {
    let checkout = checkout();
    let mut command = Command::new("bash");
    command
        .arg(checkout.join("tools/repository.sh"))
        .arg(mode)
        .arg(input)
        .arg(pin)
        .arg(checkout.join("profile/airootfs/usr/share/furros/revoked-signers"));
    if let Some(dst) = output {
        let checker = env::current_exe()?.with_file_name("verify_repository_index");
        crate::regular(&checker)
            .context("Build verify_repository_index alongside the repository tools")?;
        command.arg(dst).arg("--index-tool").arg(checker);
    }
    if !command.status()?.success() {
        bail!("Repository validation failed for {}", input.display());
    }
    Ok(())
}

fn copy_pair(path: &Path, target: &Path) -> Result<()> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("Unsupported package filename")?;
    if !Regex::new(r"^[A-Za-z0-9][A-Za-z0-9.+_:-]*\.pkg\.tar\.zst$")?.is_match(name) {
        bail!("Unexpected package name: {name}");
    }
    copy_new(path, &target.join(name))?;
    let sig = format!("{name}.sig");
    copy_new(&path.with_file_name(&sig), &target.join(&sig))
        .with_context(|| format!("Cannot stage detached signature for {name}"))
}

fn replacements(mut previous: Archives, updates: Archives) -> Result<Archives> {
    if updates.is_empty() || updates.keys().any(|k| !previous.contains_key(k)) {
        bail!("A component update must replace existing packages");
    }
    if updates.iter().all(|(k, update)| previous[k].0 == update.0) {
        bail!("No version changes")
    }
    previous.extend(updates);
    Ok(previous)
}

pub fn compose(base: &Path, updates: &Path, output: &Path, pin: &str) -> Result<()> {
    let output = new_destination(output)?;
    if !Regex::new(r"^[0-9A-F]{40}$")?.is_match(pin) {
        bail!("Expected the pinned repository signing fingerprint");
    }
    let scratch = tempfile::tempdir_in(output.parent().context("No output parent")?)?;
    let old = scratch.path().join("base");
    let delta = scratch.path().join("delta");
    let new = scratch.path().join("candidate");
    verify_and_stage(&base.canonicalize()?, pin, &old)?;
    for dir in [&delta, &new] {
        fs::create_dir(dir)?;
        for name in ["furros.fingerprint", "furros.gpg"] {
            copy_new(&old.join(name), &dir.join(name))?;
        }
    }
    for entry in fs::read_dir(updates)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .ends_with(".pkg.tar.zst")
        {
            copy_pair(&entry.path(), &delta)?;
        }
    }
    // repository.sh verifies detached signatures with the pinned certificate
    // before pacman reads metadata from any replacement archive.
    run("index", &delta, pin, None)?;
    let previous = archives(&old)?;
    let changes = archives(&delta)?;
    compare_revisions(&previous, &changes)?;
    let combined = replacements(previous, changes)?;
    let mut names = vec![];
    for (_, path) in combined.values() {
        copy_pair(path, &new)?;
        names.push(
            path.file_name()
                .context("Missing archive name")?
                .to_string_lossy()
                .into_owned(),
        );
    }
    run("index", &new, pin, None)?;
    repo_index::verify(&new, names)?;
    publish(&new, &output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_existing_packages_with_some_change() {
        let row = |name: &str, version: &str| {
            Archives::from([(
                name.to_owned(),
                (version.to_owned(), PathBuf::from("fixture")),
            )])
        };
        let old = row("one", "1-1");
        assert!(replacements(old.clone(), Archives::new()).is_err());
        assert!(replacements(old.clone(), old.clone()).is_err());
        assert!(replacements(old.clone(), row("two", "1-2")).is_err());
        let next = replacements(old, row("one", "1-2")).unwrap();
        assert_eq!(next["one"].0, "1-2");
    }
    #[test]
    fn never_replace_a_destination_that_appears_during_assembly() {
        let scratch = tempfile::tempdir().unwrap();
        let dst = new_destination(&scratch.path().join("output")).unwrap();
        let candidate = scratch.path().join("ready");
        fs::create_dir(&candidate).unwrap();
        fs::create_dir(&dst).unwrap();
        assert!(publish(&candidate, &dst).is_err());
        assert!(candidate.is_dir());
        assert!(new_destination(&dst).is_err());
    }
}
