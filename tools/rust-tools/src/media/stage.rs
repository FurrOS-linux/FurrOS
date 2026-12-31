//! Split a CI build or stage a pair of signed Arch media for the downloader.
use super::{
    checksum, checksum_name, header, images, keyring, metadata, parts, verify, ISO_SIGNER,
    MAX_LENGTH, MIN_LENGTH, PART_BYTES,
};
use crate::{
    arch, checkout, copy_new, digest,
    repository::{new_destination, publish},
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

fn suffix(name: &str, index: u64, count: u64) -> String {
    if name.starts_with("furros-ubuntu-") {
        format!(".ubuntu.part{index}-of-{count}")
    } else if [arch::STABLE, arch::BETA, "1.0-beta.4.7-rc2"].iter().any(|v| {
        ["furros", "furros-offline"]
            .iter()
            .any(|p| name == format!("{p}-{v}-x86_64.iso"))
    }) {
        format!(".part{index}")
    } else {
        format!(".preview.part{index}")
    }
}

fn split(image: &Path, stage: &Path, limit: u64, signature: bool) -> Result<()> {
    ensure!((1..(1u64 << 31)).contains(&limit), "Invalid part size");
    let name = image
        .file_name()
        .and_then(|s| s.to_str())
        .context("Missing ISO filename")?;
    ensure!(name.ends_with(".iso"), "Expected an ISO image");
    let (expected, raw) = checksum(&image.with_extension("iso.sha256"), name)?;
    let size = metadata(image, MAX_LENGTH - 1)?;
    let count = size.div_ceil(limit);
    ensure!((1..=999).contains(&count), "Invalid part count");
    let mut source = File::open(image)?;
    let mut sha = Sha256::new();
    let mut buf = vec![0; 1024 * 1024];
    for i in 1..=count {
        let path = stage.join(format!("{name}{}", suffix(name, i, count)));
        let mut out = File::create_new(path)?;
        let mut remaining = limit.min(size - (i - 1) * limit);
        while remaining > 0 {
            let n = remaining.min(buf.len() as u64) as usize;
            source.read_exact(&mut buf[..n])?;
            out.write_all(&buf[..n])?;
            sha.update(&buf[..n]);
            remaining -= n as u64;
        }
        out.flush()?;
    }
    ensure!(
        source.read(&mut buf[..1])? == 0 && format!("{:x}", sha.finalize()) == expected,
        "Image changed or checksum mismatch: {name}"
    );
    File::create_new(stage.join(checksum_name(name)))?.write_all(raw.as_bytes())?;
    if signature {
        copy_new(
            &image.with_extension("iso.sig"),
            &stage.join(format!("{name}.sig")),
        )?;
    }
    Ok(())
}

pub fn build_parts(dest: &Path, input: &[PathBuf]) -> Result<()> {
    ensure!(!input.is_empty(), "No ISO files selected");
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let output = new_destination(dest)?;
    let tmp = tempfile::tempdir_in(output.parent().context("missing parent")?)?;
    let stage = tmp.path().join("parts");
    fs::create_dir(&stage)?;
    for image in input {
        split(image, &stage, PART_BYTES, false)?;
    }
    publish(&stage, &output)
}

pub fn lengths(paths: &[PathBuf], limit: u64, min: u64) -> Result<u64> {
    let mut length = 0;
    for (i, p) in paths.iter().enumerate() {
        let bytes = metadata(p, limit)?;
        ensure!(
            bytes == limit || i + 1 == paths.len(),
            "Short ISO part: {}",
            p.display()
        );
        length += bytes;
    }
    ensure!(
        (min..MAX_LENGTH).contains(&length) && length % 2048 == 0,
        "Invalid image size"
    );
    Ok(length)
}

fn inventory(src: &Path, segmented: bool, layout: &Layout) -> Result<BTreeSet<String>> {
    ensure!(
        fs::symlink_metadata(src)?.is_dir(),
        "Expected a media directory"
    );
    let mut expected = BTreeSet::new();
    let mut sizes = BTreeSet::new();
    for name in images()? {
        let manifest = format!("{name}.sha256");
        let signature = format!("{name}.sig");
        metadata(&src.join(&manifest), 512)?;
        metadata(&src.join(&signature), 1024 * 1024)?;
        expected.extend([manifest, signature]);
        let paths = if segmented {
            parts(src, &name, false)?
        } else {
            vec![src.join(&name)]
        };
        let length = lengths(
            &paths,
            if segmented { layout.step } else { MAX_LENGTH },
            layout.min,
        )?;
        ensure!(
            sizes.insert(length),
            "Image lengths must be unique for EFI boot"
        );
        for p in paths {
            expected.insert(
                p.file_name()
                    .context("Missing part filename")?
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    let names = fs::read_dir(src)?
        .map(|e| Ok(e?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<BTreeSet<_>>>()?;
    ensure!(
        expected == names,
        "Expected exactly two Arch images or their parts, checksums and signatures"
    );
    Ok(expected)
}

struct Layout {
    step: u64,
    min: u64,
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Image {
    pub length: u64,
    pub sha256: String,
    pub parts: Vec<String>,
    pub samples: Vec<(u64, String)>,
}
#[derive(Serialize, PartialEq, Debug)]
pub struct Pins {
    pub tag: String,
    #[serde(flatten)]
    pub images: BTreeMap<String, Image>,
}
impl Image {
    pub fn measure(v: super::Verified, step: u64) -> Result<Self> {
        let samples = v.samples(step)?;
        Ok(Self {
            length: v.length,
            sha256: v.sha256,
            parts: v.parts,
            samples,
        })
    }
}
fn stage(
    src: &Path,
    output: &Path,
    segmented: bool,
    layout: &Layout,
    cert: &Path,
    signer: &str,
) -> Result<()> {
    let output = new_destination(output)?;
    ensure!(
        !output.starts_with(checkout().canonicalize()?) && !output.starts_with(src.canonicalize()?),
        "Choose a directory outside the checkout and input"
    );
    let names = inventory(src, segmented, layout)?;
    let tmp = tempfile::tempdir_in(output.parent().context("missing parent")?)?;
    let result = tmp.path().join("result");
    let assets = result.join("assets");
    fs::create_dir_all(&assets)?;
    if segmented {
        for name in names {
            copy_new(&src.join(&name), &assets.join(&name))?;
        }
    } else {
        for name in images()? {
            split(&src.join(&name), &assets, layout.step, true)?;
        }
    }
    let files = inventory(&assets, true, layout)?;
    let ver = arch::version()?;
    let tag = format!("v{ver}");
    let url = format!("https://github.com/FurrOS-linux/FurrOS/releases/download/{tag}/");
    let mut pins = Pins {
        tag,
        images: BTreeMap::new(),
    };
    let mut links = header();
    let mut checks = BTreeMap::new();
    for (name, edition) in images()?.into_iter().zip(["Lite", "Offline"]) {
        // Verify the exact bytes that clients will concatenate.
        let v = verify(&assets, &name, cert, false, Some(signer))?;
        links.push(v.links(edition, &url));
        for (p, h) in v.files.iter().zip(&v.parts) {
            let basename = p
                .file_name()
                .context("missing part filename")?
                .to_string_lossy();
            checks.insert(format!("assets/{basename}"), h.clone());
        }
        let item = Image::measure(v, layout.step)?;
        pins.images.insert(name, item);
    }
    for f in files {
        if f.ends_with(".sig") || f.ends_with(".sha256") {
            checks.insert(format!("assets/{f}"), digest(&assets.join(&f))?);
        }
    }
    for (name, raw) in [
        (
            format!("images-{ver}.json"),
            serde_json::to_string_pretty(&pins)?,
        ),
        ("downloads.md".to_string(), links.join("\n")),
    ] {
        let path = result.join(&name);
        fs::write(&path, format!("{raw}\n"))?;
        checks.insert(name, digest(&path)?);
    }
    let mut sums = File::create_new(result.join("SHA256SUMS"))?;
    for (file, h) in checks {
        writeln!(sums, "{h}  {file}")?;
    }
    sums.flush()?;
    drop(sums);
    publish(&result, &output)
}

pub fn prepare(src: &Path, output: &Path, segmented: bool) -> Result<()> {
    let home = tempfile::tempdir()?;
    let cert = home.path().join("iso.gpg");
    keyring(&cert)?;
    stage(
        src,
        output,
        segmented,
        &Layout {
            step: PART_BYTES,
            min: MIN_LENGTH,
        },
        &cert,
        ISO_SIGNER,
    )
}
#[cfg(test)]
pub(super) fn test_pair(src: &Path, out: &Path, cert: &Path, signer: &str) -> Result<()> {
    stage(
        src,
        out,
        false,
        &Layout {
            step: 65536,
            min: 131072,
        },
        cert,
        signer,
    )
}
#[cfg(test)]
mod tests;
