//! A local kit accepts only the images paired with this build.
use crate::{channel::Distribution, validate_hash, Asset, Build};
use anyhow::{ensure, Context, Result};

/// Local kits must work before publication. Select only compiled-in hashes,
/// never a manifest or checksum file next to the executable.
pub fn editions() -> Result<Vec<Build>> {
    #[cfg(feature = "beta-pair")]
    {
        let channel = crate::channel::bundled()?;
        let version = include_str!("../../../../VERSION").trim();
        ensure!(version == "1.0-beta5", "Unexpected local Live series");
        let mut builds = Vec::new();
        for (edition, prefix) in [("lite", "furros"), ("offline", "furros-offline")] {
            let name = format!("{prefix}-{version}-x86_64.iso");
            let pin = channel.images().get(&name).context("Missing local edition")?;
            let mut build = image(edition, pin.length, &pin.sha256)?;
            build.has_offline = true;
            builds.push(build);
        }
        Ok(builds)
    }
    #[cfg(not(feature = "beta-pair"))]
    {
        let edition = option_env!("FURROS_LOCAL_ISO_EDITION").unwrap_or("offline");
        let size = env!("FURROS_LOCAL_ISO_SIZE").parse::<u64>()?;
        Ok(vec![image(edition, size, env!("FURROS_LOCAL_ISO_SHA256"))?])
    }
}

/// The manifest parser rejects duplicate sizes. Length only selects which
/// trusted digest to verify; it is not the integrity check itself.
pub fn for_size(size: u64) -> Result<Build> {
    editions()?
        .into_iter()
        .find(|b| b.size == size)
        .context("The selected ISO does not match this local kit")
}

fn image(edition: &str, size: u64, hash: &str) -> Result<Build> {
    let (prefix, label, offline) = match edition {
        "offline" => ("furros-offline", "Offline", true),
        "lite" => ("furros", "Lite", false),
        _ => anyhow::bail!("Unknown local ISO edition"),
    };
    let version = include_str!("../../../../VERSION").trim();
    let name = format!("{prefix}-{version}-x86_64.iso");
    let hash = validate_hash(hash)?;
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
    let image = for_size(size)?;
    ensure!(
        image.pinned.as_deref() == Some(hash),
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
            let b = image(edition, 1 << 30, &"a".repeat(64)).unwrap();
            assert_eq!(b.iso_name, format!("{prefix}-{version}-x86_64.iso"));
            assert_eq!(b.pieces[0].name, b.iso_name);
            assert!(b.title.ends_with(title));
            assert_eq!((b.offline, b.has_offline), (offline, offline));
        }
        assert!(image("unknown", 1 << 30, &"a".repeat(64)).is_err());
    }

    #[test]
    fn only_the_paired_images_are_accepted() {
        let builds = editions().unwrap();
        assert_eq!(builds.len(), if cfg!(feature = "beta-pair") { 2 } else { 1 });
        for b in &builds {
            let hash = b.pinned.as_deref().unwrap();
            assert!(!b.split());
            assert!(check_identity(hash, b.size).is_ok());
            assert!(check_identity(hash, b.size - 1).is_err());
            assert!(check_identity("another image", b.size).is_err());
            assert!(b.pieces[0].browser_download_url.is_empty());
            for other in builds.iter().filter(|o| o.size != b.size) {
                assert!(check_identity(hash, other.size).is_err());
            }
        }
        if cfg!(feature = "beta-pair") {
            assert!(!builds[0].offline && builds[1].offline);
            assert!(builds.iter().all(|b| b.has_offline));
        } else {
            assert_eq!(builds[0].offline, option_env!("FURROS_LOCAL_ISO_EDITION") != Some("lite"));
        }
    }
}
