//! Native FurrOS ISO release discovery and verified resumable transfer.
use anyhow::{bail, ensure, Context, Result};
use regex::Regex;
use reqwest::{blocking::Client, header::ACCEPT, redirect::Policy};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::Path,
    sync::atomic::AtomicBool,
    time::Duration,
};
use url::Url;

pub mod channel;
#[cfg(any(feature = "local-offline", feature = "beta-pair"))]
pub mod local_image;
#[cfg(any(test, all(windows, feature = "windows-live")))]
pub mod live;
pub mod usb;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
pub mod winusb;

pub const REPO: &str = "FurrOS-linux/FurrOS";
pub const PROMOTED_TAG: &str = "v1.0-beta.4.7";
pub const OFFLINE_PREFIX: &str = "furros-offline-";
#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    pub browser_download_url: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Build {
    pub tag: String,
    pub title: String,
    pub iso_name: String,
    pub pieces: Vec<Asset>,
    pub checksum: Option<Asset>,
    pub size: u64,
    pub offline: bool,
    pub has_offline: bool,
    pub base: &'static str,
    pub(crate) pinned: Option<String>,
    pub(crate) distribution: channel::Distribution,
}
pub fn validate_hash(value: &str) -> Result<String> {
    let v = value.trim().to_ascii_lowercase();
    ensure!(
        v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid expected ISO SHA-256"
    );
    Ok(v)
}
fn asset_hash(a: &Asset) -> Option<String> {
    a.digest
        .as_deref()
        .map(|d| d.strip_prefix("sha256:").unwrap_or(d))
        .and_then(|d| validate_hash(d).ok())
}
impl Build {
    pub fn from_release(release: &Release, offline: bool) -> Result<Self> {
        let pattern = Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*\.iso(?:\.part[1-9][0-9]*)?$")?;
        let mut images: BTreeMap<String, Vec<Asset>> = BTreeMap::new();
        let mut names = BTreeSet::new();
        for a in &release.assets {
            ensure!(
                names.insert(a.name.clone()),
                "Duplicate release asset {}",
                a.name
            );
            if pattern.is_match(&a.name) {
                let image = a
                    .name
                    .strip_suffix(".iso")
                    .map(|_| a.name.clone())
                    .unwrap_or_else(|| a.name.rsplit_once(".part").unwrap().0.to_string());
                images.entry(image).or_default().push(a.clone());
            }
        }
        let has_offline = images.keys().any(|name| name.starts_with(OFFLINE_PREFIX));
        let mut choices = images
            .into_iter()
            .filter(|(name, _)| name.starts_with(OFFLINE_PREFIX) == offline);
        let (iso_name, assets) = choices
            .next()
            .context("This release has no ISO for the selected edition")?;
        ensure!(
            choices.next().is_none(),
            "The release contains multiple ISOs for the selected edition"
        );
        let pieces = if let Some(asset) = assets.iter().find(|a| a.name == iso_name) {
            vec![asset.clone()]
        } else {
            (1..=assets.len())
                .map(|i| {
                    assets
                        .iter()
                        .find(|a| a.name == format!("{iso_name}.part{i}"))
                        .cloned()
                        .context("The release is missing ISO parts")
                })
                .collect::<Result<Vec<_>>>()?
        };
        ensure!(
            pieces
                .iter()
                .all(|p| p.size > 0 && !p.browser_download_url.is_empty()),
            "Invalid ISO part size or URL"
        );
        let size = pieces.iter().try_fold(0u64, |sum, p| {
            sum.checked_add(p.size).context("ISO size overflow")
        })?;
        let checksum = release
            .assets
            .iter()
            .find(|a| a.name == format!("{iso_name}.sha256"))
            .cloned();
        Ok(Self {
            tag: release.tag_name.clone(),
            title: release
                .name
                .clone()
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| release.tag_name.clone()),
            iso_name,
            pieces,
            checksum,
            size,
            offline,
            has_offline,
            base: "arch",
            pinned: None,
            distribution: channel::Distribution::Direct,
        })
    }
    pub fn ubuntu(release: &Release, image_version: Option<&str>) -> Result<Self> {
        let version = image_version.unwrap_or(release.tag_name.trim_start_matches('v'));
        ensure!(
            Regex::new(r"^[0-9][0-9A-Za-z.-]*$")?.is_match(version),
            "Invalid Ubuntu image version"
        );
        let name = format!("furros-ubuntu-{version}-x86_64.iso");
        let prefix = format!("{name}.ubuntu.");
        let pattern = Regex::new(r"^part([1-9][0-9]{0,2})-of-([1-9][0-9]{0,2})$")?;
        let mut n = None;
        let mut assets = Vec::new();
        for a in &release.assets {
            let Some(suffix) = a.name.strip_prefix(&prefix) else {
                continue;
            };
            ensure!(
                a.state.as_deref() == Some("uploaded") && !a.browser_download_url.is_empty(),
                "Ubuntu asset is not uploaded"
            );
            let mut item = a.clone();
            let renamed = if suffix == "sha256" {
                suffix.to_owned()
            } else {
                let cap = pattern
                    .captures(suffix)
                    .context("Invalid Ubuntu part name")?;
                let count: usize = cap[2].parse()?;
                ensure!(
                    n.is_none() || n == Some(count),
                    "Inconsistent Ubuntu part count"
                );
                n = Some(count);
                format!("part{}", &cap[1])
            };
            item.name = format!("{name}.{renamed}");
            assets.push(item);
        }
        ensure!(
            n.is_some() && assets.len() == n.unwrap() + 1,
            "Incomplete Ubuntu assets"
        );
        let mut r = release.clone();
        r.assets = assets;
        let mut result = Self::from_release(&r, false)?;
        ensure!(result.checksum.is_some(), "Ubuntu ISO has no checksum");
        ensure!(result.pieces.len() == n.unwrap(), "Missing Ubuntu parts");
        result.base = "ubuntu";
        result.offline = true;
        result.has_offline = true;
        Ok(result)
    }
}
pub(crate) fn status(error: &anyhow::Error) -> Option<u16> {
    error
        .downcast_ref::<reqwest::Error>()?
        .status()
        .map(|s| s.as_u16())
}

