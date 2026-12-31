//! Xorg DDX compatibility for managed NVIDIA 580xx transactions on Arch.
//! Kernel module compatibility (DKMS) does not imply X11 compatibility.
//! Keep tools/test-xorg-abi.sh evidence with any newly admitted pair.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Policy {
    Allow,
    Incompatible,
    Unverified,
}

fn number(s: &str) -> Option<u32> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn fields(s: &str) -> Option<(u32, u32)> {
    let (a, b) = s.split_once('.').unwrap_or((s, "0"));
    Some((number(a)?, number(b)?))
}

pub fn video_abi(info: &str) -> Option<u32> {
    let mut values = info
        .split_whitespace()
        .filter_map(|s| s.strip_prefix("X-ABI-VIDEODRV_VERSION="));
    let (major, _) = fields(values.next()?.trim_end_matches(','))?;
    (major != 0 && values.next().is_none()).then_some(major)
}

// No 580xx package has been qualified for these ABIs yet. If an exception is
// approved, let Lite inspect its signed version before fetching the binaries.
pub fn unverified_family(abi: u32) -> bool {
    abi >= 28
}

pub fn policy(version: &str, abi: u32) -> Option<Policy> {
    let version = match version.split_once(':') {
        Some((epoch, rest)) => {
            number(epoch)?;
            rest
        }
        None => version,
    };
    let (release, revision) = version.split_once('-')?;
    fields(revision)?;
    let v = fields(release.strip_prefix("580.")?)?;
    // A higher patch number alone is not evidence that the ABI check changed.
    Some(match abi {
        0 => return None,
        _ if !unverified_family(abi) => Policy::Allow,
        _ if v <= (196, 11) => Policy::Incompatible,
        _ => Policy::Unverified,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_well_formed_video_abi_is_usable() {
        let name = "X-ABI-VIDEODRV_VERSION=";
        for version in ["", "0", "28.", "28.bad", "25.2.0", "27+1", "25x", "+27"] {
            assert_eq!(video_abi(&format!("{name}{version}")), None);
        }
        assert_eq!(video_abi(&format!("{name}25.2 {name}28")), None);
        assert_eq!(video_abi(&format!("other-{name}25.2")), None);
        assert_eq!(
            video_abi(&format!("Provides : {name}25.2 x-server")),
            Some(25)
        );
        assert_eq!(
            video_abi(&format!("xorg-server 26.1.0-4 {name}28.0")),
            Some(28)
        );
    }
    #[test]
    fn unverified_is_distinct_from_reproduced_failure() {
        for v in ["580.196.11-1", "1:580.196.11-1.1", "580.99-2"] {
            assert_eq!(policy(v, 25), Some(Policy::Allow));
            assert_eq!(policy(v, 28), Some(Policy::Incompatible));
        }
        for v in ["580.196.12-2", "580.200-1", "2:580.201.1-1"] {
            assert_eq!(policy(v, 25), Some(Policy::Allow));
            assert_eq!(policy(v, 28), Some(Policy::Unverified));
            assert_eq!(policy(v, 29), Some(Policy::Unverified));
        }
        for v in ["", "580.196.11", "580.197-.", "580.0+1-1", "590.200-1"] {
            assert_eq!(policy(v, 28), None);
        }
    }
}
