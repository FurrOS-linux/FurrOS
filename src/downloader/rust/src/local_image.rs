//! A local kit accepts only the image paired with this build.
use crate::{channel::Distribution, validate_hash, Asset, Build};
use anyhow::{ensure, Result};

pub fn build() -> Result<Build> {
    build_for(option_env!("FURROS_LOCAL_ISO_EDITION").unwrap_or("offline"))
}

fn build_for(edition: &str) -> Result<Build> {
    let (prefix, label, offline) = match edition {
        "offline" => ("furros-offline", "Offline", true),
        "lite" => ("furros", "Lite", false),
        _ => anyhow::bail!("Unknown local ISO edition"),
    };
    let version = include_str!("../../../../VERSION").trim();
    let name = format!("{prefix}-{version}-x86_64.iso");
    let size = env!("FURROS_LOCAL_ISO_SIZE").parse::<u64>()?;
    let hash = validate_hash(env!("FURROS_LOCAL_ISO_SHA256"))?;
    let build = Build {
        tag: format!("v{version}"),
        title: format!("FurrOS {version} · Arch {label}"),
        iso_name: name.clone(),
        size,
        offline,
        has_offline: offline,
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
        "The selected ISO does not match this local kit"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_edition_must_match_the_filename_and_installation_hint() {
        let version = include_str!("../../../../VERSION").trim();
        for (edition, prefix, title, offline) in [
            ("lite", "furros", "Lite", false),
            ("offline", "furros-offline", "Offline", true),
        ] {
            let b = build_for(edition).unwrap();
            assert_eq!(b.iso_name, format!("{prefix}-{version}-x86_64.iso"));
            assert_eq!(b.pieces[0].name, b.iso_name);
            assert!(b.title.ends_with(title));
            assert_eq!((b.offline, b.has_offline), (offline, offline));
        }
        assert!(build_for("unknown").is_err());
    }

    #[test]
    fn only_the_paired_image_is_accepted() {
        let b = build().unwrap();
        let hash = b.pinned.as_deref().unwrap();
        assert_eq!(b.offline, option_env!("FURROS_LOCAL_ISO_EDITION") != Some("lite"));
        assert!(!b.split());
        assert!(check_identity(hash, b.size).is_ok());
        assert!(check_identity(hash, b.size - 1).is_err());
        assert!(check_identity("another image", b.size).is_err());
        assert!(b.pieces[0].browser_download_url.is_empty());
    }
}
