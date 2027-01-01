//! ISO part names and verification shared by the build and release tools.
use crate::{arch, checkout, regular, signed_status};
use anyhow::{bail, ensure, Context, Result};
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
pub mod draft;
pub mod mirror;
pub mod stage;
pub fn plan() -> Result<Value> {
    let component = fs::read_to_string(checkout().join("src/downloader/VERSION.combined"))?;
    let component = component.trim();
    ensure!(
        Regex::new(r"^[0-9]+\.[0-9]+\.[0-9]+$")?.is_match(component),
        "Invalid downloader version"
    );
    let v = arch::version()?;
    let label = arch::label(v);
    let candidate = v != arch::STABLE;
    let mut repository = Vec::new();
    if candidate {
        repository.extend(["lite", "offline"].map(|edition| format!("arch-{edition}-{label}.tar")));
    }
    repository.extend(["*.pkg.tar.zst", "furros.db", "furros.files"].map(str::to_owned));
    Ok(json!({
        "version": v,
        "title": if candidate { "FurrOS 1.0-beta5 · ОТКРЫТЫЙ БЕТА-ТЕСТ" } else { "FurrOS 1.0 Beta 4.7" },
        "images": images()?,
        "repository": repository,
        "migration": format!("FurrOS-Migrate-to-{label}.sh"),
        "prerelease": candidate,
        "downloader_component": component,
        "downloader_name": format!("FurrOS-Downloader-{label}-{component}.exe"),
        "manifest_last": "FurrOS-release.json",
        "signers": {"package": KEYS[0].1, "iso": KEYS[1].1},
        "publish": false,
    }))
}

pub const PART_BYTES: u64 = 700 * 1024 * 1024;
pub const MIN_LENGTH: u64 = 1 << 30;
pub const MAX_LENGTH: u64 = 64 << 30;
pub const ISO_SIGNER: &str = "37B416746728B351E93F41265FFA17E1067D5A38";
pub const KEYS: [(&str, &str); 2] = [("package", arch::SIGNER), ("iso", ISO_SIGNER)];
pub(crate) const SAMPLE: u64 = 4096;

pub fn images() -> Result<[String; 2]> {
    Ok(image_names(arch::version()?))
}

pub(crate) fn image_names(v: &str) -> [String; 2] {
    ["furros", "furros-offline"].map(|prefix| format!("{prefix}-{v}-x86_64.iso"))
}

pub fn keyring(output: &Path) -> Result<()> {
    keyring_from(output, |role| {
        let path = checkout().join(format!("tools/furros-{role}-signing-public.asc"));
        regular(&path)?;
        Ok(fs::read(path)?)
    })
}

fn keyring_from(output: &Path, certificate: impl Fn(&str) -> Result<Vec<u8>>) -> Result<()> {
    let home = tempfile::tempdir()?;
    for (role, expected) in KEYS {
        let key = certificate(role)?;
        let mut inspect = Command::new("gpg");
        inspect
            .args(["--no-options", "--homedir"])
            .arg(home.path())
            .args(["--batch", "--with-colons", "--show-keys"]);
        // Both operations read the same certificate, even if the checkout changes.
        let run = |cmd: &mut Command| -> Result<Vec<u8>> {
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let result = child
                .stdin
                .take()
                .context("missing gpg input")?
                .write_all(&key);
            let out = child.wait_with_output()?;
            result?;
            ensure!(
                out.status.success(),
                "Cannot inspect {role} signing certificate"
            );
            Ok(out.stdout)
        };
        let report = run(&mut inspect)?;
        let text = String::from_utf8_lossy(&report);
        let mut primary = text
            .lines()
            .filter(|l| l.starts_with("pub:"))
            .filter_map(|l| l.split(':').nth(1));
        let fpr = text
            .lines()
            .find(|l| l.starts_with("fpr:"))
            .and_then(|l| l.split(':').nth(9));
        ensure!(
            !matches!(primary.next(), None | Some("r" | "e" | "d" | "i"))
                && primary.next().is_none()
                && fpr == Some(expected),
            "Unexpected or inactive {role} signing certificate"
        );
        if role == "iso" {
            let decoded = run(Command::new("gpg")
                .args(["--no-options", "--homedir"])
                .arg(home.path())
                .args(["--batch", "--dearmor"]))?;
            fs::File::create_new(output)?.write_all(&decoded)?;
        }
    }
    Ok(())
}

