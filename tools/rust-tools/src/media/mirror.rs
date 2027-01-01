//! Synchronize signed public media. Only a tag-scoped Beta 5 sync accepts a
//! prerelease. Promoting it to the global download links requires --latest.
use super::{
    draft::{Trust, MANIFEST, REPO},
    keyring_from, metadata,
};
use crate::{arch, fetch, repository, strict_json};
use anyhow::{ensure, Context, Result};
use regex::Regex;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

mod index;
#[cfg(all(test, target_os = "linux"))]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Channel {
    Stable,
    Beta5,
    Latest,
}

impl Channel {
    fn version(self) -> &'static str {
        match self {
            Self::Stable => arch::STABLE,
            Self::Beta5 | Self::Latest => arch::BETA,
        }
    }

    fn tag(self) -> String {
        format!("v{}", self.version())
    }

    fn images(self) -> [String; 2] {
        super::image_names(self.version())
    }

    fn metadata_url(self) -> String {
        let endpoint = format!("https://api.github.com/repos/{REPO}/releases");
        match self {
            Self::Stable | Self::Latest => format!("{endpoint}/latest"),
            Self::Beta5 => format!("{endpoint}/tags/{}", self.tag()),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
    digest: String,
}
impl Asset {
    fn hash(&self) -> Result<&str> {
        let data = self
            .digest
            .strip_prefix("sha256:")
            .context("Missing SHA-256")?;
        ensure!(
            data.len() == 64
                && data
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "Invalid asset digest"
        );
        Ok(data)
    }
    fn check(&self, path: &Path) -> Result<()> {
        fetch::valid_file(path, Some(self.size), self.hash()?)
    }
}

#[derive(Deserialize)]
struct Release {
    id: u64,
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Seal {
    repository: String,
    tag: String,
    release_id: u64,
    files: BTreeMap<String, String>,
}

type Assets = BTreeMap<String, Asset>;
trait Downloads {
    fn fetch(&self, name: &str, dst: &Path, limit: u64) -> Result<()>;
}

struct Github(Channel);
impl Downloads for Github {
    fn fetch(&self, name: &str, dst: &Path, limit: u64) -> Result<()> {
        let url = format!("{}/{}/{name}", fetch::RELEASES, self.0.tag());
        let target = repository::new_destination(dst)?;
        let ok = fetch::curl(&target, limit, 3600)
            .args(["-A", "FurrOS-ISO-mirror", "--", &url])
            .status()?;
        ensure!(ok.success(), "Cannot download {name}");
        Ok(())
    }
}

fn asset<'a>(assets: &'a Assets, name: &str, limit: u64) -> Result<&'a Asset> {
    let item = assets
        .get(name)
        .with_context(|| format!("Missing {name}"))?;
    ensure!(
        (1..=limit).contains(&item.size),
        "Incorrect size for {name}"
    );
    Ok(item)
}

fn download(src: &impl Downloads, dir: &Path, item: &Asset) -> Result<()> {
    let path = dir.join(&item.name);
    src.fetch(&item.name, &path, item.size)?;
    item.check(&path)
        .with_context(|| format!("Incorrect release file {}", item.name))
}

fn inventory(
    channel: Channel,
    src: &impl Downloads,
    dir: &Path,
    release: Release,
    trust: &Trust<'_>,
) -> Result<(String, Assets)> {
    ensure!(
        !release.draft
            && (channel == Channel::Beta5 || !release.prerelease)
            && release.tag_name == channel.tag()
            && release.id > 0,
        "Expected public {} {}",
        match channel {
            Channel::Stable => "stable release",
            Channel::Beta5 => "versioned release",
            Channel::Latest => "latest release",
        },
        channel.tag()
    );
    let mut assets = Assets::new();
    let allowed = Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.+-]{0,178}$")?;
    for a in release.assets {
        ensure!(
            a.state == "uploaded" && a.size > 0 && allowed.is_match(&a.name),
            "Incomplete release asset"
        );
        a.hash()?;
        ensure!(
            assets.insert(a.name.clone(), a).is_none(),
            "Duplicate release asset"
        );
    }
    let sig = format!("{MANIFEST}.sig");
    for (name, limit) in [(MANIFEST, 1 << 20), (sig.as_str(), 8192)] {
        download(src, dir, asset(&assets, name, limit)?)?;
    }
    trust.signature(dir, MANIFEST)?;
    let seal: Seal = serde_json::from_value(strict_json::object(&fs::read(dir.join(MANIFEST))?)?)?;
    ensure!(
        seal.repository == REPO && seal.tag == channel.tag() && seal.release_id == release.id,
        "Release metadata differs from the signed manifest"
    );
    let revision = assets
        .remove(MANIFEST)
        .context("No manifest")?
        .hash()?
        .to_owned();
    assets.remove(&sig);
    ensure!(
        assets.len() == seal.files.len()
            && assets
                .iter()
                .all(|(name, item)| seal.files.get(name) == Some(&item.digest)),
        "Asset inventory differs from the signed manifest"
    );
    Ok((revision, assets))
}