pub struct Http {
    client: Client,
    token: Option<String>,
}
impl Http {
    pub fn new(token: Option<String>) -> Result<Self> {
        let client = Client::builder()
            .user_agent("furros-downloader/1.0")
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .redirect(Policy::custom(|a| {
                let target = a.url();
                if target.scheme() != "https"
                    || !target.username().is_empty()
                    || target.password().is_some()
                    || a.previous().len() >= 10
                {
                    a.error("Refusing unsupported redirect")
                } else {
                    a.follow()
                }
            }))
            .build()?;
        Ok(Self {
            client,
            token: token.filter(|s| !s.is_empty()),
        })
    }
    fn request(&self, url: &str, accept: &str) -> Result<reqwest::blocking::RequestBuilder> {
        let target = Url::parse(url)?;
        ensure!(
            target.scheme() == "https"
                && target.username().is_empty()
                && target.password().is_none(),
            "Expected an HTTPS URL"
        );
        let mut req = self.client.get(target.clone()).header(ACCEPT, accept);
        if target.host_str() == Some("api.github.com") && target.port().is_none() {
            if let Some(token) = &self.token {
                req = req.bearer_auth(token)
            }
        }
        Ok(req)
    }
    fn bytes(&self, url: &str, timeout: Duration, max: u64) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        self.request(url, "application/vnd.github+json")?
            .timeout(timeout)
            .send()?
            .error_for_status()?
            .take(max + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= max, "Release metadata too large");
        Ok(data)
    }
    fn checksum(&self, url: &str, timeout: Duration) -> Result<String> {
        let mut data = Vec::new();
        self.request(url, "application/octet-stream")?
            .timeout(timeout)
            .send()?
            .error_for_status()?
            .take(4096)
            .read_to_end(&mut data)?;
        validate_hash(
            String::from_utf8_lossy(&data)
                .split_whitespace()
                .next()
                .unwrap_or(""),
        )
    }
    fn asset_url<'a>(&self, a: &'a Asset) -> &'a str {
        if self.token.is_some() {
            a.url.as_ref().unwrap_or(&a.browser_download_url)
        } else {
            &a.browser_download_url
        }
    }
    fn lookup(&self, url: &str) -> Result<Vec<u8>> {
        for attempt in 0..3 {
            match self.bytes(url, Duration::from_secs(30), 16 * 1024 * 1024) {
                Err(e) if attempt < 2 && status(&e).is_none() && e.is::<reqwest::Error>() => {
                    std::thread::sleep(Duration::from_secs(3))
                }
                value => return value,
            }
        }
        unreachable!()
    }
    fn selected_release(&self, repo: &str, tag: Option<&str>) -> Result<Release> {
        ensure!(
            Regex::new(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")?.is_match(repo)
                && !repo.split('/').any(|p| p == "." || p == ".."),
            "Invalid GitHub repository"
        );
        let base = format!("https://api.github.com/repos/{repo}/releases");
        let list = format!("{base}?per_page=100");
        let project = repo.eq_ignore_ascii_case(REPO);
        let release = if let Some(tag) = tag {
            let mut url = Url::parse(&format!("{base}/tags/"))?;
            url.path_segments_mut().unwrap().pop_if_empty().push(tag);
            let result: Release = match self.lookup(url.as_str()) {
                Ok(data) => serde_json::from_slice(&data)?,
                Err(err) if self.token.is_some() && status(&err) == Some(404) => {
                    let all: Vec<Release> = serde_json::from_slice(&self.lookup(&list)?)?;
                    all.into_iter()
                        .find(|r| r.draft && r.tag_name == tag)
                        .ok_or(err)?
                }
                Err(err) => return Err(err),
            };
            ensure!(result.tag_name == tag, "Unexpected release tag");
            result
        } else {
            let all: Vec<Release> = serde_json::from_slice(&self.lookup(&list)?)?;
            latest(all, project)?
        };
        Ok(release)
    }
    pub fn find(&self, repo: &str, tag: Option<&str>, offline: bool) -> Result<Build> {
        self.edition(repo, self.selected_release(repo, tag)?, offline)
    }
    /// Resolve both variants against a single immutable release response.
    pub fn editions(&self, repo: &str, tag: Option<&str>) -> Result<Vec<Build>> {
        let release = self.selected_release(repo, tag)?;
        let primary = self.edition(repo, release.clone(), false)?;
        let both = primary.has_offline;
        let mut choices = vec![primary];
        if both {
            choices.push(self.edition(repo, release, true)?);
        }
        Ok(choices)
    }
    fn edition(&self, repo: &str, release: Release, offline: bool) -> Result<Build> {
        let project = repo.eq_ignore_ascii_case(REPO);
        let draft = release.draft;
        let mut b = build_for(release, project, offline)?;
        if project && b.tag != PUBLIC_42 && self.token.is_none() && !draft {
            b.distribution = channel::Distribution::Parts;
        }
        Ok(b)
    }
    pub fn expected_hash(&self, b: &Build, override_hash: Option<&str>) -> Result<String> {
        if let Some(pinned) = &b.pinned {
            if let Some(expected) = override_hash {
                ensure!(
                    validate_hash(expected)? == *pinned,
                    "Expected ISO hash differs from the bundled checksum"
                );
            }
            return Ok(pinned.clone());
        }
        if let Some(expected) = override_hash {
            return validate_hash(expected);
        }
        if let Some(a) = &b.checksum {
            let url = self.asset_url(a);
            match self.checksum(url, Duration::from_secs(60)) {
                Ok(digest) => return Ok(digest),
                Err(e) if e.is::<reqwest::Error>() || e.is::<std::io::Error>() => return Err(e),
                Err(_) => {}
            }
        }
        if b.pieces.len() == 1 && b.pieces[0].name == b.iso_name {
            if let Some(v) = asset_hash(&b.pieces[0]) {
                return Ok(v);
            }
        }
        bail!("The ISO has no valid SHA-256 checksum")
    }
}

