use super::files::*;
use super::{
    layout::{self, Layout},
    mirrors, native, normalized, read_nonempty, Options,
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

pub(super) fn text(root: &Path, path: &str) -> Result<String> {
    Ok(String::from_utf8(read_nonempty(&root.join(path))?)?)
}

fn check_label(root: &Path, path: &str, version: &str) -> Result<()> {
    let id = format!("VERSION_ID=\"{version}\"");
    ensure!(
        text(root, path)?.lines().any(|line| line == id),
        "{path} and build-version disagree"
    );
    Ok(())
}
fn identity(root: &Path, version: &str) -> Result<()> {
    let banner = text(root, "etc/issue")?;
    let first = banner
        .lines()
        .next()
        .context("Missing Live console banner")?;
    let colors = regex::Regex::new(r"\\e\[[0-9;]*m")?;
    let title = colors.replace_all(first, "");
    ensure!(
        title.split_whitespace().take(2).eq(["FurrOS", version]),
        "Live console banner and build-version disagree"
    );
    check_label(root, "usr/lib/os-release", version)?;
    if root.join("etc/lsb-release").is_file() {
        let lsb = text(root, "etc/lsb-release")?;
        let descriptions: Vec<_> = lsb
            .lines()
            .filter(|l| l.starts_with("DISTRIB_DESCRIPTION="))
            .collect();
        ensure!(
            descriptions.is_empty()
                || descriptions == [format!("DISTRIB_DESCRIPTION=\"FurrOS {version}\"")],
            "LSB description and build-version disagree"
        );
    }
    Ok(())
}

#[cfg(unix)]
fn executable(root: &Path, name: &str, all: bool) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::symlink_metadata(root.join(name)).with_context(|| format!("Missing {name}"))?;
    let mode = meta.permissions().mode() & 0o111;
    ensure!(
        meta.is_file() && mode != 0 && (!all || mode == 0o111),
        "Missing executable mode on {name}"
    );
    Ok(())
}
#[cfg(not(unix))]
fn executable(_: &Path, _: &str, _: bool) -> Result<()> {
    anyhow::bail!("Live mode verification needs a POSIX host")
}

fn compare_translation(path: &Path, source: &Path) -> Result<()> {
    // Compare the catalogs, ignoring the order and binary hash table.
    let output = tempfile::NamedTempFile::new()?;
    let status = Command::new("msgfmt")
        .args(["--check-format", "-o"])
        .arg(output.path())
        .arg(source)
        .status()?;
    ensure!(status.success(), "Could not compile {}", source.display());
    let catalog = |file: &Path| -> Result<Vec<u8>> {
        let result = Command::new("msgunfmt")
            .args(["--no-wrap", "--sort-output", "--force-po"])
            .arg(file)
            .output()?;
        ensure!(
            result.status.success() && !result.stdout.is_empty(),
            "Cannot read translation {}",
            file.display()
        );
        Ok(result.stdout)
    };
    ensure!(
        catalog(path)? == catalog(output.path())?,
        "Live translation {} differs from checkout",
        path.display()
    );
    Ok(())
}