fn folder(root: &Path, name: &str) -> Result<PathBuf> {
    let dir = root.join(name);
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "Expected a real directory {}",
        dir.display()
    );
    Ok(dir)
}

fn sync(
    channel: Channel,
    root: &Path,
    src: &impl Downloads,
    release: Release,
    trust: &Trust<'_>,
    direct: bool,
) -> Result<()> {
    let work = tempfile::tempdir_in(root)?;
    let (revision, assets) = inventory(channel, src, work.path(), release, trust)?;
    let iso = folder(root, "iso")?;
    let version = folder(&iso, &channel.tag())?;
    let dest = version.join(&revision);
    let temp = tempfile::tempdir_in(&iso)?;
    let stage = temp.path().join("media");
    let existed = dest.try_exists()?;
    let dir = if existed {
        ensure!(
            dest.symlink_metadata()?.is_dir(),
            "Incorrect media destination"
        );
        &dest
    } else {
        fs::create_dir(&stage)?;
        &stage
    };
    let checked = index::inspect(channel, src, dir, &assets, trust, &revision, existed)?;
    if !existed {
        repository::publish(&stage, &dest)?;
    }
    if direct {
        index::direct(channel, src, root, &dest, &checked, &assets, trust)?;
    }
    if channel != Channel::Stable {
        index::pointer(&version.join("current.json"), &checked)?;
    }
    if channel != Channel::Beta5 {
        index::pointer(&root.join("iso-current.json"), &checked)?;
    }
    Ok(())
}

pub fn stable(root: &Path, direct: bool) -> Result<()> {
    from_github(Channel::Stable, root, direct)
}

pub fn beta5(root: &Path, direct: bool) -> Result<()> {
    from_github(Channel::Beta5, root, direct)
}

/// Publish only the pinned Beta 5 media after promotion to GitHub Latest.
/// Verify the downloader and migration tool before advancing any pointer.
pub fn latest(root: &Path) -> Result<()> {
    from_github(Channel::Latest, root, true)
}

// Mirrors may be installed without the build machine's checkout. Keep the
// two public certificates with the binary and verify their pinned identities.
fn mirror_keyring(output: &Path) -> Result<()> {
    keyring_from(output, |role| match role {
        "package" => Ok(include_bytes!("../../../furros-package-signing-public.asc").to_vec()),
        "iso" => Ok(include_bytes!("../../../furros-iso-signing-public.asc").to_vec()),
        _ => anyhow::bail!("Unknown release certificate: {role}"),
    })
}

fn from_github(channel: Channel, root: &Path, direct: bool) -> Result<()> {
    let root = root.canonicalize()?;
    ensure!(root.is_dir(), "Expected downloads directory");
    let tmp = tempfile::tempdir()?;
    let cert = tmp.path().join("iso.gpg");
    mirror_keyring(&cert)?;
    let trust = Trust::stable(&cert);
    let meta = tmp.path().join("latest.json");
    let limit = 4 << 20;
    let ok = fetch::curl(&meta, limit, 60)
        .args(["-A", "FurrOS-ISO-mirror", "--", &channel.metadata_url()])
        .status()?;
    ensure!(ok.success(), "Cannot download release metadata");
    metadata(&meta, limit)?;
    let release = serde_json::from_value(strict_json::object(&fs::read(meta)?)?)?;
    sync(channel, &root, &Github(channel), release, &trust, direct)
}
