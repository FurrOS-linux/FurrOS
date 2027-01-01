//! A packaged downloader selects a complete, published release of the channel
//! embedded at build time. Both editions must agree with the reviewed manifest.
use super::{validate_hash, Build, Http, Release, PROMOTED_TAG, REPO};
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

pub const PART_BYTES: u64 = 700 * 1024 * 1024;
pub const MIRRORS: &[&str] = &["furros.xyz", "furros.ru", "furros.online"];
const R4: &str = "v1.0-beta.4.3.2.1-r4";

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Distribution {
    #[default]
    Direct,
    Parts,
    Channel,
}

#[derive(Deserialize, serde::Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub length: u64,
    pub sha256: String,
    pub parts: Vec<String>,
    #[serde(default)]
    pub samples: Vec<(u64, String)>,
}

#[derive(Clone, Debug)]
pub struct Channel {
    pub(crate) tag: String,
    images: BTreeMap<String, Pin>,
}

pub fn github_root(tag: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/{tag}/")
}
pub fn mirror_root(host: &str, tag: &str) -> String {
    format!("https://{host}/downloads/releases/{tag}/")
}

pub fn filename(tag: &str, name: &str) -> String {
    if tag == R4 {
        name.replace("-x86_64.iso", "-r4b-x86_64.iso")
    } else {
        name.to_owned()
    }
}

fn tag(version: &str) -> Result<String> {
    let extra = match version {
        "1.0-beta.4.3.2.1" => "-r4",
        "1.0-beta.4.6" => "-rc4",
        "1.0-beta.4.7" | "1.0-beta.4.7-rc2" | "1.0-beta5" => "",
        _ => bail!("Unsupported image version"),
    };
    Ok(format!("v{version}{extra}"))
}

