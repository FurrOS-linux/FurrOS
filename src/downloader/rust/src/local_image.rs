//! An offline kit accepts only the image paired with this build.
use crate::{channel::Distribution, validate_hash, Asset, Build};
use anyhow::{ensure, Result};

pub fn build() -> Result<Build> {
    let version = include_str!("../../../../VERSION").trim();
    let name = format!("furros-offline-{version}-x86_64.iso");
    let size = env!("FURROS_LOCAL_ISO_SIZE").parse::<u64>()?;
    let hash = validate_hash(env!("FURROS_LOCAL_ISO_SHA256"))?;
    let build = Build {
        tag: format!("v{version}"),
        title: format!("FurrOS {} · Arch Offline", version.trim_start_matches("1.0-beta.")),
        iso_name: name.clone(),
        size,
        offline: true,
        has_offline: true,
        base: "arch",
        checksum: None,
        pinned: Some(hash.clone()),
        distribution: Distribution::Direct,
        pieces: vec![Asset {
            name,
            size,
            browser_download_url: String::new(),
            digest: Some(format!("sha256:{hash}")),
            state: None,
            url: None,
        }],
    };
    build.check_parts(&hash)?;
    Ok(build)
}

pub fn check_identity(hash: &str, size: u64) -> Result<()> {
    let image = build()?;
    ensure!(
        image.size == size && image.pinned.as_deref() == Some(hash),
        "The selected ISO does not match this offline kit"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_paired_image_is_accepted() {
        let b = build().unwrap();
        let hash = b.pinned.as_deref().unwrap();
        assert!(b.offline && !b.split());
        assert!(check_identity(hash, b.size).is_ok());
        assert!(check_identity(hash, b.size - 1).is_err());
        assert!(check_identity("another image", b.size).is_err());
        assert!(b.pieces[0].browser_download_url.is_empty());
    }
}
