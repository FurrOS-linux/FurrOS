//! Validate an APT repository before accepting it as an ISO input.
use crate::{arch, command_text, digest, legacy_feeds, regular, signed_status};
use anyhow::{bail, ensure, Context, Result};
use flate2::read::MultiGzDecoder;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

const MAX_INDEX: u64 = 4 * 1024 * 1024;
const KEY: &str = "furros-archive-keyring.gpg";
fn read(path: &Path) -> Result<Vec<u8>> {
    regular(path)?;
    let mut buffer = Vec::new();
    fs::File::open(path)?
        .take(MAX_INDEX + 1)
        .read_to_end(&mut buffer)?;
    ensure!(
        (1..=MAX_INDEX).contains(&(buffer.len() as u64)),
        "Empty or oversized APT metadata {path:?}"
    );
    Ok(buffer)
}

fn certificate(dir: &Path, home: &Path, pin: &str) -> Result<()> {
    let output = command_text(
        Command::new("timeout")
            .args(["30", "gpg", "--no-options", "--batch", "--homedir"])
            .arg(home)
            .args(["--with-colons", "--show-keys"])
            .arg(dir.join(KEY)),
    )?;
    let mut primary = 0;
    let mut fpr = None;
    let mut pending = false;
    for line in output.lines() {
        let mut cols = line.split(':');
        match cols.next() {
            Some("pub") => {
                primary += 1;
                pending = true;
            }
            Some("sub") => pending = false,
            Some("fpr") if pending => {
                fpr = cols.nth(8);
                pending = false;
            }
            _ => {}
        }
    }
    ensure!(
        primary == 1 && fpr == Some(pin),
        "Unexpected APT certificate"
    );
    Ok(())
}
fn signatures(dir: &Path, pin: &str) -> Result<Vec<u8>> {
    let scratch = tempfile::tempdir()?;
    let home = scratch.path();
    certificate(dir, home, pin)?;
    for inline in [false, true] {
        let mut command = Command::new("timeout");
        command
            .current_dir(dir)
            .args(["20", "gpgv", "--homedir"])
            .arg(home)
            .args(["--status-fd", "1", "--keyring"])
            .arg(dir.join(KEY));
        if inline {
            command
                .arg("--output")
                .arg(home.join("plain"))
                .arg("InRelease");
        } else {
            command.args(["Release.gpg", "Release"]);
        }
        let status = command_text(&mut command)?;
        ensure!(
            signed_status::signed_by(&status, pin),
            "Unexpected APT signer"
        );
    }
    let raw = read(&dir.join("Release"))?;
    let plain = read(&home.join("plain"))?;
    ensure!(
        raw.ends_with(b"\n") && (plain == raw || plain.strip_suffix(b"\n") == Some(raw.as_slice())),
        "APT detached and inline metadata disagree"
    );
    Ok(raw)
}

type Fields<'a> = BTreeMap<&'a str, &'a str>;
fn fields(text: &str) -> Result<Fields<'_>> {
    let mut rows = Fields::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t']) || line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once(':').context("Malformed APT field")?;
        ensure!(
            !key.is_empty() && rows.insert(key, value.trim_start()).is_none(),
            "Duplicate APT field {key}"
        );
    }
    Ok(rows)
}

fn verify_release(root: &Path, metadata: &str, version: &str) -> Result<()> {
    let row = fields(metadata)?;
    for (key, value) in [
        ("Codename", "resolute"),
        ("Origin", "FurrOS"),
        ("Version", version),
    ] {
        ensure!(row.get(key) == Some(&value), "APT {key} must be {value}");
    }
    let section = metadata
        .split_once("\nSHA256:\n")
        .context("Missing SHA256 section")?
        .1;
    let mut pending = BTreeSet::from(["Packages", "Packages.gz"]);
    for line in section.lines().take_while(|line| line.starts_with(' ')) {
        let cols: Vec<_> = line.split_whitespace().collect();
        let [hash, bytes, name] = cols.as_slice() else {
            bail!("Malformed APT digest")
        };
        if !matches!(*name, "Packages" | "Packages.gz") {
            continue;
        }
        ensure!(pending.remove(name), "Repeated APT digest for {name}");
        let path = root.join(name);
        let len = path.metadata()?.len();
        ensure!(
            len > 0 && len <= MAX_INDEX && len.to_string() == *bytes && digest(&path)? == *hash,
            "Bad APT digest for {name}"
        );
    }
    ensure!(pending.is_empty(), "Missing APT checksums {pending:?}");
    Ok(())
}

fn package_identity(path: &Path, name: &str, version: &str, arch: &str) -> Result<()> {
    let meta = command_text(
        Command::new("timeout")
            .args(["30", "dpkg-deb", "--field"])
            .arg(path)
            .args(["Package", "Version", "Architecture"]),
    )?;
    let row = fields(&meta)?;
    ensure!(
        row.get("Package") == Some(&name)
            && row.get("Version") == Some(&version)
            && row.get("Architecture") == Some(&arch),
        "Debian package identity disagrees with index: {path:?}"
    );
    Ok(())
}

