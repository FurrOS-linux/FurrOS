//! The previous Ubuntu and Arch channels remain separate from 4.7.
//! A 4.7 build must explicitly opt in to its own release snapshots.
use crate::{
    arch, checkout, fetch,
    inputs::{self, Pins},
    repository,
};
use anyhow::{bail, ensure, Context, Result};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    thread,
};

pub const TARGET: &str = "1.0-beta.4.6";
pub const BASE: [&str; 7] = [
    "furros-branding",
    "furros-academy",
    "furros-wallpapers",
    "furros-keyring",
    "furros-staya",
    "furros-drivers",
    "furrboot",
];
pub const APT: [&str; 6] = [
    "InRelease",
    "Release",
    "Release.gpg",
    "Packages",
    "Packages.gz",
    "furros-archive-keyring.gpg",
];
pub const PACMAN: [&str; 6] = [
    "furros.db",
    "furros.db.sig",
    "furros.files",
    "furros.files.sig",
    "furros.gpg",
    "furros.fingerprint",
];

pub fn preview_tag() -> Result<String> {
    let s = fs::read_to_string(checkout().join("tools/migration/preview-tag"))?;
    let tag = s.trim();
    ensure!(
        Regex::new(r"^v1\.0-beta\.4\.6-rc[1-9][0-9]{0,3}$")?.is_match(tag),
        "Invalid 4.6 preview tag"
    );
    Ok(tag.to_owned())
}
pub fn check_names<'a>(
    base: &str,
    entries: impl IntoIterator<Item = &'a str>,
    players: bool,
) -> Result<BTreeMap<String, String>> {
    let names: BTreeSet<_> = entries.into_iter().collect();
    let mut needed: BTreeSet<_> = BASE.into_iter().collect();
    let (meta, pattern, suffix) = match base {
        "arch" => {
            needed.insert("furros-mirrorlist");
            needed.extend(arch::DRIVERS);
            (
                PACMAN,
                r"^([a-z0-9-]+)-r?[0-9][0-9a-z.]*-[0-9]+-(?:any|x86_64)\.pkg\.tar\.zst$",
                ".pkg.tar.zst",
            )
        }
        "ubuntu" => (
            APT,
            r"^([a-z0-9-]+)_1\.0\.[0-9]{12}_(?:all|amd64)\.deb$",
            ".deb",
        ),
        _ => bail!("Unknown distribution"),
    };
    let pattern = Regex::new(pattern)?;
    let mut expected: BTreeSet<_> = meta.into_iter().map(String::from).collect();
    let mut files = BTreeMap::new();
    for &file in &names {
        if !file.ends_with(suffix) {
            continue;
        }
        let m = pattern
            .captures(file)
            .with_context(|| format!("Invalid package name {file}"))?;
        ensure!(
            files.insert(m[1].to_owned(), file.to_owned()).is_none(),
            "Duplicate package {file}"
        );
        expected.insert(file.to_owned());
        if base == "arch" {
            expected.insert(format!("{file}.sig"));
        }
    }
    if base == "arch" && (players || arch::PLAYERS.iter().any(|name| files.contains_key(*name))) {
        needed.extend(arch::PLAYERS);
    }
    ensure!(
        expected
            .iter()
            .map(String::as_str)
            .eq(names.iter().copied())
            && files.keys().map(String::as_str).eq(needed),
        "Unexpected {base} package set or missing signature"
    );
    Ok(files)
}

pub fn feed_pins(data: &Value) -> Result<(Pins, Pins)> {
    ensure!(
        data["tag"] == preview_tag()? && data.as_object().is_some_and(|o| o.len() == 3),
        "Unexpected native update release tag or missing feeds"
    );
    let arch = inputs::pins(&data["arch"])?;
    let ubuntu = inputs::pins(&data["ubuntu"])?;
    check_names("arch", arch.keys().map(String::as_str), false)?;
    check_names("ubuntu", ubuntu.keys().map(String::as_str), false)?;
    ensure!(
        !arch.keys().any(|k| ubuntu.contains_key(k)),
        "Ambiguous update assets"
    );
    Ok((arch, ubuntu))
}

