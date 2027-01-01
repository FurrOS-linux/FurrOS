//! Validate an offline export of the draft against the tested release files.
use super::{
    images, keyring, metadata, plan,
    stage::{lengths, Image, Pins},
    verify, ISO_SIGNER, MAX_LENGTH, MIN_LENGTH, PART_BYTES,
};
use crate::{arch, checkout, command_text, digest, inputs, repository, signed_status};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
    process::Command,
    time::SystemTime,
};

pub(super) const REPO: &str = "FurrOS-linux/FurrOS";
pub const MANIFEST: &str = "FurrOS-release.json";
const MAX_MANIFEST: u64 = 4 * 1024 * 1024;
type Files = BTreeMap<String, String>;
type Inventory = BTreeMap<String, Stamp>;
#[derive(Debug, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: SystemTime,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    changed: (i64, i64),
}
fn inventory(dir: &Path) -> Result<Inventory> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    ensure!(
        fs::symlink_metadata(dir)?.is_dir(),
        "Expected a directory of assets"
    );
    let mut files = Inventory::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Expected UTF-8 filenames"))?;
        let m = fs::symlink_metadata(entry.path())?;
        ensure!(
            m.is_file() && m.len() > 0 && m.len() <= 2 << 30,
            "Invalid release asset: {name}"
        );
        let stamp = Stamp {
            size: m.len(),
            modified: m.modified()?,
            #[cfg(unix)]
            inode: m.ino(),
            #[cfg(unix)]
            changed: (m.ctime(), m.ctime_nsec()),
        };
        files.insert(name, stamp);
    }
    Ok(files)
}

fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) struct Trust<'a> {
    pub(super) cert: &'a Path,
    pub(super) media: &'a str,
    pub(super) package: &'a str,
    pub(super) step: u64,
    pub(super) min: u64,
}
impl<'a> Trust<'a> {
    pub(super) fn stable(cert: &'a Path) -> Self {
        Self {
            cert,
            media: ISO_SIGNER,
            package: arch::SIGNER,
            step: PART_BYTES,
            min: MIN_LENGTH,
        }
    }
    pub(super) fn signature(&self, dir: &Path, name: &str) -> Result<()> {
        let home = tempfile::tempdir()?;
        let sig = dir.join(format!("{name}.sig"));
        metadata(&sig, 8192)?;
        let rows = command_text(
            Command::new("gpgv")
                .arg("--homedir")
                .arg(home.path())
                .args(["--status-fd", "1", "--keyring"])
                .arg(self.cert.canonicalize()?)
                .arg(sig.canonicalize()?)
                .arg(dir.join(name).canonicalize()?),
        )?;
        ensure!(
            signed_status::signed_by(&rows, self.media)
                && rows
                    .lines()
                    .any(|r| r.starts_with(&format!("[GNUPG:] VALIDSIG {} ", self.media))),
            "Unexpected signature for {name}"
        );
        Ok(())
    }
    fn pins(&self, path: &Path) -> Result<Pins> {
        let data = inputs::read_manifest(path)?;
        let tag = format!("v{}", arch::version()?);
        ensure!(
            data["tag"] == tag && data.as_object().is_some_and(|o| o.len() == 3),
            "Incorrect image tag or inventory"
        );
        let mut lengths = BTreeSet::new();
        let mut rows = BTreeMap::new();
        for name in images()? {
            let item: Image = serde_json::from_value(data[&name].clone())?;
            ensure!(
                (self.min..MAX_LENGTH).contains(&item.length)
                    && item.length.is_multiple_of(2048)
                    && lengths.insert(item.length),
                "Invalid or ambiguous image size: {name}"
            );
            ensure!(
                item.parts.len() as u64 == item.length.div_ceil(self.step)
                    && hex(&item.sha256, 64)
                    && item.parts.iter().all(|p| hex(p, 64)),
                "Invalid part manifest: {name}"
            );
            let mut offsets = BTreeSet::new();
            ensure!(
                item.samples.len() == 3
                    && item
                        .samples
                        .iter()
                        .all(|(pos, h)| *pos <= item.length - 4096
                            && offsets.insert(*pos)
                            && hex(h, 64)),
                "Invalid mirror samples: {name}"
            );
            rows.insert(name, item);
        }
        Ok(Pins { tag, images: rows })
    }
    pub(super) fn program(&self, dir: &Path, name: &str, max: u64, hash: &str) -> Result<()> {
        metadata(&dir.join(name), max)?;
        let path = dir.join(format!("{name}.sha256"));
        metadata(&path, 1024)?;
        let text = fs::read_to_string(path)?;
        ensure!(
            text.is_ascii() && text.split_ascii_whitespace().eq([hash, name]),
            "Checksum mismatch: {name}"
        );
        self.signature(dir, name)
    }
    fn archive(&self, dir: &Path, edition: &str, row: &Value) -> Result<()> {
        let path = dir.join(arch::archive_name(edition)?);
        ensure!(
            Some(path.metadata()?.len()) == row["size"].as_u64(),
            "Wrong {edition} archive size"
        );
        let tmp = tempfile::tempdir()?;
        inputs::unpack(&path, tmp.path(), &inputs::pins(&row["files"])?, None)?;
        let names = arch::filenames(tmp.path(), false)?;
        let files = arch::check_names(edition, names.iter().map(String::as_str))?;
        arch::verify_edition(tmp.path(), &files, self.package)
    }
}
struct Checked {
    files: Files,
    initial: Inventory,
    sealed: bool,
}
fn programs() -> Result<BTreeMap<String, u64>> {
    let cfg = plan()?;
    let mut out = BTreeMap::new();
    let exe = cfg["downloader_name"]
        .as_str()
        .context("Missing downloader")?;
    out.insert(exe.to_owned(), 128 * 1024 * 1024);
    if let Some(script) = cfg["migration"].as_str() {
        out.insert(script.to_string(), 16 * 1024 * 1024);
    }
    Ok(out)
}
impl Trust<'_> {
    fn check(
        &self,
        dir: &Path,
        input: &Path,
        images: &Path,
        exe_sha: &str,
        sealed: bool,
    ) -> Result<Checked> {
        ensure!(
            hex(exe_sha, 64),
            "Supply the SHA-256 recorded after checking Authenticode on Windows"
        );
        let initial = inventory(dir)?;
        let inputs = inputs::read_manifest(input)?;
        arch::validate(&inputs)?;
        let pins = self.pins(images)?;
        // Installed pre-channel updaters only discover releases with a flat pacman repo.
        // Every public file must be byte-identical to the signed Offline inventory.
        let mut required = inputs::pins(&inputs["offline"]["files"])?;
        for edition in arch::EDITIONS {
            required.insert(
                arch::archive_name(edition)?,
                arch::sha(&inputs[edition]["sha256"])?.to_owned(),
            );
        }
        let targets = programs()?;
        for name in targets.keys() {
            if name.ends_with(".exe") {
                required.insert(name.clone(), exe_sha.to_owned());
            }
        }
        let mut expected = required.keys().cloned().collect::<BTreeSet<_>>();
        expected.extend(targets.keys().cloned());
        for name in targets.keys().chain(pins.images.keys()) {
            expected.insert(format!("{name}.sha256"));
            expected.insert(format!("{name}.sig"));
        }
        for (name, row) in &pins.images {
            expected.extend((1..=row.parts.len()).map(|i| format!("{name}.part{i}")));
        }
        let assets = expected.clone();
        if sealed {
            expected.extend([MANIFEST.to_owned(), format!("{MANIFEST}.sig")]);
        }
        ensure!(
            expected.iter().eq(initial.keys()),
            "Incomplete or unexpected release files, including stale seals"
        );
        if sealed {
            metadata(&dir.join(MANIFEST), MAX_MANIFEST)?;
            metadata(&dir.join(format!("{MANIFEST}.sig")), 8192)?;
        }
        let mut files = Files::new();
        // Measure the exact byte stream passed to gpgv, including each part.
        for (name, row) in &pins.images {
            let parts = super::parts(dir, name, false)?;
            ensure!(
                lengths(&parts, self.step, self.min)? == row.length,
                "Wrong size: {name}"
            );
            let measured = verify(dir, name, self.cert, false, Some(self.media))?;
            ensure!(
                &Image::measure(measured, self.step)? == row,
                "Image and downloader data disagree: {name}"
            );
            for (i, pin) in row.parts.iter().enumerate() {
                files.insert(format!("{name}.part{}", i + 1), format!("sha256:{pin}"));
            }
        }
        for name in assets {
            if files.contains_key(&name) {
                continue;
            }
            let hash = digest(&dir.join(&name))?;
            ensure!(
                required.get(&name).is_none_or(|pin| pin == &hash),
                "Unexpected digest: {name}"
            );
            if let Some(max) = targets.get(&name) {
                self.program(dir, &name, *max, &hash)?;
            }
            files.insert(name, format!("sha256:{hash}"));
        }
        for edition in arch::EDITIONS {
            self.archive(dir, edition, &inputs[edition])?;
        }
        ensure!(
            inventory(dir)? == initial,
            "Asset set changed during verification"
        );
        Ok(Checked {
            files,
            initial,
            sealed,
        })
    }
}
fn seal(
    check: &Checked,
    trust: &Trust<'_>,
    dir: &Path,
    draft: &Value,
    commit: &str,
) -> Result<Vec<u8>> {
    let id = draft["id"]
        .as_u64()
        .filter(|n| *n != 0)
        .context("Expected release ID")?;
    let tag = format!("v{}", arch::version()?);
    ensure!(
        hex(commit, 40)
            && draft["target_commitish"] == commit
            && draft["url"] == format!("https://api.github.com/repos/{REPO}/releases/{id}")
            && draft["tag_name"] == tag
            && draft["draft"] == true
            && draft["prerelease"] == (arch::version()? != arch::STABLE)
            && ["name", "body"]
                .iter()
                .all(|k| draft[*k].as_str().is_some_and(|s| !s.trim().is_empty())),
        "Expected a draft of the tested commit on the selected channel"
    );
    let payload = json!({"repository":REPO,"commit":commit,"tag":tag,"release_id":id,"title":draft["name"],"notes":draft["body"],"files":check.files});
    let mut bytes = serde_json::to_vec_pretty(&payload)?;
    bytes.push(b'\n');
    ensure!(
        bytes.len() <= MAX_MANIFEST as usize,
        "Oversized release manifest"
    );
    let mut expected = check.files.clone();
    if check.sealed {
        ensure!(
            fs::read(dir.join(MANIFEST))? == bytes,
            "Draft or files differ from the signed manifest"
        );
        trust.signature(dir, MANIFEST)?;
        for name in [MANIFEST.to_owned(), format!("{MANIFEST}.sig")] {
            let d = digest(&dir.join(&name))?;
            expected.insert(name, format!("sha256:{d}"));
        }
    }
    for item in draft["assets"]
        .as_array()
        .context("Expected release files")?
    {
        let name = item["name"].as_str().context("Missing asset name")?;
        let hash = expected
            .remove(name)
            .context("Unexpected or duplicate asset")?;
        ensure!(
            item["state"] == "uploaded"
                && item["size"].as_u64() == Some(check.initial[name].size)
                && item["digest"] == hash,
            "Incomplete or changed asset: {name}"
        );
    }
    ensure!(
        expected.is_empty() && inventory(dir)? == check.initial,
        "Missing or changed assets"
    );
    Ok(bytes)
}
pub struct Export<'a> {
    pub path: &'a Path,
    pub commit: &'a str,
    pub output: Option<&'a Path>,
}
pub fn run(
    dir: &Path,
    inputs_path: &Path,
    exe_sha: &str,
    sealed: bool,
    export: Option<Export<'_>>,
) -> Result<usize> {
    ensure!(
        !sealed || export.is_some(),
        "Specify --draft and --commit to check the signed draft"
    );
    let v = arch::version()?;
    let images = checkout().join(format!("tools/images-{v}.json"));
    ensure!(
        images.is_file(),
        "Missing images-{v}.json. Stage and approve the signed ISOs first"
    );
    let home = tempfile::tempdir()?;
    let cert = home.path().join("iso.gpg");
    keyring(&cert)?;
    let trust = Trust {
        cert: &cert,
        media: ISO_SIGNER,
        package: arch::SIGNER,
        step: PART_BYTES,
        min: MIN_LENGTH,
    };
    let checked = trust.check(dir, inputs_path, &images, exe_sha, sealed)?;
    if let Some(api) = export {
        let bytes = seal(
            &checked,
            &trust,
            dir,
            &inputs::read_manifest(api.path)?,
            api.commit,
        )?;
        if let Some(out) = api.output {
            let target = repository::new_destination(out)?;
            ensure!(
                !sealed
                    && target.file_name().is_some_and(|s| s == MANIFEST)
                    && !target.starts_with(dir.canonicalize()?)
                    && !target.starts_with(checkout().canonicalize()?),
                "Choose a new {MANIFEST} outside assets and the checkout"
            );
            let mut tmp =
                tempfile::NamedTempFile::new_in(target.parent().context("missing output parent")?)?;
            tmp.write_all(&bytes)?;
            tmp.flush()?;
            tmp.persist_noclobber(target)?;
            println!("Unsigned manifest written for independent review and detached signing.");
        }
        println!("Draft inventory matches the local files.");
    }
    Ok(checked.initial.len())
}
#[cfg(test)]
mod tests;
