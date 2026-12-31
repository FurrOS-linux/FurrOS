//! Pair the archived 4.6 native feeds. New Arch images use arch_release
//! and new Ubuntu images must pass the version of the active checkout.
use crate::{
    apt, arch, checkout, copy_new, digest,
    inputs::{self, Pins},
    legacy_feeds::{self, TARGET},
    repository,
};
use anyhow::{ensure, Context, Result};
use serde_json::json;
use std::{fs, path::Path};

pub fn expected_assets(tag: &str) -> Result<Pins> {
    ensure!(
        tag == legacy_feeds::preview_tag()?,
        "Wrong native update tag"
    );
    let file = checkout().join(format!("tools/update-assets-{TARGET}.json"));
    let (arch, ubuntu) = legacy_feeds::feed_pins(&inputs::read_manifest(&file)?)?;
    let (_, archives, _) = legacy_feeds::legacy_arch(tag)?;
    let mut result = Pins::new();
    for (name, hash) in arch.into_iter().chain(ubuntu).chain(archives) {
        ensure!(
            result.insert(name, format!("sha256:{hash}")).is_none(),
            "Repeated release asset"
        );
    }
    Ok(result)
}

fn verify_arch_at(dir: &Path, pin: &str) -> Result<()> {
    let names = arch::filenames(dir, false)?;
    let files = legacy_feeds::check_names("arch", names.iter().map(String::as_str), false)?;
    let index = repository::verify(dir, pin, files.values().cloned())?;
    for (pkg, name) in &files {
        ensure!(
            index.get(name).and_then(|row| row.get("%NAME%")) == Some(pkg),
            "Index names do not match {name}"
        );
    }
    arch::verify_core(dir, &files["furros-branding"], TARGET)
}
pub fn verify_arch(dir: &Path) -> Result<()> {
    verify_arch_at(&dir.canonicalize()?, arch::SIGNER)
}
pub fn verify_ubuntu(dir: &Path) -> Result<()> {
    apt::verify_pinned(dir, TARGET, arch::SIGNER)
}

pub fn stage(arch: &Path, ubuntu: &Path, dest: &Path) -> Result<()> {
    stage_pinned(arch, ubuntu, dest, arch::SIGNER)
}
fn stage_pinned(arch: &Path, ubuntu: &Path, dest: &Path, pin: &str) -> Result<()> {
    let output = repository::new_destination(dest)?;
    ensure!(
        !output.starts_with(checkout().canonicalize()?),
        "Choose a new directory outside Git"
    );
    let temp = tempfile::tempdir_in(output.parent().context("Missing output parent")?)?;
    let result = temp.path().join("stage");
    let mut data = json!({"tag":legacy_feeds::preview_tag()?});
    for (base, source, subdir) in [("arch", arch, "x86_64"), ("ubuntu", ubuntu, "apt/amd64")] {
        let names = arch::filenames(source, false)?;
        legacy_feeds::check_names(base, names.iter().map(String::as_str), true)?;
        let dir = result.join("repo").join(TARGET).join(subdir);
        fs::create_dir_all(&dir)?;
        let mut budget = 2_u64 << 30;
        for name in &names {
            let input = source.join(name);
            let len = input.metadata()?.len();
            ensure!(len > 0, "Empty input {name}");
            budget = budget
                .checked_sub(len)
                .context("Repository exceeds 2 GiB")?;
            copy_new(&input, &dir.join(name))?;
        }
        if base == "arch" {
            verify_arch_at(&dir, pin)?;
        } else {
            apt::verify_pinned(&dir, TARGET, pin)?;
        }
        let mut files = Pins::new();
        for name in names {
            files.insert(name.clone(), digest(&dir.join(&name))?);
        }
        data[base] = serde_json::to_value(files)?;
    }
    legacy_feeds::feed_pins(&data)?;
    fs::write(
        result.join(format!("update-assets-{TARGET}.json")),
        serde_json::to_string_pretty(&data)? + "\n",
    )?;
    repository::publish(&result, &output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_release_pins() {
        let tag = legacy_feeds::preview_tag().unwrap();
        let all = expected_assets(&tag).unwrap();
        assert_eq!(
            all.values().filter(|v| v.starts_with("sha256:")).count(),
            43
        );
        assert!(expected_assets(&format!("v{}", arch::BETA)).is_err());
    }
    #[test]
    #[ignore = "requires disposable signed repositories"]
    fn signed_feeds() {
        let base = std::env::var("FURROS_TEST_REPOS").expect("use tests/signed-repositories.sh");
        let dir = Path::new(&base);
        let fingerprint = fs::read_to_string(dir.join("arch46/furros.fingerprint")).unwrap();
        let pin = fingerprint.trim();
        assert_ne!(pin, arch::SIGNER);
        let (a, u, result) = (dir.join("arch46"), dir.join("apt46"), dir.join("feeds"));
        assert!(stage(&a, &u, &result).is_err());
        assert!(!result.exists());
        assert!(verify_ubuntu(&u).is_err());
        stage_pinned(&a, &u, &result, pin).unwrap();
        assert!(stage_pinned(&a, &u, &result, pin).is_err());
        let target = arch::version().unwrap();
        let current = dir.join("apt47");
        assert!(apt::verify_pinned(&u, target, pin).is_err());
        assert!(apt::verify_pinned(&current, TARGET, pin).is_err());
        apt::verify_pinned(&current, target, pin).unwrap();
        let stale = dir.join("apt47-stale");
        assert!(apt::verify_pinned(&stale, target, pin).is_err());
        let swap = dir.join("apt47-swap");
        assert!(apt::verify_pinned(&swap, target, pin).is_err());
        let bad = dir.join("apt47-index");
        assert!(apt::verify_pinned(&bad, target, pin).is_err());
        let inventory = |repo: &Path| {
            let names = arch::filenames(repo, false).unwrap();
            let files: Pins = names
                .into_iter()
                .map(|name| {
                    let sha = digest(&repo.join(&name)).unwrap();
                    (name, sha)
                })
                .collect();
            json!({"tag":format!("v{target}"), "ubuntu":files})
        };
        let approved = inventory(&current);
        let fresh = dir.join("verified-apt");
        let prepare = |input: &serde_json::Value, cache: &Path, out: &Path| {
            inputs::prepare_ubuntu(input, target, pin, out, Some(cache))
        };
        let mut old = approved.clone();
        old["tag"] = json!(format!("v{TARGET}"));
        assert!(prepare(&old, &current, &fresh).is_err());
        assert!(!fresh.exists());
        for case in [&u, &stale, &swap, &bad] {
            assert!(prepare(&inventory(case), case, &fresh).is_err());
            assert!(prepare(&approved, case, &fresh).is_err());
            assert!(!fresh.exists());
        }
        prepare(&approved, &current, &fresh).unwrap();
        assert_eq!(inventory(&fresh), approved);
        assert!(prepare(&approved, &current, &fresh).is_err());
        // Other tests reuse this signed archive. Corrupt only an independent copy.
        let broken = dir.join("apt46-truncated");
        fs::create_dir(&broken).unwrap();
        for entry in fs::read_dir(&u).unwrap() {
            let item = entry.unwrap();
            fs::copy(item.path(), broken.join(item.file_name())).unwrap();
        }
        let changed = fs::read_dir(&broken)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|f| f.extension().is_some_and(|e| e == "deb"))
            .unwrap();
        fs::write(changed, b"truncated").unwrap();
        let invalid = dir.join("invalid-pair");
        assert!(stage_pinned(&a, &broken, &invalid, pin).is_err());
        assert!(!invalid.exists());
    }
}
