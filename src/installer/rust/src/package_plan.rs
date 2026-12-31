//! Check declared package conflicts in the exact transaction resolved by pacman.
//! A successful -Sp alone can list mutually exclusive packages, including
//! deepin-kwin and kwin. Never use the Live system's installed package list.
use super::{bootstrap::capture, Result};
use std::collections::BTreeMap;

pub const ARGS: [&str; 4] = ["-Sp", "--print-format", "%n\t%v\t%P\t%H", "--noconfirm"];
const INVALID: &str = "cannot verify package conflicts";
const CONFLICT: &str = "conflicting packages before partitioning";

fn matches_version(version: Option<&str>, constraint: &str) -> Result<bool> {
    if constraint.is_empty() {
        return Ok(true);
    }
    let op = ["<=", ">=", "<", ">", "="]
        .into_iter()
        .find(|op| constraint.starts_with(op))
        .ok_or(INVALID)?;
    let required = &constraint[op.len()..];
    if required.is_empty() || required.contains(['<', '>', '=']) {
        return Err(INVALID);
    }
    // A name-only provides entry cannot satisfy a versioned dependency.
    let Some(actual) = version else {
        return Ok(false);
    };
    let order = capture("/usr/bin/vercmp", &[actual, required]).map_err(|_| INVALID)?;
    let relation = match order.trim().parse::<i32>().map_err(|_| INVALID)?.signum() {
        -1 => '<',
        0 => '=',
        _ => '>',
    };
    Ok(op.contains(relation))
}

/// Keep only the name and provides columns for the Xorg ABI check.
pub fn checked(raw: &str) -> Result<String> {
    let mut providers: BTreeMap<&str, Vec<(&str, Option<&str>)>> = BTreeMap::new();
    let mut rules = Vec::new();
    let mut plan = String::new();
    for row in raw.lines() {
        let mut cols = row.split('\t');
        let (Some(name), Some(version), Some(provides), Some(conflicts), None) = (
            cols.next(),
            cols.next(),
            cols.next(),
            cols.next(),
            cols.next(),
        ) else {
            return Err(INVALID);
        };
        if name.is_empty()
            || version.is_empty()
            || name.contains(char::is_whitespace)
            || version.contains(char::is_whitespace)
            || provides == "%P"
            || conflicts == "%H"
        {
            return Err(INVALID);
        }
        providers
            .entry(name)
            .or_default()
            .push((name, Some(version)));
        for provide in provides.split_whitespace() {
            let (alias, value) = match provide.split_once('=') {
                Some((_, "")) => return Err(INVALID),
                Some((alias, version)) => (alias, Some(version)),
                None => (provide, None),
            };
            if alias.is_empty() {
                return Err(INVALID);
            }
            providers.entry(alias).or_default().push((name, value));
        }
        rules.extend(conflicts.split_whitespace().map(|rule| (name, rule)));
        plan.push_str(name);
        plan.push(' ');
        plan.push_str(provides);
        plan.push('\n');
    }
    if plan.is_empty() {
        return Err(INVALID);
    }
    for (owner, rule) in rules {
        let (target, version) = rule.split_at(rule.find(['<', '>', '=']).unwrap_or(rule.len()));
        if target.is_empty() {
            return Err(INVALID);
        }
        if let Some(packages) = providers.get(target) {
            for &(name, provided) in packages {
                if name != owner && matches_version(provided, version)? {
                    // The wizard reads the install log on stdout.
                    use std::io::Write;
                    let _ = writeln!(
                        std::io::stdout().lock(),
                        "Package conflict: {owner} and {name} ({rule})"
                    );
                    return Err(CONFLICT);
                }
            }
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_direct_and_virtual_conflicts_in_both_orders() {
        let deepin = "deepin-kwin\t6.1.72-1\t\tkwin kwin-x11\n";
        let plasma = "kwin\t6.8.4-3\t\t\n";
        let alternative = "compositor\t5\tother kwin-x11=2\t\n";
        for other in [plasma, alternative] {
            for input in [format!("{deepin}{other}"), format!("{other}{deepin}")] {
                assert_eq!(checked(&input), Err(CONFLICT));
            }
        }
        assert!(checked(deepin).is_ok());
        assert!(checked(plasma).is_ok());
        assert!(
            checked("systemd\t263-1\tudev=263 systemd-tools=263\tudev systemd-tools\n").is_ok()
        );
    }
    #[test]
    fn only_provides_reaches_the_xorg_check() {
        let actual = checked("xorg-server\t26.1.0-5\tX-ABI-VIDEODRV_VERSION=28.0 x-server\tnvidia-utils<=331.20 X-ABI-VIDEODRV_VERSION=25\n").unwrap();
        assert_eq!(actual, "xorg-server X-ABI-VIDEODRV_VERSION=28.0 x-server\n");
        assert!(crate::nvidia::check_lite(&actual).is_err());
    }
    #[test]
    fn rejects_incomplete_pacman_metadata() {
        for row in [
            "",
            "pkg\t1\tname",
            "pkg\t\t\t",
            "pkg\t1\tname\t%H",
            "pkg\t1\t\t\textra",
            "a b\t1\t\t",
            "pkg\t2\t=3\t",
        ] {
            assert_eq!(checked(row), Err(INVALID));
        }
        assert!(!matches_version(None, ">=1").unwrap());
        assert_eq!(matches_version(Some("1"), ">="), Err(INVALID));
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn uses_arch_epochs_releases_and_provided_versions() {
        if !std::path::Path::new("/usr/bin/vercmp").is_file() {
            return;
        }
        let base = "mesa\t1:26.3.3-1\tmesa-libgl=1:26.3.3-1 opengl-driver\tmesa-libgl<17.0.1-2\n";
        for (rule, conflict) in [
            ("mesa-libgl<17.0.1-2", false),
            ("mesa-libgl>=1:26.3.3", true),
            ("mesa=1:26.3.3", true),
            ("mesa>1:26.3.3-1", false),
            ("mesa<=1:26.3.3-1", true),
            ("mesa-libgl=9", false),
            ("opengl-driver>=1", false),
        ] {
            let raw = format!("{base}other\t8\t\t{rule}\n");
            assert_eq!(checked(&raw).is_err(), conflict, "{rule}");
        }
    }
}

#[cfg(test)]
mod profiles;