pub(crate) fn legacy_arch(tag: &str) -> Result<(Value, Pins, Pins)> {
    let data = inputs::read_manifest(&checkout().join(format!("tools/arch-inputs-{TARGET}.json")))?;
    ensure!(data["tag"] == tag, "Wrong Arch snapshot tag");
    let archives = inputs::pins(&data["archives"])?;
    let lite = inputs::pins(&data["lite_indexes"])?;
    let suffix = tag.trim_start_matches("v1.0-beta.");
    ensure!(
        lite.len() == 4 && arch::INDEXES.iter().all(|n| lite.contains_key(*n)),
        "Invalid Lite indexes"
    );
    ensure!(
        archives.len() == 2
            && arch::EDITIONS
                .iter()
                .all(|e| archives.contains_key(&format!("arch-{e}-{suffix}.tar"))),
        "Invalid 4.6 snapshot names"
    );
    Ok((data, archives, lite))
}

// Only 4.6 published an embedded Rust target directory. Read it through the
// same manifest parser and release tag check as the legacy repository.
pub fn rust_source_prefix() -> Result<String> {
    let (manifest, _, _) = legacy_arch(&preview_tag()?)?;
    Ok(prefix_from_manifest(&manifest)?.to_owned())
}

fn prefix_from_manifest(manifest: &Value) -> Result<&str> {
    let prefix = manifest["rust_source_prefix"]
        .as_str()
        .context("Missing Rust source prefix in Arch build inputs")?;
    ensure!(
        prefix == "/usr/src/furros/target"
            || Regex::new(r"^/var/tmp/furros-build\.[a-zA-Z0-9]{8}/rust\z")?.is_match(prefix),
        "Invalid Rust source prefix in Arch build inputs"
    );
    Ok(prefix)
}

#[test]
fn rust_source_paths_are_limited_to_the_baked_in_locations() {
    assert_eq!(
        rust_source_prefix().unwrap(),
        "/var/tmp/furros-build.Q9v9mCrC/rust"
    );
    for prefix in [
        "/usr/src/furros/target",
        "/var/tmp/furros-build.1aBCdef4/rust",
    ] {
        let v = serde_json::json!({"rust_source_prefix": prefix});
        assert_eq!(prefix_from_manifest(&v).unwrap(), prefix);
    }
    for prefix in [
        "",
        "/tmp/rust",
        "/var/tmp/furros-build.X/rust",
        "/var/tmp/furros-build.abcdefgh/rust\n",
        "/usr/src/furros/target/",
    ] {
        let v = serde_json::json!({"rust_source_prefix": prefix});
        assert!(prefix_from_manifest(&v).is_err());
    }
    assert!(prefix_from_manifest(&Value::Null).is_err());
    assert!(prefix_from_manifest(&serde_json::json!({"rust_source_prefix":42})).is_err());
}

pub fn prepare(edition: &str, dest: &Path, cache: Option<&Path>) -> Result<()> {
    let tag = preview_tag()?;
    let data =
        inputs::read_manifest(&checkout().join(format!("tools/update-assets-{TARGET}.json")))?;
    let (mut index, _) = feed_pins(&data)?;
    let packages = check_names("arch", index.keys().map(String::as_str), false)?;
    let drivers = arch::DRIVERS.map(|n| packages[n].clone());
    if edition == "drivers" {
        let output = repository::new_destination(dest)?;
        let tmp = tempfile::tempdir_in(output.parent().unwrap())?;
        let stage = tmp.path().join("packages");
        fs::create_dir(&stage)?;
        for name in drivers {
            let path = stage.join(&name);
            if let Some(dir) = cache {
                crate::copy_new(&dir.join(&name), &path)?;
                fetch::valid_file(&path, None, &index[&name])?;
            } else {
                let urls: Vec<_> = fetch::HOSTS
                    .into_iter()
                    .map(|host| format!("https://{host}/repo/{TARGET}/x86_64/{name}"))
                    .chain([format!("{}/{tag}/{name}", fetch::RELEASES)])
                    .collect();
                fetch::fetch(&path, &urls, None, &index[&name])?;
            }
        }
        return repository::publish(&stage, &output);
    }
    ensure!(
        arch::EDITIONS.contains(&edition),
        "Expected Lite, Offline or drivers"
    );
    let (manifest, archives, lite) = legacy_arch(&tag)?;
    let name = format!(
        "arch-{edition}-{}.tar",
        tag.trim_start_matches("v1.0-beta.")
    );
    let size = manifest["archive_sizes"][&name]
        .as_u64()
        .context("Missing archive size")?;
    ensure!(
        (1..=fetch::LIMIT).contains(&size),
        "Unexpected archive size"
    );
    if edition == "lite" {
        for driver in drivers {
            index.remove(&driver);
            index.remove(&format!("{driver}.sig"));
        }
        index.extend(lite);
    }
    inputs::prepare(
        &name,
        &tag,
        (size, &archives[&name]),
        &index,
        None,
        dest,
        cache,
    )
}

