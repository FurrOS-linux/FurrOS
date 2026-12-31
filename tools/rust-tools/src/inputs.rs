//! Pinned release inputs for 4.7. Development builds may reuse only the
//! third-party pairs from the immutable, published 4.7 inventory.
use crate::{arch, cachyos, checkout, digest, fetch, regular, repository};
use anyhow::{ensure, Context, Result};
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io,
    path::Path,
};
pub type Pins = BTreeMap<String, String>;
pub fn read_manifest(file: &Path) -> Result<Value> {
    regular(file)?;
    ensure!(
        file.metadata()?.len() <= 4 * 1024 * 1024,
        "Oversized manifest"
    );
    crate::strict_json::object(&fs::read(file)?)
}
pub fn archived_inputs() -> Result<Value> {
    let bytes =
        fs::read_to_string(checkout().join(format!("tools/arch-inputs-{}.json", arch::STABLE)))?
            .replace("\r\n", "\n");
    ensure!(
        format!("{:x}", Sha256::digest(bytes.as_bytes()))
            == "cbab2b86b788d263a7436bdf2a3c9a77d4bae853c9ae2eb0bed0353b48f9c418",
        "Archived 4.7 package inventory changed"
    );
    Ok(serde_json::from_str(&bytes)?)
}
pub fn pins(value: &Value) -> Result<Pins> {
    let names = Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._+-]{0,159}$")?;
    let files = value.as_object().context("Expected file inventory")?;
    ensure!(!files.is_empty(), "No files specified");
    files
        .iter()
        .map(|(name, v)| {
            ensure!(names.is_match(name), "Invalid archive filename: {name}");
            Ok((name.to_owned(), arch::sha(v)?.to_owned()))
        })
        .collect()
}
pub fn unpack(
    archive: &Path,
    dest: &Path,
    expected: &Pins,
    selection: Option<&BTreeSet<String>>,
) -> Result<()> {
    extract(archive, dest, Some(expected), selection)
}

fn extract(
    archive: &Path,
    dest: &Path,
    expected: Option<&Pins>,
    selection: Option<&BTreeSet<String>>,
) -> Result<()> {
    regular(archive)?;
    let names = Regex::new(r"^[A-Za-z0-9][a-zA-Z0-9._+-]{0,159}$")?;
    let mut missing = expected.cloned().unwrap_or_default();
    let mut tar = tar::Archive::new(io::BufReader::new(File::open(archive)?));
    let mut budget = 2u64 << 30;
    for entry in tar.entries()? {
        let mut member = entry?;
        let path = member.path_bytes();
        let name = std::str::from_utf8(path.as_ref())?;
        let ty = member.header().entry_type();
        if ty.is_dir() && matches!(name, "." | "./") {
            continue;
        }
        let name = name.strip_prefix("./").unwrap_or(name);
        let len = member.size();
        ensure!(
            ty.is_file() && (1..=fetch::LIMIT).contains(&len) && names.is_match(name),
            "Unexpected snapshot member: {name}"
        );
        budget = budget
            .checked_sub(len)
            .context("Repository exceeds 2 GiB")?;
        let hash = missing.remove(name);
        ensure!(
            expected.is_none() || hash.is_some(),
            "Duplicate or unexpected file {name}"
        );
        let file = dest.join(name);
        let selected = selection.is_none_or(|set| set.contains(name));
        let n = io::copy(&mut member, &mut File::create_new(&file)?)?;
        ensure!(n == len, "Short file: {file:?}");
        if let Some(h) = hash {
            ensure!(digest(&file)? == h, "Wrong bytes in {file:?}");
        }
        if !selected {
            fs::remove_file(file)?;
        }
    }
    ensure!(
        missing.is_empty(),
        "Incomplete Arch snapshot: {:?}",
        missing.keys()
    );
    if let (Some(set), Some(expected)) = (selection, expected) {
        ensure!(
            set.iter().all(|f| expected.contains_key(f)),
            "Incomplete external package set"
        );
    }
    Ok(())
}