// The last single-file release whose metadata lived outside GitHub.
const PUBLIC_42: &str = "v1.0-beta.4.2";
fn build_for(mut release: Release, project: bool, offline: bool) -> Result<Build> {
    if project
        && release.tag_name == PUBLIC_42
        && !offline
        && !release.draft
        && !release.assets.iter().any(|a| {
            !a.name.starts_with(OFFLINE_PREFIX)
                && (a.name.ends_with(".iso") || a.name.contains(".iso.part"))
        })
    {
        let name = "furros-1.0-beta.4.2-x86_64.iso";
        let digest = "5f82160adad43f5190fe1b2420c0c45d46ca76af77f3a021633adac2ebd5fcfb";
        release.assets.push(Asset {
            name: name.into(),
            size: 2_750_447_616,
            browser_download_url: format!("https://furros.ru/downloads/{name}"),
            digest: Some(format!("sha256:{digest}")),
            url: None,
            state: None,
        });
        let mut result = Build::from_release(&release, false)?;
        result.pinned = Some(digest.into());
        return Ok(result);
    }
    Build::from_release(&release, offline)
}

#[test]
fn archived_iso_requires_the_matching_project_and_edition() {
    let release = Release {
        tag_name: PUBLIC_42.into(),
        name: None,
        assets: vec![],
        draft: false,
        prerelease: false,
        published_at: Some("2026-01-01".into()),
    };
    assert!(latest(vec![release.clone()], false).is_err());
    assert!(build_for(release.clone(), false, false).is_err());
    assert!(build_for(release.clone(), true, true).is_err());
    let selected = build_for(latest(vec![release], true).unwrap(), true, false).unwrap();
    assert_eq!(selected.size, 2_750_447_616);
    assert_eq!(
        selected.pinned.as_deref(),
        asset_hash(&selected.pieces[0]).as_deref()
    );
}

