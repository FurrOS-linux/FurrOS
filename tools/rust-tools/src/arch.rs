//! The paired Lite and Offline repositories are a single release.
use crate::{cachyos, checkout, command_text, copy_new, digest, regular, repository};
use anyhow::{bail, ensure, Context, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::Command,
};

pub const STABLE: &str = "1.0-beta.4.7";
pub const BETA: &str = "1.0-beta5";

pub fn label(v: &str) -> &str {
    match v {
        BETA => "beta5",
        _ => v.trim_start_matches("1.0-beta."),
    }
}

pub fn version() -> Result<&'static str> {
    let v = include_str!("../../../VERSION").trim();
    if !matches!(v, STABLE | BETA) {
        bail!("Unknown Arch target: {v}");
    }
    Ok(v)
}

pub const SIGNER: &str = "5F0751FABFB70AB57362FFB4B72F620D0762C85A";
pub const REQUIRED: [&str; 12] = [
    "furros-keyring",
    "furros-mirrorlist",
    "furros-desktop",
    "furros-core",
    "furros-update",
    "furros-control-center",
    "furros-report",
    "furros-branding",
    "furros-academy",
    "furros-drivers",
    "furros-staya",
    "furros-wallpapers",
];
pub const DRIVERS: [&str; 3] = [
    "lib32-nvidia-580xx-utils",
    "nvidia-580xx-utils",
    "nvidia-580xx-dkms",
];
pub const PLAYERS: [&str; 3] = [
    "mpvpaper",
    "xwinwrap-git",
    "plasma6-wallpapers-smart-video-wallpaper-reborn",
];
pub const INDEXES: [&str; 4] = [
    "furros.db",
    "furros.files",
    "furros.db.sig",
    "furros.files.sig",
];
pub const KEYS: [&str; 2] = ["furros.gpg", "furros.fingerprint"];
pub const EDITIONS: [&str; 2] = ["lite", "offline"];
const SUFFIX: &str = ".pkg.tar.zst";
const MAX_SIZE: u64 = 2 << 30;

pub fn required(edition: &str) -> Result<BTreeSet<&'static str>> {
    ensure!(
        EDITIONS.contains(&edition),
        "Unknown Arch edition: {edition}"
    );
    let mut names: BTreeSet<_> = REQUIRED
        .into_iter()
        .chain(PLAYERS)
        .chain(cachyos::PACKAGES)
        .chain(["furrboot"])
        .collect();
    if edition == "offline" {
        names.extend(DRIVERS);
    }
    Ok(names)
}
fn expected_revision(pkg: &str) -> Result<String> {
    let path = checkout()
        .join("packages/staged")
        .join(format!("{pkg}.json"));
    let meta: Value = serde_json::from_slice(&fs::read(path)?)?;
    let version = meta["pkgver"].as_str().context("missing pkgver")?;
    let release = meta["pkgrel"].as_u64().context("missing pkgrel")?;
    Ok(format!("{version}-{release}"))
}

pub fn package_pattern() -> Result<Regex> {
    Ok(Regex::new(
        r"^([a-z0-9-]+)-([0-9r][a-zA-Z0-9.+_]*-[0-9]+)-(any|x86_64)\.pkg\.tar\.zst$",
    )?)
}

/// Return exact filenames for subsequent metadata checks.
pub fn check_names<'a>(
    edition: &str,
    entries: impl IntoIterator<Item = &'a str>,
) -> Result<BTreeMap<String, String>> {
    let expected = required(edition)?;
    let names: BTreeSet<_> = entries.into_iter().collect();
    let pattern = package_pattern()?;
    let kernel = cachyos::version(&checkout())?;
    let mut files = BTreeMap::new();
    let mut paired: BTreeSet<_> = INDEXES.into_iter().chain(KEYS).map(String::from).collect();
    let mut drivers = BTreeSet::new();
    for &file in &names {
        if !file.ends_with(SUFFIX) {
            continue;
        }
        let groups = pattern
            .captures(file)
            .with_context(|| format!("Invalid package filename: {file}"))?;
        let (pkg, revision, architecture) = (&groups[1], &groups[2], &groups[3]);
        ensure!(
            expected.contains(pkg) && files.insert(pkg.to_owned(), file.to_owned()).is_none(),
            "Unknown or duplicate Arch package: {file}"
        );
        if cachyos::PACKAGES.contains(&pkg) {
            ensure!(
                revision == kernel && architecture == "x86_64",
                "Wrong CachyOS kernel or headers: {file}"
            );
        }
        if REQUIRED.contains(&pkg) {
            ensure!(
                revision == expected_revision(pkg)?,
                "Wrong revision of {pkg}"
            );
        }
        if DRIVERS.contains(&pkg) {
            drivers.insert(
                revision
                    .rsplit_once('-')
                    .context("Missing pkgrel")?
                    .0
                    .to_owned(),
            );
        }
        paired.insert(file.to_owned());
        paired.insert(format!("{file}.sig"));
    }
    for pkg in expected {
        ensure!(
            files.contains_key(pkg),
            "Missing package in {edition}: {pkg}"
        );
    }
    ensure!(
        drivers.len() <= 1,
        "NVIDIA packages must be from the same upstream release"
    );
    ensure!(
        paired.len() == names.len() && paired.iter().all(|n| names.contains(n.as_str())),
        "Unexpected repository entry or missing signature"
    );
    Ok(files)
}