pub fn checksum_name(image: &str) -> String {
    let suffix = if image.starts_with("furros-ubuntu-") {
        ".ubuntu.sha256"
    } else {
        ".sha256"
    };
    format!("{image}{suffix}")
}
fn metadata(path: &Path, max: u64) -> Result<u64> {
    regular(path)?;
    let len = path.metadata()?.len();
    ensure!(
        (1..=max).contains(&len),
        "Invalid file size: {}",
        path.display()
    );
    Ok(len)
}
fn checksum(path: &Path, image: &str) -> Result<(String, String)> {
    metadata(path, 512)?;
    let text = fs::read_to_string(path)?;
    let fields: Vec<_> = text.split_ascii_whitespace().collect();
    ensure!(
        text.is_ascii()
            && fields.len() == 2
            && fields[1].strip_prefix('*').unwrap_or(fields[1]) == image
            && fields[0].len() == 64
            && fields[0]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "Invalid manifest for {image}"
    );
    Ok((fields[0].to_owned(), text))
}

pub fn parts(dir: &Path, image: &str, preview: bool) -> Result<Vec<PathBuf>> {
    let ubuntu = image.starts_with("furros-ubuntu-");
    let prefix = format!(
        "{image}{}",
        if ubuntu {
            ".ubuntu"
        } else if preview {
            ".preview"
        } else {
            ""
        }
    );
    let mut numbered = BTreeMap::new();
    let mut count = None;
    let re = Regex::new(if ubuntu {
        r"^\.part([1-9][0-9]{0,2})-of-([1-9][0-9]{0,2})$"
    } else {
        r"^\.part([1-9][0-9]{0,2})$"
    })?;
    for ent in fs::read_dir(dir)? {
        let path = ent?.path();
        let name = path
            .file_name()
            .context("missing filename")?
            .to_string_lossy();
        if preview && (name == image || name.starts_with(&format!("{image}.part"))) {
            bail!("Public ISO files in preview directory: {image}")
        };
        let Some(tail) = name.strip_prefix(&prefix) else {
            continue;
        };
        if !tail.starts_with(".part") {
            continue;
        };
        let cap = re
            .captures(tail)
            .with_context(|| format!("Invalid ISO part: {name}"))?;
        let n: usize = cap[1].parse()?;
        if ubuntu {
            let total: usize = cap[2].parse()?;
            if count.is_some() && count != Some(total) {
                bail!("Invalid Ubuntu part count: {name}")
            };
            count = Some(total)
        };
        metadata(&path, MAX_LENGTH)?;
        if numbered.insert(n, path).is_some() {
            bail!("Duplicate parts for {image}")
        }
    }
    if numbered.is_empty()
        || count.is_some_and(|c| c != numbered.len())
        || numbered.keys().copied().ne(1..=numbered.len())
    {
        bail!("Missing parts for {image}")
    };
    Ok(numbered.into_values().collect())
}

pub struct Verified {
    pub files: Vec<PathBuf>,
    pub length: u64,
    pub sha256: String,
    pub parts: Vec<String>,
}

impl Verified {
    pub fn samples(&self, limit: u64) -> Result<Vec<(u64, String)>> {
        ensure!(
            limit >= SAMPLE && self.length < MAX_LENGTH,
            "Invalid media dimensions"
        );
        let mut values = Vec::new();
        for offset in [32768, self.length / 3, 2 * self.length / 3] {
            let i = offset / limit;
            ensure!((i as usize) < self.parts.len(), "Missing ISO part");
            let mut f = fs::File::open(&self.files[i as usize])?;
            let start = (offset % limit).min(
                f.metadata()?
                    .len()
                    .checked_sub(SAMPLE)
                    .context("ISO part is too small for a mirror sample")?,
            );
            f.seek(SeekFrom::Start(start))?;
            let mut buf = [0; SAMPLE as usize];
            f.read_exact(&mut buf)?;
            let pos = i * limit + start;
            ensure!(!values.iter().any(|(x, _)| *x == pos), "Repeated sample");
            values.push((pos, format!("{:x}", Sha256::digest(buf))));
        }
        Ok(values)
    }
    pub fn links(&self, edition: &str, url: &str) -> String {
        let links = self
            .files
            .iter()
            .map(|p| {
                format!(
                    "[{}]({url}{})",
                    p.extension().unwrap_or_default().to_string_lossy(),
                    p.file_name().unwrap_or_default().to_string_lossy()
                )
            })
            .collect::<Vec<_>>()
            .join(" · ");
        format!("| {edition} | {links} |")
    }
}

