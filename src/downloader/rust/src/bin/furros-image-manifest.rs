//! Measure both finished images or validate the reviewed release manifest.
//! Always writes to stdout. Never overwrites inputs or their sidecars.
use anyhow::{ensure, Context, Result};
use clap::Parser;
use furros_downloader::channel::{Channel, Pin, PART_BYTES};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(version)]
struct Args {
    #[arg(long)]
    series: Option<String>,
    #[arg(long, required_unless_present = "check")]
    images: Option<PathBuf>,
    #[arg(long, required_unless_present = "images")]
    check: Option<PathBuf>,
}
#[derive(Serialize)]
struct Manifest<'a> {
    tag: String,
    #[serde(flatten)]
    entries: &'a BTreeMap<String, Pin>,
}

fn read_image(stream: &mut (impl Read + Seek), length: u64, block: u64) -> Result<Pin> {
    ensure!(
        length >= 65536 && block >= 4096 && length.is_multiple_of(2048),
        "Invalid ISO size"
    );
    let mut buffer = vec![0; 4 * 1024 * 1024];
    let mut full = Sha256::new();
    let mut left = length;
    let mut parts = vec![];
    while left > 0 {
        let mut part = Sha256::new();
        let mut count = left.min(block);
        left -= count;
        while count > 0 {
            let size = count.min(buffer.len() as u64) as usize;
            stream
                .read_exact(&mut buffer[..size])
                .context("Short ISO")?;
            full.update(&buffer[..size]);
            part.update(&buffer[..size]);
            count -= size as u64;
        }
        parts.push(format!("{:x}", part.finalize()));
    }
    ensure!(stream.read(&mut buffer[..1])? == 0, "ISO size changed");
    let mut samples = Vec::new();
    for offset in [32768, length / 3, 2 * length / 3] {
        let end = length.min((offset / block + 1) * block);
        let at = offset.min(end - 4096);
        stream.seek(SeekFrom::Start(at))?;
        stream.read_exact(&mut buffer[..4096])?;
        samples.push((at, format!("{:x}", Sha256::digest(&buffer[..4096]))));
    }
    Ok(Pin {
        length,
        sha256: format!("{:x}", full.finalize()),
        parts,
        samples,
    })
}
fn measure(dir: &Path, name: &str) -> Result<Pin> {
    let file = File::open(dir.join(name))?;
    let meta = file.metadata()?;
    let length = meta.len();
    ensure!(
        meta.is_file() && (1 << 30..64u64 << 30).contains(&length),
        "Expected a finished ISO"
    );
    let pin = read_image(&mut BufReader::new(file), length, PART_BYTES)?;
    let sum = dir.join(format!("{name}.sha256"));
    ensure!(sum.metadata()?.len() < 4096, "Unexpected checksum length");
    let text = std::fs::read_to_string(sum)?;
    ensure!(
        text.split_whitespace().eq([pin.sha256.as_str(), name]),
        "Checksum mismatch for {name}"
    );
    Ok(pin)
}
fn run(a: Args) -> Result<String> {
    let version = a
        .series
        .as_deref()
        .unwrap_or(include_str!("../../../../../VERSION").trim());
    ensure!(
        matches!(version, "1.0-beta.4.7" | "1.0-beta.4.7-rc2" | "1.0-beta5"),
        "Unsupported Arch release"
    );
    let mut entries = BTreeMap::new();
    if let Some(path) = a.check {
        ensure!(
            path.metadata()?.len() <= 1024 * 1024,
            "Unexpected manifest size"
        );
        let channel = Channel::from_manifest(version, &std::fs::read(&path)?)?;
        entries = channel.images().clone();
    }
    if let Some(dir) = a.images {
        for prefix in ["furros", "furros-offline"] {
            let name = format!("{prefix}-{version}-x86_64.iso");
            let pin = measure(&dir, &name).with_context(|| format!("Measure {name}"))?;
            if let Some(old) = entries.insert(name.clone(), pin.clone()) {
                ensure!(old == pin, "Reviewed manifest differs for {name}");
            }
        }
    }
    let text = serde_json::to_string_pretty(&Manifest {
        tag: format!("v{version}"),
        entries: &entries,
    })?;
    Channel::from_manifest(version, text.as_bytes())?;
    Ok(text)
}
fn main() -> Result<()> {
    println!("{}", run(Args::parse())?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn short_final_part_and_samples_never_cross_a_split() {
        let bytes = (0..(96 * 1024 + 2048))
            .map(|i| (i % 251) as u8)
            .collect::<Vec<_>>();
        let mut reader = Cursor::new(&bytes);
        let len = bytes.len() as u64;
        let block = 34 * 1024;
        let p = read_image(&mut reader, len, block).unwrap();
        assert_eq!(p.sha256, format!("{:x}", Sha256::digest(&bytes)));
        assert_eq!(p.parts.len(), 3);
        for (sum, slice) in p.parts.iter().zip(bytes.chunks(block as usize)) {
            assert_eq!(sum, &format!("{:x}", Sha256::digest(slice)));
        }
        for (i, s) in p.samples {
            assert_eq!(i / block, (i + 4095) / block);
            assert_eq!(
                s,
                format!(
                    "{:x}",
                    Sha256::digest(&bytes[i as usize..i as usize + 4096])
                )
            );
        }
        for size in [len - 2048, len + 2048, len - 1, 0] {
            assert!(read_image(&mut Cursor::new(&bytes), size, block).is_err());
        }
    }
    #[test]
    fn a_stable_manifest_cannot_be_substituted_for_a_candidate() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/images-1.0-beta.4.7.json");
        for (v, ok) in [("1.0-beta.4.7", true), ("1.0-beta.4.7-rc2", false), ("1.0-beta5", false)] {
            assert_eq!(
                run(Args {
                    series: Some(v.to_owned()),
                    images: None,
                    check: Some(path.clone())
                })
                .is_ok(),
                ok
            );
        }
    }
}