pub fn filenames(root: &Path, ignore_aliases: bool) -> Result<Vec<String>> {
    let mut names = vec![];
    for ent in fs::read_dir(root)? {
        let ent = ent?;
        let name = ent
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Expected UTF-8 filenames"))?;
        if ignore_aliases && matches!(name.as_str(), "furros.db.tar.zst" | "furros.files.tar.zst") {
            continue;
        }
        regular(&ent.path())?;
        names.push(name);
    }
    names.sort();
    Ok(names)
}
pub fn sha(v: &Value) -> Result<&str> {
    let s = v.as_str().context("Expected SHA-256 string")?;
    ensure!(
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "Invalid Arch release digest"
    );
    Ok(s)
}
pub fn validate(data: &Value) -> Result<()> {
    let rows = data.as_object().context("Invalid repository manifest")?;
    ensure!(
        rows.len() == 3 && data["tag"] == format!("v{}", version()?),
        "Wrong Arch release or missing edition"
    );
    for edition in EDITIONS {
        let row = &data[edition];
        let files = row["files"]
            .as_object()
            .context("Missing package inventory")?;
        ensure!(
            row.as_object().is_some_and(|o| o.len() == 3)
                && matches!(row["size"].as_u64(), Some(1..=MAX_SIZE)),
            "Invalid archive description"
        );
        check_names(edition, files.keys().map(String::as_str))?;
        sha(&row["sha256"])?;
        for (name, digest) in files {
            sha(digest)?;
            if edition == "lite" && !INDEXES.contains(&name.as_str()) {
                ensure!(
                    data["offline"]["files"][name] == *digest,
                    "Inconsistent Lite and Offline release file: {name}"
                );
            }
        }
    }
    Ok(())
}

pub fn archive_name(edition: &str) -> Result<String> {
    ensure!(
        EDITIONS.contains(&edition),
        "Unknown Arch edition: {edition}"
    );
    Ok(format!(
        "arch-{edition}-{}.tar",
        label(version()?)
    ))
}

fn write_tar(dir: &Path, names: &[String], path: &Path) -> Result<()> {
    // Match Python tarfile.GNU_FORMAT with a fresh TarInfo for every member.
    // Send to an exclusively created descriptor, never to an existing path.
    let output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    let status = Command::new("tar")
        .current_dir(dir)
        .env_remove("TAR_OPTIONS")
        .env("LC_ALL", "C")
        .args([
            "--format=gnu",
            "--owner=0",
            "--group=0",
            "--numeric-owner",
            "--mtime=@0",
            "--mode=0644",
            "--blocking-factor=20",
            "-cf",
            "-",
            "--",
        ])
        .args(names)
        .stdout(output)
        .status()?;
    ensure!(status.success(), "Could not write {}", path.display());
    Ok(())
}

pub fn verify_core(dir: &Path, name: &str, expected: &str) -> Result<()> {
    let v = command_text(Command::new("bsdtar").current_dir(dir).args([
        "-xOf",
        name,
        "usr/share/furros/build-version",
    ]))?;
    ensure!(
        v.trim() == expected,
        "The package {name} is for a different release"
    );
    Ok(())
}

pub(crate) fn verify_edition(
    dir: &Path,
    files: &BTreeMap<String, String>,
    signer: &str,
) -> Result<()> {
    let index = repository::verify(dir, signer, files.values().cloned())?;
    for (pkg, name) in files {
        ensure!(
            index.get(name).and_then(|row| row.get("%NAME%")) == Some(pkg),
            "Index names do not match {name}"
        );
    }
    verify_core(dir, &files["furros-core"], version()?)?;
    cachyos::validate(&checkout(), dir)?;
    Ok(())
}