// The reviewed checksum selects the draft before its per-file manifest is
// available. The signed build rechecks the repository in the Arch container.
pub fn unpack_draft(archive: &Path, edition: &str, hash: &str, dest: &Path) -> Result<()> {
    ensure!(
        arch::version()? == arch::RC2 && arch::EDITIONS.contains(&edition),
        "Expected an RC2 edition"
    );
    regular(archive)?;
    let size = archive.metadata()?.len();
    ensure!((1..=(2u64 << 30)).contains(&size), "Invalid archive size");
    ensure!(digest(archive)? == hash, "Unexpected draft archive digest");
    let out = repository::new_destination(dest)?;
    let temp = tempfile::tempdir_in(out.parent().context("missing output parent")?)?;
    let stage = temp.path().join("packages");
    fs::create_dir(&stage)?;
    extract(archive, &stage, None, None)?;
    let names = arch::filenames(&stage, false)?;
    arch::check_names(edition, names.iter().map(String::as_str))?;
    ensure!(
        digest(archive)? == hash,
        "Draft archive changed while unpacking"
    );
    repository::publish(&stage, &out)
}

fn materialize(
    row: &Value,
    edition: &str,
    external: bool,
    dest: &Path,
    cache: Option<&Path>,
) -> Result<()> {
    let version = if external {
        arch::STABLE
    } else {
        arch::version()?
    };
    let label = version
        .strip_prefix("1.0-beta.")
        .context("Unknown target")?;
    let name = format!("arch-{edition}-{label}.tar");
    let selection = if external {
        Some(external_pairs(edition, &row["files"])?)
    } else {
        None
    };
    let files = pins(&row["files"])?;
    let size = row["size"].as_u64().context("Missing archive size")?;
    ensure!((1..=(2 << 30)).contains(&size), "Unexpected archive size");
    prepare(
        &name,
        &format!("v{version}"),
        (size, arch::sha(&row["sha256"])?),
        &files,
        selection.as_ref(),
        dest,
        cache,
    )
}

pub fn prepare(
    name: &str,
    tag: &str,
    expected: (u64, &str),
    files: &Pins,
    selection: Option<&BTreeSet<String>>,
    dest: &Path,
    cache: Option<&Path>,
) -> Result<()> {
    let (size, hash) = expected;
    let out = repository::new_destination(dest)?;
    let temp = tempfile::tempdir_in(out.parent().unwrap())?;
    let stage = temp.path().join("packages");
    fs::create_dir(&stage)?;
    let archive = if let Some(dir) = cache {
        let path = dir.join(name);
        fetch::valid_file(&path, Some(size), hash)?;
        path
    } else {
        let path = temp.path().join(name);
        fetch::fetch(&path, &fetch::release_urls(tag, name), Some(size), hash)?;
        path
    };
    unpack(&archive, &stage, files, selection)?;
    repository::publish(&stage, &out)
}

fn external_pairs(edition: &str, files: &Value) -> Result<BTreeSet<String>> {
    let mut needed: BTreeSet<_> = arch::PLAYERS.into_iter().chain(cachyos::PACKAGES).collect();
    if edition == "offline" {
        needed.extend(arch::DRIVERS);
    }
    let mut selected = BTreeSet::new();
    let files = files.as_object().context("Missing 4.7 package inventory")?;
    let pattern = arch::package_pattern()?;
    for name in files.keys() {
        if let Some(m) = pattern.captures(name) {
            if needed.remove(&m[1]) {
                let sig = format!("{name}.sig");
                ensure!(
                    files.contains_key(&sig),
                    "External package without signature: {name}"
                );
                selected.extend([name.clone(), sig]);
            }
        }
    }
    ensure!(needed.is_empty(), "Missing external packages: {needed:?}");
    Ok(selected)
}
fn ubuntu_pins(data: &Value, tag: &str) -> Result<Pins> {
    ensure!(
        data["tag"] == tag,
        "Expected APT inputs for {tag}. Supply a signed draft for this checkout or build local packages."
    );
    let files = pins(&data["ubuntu"])?;
    crate::legacy_feeds::check_names("ubuntu", files.keys().map(String::as_str), false)?;
    Ok(files)
}

