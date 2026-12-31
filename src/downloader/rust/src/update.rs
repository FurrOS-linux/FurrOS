//! Validate release metadata for portable downloader updates.
//! The Windows client must verify both copies and ask before installing.
#[cfg(any(windows, test))]
mod desktop;
use crate::{validate_hash, Release, REPO};
use anyhow::{ensure, Context, Result};
#[cfg(windows)]
pub use desktop::native::{available, check, install};
use regex::Regex;
use std::collections::BTreeMap;
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Update {
    pub version: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub digest: String,
    pub combined: bool,
}
pub fn version_number(version: &str) -> Result<[u16; 3]> {
    ensure!(
        Regex::new(r"^(0|[1-9][0-9]{0,4})(\.(0|[1-9][0-9]{0,4})){2}$")?.is_match(version),
        "Invalid downloader version"
    );
    let v = version
        .split('.')
        .map(str::parse::<u16>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok([v[0], v[1], v[2]])
}
pub fn namespace(combined: bool) -> &'static str {
    if combined {
        "downloader-combined"
    } else {
        "downloader"
    }
}
pub fn asset_name(version: &str, combined: bool) -> String {
    let prefix = if combined {
        "FurrOS-Downloader-4.7"
    } else {
        "FurrOS-Downloader"
    };
    format!("{prefix}-{version}.exe")
}
pub fn validate(update: &Update, installed: &str, combined: bool) -> Result<()> {
    let name = asset_name(&update.version, combined);
    let valid_path = ["/", "%2F"].iter().any(|sep| {
        update.url
            == format!(
                "https://github.com/{REPO}/releases/download/{}{sep}v{}/{name}",
                namespace(combined),
                update.version
            )
    });
    ensure!(
        update.combined == combined
            && version_number(&update.version)? > version_number(installed)?
            && update.name == name
            && valid_path
            && (1..=512 * 1024 * 1024).contains(&update.size),
        "Invalid downloader asset"
    );
    let digest = update
        .digest
        .strip_prefix("sha256:")
        .context("Missing SHA-256 digest")?;
    ensure!(validate_hash(digest)? == digest, "Invalid update digest");
    Ok(())
}
pub fn select(releases: &[Release], installed: &str, combined: bool) -> Result<Option<Update>> {
    let prefix = format!("{}/v", namespace(combined));
    let current = version_number(installed)?;
    let mut updates = BTreeMap::new();
    for r in releases.iter().filter(|r| !r.draft && !r.prerelease) {
        let Some(v) = r.tag_name.strip_prefix(&prefix) else {
            continue;
        };
        let Ok(num) = version_number(v) else { continue };
        if num <= current {
            continue;
        }
        let name = asset_name(v, combined);
        let assets = r
            .assets
            .iter()
            .filter(|a| a.name == name)
            .collect::<Vec<_>>();
        if assets.is_empty() {
            continue;
        }
        ensure!(
            assets.len() == 1 && !updates.contains_key(&num),
            "Ambiguous downloader release"
        );
        let a = assets[0];
        ensure!(
            a.state.as_deref() == Some("uploaded"),
            "Invalid downloader asset"
        );
        let item = Update {
            version: v.to_owned(),
            name,
            url: a.browser_download_url.clone(),
            size: a.size,
            digest: a.digest.clone().context("Missing update digest")?,
            combined,
        };
        validate(&item, installed, combined)?;
        updates.insert(num, item);
    }
    Ok(updates.into_values().next_back())
}
