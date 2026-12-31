use super::files::*;
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Layout {
    Branding,
    Center,
    Split,
    Native,
}
impl Layout {
    pub fn from(version: &str) -> Self {
        if version == crate::arch::BETA {
            return Self::Native;
        }
        let v = version.strip_prefix("1.0-beta.").unwrap_or(version);
        let mut parts = v.split(['-', '+']).next().unwrap_or("").split('.');
        let mut number = || {
            parts
                .next()
                .filter(|v| v.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|v| v.parse::<u32>().ok())
        };
        let (Some(major), Some(minor)) = (number(), number()) else {
            return Self::Branding;
        };
        let native_rc = version
            .strip_prefix("1.0-beta.4.7-rc")
            .and_then(|s| s.split(['.', '-', '+']).next())
            .and_then(|s| s.parse::<u32>().ok())
            .is_some_and(|rc| rc >= 2);
        let patch = version
            .strip_prefix("1.0-beta.4.7.")
            .is_some_and(|s| matches!(s.as_bytes().first(), Some(b'1'..=b'9')));
        if (major, minor) >= (4, 8) || native_rc || patch {
            Self::Native
        } else if (major, minor) >= (4, 7) {
            Self::Split
        } else if (major, minor) >= (4, 6) {
            Self::Center
        } else {
            Self::Branding
        }
    }
    pub fn aliases(self) -> BTreeMap<&'static str, &'static str> {
        if self >= Self::Split {
            CENTER_ALIASES.into_iter().collect()
        } else {
            BTreeMap::new()
        }
    }
    pub fn programs(self) -> BTreeSet<&'static str> {
        let mut list = BTreeSet::new();
        if self >= Self::Center {
            list.extend(LIVE_PROGRAMS);
        }
        if self >= Self::Split {
            list.extend(SPLIT_PROGRAMS);
        }
        if self == Self::Native {
            list.retain(|p| replacement(p).is_none());
            list.extend(binaries());
        }
        list
    }
    /// Insertion order also determines the list of compatibility differences.
    pub fn inputs(self, checkout: &Path, channel: bool) -> Result<Vec<Input>> {
        let mut files = Vec::new();
        for dest in BRANDING_FILES {
            files.push(Input::from(dest, format!("profile/airootfs/{dest}")));
        }
        files.extend(LOCALES.map(Input::file));
        if self >= Self::Center {
            files.push(Input::file(CENTER_EXE));
            files.extend(launchers(checkout)?);
            for (dest, src) in CENTER_SOURCES {
                files.push(Input::from(dest, src));
            }
            files.push(Input::file(GERMAN));
        }
        if channel && self != Self::Native {
            files.push(Input::from(
                RELEASE_CHANNEL,
                "src/update-center/release_channel.py",
            ));
        }
        if self >= Self::Split {
            for dest in CORE_DEFAULTS {
                files.push(Input::from(dest, format!("packages/core/{dest}")));
            }
            for (dest, src) in SPLIT_SOURCES {
                let src = if self == Self::Native
                    && dest == "usr/lib/furros/update-center/update_journal.py"
                {
                    "src/update-center/legacy_journal.py"
                } else {
                    src
                };
                files.push(Input::from(dest, src));
            }
        }
        if self == Self::Native {
            files.retain(|entry| {
                replacement(&entry.dest).is_none() && !binaries().any(|b| b == entry.dest)
            });
            files.extend(binaries().map(Input::file));
        }
        Ok(files)
    }
}

pub(super) struct Input {
    pub dest: String,
    pub source: Option<String>,
}
impl Input {
    fn file(dest: &str) -> Self {
        Self {
            dest: dest.into(),
            source: None,
        }
    }
    fn from(dest: &str, source: impl Into<String>) -> Self {
        Self {
            dest: dest.into(),
            source: Some(source.into()),
        }
    }
}

fn launchers(checkout: &Path) -> Result<Vec<Input>> {
    let mut list = Vec::new();
    for file in
        fs::read_dir(checkout.join("src/update-center")).context("Read Control Center launchers")?
    {
        let name = file?
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Invalid desktop entry name"))?;
        if name.starts_with("furros-section-") && name.ends_with(".desktop") {
            list.push(Input::from(
                &format!("usr/share/applications/{name}"),
                format!("src/update-center/{name}"),
            ));
        }
    }
    list.sort_by(|a, b| a.dest.cmp(&b.dest));
    Ok(list)
}

pub(super) fn extract_paths(checkout: &Path) -> Result<Vec<String>> {
    let mut paths: BTreeSet<_> = [
        "etc/os-release",
        "usr/lib/os-release",
        "etc/issue",
        "etc/lsb-release",
        "etc/pacman.conf",
        "etc/pacman.d/mirrorlist",
        VERSION,
        REPOSITORY_VERSION,
        REVOKED,
    ]
    .into_iter()
    .map(String::from)
    .collect();
    for mode in [Layout::Split, Layout::Native] {
        paths.extend(
            mode.inputs(checkout, true)?
                .into_iter()
                .map(|item| item.dest),
        );
        paths.extend(mode.programs().into_iter().map(String::from));
    }
    paths.extend(CENTER_ALIASES.map(|(file, _)| file.to_string()));
    paths.extend(
        REPO_METADATA
            .into_iter()
            .chain(INSTALL_ARCHIVES)
            .map(|name| format!("{REPO}/{name}")),
    );
    Ok(paths.into_iter().collect())
}

pub(super) fn has_channel(root: &Path, reference: Option<&Path>) -> bool {
    root.join(RELEASE_CHANNEL).exists()
        || reference.is_some_and(|p| p.join("src/update-center/release_channel.py").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_boundaries() {
        use Layout::*;
        for (v, wanted) in [
            ("4.5-rc.7", Branding),
            ("4.6+build", Center),
            ("4.7unknown", Branding),
            ("4.7", Split),
            ("4.7-rc1", Split),
            ("4.7-rc.3", Split),
            ("4.7-rc2", Native),
            ("4.7-rc20.a", Native),
            ("4.7-rc2foo", Split),
            ("4.7.1", Native),
            ("4.10", Native),
        ] {
            assert_eq!(Layout::from(&format!("1.0-beta.{v}")), wanted, "{v}");
        }
    }
    #[test]
    fn selection_includes_all_historical_and_native_programs() {
        let selected = extract_paths(&crate::checkout()).unwrap();
        for mode in [
            Layout::Branding,
            Layout::Center,
            Layout::Split,
            Layout::Native,
        ] {
            let inputs = mode.inputs(&crate::checkout(), true).unwrap();
            let names = inputs
                .iter()
                .map(|x| x.dest.as_str())
                .collect::<BTreeSet<_>>();
            assert_eq!(inputs.len(), names.len());
            assert!(names
                .iter()
                .copied()
                .chain(mode.programs())
                .all(|n| selected.iter().any(|p| p == n)));
        }
        assert_eq!(binaries().count(), 29);
        assert!(Layout::Native
            .programs()
            .iter()
            .all(|p| !p.ends_with(".py") || p.ends_with("/update_journal.py")));
    }
}