pub(crate) fn prepare_ubuntu(
    data: &Value,
    target: &str,
    pin: &str,
    dest: &Path,
    cache: Option<&Path>,
) -> Result<()> {
    let tag = format!("v{target}");
    let files = ubuntu_pins(data, &tag)?;
    let out = repository::new_destination(dest)?;
    let temp = tempfile::tempdir_in(out.parent().context("Missing output parent")?)?;
    let stage = temp.path().join("apt");
    fs::create_dir(&stage)?;
    for (name, hash) in &files {
        let path = stage.join(name);
        if let Some(dir) = cache {
            crate::copy_new(&dir.join(name), &path)?;
            fetch::valid_file(&path, None, hash)?;
        } else {
            fetch::fetch(&path, &fetch::release_urls(&tag, name), None, hash)?;
        }
    }
    crate::apt::verify_pinned(&stage, target, pin)?;
    repository::publish(&stage, &out)
}

pub fn prepare_47(edition: &str, dest: &Path, cache: Option<&Path>, external: bool) -> Result<()> {
    if edition == "ubuntu" {
        ensure!(!external, "External-only inputs require Arch");
        let data = read_manifest(&checkout().join("tools/iso-refresh-inputs.json"))?;
        return prepare_ubuntu(&data, arch::version()?, arch::SIGNER, dest, cache);
    }
    ensure!(
        arch::EDITIONS.contains(&edition),
        "4.7 requires Lite, Offline or Ubuntu"
    );
    let data = if external {
        archived_inputs()?
    } else {
        let path = checkout().join(format!("tools/arch-inputs-{}.json", arch::version()?));
        let data = read_manifest(&path)
            .with_context(|| format!("Missing or invalid inputs {}", path.display()))?;
        arch::validate(&data)?;
        data
    };
    materialize(&data[edition], edition, external, dest, cache)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_sources_only_give_complete_external_pairs() {
        let data = archived_inputs().unwrap();
        assert_eq!(data["tag"], "v1.0-beta.4.7");
        for (edition, n) in [("lite", 10), ("offline", 16)] {
            let entries = &data[edition]["files"];
            let result = external_pairs(edition, entries).unwrap();
            assert_eq!(result.len(), n);
            assert!(!result
                .iter()
                .any(|name| name.starts_with("furros-") || name.starts_with("furrboot-")));
            let sig = result.iter().find(|f| f.ends_with(".sig")).unwrap();
            let mut broken = entries.clone();
            broken.as_object_mut().unwrap().remove(sig);
            assert!(external_pairs(edition, &broken).is_err());
        }
    }
    #[test]
    fn unpack_checks_the_whole_archive_even_for_a_subset() {
        let hash = format!("{:x}", Sha256::digest(b"abc"));
        let files = Pins::from([("one".into(), hash.clone()), ("two".into(), hash)]);
        let select = BTreeSet::from(["one".into()]);
        for (second, kind, success) in [
            ("two", 0, true),
            ("bad", 0, false),
            ("one", 0, false),
            ("two", 1, false),
            ("two", 2, false),
            ("two", 3, false),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let archive = tmp.path().join("files.tar");
            let mut tar = tar::Builder::new(File::create(&archive).unwrap());
            for (file, kind) in [("one", 0), (second, kind)] {
                if kind == 3 {
                    continue;
                }
                let mut h = tar::Header::new_gnu();
                let content = if kind == 1 { b"xyz" } else { b"abc" };
                if kind == 2 {
                    h.set_entry_type(tar::EntryType::Symlink);
                }
                h.set_size(3);
                h.set_mode(0o644);
                tar.append_data(&mut h, file, &content[..]).unwrap();
            }
            tar.finish().unwrap();
            assert_eq!(
                unpack(&archive, tmp.path(), &files, Some(&select)).is_ok(),
                success
            );
            if success {
                assert_eq!(fs::read(tmp.path().join("one")).unwrap(), b"abc");
                assert!(!tmp.path().join("two").exists());
            }
        }
    }
}