pub(super) struct Live {
    pub hashes: Vec<(String, String)>,
    pub aliases: BTreeMap<&'static str, &'static str>,
    pub report: Value,
}
pub(super) fn inspect(root: &Path, opts: &Options, iso: bool) -> Result<Live> {
    let version = text(root, VERSION)?.trim().to_owned();
    ensure!(
        version == opts.version,
        "Live version {version} differs from expected {}",
        opts.version
    );
    check_label(root, "etc/os-release", &version)?;
    let declared = if root.join(REPOSITORY_VERSION).is_file() {
        text(root, REPOSITORY_VERSION)?.trim().to_owned()
    } else {
        version.clone()
    };
    ensure!(
        declared == opts.repo_version(),
        "Repository pin {declared} differs from expected {}",
        opts.repo_version()
    );
    let mode = Layout::from(&version);
    let checkout = opts.against_checkout.then_some(opts.checkout.as_path());
    if iso {
        if mode == Layout::Native {
            identity(root, &version)?;
        }
        for name in mode.programs() {
            executable(root, name, true)?;
        }
    } else if mode == Layout::Native {
        for name in binaries() {
            executable(root, name, true)?;
        }
    }
    let aliases = mode.aliases();
    for (&name, &target) in &aliases {
        let link =
            fs::read_link(root.join(name)).with_context(|| format!("Expected symlink {name}"))?;
        ensure!(
            link.as_os_str() == target,
            "Expected {name} to point to {target}"
        );
    }
    let channel = mode != Layout::Native && layout::has_channel(root, checkout);
    if channel {
        executable(root, RELEASE_CHANNEL, false)?;
    }
    if mode >= Layout::Center {
        let center = if mode == Layout::Native {
            "usr/lib/furros/update-center/center"
        } else {
            "usr/lib/furros/update-center/center.py"
        };
        for name in [CENTER_EXE, center, "usr/lib/furros/snapshot-before-upgrade"] {
            executable(root, name, false)?;
        }
    }
    let mut builds = native::Builds::default();
    let mut hashes = vec![];
    for item in mode.inputs(&opts.checkout, channel)? {
        let name = item.dest;
        let path = root.join(&name);
        let data = read_nonempty(&path)?;
        if mode == Layout::Native {
            builds.observe(&name, &data, checkout)?;
        }
        if name == CENTER_EXE {
            ensure!(
                native::x86_64(&data),
                "Control Center must be an x86_64 Linux executable"
            );
        }
        if let Some(tree) = checkout {
            if let Some(source) = item.source {
                ensure!(
                    data == normalized(&tree.join(source))?,
                    "Live file {name} differs from the release checkout"
                );
            } else if let Some(lang) = name
                .strip_prefix("usr/share/locale/")
                .and_then(|n| n.split('/').next())
            {
                compare_translation(&path, &tree.join(format!("src/update/locale/{lang}.po")))?;
            }
            if mode >= Layout::Center && name == "usr/local/bin/furros-update" {
                ensure!(
                    data.windows(8).any(|s| s == b"noautofs"),
                    "The Live updater lacks boot automount handling"
                );
            }
        }
        hashes.push((name, format!("{:x}", Sha256::digest(&data))));
    }
    let mut report = json!({
        "live_version":version,"repository_version":declared,"live_symlinks":aliases,
        "live_sha256":hashes.iter().map(|(name,sha)|(name,sha)).collect::<BTreeMap<_,_>>()
    });
    if let Some(tree) = checkout {
        let list = "etc/pacman.d/mirrorlist";
        let source = tree.join("profile/airootfs").join(list);
        if source.is_file() {
            let mirrors = text(root, list)?;
            ensure!(
                fs::read_to_string(source)?
                    .lines()
                    .all(|l| mirrors.lines().any(|m| m == l)),
                "Live Arch mirrorlist lacks fallback mirrors"
            );
        }
        if mode >= Layout::Center {
            report["arch_mirror_hosts"] = json!(mirrors::count(
                &text(root, "etc/pacman.conf")?,
                &text(root, list)?
            )?);
        }
    }
    Ok(Live {
        hashes,
        aliases,
        report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_console_token_and_vendor_labels() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        fs::create_dir(root.join("etc")).unwrap();
        fs::create_dir_all(root.join("usr/lib")).unwrap();
        let ver = crate::arch::BETA;
        fs::write(
            root.join("usr/lib/os-release"),
            format!("VERSION_ID=\"{ver}\"\n"),
        )
        .unwrap();
        let banner = root.join("etc/issue");
        fs::write(&banner, format!("\\e[31mFurrOS\\e[0m {ver} tty")).unwrap();
        identity(root, ver).unwrap();
        fs::write(&banner, format!("FurrOS {ver}0")).unwrap();
        assert!(identity(root, ver).is_err());
        fs::write(&banner, format!("FurrOS {ver}")).unwrap();
        fs::write(
            root.join("etc/lsb-release"),
            "DISTRIB_DESCRIPTION=\"FurrOS 4.7\"",
        )
        .unwrap();
        assert!(identity(root, ver).is_err());
    }
}
