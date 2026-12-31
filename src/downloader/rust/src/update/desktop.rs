use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::NamedTempFile;

#[cfg(windows)]
pub(super) mod native;
#[cfg(test)]
mod tests;

const PAGE: u64 = 4 * 1024 * 1024;
const MAX_PAGES: usize = 20;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Metadata {
    publisher: String,
    subject: String,
    name: String,
    product: String,
    version: String,
    file_version: String,
    file_parts: [u16; 4],
    product_parts: [u16; 4],
}

#[derive(Clone, Copy)]
struct Policy<'a> {
    combined: bool,
    publisher: Option<&'a str>,
}

impl Policy<'_> {
    fn verify(&self, image: &Metadata) -> Result<()> {
        let version = version_number(&image.version)?;
        ensure!(
            image.product == "FurrOS"
                && image.name == asset_name(&image.version, self.combined)
                && image.file_version == image.version,
            "Unexpected signed downloader metadata"
        );
        ensure!(
            validate_hash(&image.publisher)? == image.publisher,
            "Missing publisher fingerprint"
        );
        if self.combined {
            let parts = [version[0], version[1], version[2], 0];
            ensure!(
                image.product_parts == parts && image.file_parts == parts,
                "Unexpected fixed version for the combined downloader"
            );
            ensure!(
                !image.subject.is_empty()
                    && !image
                        .subject
                        .to_ascii_lowercase()
                        .contains("test certificate")
                    && self.publisher == Some(image.publisher.as_str()),
                "The combined downloader requires the pinned release publisher"
            );
        }
        Ok(())
    }
}
trait Desktop {
    fn inspect(&self, path: &Path) -> Result<Metadata>;
    fn page(&self, number: usize) -> Result<Box<dyn Read>>;
    fn fetch(&self, update: &Update) -> Result<Box<dyn Read>>;
    fn launch(&self, path: &Path) -> Result<()>;
}

fn cancelled(stop: &AtomicBool) -> Result<()> {
    ensure!(!stop.load(Ordering::Acquire), "Cancelled");
    Ok(())
}
fn lookup(
    backend: &impl Desktop,
    exe: &Path,
    policy: Policy<'_>,
    stop: &AtomicBool,
) -> Result<Option<Update>> {
    cancelled(stop)?;
    let installed = backend.inspect(exe)?;
    policy.verify(&installed)?;
    let mut releases = vec![];
    for i in 1..=MAX_PAGES {
        cancelled(stop)?;
        let mut data = Vec::new();
        backend.page(i)?.take(PAGE + 1).read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= PAGE, "Release metadata is too large");
        let page: Vec<serde_json::Value> = serde_json::from_slice(&data)?;
        ensure!(page.len() <= 100, "Unexpected release page");
        let last = page.len() < 100;
        let prefix = format!("{}/v", namespace(policy.combined));
        for record in page {
            if record["draft"] == false
                && record["prerelease"] == false
                && record["tag_name"]
                    .as_str()
                    .is_some_and(|s| s.starts_with(&prefix))
            {
                releases.push(serde_json::from_value::<Release>(record)?);
            }
        }
        cancelled(stop)?;
        if last {
            return select(&releases, &installed.version, policy.combined);
        }
    }
    anyhow::bail!("Could not enumerate all downloader releases")
}

fn stream(mut response: impl Read, file: &mut File, expected: u64) -> Result<()> {
    let mut remaining = expected;
    let mut buf = vec![0; 1024 * 1024];
    while remaining > 0 {
        let n = buf.len().min(remaining as usize);
        let got = response.read(&mut buf[..n])?;
        ensure!(got > 0, "Incomplete download");
        file.write_all(&buf[..got])?;
        remaining -= got as u64;
    }
    ensure!(
        response.read(&mut buf[..1])? == 0,
        "Unexpected download size"
    );
    file.sync_all()?;
    Ok(())
}

fn checked_file(path: &Path) -> Result<File> {
    let mut open = OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        open.share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = open.open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && !std::fs::symlink_metadata(path)?.is_symlink(),
        "Expected a regular executable"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        ensure!(
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "Unexpected reparse point"
        );
    }
    Ok(file)
}

fn verify(
    backend: &impl Desktop,
    path: &Path,
    policy: Policy<'_>,
    update: &Update,
    publisher: &str,
) -> Result<File> {
    let mut file = checked_file(path)?;
    ensure!(
        file.metadata()?.len() == update.size,
        "Unexpected download size"
    );
    let mut hash = Sha256::new();
    let n = io::copy(&mut file, &mut hash)?;
    ensure!(
        n == update.size && format!("sha256:{:x}", hash.finalize()) == update.digest,
        "The checksum differs from the release index"
    );
    let image = backend.inspect(path)?;
    policy.verify(&image)?;
    ensure!(
        image.version == update.version && image.publisher == publisher,
        "The update publisher or signed version is incorrect"
    );
    Ok(file)
}

fn publish(
    backend: &impl Desktop,
    exe: &Path,
    policy: Policy<'_>,
    update: &Update,
    consent: bool,
) -> Result<()> {
    ensure!(consent, "Update requires confirmation");
    let installed = backend.inspect(exe)?;
    policy.verify(&installed)?;
    validate(update, &installed.version, policy.combined)?;
    let root = exe.parent().context("Missing application directory")?;
    let path = root.join(&update.name);
    ensure!(path != exe, "Cannot replace the running image");
    if !path.try_exists()? {
        let mut temp: NamedTempFile = tempfile::Builder::new()
            .prefix(".furros-update-")
            .suffix(".exe")
            .tempfile_in(root)?;
        stream(backend.fetch(update)?, temp.as_file_mut(), update.size)?;
        let temp = temp.into_temp_path();
        drop(verify(
            backend,
            &temp,
            policy,
            update,
            &installed.publisher,
        )?);
        if let Err(e) = temp.persist_noclobber(&path) {
            if e.error.kind() != io::ErrorKind::AlreadyExists {
                return Err(e.error.into());
            }
        }
    }
    // A concurrent updater can win publication. Verify the destination again
    // and keep the read handle open while Windows starts the new program.
    let _image = verify(backend, &path, policy, update, &installed.publisher)?;
    backend.launch(&path)
}