impl Channel {
    pub fn from_manifest(version: &str, data: &[u8]) -> Result<Self> {
        // Read entries in order so repeated names cannot override a pin.
        struct Manifest(String, BTreeMap<String, Pin>);
        impl<'de> serde::de::Visitor<'de> for Manifest {
            type Value = Self;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a FurrOS image manifest")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                mut self,
                mut map: M,
            ) -> Result<Self, M::Error> {
                use serde::de::Error;
                let mut seen = HashSet::new();
                while let Some(k) = map.next_key::<String>()? {
                    if !seen.insert(k.clone()) {
                        return Err(M::Error::custom("Repeated image or tag"));
                    }
                    if k == "tag" {
                        self.0 = map.next_value()?;
                    } else {
                        self.1.insert(k, map.next_value()?);
                    }
                }
                Ok(self)
            }
        }
        let mut d = serde_json::Deserializer::from_slice(data);
        let Manifest(release, images) =
            serde::Deserializer::deserialize_map(&mut d, Manifest(String::new(), BTreeMap::new()))?;
        d.end()?;
        ensure!(
            release == tag(version)?,
            "The download manifest targets another channel"
        );
        let mut prefixes = vec!["furros", "furros-offline"];
        if version == "1.0-beta.4.6" {
            prefixes.push("furros-ubuntu");
        }
        ensure!(
            images.len() == prefixes.len(),
            "Unexpected number of editions"
        );
        let mut sizes = HashSet::new();
        let mut hashes = HashSet::new();
        for prefix in prefixes {
            let item = images
                .get(&format!("{prefix}-{version}-x86_64.iso"))
                .context("Missing ISO edition")?;
            ensure!(
                (1 << 30..64u64 << 30).contains(&item.length)
                    && item.length.is_multiple_of(2048)
                    && sizes.insert(item.length)
                    && hashes.insert(&item.sha256),
                "Empty image or ambiguous edition"
            );
            ensure!(
                item.parts.len() as u64 == item.length.div_ceil(PART_BYTES),
                "Incorrect part count"
            );
            for digest in std::iter::once(&item.sha256).chain(item.parts.iter()) {
                ensure!(&validate_hash(digest)? == digest, "Invalid pinned hash");
            }
            ensure!(item.samples.len() == 3, "Missing mirror samples");
            let mut offsets = HashSet::new();
            for (off, sum) in &item.samples {
                ensure!(
                    *off <= item.length - 4096
                        && offsets.insert(*off)
                        && &validate_hash(sum)? == sum,
                    "Invalid ISO sample"
                );
            }
        }
        Ok(Self {
            tag: release,
            images,
        })
    }
    pub fn tag(&self) -> &str {
        &self.tag
    }
    pub fn images(&self) -> &BTreeMap<String, Pin> {
        &self.images
    }
    fn asset_name(&self, image: &str, i: Option<usize>) -> String {
        let name = filename(&self.tag, image);
        let ubuntu = image.starts_with("furros-ubuntu-");
        match i {
            Some(part) if ubuntu => format!(
                "{name}.ubuntu.part{part}-of-{}",
                self.images[image].parts.len()
            ),
            Some(part) if self.tag == R4 => format!("{name}.r4b.part{part}"),
            Some(part) if self.tag == "v1.0-beta.4.6-rc4" => format!("{name}.preview.part{part}"),
            Some(part) => format!("{name}.part{part}"),
            None if ubuntu => format!("{name}.ubuntu.sha256"),
            None => format!("{name}.sha256"),
        }
    }

    fn builds_for_assets(&self, assets: Option<&[super::Asset]>) -> Result<Vec<Build>> {
        let mut seen = BTreeMap::new();
        let root = github_root(&self.tag);
        for a in assets.unwrap_or_default() {
            ensure!(seen.insert(&a.name, a).is_none(), "Duplicate release asset");
        }
        let mut result = vec![];
        let mut allowed = HashSet::new();
        for (name, pin) in &self.images {
            let ubuntu = name.starts_with("furros-ubuntu-");
            let mut piece = |i: Option<usize>| -> Result<super::Asset> {
                let asset = self.asset_name(name, i);
                allowed.insert(asset.clone());
                let url = format!("{root}{asset}");
                let size = if let Some(part) = i {
                    (pin.length - PART_BYTES * (part as u64 - 1)).min(PART_BYTES)
                } else {
                    0
                };
                let digest = i.map(|part| format!("sha256:{}", pin.parts[part - 1]));
                if assets.is_some() {
                    let actual = *seen.get(&asset).context("Release is incomplete")?;
                    ensure!(
                        actual.state.as_deref() == Some("uploaded")
                            && actual.browser_download_url == url,
                        "Wrong release asset location or state"
                    );
                    if i.is_some() {
                        ensure!(
                            actual.size == size
                                && (actual.digest.is_none() || actual.digest == digest),
                            "Unexpected ISO piece size or digest"
                        );
                    }
                }
                Ok(super::Asset {
                    name: match i {
                        Some(j) => format!("{name}.part{j}"),
                        None => format!("{name}.sha256"),
                    },
                    size,
                    browser_download_url: url,
                    url: None,
                    digest,
                    state: Some("uploaded".into()),
                })
            };
            let pieces = (1..=pin.parts.len())
                .map(|i| piece(Some(i)))
                .collect::<Result<Vec<_>>>()?;
            let checksum = Some(piece(None)?);
            result.push(Build {
                tag: self.tag.clone(),
                title: self.tag.clone(),
                iso_name: name.clone(),
                size: pin.length,
                base: if ubuntu { "ubuntu" } else { "arch" },
                offline: ubuntu || name.starts_with(super::OFFLINE_PREFIX),
                has_offline: true,
                pieces,
                checksum,
                pinned: Some(pin.sha256.clone()),
                distribution: Distribution::Channel,
            });
        }
        for f in seen.keys() {
            if self.images.keys().any(|k| {
                f.strip_prefix(&filename(&self.tag, k))
                    .is_some_and(|suffix| {
                        suffix.is_empty()
                            || suffix.starts_with(".part")
                            || suffix.starts_with(".r4b.part")
                            || suffix.starts_with(".preview.part")
                            || suffix.starts_with(".ubuntu.part")
                    })
            }) {
                ensure!(allowed.contains(*f), "Unexpected ISO component");
            }
        }
        Ok(result)
    }

    pub fn select(&self, data: &[u8]) -> Result<Vec<Build>> {
        let meta: serde_json::Value = serde_json::from_slice(data)?;
        ensure!(
            meta["draft"] == false && meta["prerelease"].is_boolean() && meta["assets"].is_array(),
            "Release has not been published"
        );
        let release: Release = serde_json::from_value(meta)?;
        // GitHub clears the prerelease flag when a published beta becomes Latest.
        // Keep the exact pinned tag and check every ISO component in both states.
        ensure!(
            release.tag_name == self.tag
                && (matches!(self.tag.as_str(), R4 | "v1.0-beta5")
                    || release.prerelease == (self.tag != PROMOTED_TAG)),
            "Publication does not match the selected channel"
        );
        let mut builds = self.builds_for_assets(Some(&release.assets))?;
        if let Some(title) = release.name.filter(|n| !n.is_empty()) {
            for b in &mut builds {
                b.title.clone_from(&title);
            }
        }
        Ok(builds)
    }

    fn confirms(&self, host: Option<&str>, read: impl Fn(&str) -> Result<String>) -> bool {
        let root = host.map_or_else(|| github_root(&self.tag), |h| mirror_root(h, &self.tag));
        self.images.iter().all(|(name, item)| {
            let sidecar = self.asset_name(name, None);
            let sum = if host.is_some() && name.starts_with("furros-ubuntu-") {
                let s = read(&format!("{root}{name}.sha256"));
                if s.as_ref().is_err_and(|e| super::status(e) == Some(404)) {
                    read(&format!("{root}{sidecar}"))
                } else {
                    s
                }
            } else {
                read(&format!("{root}{sidecar}"))
            };
            sum.is_ok_and(|s| s == item.sha256)
        })
    }

    // Let the picker and partial-file scanner work without a connection.
    // Download URLs become available only after find() confirms publication.
    #[cfg(all(feature = "beta-pair", not(feature = "local-offline")))]
    pub fn preview(&self) -> Result<Vec<Build>> {
        ensure!(self.tag == "v1.0-beta5", "Unexpected Live channel");
        let mut builds = self.builds_for_assets(None)?;
        for build in &mut builds {
            build.checksum = None;
            for piece in &mut build.pieces {
                piece.browser_download_url.clear();
            }
        }
        Ok(builds)
    }

    /// The fallback proves the entire channel is published at *one* origin.
    /// Removed releases and contradictory metadata must stay unavailable.
    pub fn find(&self, http: &Http) -> Result<Vec<Build>> {
        let api = format!(
            "https://api.github.com/repos/{REPO}/releases/tags/{}",
            self.tag
        );
        match http.bytes(&api, Duration::from_secs(8), 8 * 1024 * 1024) {
            Ok(raw) => self.select(&raw),
            Err(error)
                if (error.is::<reqwest::Error>() || error.is::<std::io::Error>())
                    && allow_fallback(super::status(&error)) =>
            {
                let available = std::thread::scope(|s| {
                    let jobs = MIRRORS
                        .iter()
                        .copied()
                        .map(Some)
                        .chain([None])
                        .map(|origin| {
                            s.spawn(move || {
                                self.confirms(origin, |url| {
                                    http.checksum(url, Duration::from_secs(3))
                                })
                            })
                        })
                        .collect::<Vec<_>>();
                    jobs.into_iter().any(|j| j.join().unwrap_or(false))
                });
                if available {
                    self.builds_for_assets(None)
                } else {
                    Err(error)
                }
            }
            Err(error) => Err(error),
        }
    }
}