pub fn verify(
    dir: &Path,
    image: &str,
    keyring: &Path,
    preview: bool,
    signer: Option<&str>,
) -> Result<Verified> {
    let mut files = parts(dir, image, preview)?;
    let manifest = dir.join(checksum_name(image));
    let sig = dir.join(format!("{image}.sig"));
    let (expected, _) = checksum(&manifest, image)?;
    metadata(&sig, 1024 * 1024)?;
    regular(keyring)?;
    let home = tempfile::tempdir()?;
    let mut status = tempfile::tempfile()?;
    let mut proc = Command::new("gpgv")
        .arg("--homedir")
        .arg(home.path())
        .args(["--status-fd", "1", "--keyring"])
        .arg(keyring.canonicalize()?)
        .arg(sig.canonicalize()?)
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(status.try_clone()?)
        .spawn()?;
    let mut hash = Sha256::new();
    let mut parts = Vec::with_capacity(files.len());
    let mut length = 0;
    let result = (|| -> Result<()> {
        let mut input = proc.stdin.take().context("No verifier input")?;
        let mut buf = vec![0; 1024 * 1024];
        for path in &files {
            let mut f = fs::File::open(path)?;
            let mut piece = Sha256::new();
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                length += n as u64;
                ensure!(length < MAX_LENGTH, "ISO too large");
                hash.update(&buf[..n]);
                piece.update(&buf[..n]);
                input.write_all(&buf[..n])?;
            }
            parts.push(format!("{:x}", piece.finalize()));
        }
        Ok(())
    })();
    let ok = proc.wait()?.success();
    result?;
    ensure!(
        ok && format!("{:x}", hash.finalize()) == expected,
        "Verification failed for {image}"
    );
    if let Some(pin) = signer {
        status.rewind()?;
        let mut rows = String::new();
        status.read_to_string(&mut rows)?;
        ensure!(
            signed_status::signed_by(&rows, pin),
            "Unexpected signature for {image}"
        );
    }
    files.extend([manifest, sig]);
    Ok(Verified {
        files,
        length,
        sha256: expected,
        parts,
    })
}
pub fn header() -> Vec<String> {
    vec!["| ISO | Файлы |".into(), "|---|---|".into()]
}

pub fn table(
    dir: &Path,
    version: &str,
    keyring: &Path,
    preview: bool,
    candidate: Option<&str>,
) -> Result<String> {
    let r4 = preview && version == "1.0-beta.4.3.2.1";
    let mut tag = format!("v{version}{}", if r4 { "-r4" } else { "" });
    if let Some(c) = candidate {
        if !preview
            || r4
            || !Regex::new(&format!(r"^{}-rc[1-9][0-9]{{0,3}}$", regex::escape(&tag)))?.is_match(c)
        {
            bail!("Invalid candidate tag for these images")
        };
        tag = c.to_owned()
    };
    let url = format!("https://github.com/FurrOS-linux/FurrOS/releases/download/{tag}/");
    let editions = if ["1.0-beta.4.5", "1.0-beta.4.6"].contains(&version) {
        vec![
            ("Ubuntu LTS", "furros-ubuntu"),
            ("Arch Lite", "furros"),
            ("Arch Offline", "furros-offline"),
        ]
    } else {
        vec![("Lite", "furros"), ("Offline", "furros-offline")]
    };
    let mut rows = header();
    for (edition, prefix) in editions {
        if r4 && edition == "Lite" {
            continue;
        };
        let image = format!("{prefix}-{version}-x86_64.iso");
        rows.push(verify(dir, &image, keyring, preview, None)?.links(edition, &url))
    }
    Ok(rows.join("\n"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn part_validation() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let image = "furros-1.0-beta.4.7-x86_64.iso";
        fs::write(p.join(format!("{image}.part1")), "abc").unwrap();
        fs::write(p.join(format!("{image}.part3")), "def").unwrap();
        assert!(parts(p, image, false).is_err());
        fs::write(p.join(format!("{image}.part2")), "xyz").unwrap();
        assert_eq!(parts(p, image, false).unwrap().len(), 3);
        assert!(parts(p, image, true).is_err())
    }
}