pub fn refresh(edition: &str, dest: &Path) -> Result<()> {
    let output = repository::new_destination(dest)?;
    let tmp = tempfile::tempdir_in(output.parent().unwrap())?;
    let stage = tmp.path().join("packages");
    fs::create_dir(&stage)?;
    let tag = preview_tag()?;
    let data = inputs::read_manifest(&checkout().join("tools/iso-refresh-inputs.json"))?;
    let prefix = data["asset_prefix"]
        .as_str()
        .context("Missing asset prefix")?;
    let keys = ["tag", "asset_prefix", "lite", "offline", "ubuntu"];
    ensure!(
        data["tag"] == tag
            && data
                .as_object()
                .is_some_and(|m| m.len() == keys.len() && keys.iter().all(|k| m.contains_key(*k)))
            && Regex::new("^[a-z0-9-]{1,30}$")?.is_match(prefix),
        "Invalid refreshed ISO input manifest"
    );
    ensure!(
        matches!(edition, "lite" | "offline" | "ubuntu"),
        "Invalid refresh edition"
    );
    let files = inputs::pins(&data[edition])?;
    if edition == "lite" {
        ensure!(
            PACMAN.iter().all(|name| files.contains_key(*name)),
            "Incomplete refreshed ISO package repository"
        );
    } else {
        check_names(
            if edition == "offline" {
                "arch"
            } else {
                "ubuntu"
            },
            files.keys().map(String::as_str),
            false,
        )?;
    }
    let entries: Vec<_> = files.into_iter().collect();
    for group in entries.chunks(4) {
        thread::scope(|scope| -> Result<()> {
            let jobs: Vec<_> = group
                .iter()
                .map(|(name, hash)| {
                    let asset = if arch::INDEXES.contains(&name.as_str()) {
                        format!("{prefix}-{edition}-{name}")
                    } else {
                        name.clone()
                    };
                    let url = format!("{}/{tag}/{asset}", fetch::RELEASES);
                    let path = stage.join(name);
                    scope.spawn(move || fetch::fetch(&path, &[url], None, hash))
                })
                .collect();
            for job in jobs {
                job.join()
                    .map_err(|_| anyhow::anyhow!("Asset worker stopped"))??;
            }
            Ok(())
        })?;
    }
    repository::publish(&stage, &output)
}

#[test]
fn archived_46_pins_stay_separate() {
    let mut pins =
        inputs::read_manifest(&checkout().join(format!("tools/update-assets-{TARGET}.json")))
            .unwrap();
    let (arch, ubuntu) = feed_pins(&pins).unwrap();
    assert_eq!((arch.len(), ubuntu.len()), (28, 13));
    legacy_arch(&preview_tag().unwrap()).unwrap();
    let signature = arch.keys().find(|f| f.ends_with(".sig")).unwrap();
    pins["arch"].as_object_mut().unwrap().remove(signature);
    assert!(feed_pins(&pins).is_err());
    pins["tag"] = Value::from("v1.0-beta.4.7-rc2");
    assert!(feed_pins(&pins).is_err());
}