fn allow_fallback(code: Option<u16>) -> bool {
    matches!(code, None | Some(403 | 408 | 429 | 500..=599))
}
#[cfg(feature = "bundled")]
pub fn bundled() -> Result<Channel> {
    Channel::from_manifest(
        include_str!("../../../../VERSION").trim(),
        include_bytes!(concat!(env!("OUT_DIR"), "/images.json")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_complete_mirror_can_confirm_the_index() {
        let c = Channel::from_manifest(
            "1.0-beta.4.7",
            include_bytes!("../../../../tools/images-1.0-beta.4.7.json"),
        )
        .unwrap();
        let host = "furros.ru";
        let root = mirror_root(host, c.tag());
        let published: Vec<_> = c
            .images
            .iter()
            .map(|(name, p)| (format!("{root}{name}.sha256"), p.sha256.clone()))
            .collect();
        let check = |data: &[(String, String)]| {
            c.confirms(Some(host), |url| {
                data.iter()
                    .find(|(u, _)| u == url)
                    .map(|(_, d)| d.clone())
                    .context("Offline")
            })
        };
        assert!(!check(&published[..1]) && !check(&published[1..]));
        assert!(check(&published));
        assert!(c.builds_for_assets(None).is_ok());
    }
    #[test]
    fn withdrawn_releases_never_use_pins() {
        for n in [400, 401, 404, 410, 422] {
            assert!(!allow_fallback(Some(n)))
        }
        for n in [403, 408, 429, 502, 504] {
            assert!(allow_fallback(Some(n)))
        }
    }
}