fn latest(releases: Vec<Release>, project: bool) -> Result<Release> {
    let image = Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*\.iso(?:\.part[1-9][0-9]*)?$")?;
    releases
        .into_iter()
        .filter(|r| {
            !r.draft
                && r.published_at.as_ref().is_some_and(|s| !s.is_empty())
                && (!project || !r.prerelease)
                && ((project && r.tag_name == PUBLIC_42)
                    || r.assets
                        .iter()
                        .any(|a| !a.name.starts_with(OFFLINE_PREFIX) && image.is_match(&a.name)))
        })
        .max_by(|a, b| a.published_at.cmp(&b.published_at))
        .context("Build not found. It may not be published yet")
}
pub fn sha256_file(p: &Path, stop: &AtomicBool) -> Result<String> {
    transfer::hash(p, stop, |_| {})
}
fn regular_size(p: &Path) -> Result<Option<u64>> {
    match fs::symlink_metadata(p) {
        Ok(m) => {
            ensure!(m.file_type().is_file(), "Refusing non-file {}", p.display());
            Ok(Some(m.len()))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn ensure_dir(p: &Path) -> Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) => ensure!(
            m.is_dir() && !m.file_type().is_symlink(),
            "Refusing non-directory {}",
            p.display()
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(p)?,
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
mod cache;
mod sources;
mod stream;
mod transfer;
pub use cache::{inspect_saved, Saved};
pub use transfer::{Progress, Transfer};

pub mod boot;
pub mod nousb;
#[cfg(any(windows, test))]
pub mod repair;
pub mod update;
