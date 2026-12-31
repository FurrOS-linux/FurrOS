//! Compare a measured load of the signed DDX with install and update policy.
//! Never grant a new exception just because a headless probe succeeded.
use anyhow::{bail, ensure, Context, Result};
use std::env;

#[path = "../../../../src/xorg_compat.rs"]
mod xorg_compat;
use xorg_compat::{policy, video_abi, Policy};

fn compare(abi: &str, version: &str, measured: &str) -> Result<&'static str> {
    ensure!(
        abi.bytes().all(|c| c.is_ascii_digit() || c == b'.'),
        "invalid video ABI"
    );
    let major = video_abi(&format!("X-ABI-VIDEODRV_VERSION={abi}"))
        .context("missing or ambiguous Xorg video ABI")?;
    let rule = policy(version, major).context("invalid NVIDIA 580xx version")?;
    match (rule, measured) {
        (Policy::Allow, "no-rejection") => Ok("module accepted, hardware login still required"),
        (Policy::Incompatible, "reject") => Ok("known incompatibility, offer Nouveau"),
        (Policy::Unverified, "reject" | "no-rejection") => {
            Ok("unverified driver, keep Nouveau fallback pending hardware tests")
        }
        (Policy::Allow, "reject") => bail!("Xorg rejected a driver permitted by the installer"),
        (Policy::Incompatible, "no-rejection") => {
            bail!("expected Xorg rejection was not reproduced, review the package pair")
        }
        _ => bail!("inconclusive Xorg module probe"),
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [abi, version, measured] = &args[..] else {
        bail!("usage: verify_xorg_pair VIDEO_ABI NVIDIA_VERSION reject|no-rejection");
    };
    println!("NVIDIA 580xx policy: {}", compare(abi, version, measured)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const DDX: &str = "580.196.11-1";

    #[test]
    fn known_pairs_must_reproduce_the_recorded_result() {
        assert!(compare("25.2", DDX, "no-rejection").is_ok());
        assert!(compare("25.2", DDX, "reject").is_err());
        assert!(compare("28.0", DDX, "reject").unwrap().contains("Nouveau"));
        assert!(compare("28.0", DDX, "no-rejection").is_err());
    }

    #[test]
    fn positive_probe_alone_does_not_clear_new_drivers() {
        for measurement in ["reject", "no-rejection"] {
            let rule = compare("28.0", "580.196.12-2", measurement).unwrap();
            assert!(rule.contains("unverified") && rule.contains("Nouveau"));
        }
    }

    #[test]
    fn bad_or_ambiguous_measurements_are_errors() {
        for abi in ["", "0", "28.", "28.1 25.2", "25.2,", "28.1.1"] {
            assert!(compare(abi, DDX, "reject").is_err());
        }
        assert!(compare("28", "590.1-1", "reject").is_err());
        assert!(compare("28", DDX, "timeout").is_err());
        assert!(compare("28", "580.196.12-2", "timeout").is_err());
    }
}
