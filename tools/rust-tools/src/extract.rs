//! Verify all bytes before exposing the selected files for release inspection.
//! Use unsquashfs -offset when the ISO contains a contiguous SquashFS.
use crate::iso::{live_root, squashfs, xorriso};

use crate::{command_text, regular};
use anyhow::{bail, ensure, Result};
use sha2::{Digest, Sha512};
use std::fs;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path};
use std::process::Stdio;

const SUM: &str = "/arch/x86_64/airootfs.sha512";

fn verify(image: &Path, offset: u64, size: u64, checksum: &str) -> Result<()> {
    let parts: Vec<_> = checksum.split_ascii_whitespace().collect();
    let [sum, "airootfs.sfs" | "*airootfs.sfs"] = parts.as_slice() else {
        bail!("Invalid SquashFS checksum record");
    };
    ensure!(
        sum.len() == 128 && sum.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid SHA-512"
    );
    let mut f = BufReader::with_capacity(256 * 1024, fs::File::open(image)?);
    let mut header = [0u8; 96];
    ensure!(size >= header.len() as u64, "Truncated SquashFS");
    f.seek(SeekFrom::Start(offset))?;
    f.read_exact(&mut header)?;
    ensure!(
        &header[..4] == b"hsqs" && header[28..30] == 4u16.to_le_bytes(),
        "Expected SquashFS v4"
    );
    let used = u64::from_le_bytes(header[40..48].try_into()?);
    ensure!((96..=size).contains(&used), "Invalid SquashFS bytes_used");
    let mut hash = Sha512::new();
    hash.update(header);
    let rest = size - header.len() as u64;
    ensure!(
        std::io::copy(&mut f.take(rest), &mut hash)? == rest,
        "Short SquashFS read"
    );
    ensure!(
        format!("{:x}", hash.finalize()).eq_ignore_ascii_case(sum),
        "The ISO's SquashFS does not match its SHA-512 record"
    );
    Ok(())
}

pub fn inspect(iso: &Path, dir: &Path, paths: &[String]) -> Result<()> {
    ensure!(
        !paths.is_empty()
            && paths.iter().all(|p| !p.is_empty()
                && !p.starts_with('-')
                && Path::new(p)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)))),
        "Expected relative Live file names"
    );
    regular(iso)?;
    ensure!(
        fs::symlink_metadata(dir)?.is_dir() && dir.read_dir()?.next().is_none(),
        "Expected an empty work directory"
    );
    let iso = iso.canonicalize()?;
    let layout = live_root(&iso, dir)?;
    let checksum = dir.join("airootfs.sha512");
    command_text(
        xorriso(&iso)
            .args(["-extract", SUM])
            .arg(&checksum)
            .arg("-end"),
    )?;
    let src = &layout.file;
    let offset = layout.offset;
    regular(&checksum)?;
    ensure!(
        checksum.metadata()?.len() <= 512,
        "Invalid checksum record length"
    );
    verify(src, offset, layout.size, &fs::read_to_string(checksum)?)?;
    let bytes = offset.to_string();
    let status = squashfs()
        .args(["-offset", &bytes, "-strict-errors", "-pf", "-"])
        .arg(src)
        .stdout(Stdio::null())
        .status()?;
    ensure!(status.success(), "Cannot read complete SquashFS ({status})");
    let status = squashfs()
        .args(["-offset", &bytes, "-no-xattrs", "-d"])
        .arg(dir.join("root"))
        .arg(src)
        .args(paths)
        .stdout(Stdio::null())
        .status()?;
    ensure!(status.success(), "Cannot extract Live files ({status})");
    eprintln!(
        "Verified {} SquashFS bytes, offset {offset}, SHA-512 and all file contents",
        layout.size
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hash_excludes_external_bytes_and_binds_padding() {
        let mut data = [0u8; 1024];
        let offset = 75;
        data[offset..offset + 4].copy_from_slice(b"hsqs");
        data[offset + 28] = 4;
        data[offset + 40] = 100;
        let temp = tempfile::tempdir().unwrap();
        let image = temp.path().join("iso");
        fs::write(&image, data).unwrap();
        let sha = format!("{:x}", Sha512::digest(&data[offset..offset + 128]));
        let sum = format!("{sha} *airootfs.sfs\n");
        assert!(verify(&image, 75, 128, &sum).is_ok());
        for value in [
            format!("{sha} other"),
            format!("{sum}{sum}"),
            format!("abc {sum}"),
            "bad airootfs.sfs".to_owned(),
        ] {
            assert!(verify(&image, 75, 128, &value).is_err());
        }
        assert!(verify(&image, 75, 99, &sum).is_err());
        assert!(verify(&image, 75, 1024, &sum).is_err());
        data[offset + 127] = 1;
        fs::write(&image, data).unwrap();
        assert!(verify(&image, 75, 128, &sum).is_err());
    }
}
