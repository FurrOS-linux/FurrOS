use super::{asset, download, folder, Assets, Channel, Downloads, Trust};
use crate::{digest, media, regular, repository, strict_json};
use anyhow::{ensure, Context, Result};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(m) => {
            ensure!(m.is_file(), "Expected regular file {}", path.display());
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn encode(data: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(data)?;
    bytes.push(b'\n');
    Ok(bytes)
}
#[cfg(unix)]
fn readable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o644))?;
    Ok(())
}
#[cfg(not(unix))]
fn readable(_path: &Path) -> Result<()> {
    Ok(())
}

pub(super) fn pointer(path: &Path, data: &impl Serialize) -> Result<()> {
    let bytes = encode(data)?;
    if exists(path)? && path.metadata()?.len() <= 1024 * 1024 {
        let old = fs::read(path)?;
        if old == bytes
            || strict_json::object(&old)
                .is_ok_and(|v| serde_json::to_value(data).ok().as_ref() == Some(&v))
        {
            return Ok(());
        }
    }
    let base = path.parent().context("No parent directory")?;
    let mut temp = tempfile::NamedTempFile::new_in(base)?;
    temp.write_all(&bytes)?;
    readable(temp.path())?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

#[derive(Serialize)]
struct Entry {
    iso: String,
    parts: Vec<String>,
    checksum: String,
    signature: String,
    sha256: String,
}
impl Entry {
    fn paths(&self) -> impl Iterator<Item = &str> {
        [&self.iso, &self.checksum, &self.signature]
            .into_iter()
            .chain(self.parts.iter())
            .map(String::as_str)
    }
}
#[derive(Serialize)]
pub(super) struct Index {
    tag: String,
    revision: String,
    images: Vec<Entry>,
}

fn parts(assets: &Assets, iso: &str) -> Result<Vec<String>> {
    let pre = format!("{iso}.part");
    let count = assets.keys().filter(|k| k.starts_with(&pre)).count();
    ensure!(
        (1..=999).contains(&count),
        "Missing or excessive parts for {iso}"
    );
    let names: Vec<_> = (1..=count).map(|i| format!("{pre}{i}")).collect();
    ensure!(
        names.iter().all(|n| assets.contains_key(n)),
        "Invalid ISO part sequence for {iso}"
    );
    Ok(names)
}
fn image(
    src: &impl Downloads,
    dir: &Path,
    name: String,
    assets: &Assets,
    trust: &Trust<'_>,
    existing: bool,
) -> Result<Entry> {
    let parts = parts(assets, &name)?;
    let checksum = format!("{name}.sha256");
    let signature = format!("{name}.sig");
    for (n, max) in parts
        .iter()
        .map(|n| (n, trust.step))
        .chain([(&checksum, 512), (&signature, 8192)])
    {
        let item = asset(assets, n, max)?;
        if existing {
            // The verification stream below hashes every ISO part while feeding gpgv.
            let p = dir.join(n);
            if n == &checksum || n == &signature {
                item.check(&p)?;
            } else {
                ensure!(
                    media::metadata(&p, max)? == item.size,
                    "Incorrect part size for {n}"
                );
            }
        } else {
            download(src, dir, item)?;
            readable(&dir.join(n))?;
        }
    }
    let files = media::parts(dir, &name, false)?;
    ensure!(
        files.len() == parts.len(),
        "Unexpected ISO parts for {name}"
    );
    let length = media::stage::lengths(&files, trust.step, trust.min)?;
    let actual = media::verify(dir, &name, trust.cert, false, Some(trust.media))?;
    ensure!(
        actual.length == length && actual.parts.len() == parts.len(),
        "Invalid image length for {name}"
    );
    for (n, h) in parts.iter().zip(&actual.parts) {
        ensure!(
            asset(assets, n, trust.step)?.hash()? == h,
            "Incorrect digest for {n}"
        );
    }
    let full = dir.join(&name);
    if !existing {
        let mut out = fs::File::create_new(&full)?;
        for p in &files {
            io::copy(&mut fs::File::open(p)?, &mut out)?;
        }
        readable(&full)?;
        out.sync_all()?;
    }
    regular(&full)?;
    ensure!(
        full.metadata()?.len() == length && digest(&full)? == actual.sha256,
        "Incorrect reconstructed image {name}"
    );
    Ok(Entry {
        iso: name,
        parts,
        checksum,
        signature,
        sha256: actual.sha256,
    })
}

pub(super) fn inspect(
    channel: Channel,
    src: &impl Downloads,
    dir: &Path,
    assets: &Assets,
    trust: &Trust<'_>,
    rev: &str,
    existing: bool,
) -> Result<Index> {
    let mut entries = Vec::new();
    for iso in channel.images() {
        entries.push(image(src, dir, iso, assets, trust, existing)?);
    }
    let index = Index {
        tag: channel.tag(),
        revision: rev.to_owned(),
        images: entries,
    };
    let path = dir.join("index.json");
    if existing {
        media::metadata(&path, 1 << 20)?;
        let data = strict_json::object(&fs::read(path)?)?;
        ensure!(
            data == serde_json::to_value(&index)?,
            "Cached index differs from signed files"
        );
    } else {
        pointer(&path, &index)?;
    }
    Ok(index)
}

#[cfg(unix)]
fn same(a: &Path, b: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let (a, b) = (a.metadata()?, b.metadata()?);
    Ok(a.dev() == b.dev() && a.ino() == b.ino())
}
#[cfg(not(unix))]
fn same(a: &Path, b: &Path) -> Result<bool> {
    Ok(a.metadata()?.len() == b.metadata()?.len() && digest(a)? == digest(b)?)
}

fn prepare_program(
    src: &impl Downloads,
    assets: &Assets,
    target: &Path,
    pending: &Path,
    trust: &Trust<'_>,
    name: &str,
    max: u64,
) -> Result<()> {
    for (suffix, limit) in [("", max), (".sha256", 1024), (".sig", 8192)] {
        let file = format!("{name}{suffix}");
        let a = asset(assets, &file, limit)?;
        let dst = target.join(&file);
        if exists(&dst)? {
            a.check(&dst)?;
            fs::hard_link(&dst, pending.join(&file))?;
        } else {
            download(src, pending, a)?;
            readable(&pending.join(&file))?;
        }
    }
    trust.program(pending, name, max, asset(assets, name, max)?.hash()?)
}
pub(super) fn direct(
    channel: Channel,
    src: &impl Downloads,
    root: &Path,
    dir: &Path,
    index: &Index,
    assets: &Assets,
    trust: &Trust<'_>,
) -> Result<()> {
    let exe = match channel {
        Channel::Stable => Regex::new(r"^FurrOS-Downloader-4\.7-[0-9]+\.[0-9]+\.[0-9]+\.exe$")?,
        Channel::Beta5 | Channel::Latest => {
            let version = include_str!("../../../../../src/downloader/VERSION.combined").trim();
            Regex::new(&format!(
                r"^FurrOS-Downloader-beta5-{}\.exe$",
                regex::escape(version)
            ))?
        }
    };
    let mut found = assets.keys().filter(|n| exe.is_match(n));
    let exe = found.next().context("No Windows downloader")?;
    ensure!(found.next().is_none(), "Multiple Windows downloaders");
    let releases = folder(root, "releases")?;
    let target = releases.join(&index.tag);
    let exists_before = target.try_exists()?;
    if exists_before {
        ensure!(
            target.symlink_metadata()?.is_dir(),
            "Expected a real release directory"
        );
    }
    let work = tempfile::tempdir_in(&releases)?;
    let stage = folder(work.path(), "files")?;
    prepare_program(src, assets, &target, &stage, trust, exe, 128 << 20)?;
    let migrator = match channel {
        Channel::Stable => "FurrOS-Migrate-to-4.7.sh",
        Channel::Beta5 | Channel::Latest => "FurrOS-Migrate-to-beta5.sh",
    };
    prepare_program(src, assets, &target, &stage, trust, migrator, 16 << 20)?;
    for item in &index.images {
        for name in item.paths() {
            let src = dir.join(name);
            let dst = target.join(name);
            if exists(&dst)? {
                ensure!(same(&src, &dst)?, "Conflicting direct link {name}");
            } else {
                fs::hard_link(src, stage.join(name))?;
            }
        }
    }
    if exists_before {
        for f in fs::read_dir(&stage)? {
            let f = f?;
            let dst = target.join(f.file_name());
            if exists(&dst)? {
                ensure!(same(&f.path(), &dst)?, "Conflicting direct file");
            } else {
                fs::hard_link(f.path(), dst)?;
            }
        }
    } else {
        repository::publish(&stage, &target)?;
    }
    if channel != Channel::Beta5 {
        let [lite, offline] = channel.images();
        let latest: Value = json!({"tag":index.tag,"version":channel.version(),"iso":lite,"offline_iso":offline,
            "exe":exe,"revision":index.revision});
        pointer(&releases.join("current.json"), &latest)?;
    }
    Ok(())
}