fn write_archive(root: &Path, edition: &str, out: &Path, signer: &str) -> Result<Value> {
    let names = filenames(root, true)?;
    let files = check_names(edition, names.iter().map(String::as_str))?;
    // Verify, hash and pack the very same private copies, including the
    // original public certificate. Re-exporting it can change its bytes.
    let scratch = tempfile::tempdir_in(out)?;
    let dir = scratch.path();
    let mut budget = MAX_SIZE;
    for name in &names {
        let src = root.join(name);
        budget = budget
            .checked_sub(fs::metadata(&src)?.len())
            .context("Repository exceeds 2 GiB")?;
        copy_new(&src, &dir.join(name))?;
    }
    verify_edition(dir, &files, signer)?;
    let mut hashes = BTreeMap::new();
    for n in &names {
        hashes.insert(n, digest(&dir.join(n))?);
    }
    let dest = out.join(archive_name(edition)?);
    write_tar(dir, &names, &dest)?;
    Ok(json!({"sha256":digest(&dest)?,"size":fs::metadata(&dest)?.len(),"files":hashes}))
}
pub fn stage(lite: &Path, offline: &Path, destination: &Path) -> Result<()> {
    stage_pinned(lite, offline, destination, SIGNER)
}
fn stage_pinned(lite: &Path, offline: &Path, destination: &Path, signer: &str) -> Result<()> {
    let output = repository::new_destination(destination)?;
    let scratch = tempfile::tempdir_in(output.parent().context("missing output parent")?)?;
    let out = scratch.path().join("ready");
    fs::create_dir(&out)?;
    let mut manifest = json!({"tag":format!("v{}",version()?)});
    for (edition, root) in EDITIONS.into_iter().zip([lite, offline]) {
        manifest[edition] = write_archive(root, edition, &out, signer)?;
    }
    validate(&manifest)?;
    let path = out.join(format!("arch-inputs-{}.json", version()?));
    fs::write(path, serde_json::to_string_pretty(&manifest)? + "\n")?;
    repository::publish(&out, &output)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(edition: &str) -> Value {
        let mut files = json!({});
        let digest = "0".repeat(64);
        for n in INDEXES.into_iter().chain(KEYS) {
            files[n] = json!(digest);
        }
        for n in required(edition).unwrap() {
            let v = if REQUIRED.contains(&n) {
                expected_revision(n).unwrap()
            } else if cachyos::PACKAGES.contains(&n) {
                cachyos::version(&checkout()).unwrap()
            } else {
                "1.0-1".into()
            };
            let name = format!("{n}-{v}-x86_64{SUFFIX}");
            files[&name] = json!(digest);
            files[format!("{name}.sig")] = json!(digest);
        }
        json!({"files":files,"sha256":digest,"size":1})
    }
    #[test]
    #[ignore = "requires a pair of disposable signed package repositories"]
    fn signed_editions() {
        let base = std::env::var("FURROS_TEST_REPOS").expect("use tests/signed-repositories.sh");
        let dir = Path::new(&base);
        let fingerprint = fs::read_to_string(dir.join("lite/furros.fingerprint")).unwrap();
        assert_ne!(fingerprint.trim(), SIGNER);
        let (lite, offline, out) = (dir.join("lite"), dir.join("offline"), dir.join("native"));
        assert!(stage(&lite, &offline, &out).is_err());
        assert!(!out.exists());
        stage_pinned(&lite, &offline, &out, fingerprint.trim()).unwrap();
        assert!(stage_pinned(&lite, &offline, &out, fingerprint.trim()).is_err());
    }
    #[test]
    fn edition_pairs() {
        let good = json!({"tag":format!("v{}",version().unwrap()),"lite":row("lite"),"offline":row("offline")});
        validate(&good).unwrap();
        let mut bad = good.clone();
        bad["lite"]["files"]["furros.gpg"] = json!("f".repeat(64));
        assert!(validate(&bad).is_err());
        bad = good.clone();
        bad["offline"]["files"]
            .as_object_mut()
            .unwrap()
            .remove("furros.db.sig");
        assert!(validate(&bad).is_err());
        for v in [json!(false), json!(0), json!(MAX_SIZE + 1), json!(1.75)] {
            bad = good.clone();
            bad["lite"]["size"] = v;
            assert!(validate(&bad).is_err());
        }
        bad = good.clone();
        bad["lite"]["sha256"] = json!("G".repeat(64));
        assert!(validate(&bad).is_err());
        bad = good.clone();
        bad["offline"] = good["lite"].clone();
        assert!(validate(&bad).is_err());
        bad = good.clone();
        bad["tag"] = json!("v0");
        assert!(validate(&bad).is_err());
    }
    #[test]
    fn paired_revision_architecture_and_signature() {
        let original = row("offline");
        let files = original["files"].as_object().unwrap();
        for (prefix, change) in [
            ("nvidia-580xx-dkms-", "nvidia-580xx-dkms-580.5-2-x86_64"),
            ("furros-core-", "furros-core-0-0-any"),
            ("linux-cachyos-headers-", "linux-cachyos-headers-1-1-any"),
        ] {
            let from = files
                .keys()
                .find(|f| f.starts_with(prefix) && f.ends_with(SUFFIX))
                .unwrap()
                .trim_end_matches(SUFFIX);
            let broken = files
                .keys()
                .map(|n| n.replace(from, change))
                .collect::<Vec<_>>();
            assert!(check_names("offline", broken.iter().map(String::as_str)).is_err());
        }
        assert!(check_names("extra", files.keys().map(String::as_str)).is_err());
        assert!(check_names(
            "offline",
            files.keys().map(String::as_str).chain(["stray.sig"])
        )
        .is_err());
    }

    #[test]
    fn tar_is_deterministic_and_exclusive() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("pkg"), "fixture").unwrap();
        let (a, b) = (root.join("a.tar"), root.join("b.tar"));
        let names = ["pkg".to_string()];
        write_tar(root, &names, &a).unwrap();
        write_tar(root, &names, &b).unwrap();
        assert_eq!(digest(&a).unwrap(), digest(&b).unwrap());
        assert_eq!(fs::metadata(&a).unwrap().len(), 10240);
        assert!(write_tar(root, &names, &a).is_err());
    }
}