fn branding_version(package: &Path, target: &str) -> Result<()> {
    let mut p = Command::new("timeout")
        .args(["90", "dpkg-deb", "--fsys-tarfile"])
        .arg(package)
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> Result<()> {
        let reader = p.stdout.take().context("Cannot read Debian payload")?;
        let mut archive = tar::Archive::new(reader.take(2 * 1024 * 1024 * 1024));
        let mut marker = None;
        for entry in archive.entries()? {
            let mut item = entry?;
            let path = item.path()?;
            if path.strip_prefix(".").unwrap_or(&path)
                != Path::new("usr/share/furros/build-version")
            {
                continue;
            }
            ensure!(
                marker.is_none() && item.header().entry_type().is_file() && item.size() <= 128,
                "Invalid Ubuntu build marker"
            );
            let mut text = String::new();
            item.read_to_string(&mut text)?;
            marker = Some(text);
        }
        let mut stream = archive.into_inner();
        io::copy(&mut stream, &mut io::sink())?;
        ensure!(
            stream.limit() > 0 && marker.as_deref().map(str::trim) == Some(target),
            "Wrong release in furros-branding"
        );
        Ok(())
    })();
    if result.is_err() {
        let _ = p.kill();
    }
    let status = p.wait()?;
    result?;
    ensure!(status.success(), "Could not unpack furros-branding");
    Ok(())
}

fn packages(root: &Path, target: &str, expected: &BTreeMap<String, String>) -> Result<()> {
    let index = read(&root.join("Packages"))?;
    let mut decompressed = Vec::new();
    MultiGzDecoder::new(fs::File::open(root.join("Packages.gz"))?)
        .take(index.len() as u64 + 1)
        .read_to_end(&mut decompressed)?;
    ensure!(decompressed == index, "Inconsistent compressed APT index");
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    for paragraph in std::str::from_utf8(&index)?.trim_end().split("\n\n") {
        let row = fields(paragraph)?;
        let value = |k| {
            row.get(k)
                .copied()
                .with_context(|| format!("Missing Debian field {k}"))
        };
        let name = value("Package")?;
        let version = value("Version")?;
        let architecture = value("Architecture")?;
        let filename = value("Filename")?;
        let filename = filename.strip_prefix("./").unwrap_or(filename);
        ensure!(
            expected.get(name).map(String::as_str) == Some(filename)
                && seen.insert(name)
                && filename == format!("{name}_{version}_{architecture}.deb"),
            "Unexpected Debian package {filename}"
        );
        if name == "furros-branding" {
            // The name check fixes the format to 1.0. followed by 12 digits.
            ensure!(
                architecture == "amd64" && version >= "1.0.202612190000",
                "Unexpected branding package version"
            );
        }
        let path = root.join(filename);
        ensure!(
            path.metadata()?.len().to_string() == value("Size")?
                && digest(&path)? == value("SHA256")?,
            "Debian package does not match signed index: {filename}"
        );
        files.push((path, name, version, architecture));
    }
    ensure!(seen.len() == expected.len(), "Incomplete APT feed");
    for (path, name, version, architecture) in files {
        package_identity(&path, name, version, architecture)?;
        if name == "furros-branding" && target != legacy_feeds::TARGET {
            branding_version(&path, target)?;
        }
    }
    Ok(())
}

pub(crate) fn verify_pinned(path: &Path, target: &str, pin: &str) -> Result<()> {
    let root = path.canonicalize()?;
    let names = arch::filenames(&root, false)?;
    let expected = legacy_feeds::check_names("ubuntu", names.iter().map(String::as_str), false)?;
    for item in names {
        let bytes = root.join(&item).metadata()?.len();
        let limit = if item.ends_with(".deb") {
            2 * 1024 * 1024 * 1024
        } else {
            MAX_INDEX
        };
        ensure!(bytes > 0 && bytes <= limit, "Bad APT asset size for {item}");
    }
    let release = signatures(&root, pin)?;
    verify_release(&root, std::str::from_utf8(&release)?, target)?;
    packages(&root, target, &expected)
}

pub fn verify(path: &Path) -> Result<()> {
    verify_pinned(path, arch::version()?, arch::SIGNER)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_indexes_must_be_named_in_the_correct_release() {
        let dir = tempfile::tempdir().unwrap();
        let mut release = format!(
            "Codename: resolute\nOrigin: FurrOS\nVersion: {}\nSHA256:\n",
            arch::BETA
        );
        for name in ["Packages", "Packages.gz"] {
            let path = dir.path().join(name);
            fs::write(&path, b"test").unwrap();
            release.push_str(&format!(" {} 4 {name}\n", digest(&path).unwrap()));
        }
        let good = |s: &str| verify_release(dir.path(), s, arch::BETA).is_ok();
        assert!(good(&release));
        assert!(!good(&release.replace(arch::BETA, legacy_feeds::TARGET)));
        assert!(!good(&release.replace(" 4 Packages\n", " 9 Packages\n")));
        assert!(!good(&release.replace("Packages.gz", "Packages")));
        assert!(!good(&format!("{release}Origin: FurrOS\n")));
        assert!(!good(&release.replace("SHA256:", "SHA512:")));
    }
}
