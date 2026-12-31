//! Transport-independent, bounded image copy with readback verification.
//! Publish the partition table last and retry at most once per operation.
use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Seek, SeekFrom, Write};

const CHUNK: u64 = 4 * 1024 * 1024;
#[cfg(not(test))]
const BLOCK: u64 = 64 * 1024 * 1024;
#[cfg(test)]
const BLOCK: u64 = 128 * 1024;

pub(super) trait Target: Read + Write + Seek {
    fn reset(&mut self) -> Result<()>;
    fn refresh(&mut self) -> Result<()>;
}

pub(super) type Report<'a> = dyn FnMut(&'static str, u64, u64) + 'a;

#[derive(Debug)]
struct Hashes {
    full: String,
    blocks: Vec<[u8; 32]>,
}

fn hash(
    reader: &mut impl Read,
    size: u64,
    stage: &'static str,
    report: &mut Report,
) -> Result<Hashes> {
    let mut full = Sha256::new();
    let mut blocks = Vec::new();
    let mut buf = vec![0u8; CHUNK.min(size) as usize];
    let mut pos = 0;
    while pos < size {
        let mut block = Sha256::new();
        let end = pos + BLOCK.min(size - pos);
        while pos < end {
            let part = &mut buf[..CHUNK.min(end - pos) as usize];
            reader
                .read_exact(part)
                .with_context(|| format!("Unexpected end of stream at byte {pos}"))?;
            full.update(&*part);
            block.update(&*part);
            pos += part.len() as u64;
            report(stage, pos, size);
        }
        blocks.push(block.finalize().into());
    }
    Ok(Hashes {
        full: format!("{:x}", full.finalize()),
        blocks,
    })
}

fn different(original: &Hashes, copy: Hashes) -> Result<Vec<u64>> {
    if original.full == copy.full {
        return Ok(vec![]);
    }
    ensure!(
        original.blocks.len() == copy.blocks.len(),
        "USB block count differs from the ISO"
    );
    let offsets = original
        .blocks
        .iter()
        .zip(copy.blocks)
        .enumerate()
        .filter_map(|(i, (a, b))| (a != &b).then_some(i as u64 * BLOCK))
        .collect::<Vec<_>>();
    ensure!(
        !offsets.is_empty(),
        "The final USB SHA-256 did not match the ISO"
    );
    Ok(offsets)
}

#[derive(Debug)]
struct ShortWrite(u64, io::Error);
impl std::fmt::Display for ShortWrite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "USB write at byte {}: {}", self.0, self.1)
    }
}
impl std::error::Error for ShortWrite {}

fn aligned_write(target: &mut impl Write, mut data: &[u8], mut at: u64) -> Result<()> {
    while !data.is_empty() {
        let n = match target.write(data) {
            Ok(n) if n > 0 && n <= data.len() && n % 512 == 0 => n,
            Ok(n) => bail!("Invalid USB write length {n} at byte {at}"),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => bail!(ShortWrite(at, e)),
        };
        data = &data[n..];
        at += n as u64;
    }
    Ok(())
}

fn write_ranges(
    source: &mut (impl Read + Seek),
    target: &mut impl Target,
    size: u64,
    offsets: Option<&[u64]>,
    report: &mut Report,
) -> Result<()> {
    let stage = if offsets.is_some() {
        "repair-usb"
    } else {
        "write"
    };
    let ranges = if let Some(changed) = offsets {
        changed
            .iter()
            .map(|&at| (at, at + BLOCK.min(size - at)))
            .collect::<Vec<_>>()
    } else {
        vec![(0, size)]
    };
    let total = ranges.iter().map(|(at, end)| end - at).sum();
    report(stage, 0, total);
    let mut buf = vec![0u8; CHUNK.min(size) as usize];
    let prefix = if ranges.first().is_some_and(|r| r.0 == 0) {
        size.min(512 * 34)
    } else {
        0
    };
    let mut done = 0;
    for (at, end) in ranges {
        let mut pos = at.max(prefix);
        source.seek(SeekFrom::Start(pos))?;
        target.seek(SeekFrom::Start(pos))?;
        while pos < end {
            let n = CHUNK.min(end - pos) as usize;
            source.read_exact(&mut buf[..n])?;
            aligned_write(target, &buf[..n], pos)?;
            pos += n as u64;
            done += n as u64;
            report(stage, done, total);
        }
    }
    if prefix > 0 {
        source.rewind()?;
        target.rewind()?;
        source.read_exact(&mut buf[..prefix as usize])?;
        aligned_write(target, &buf[..prefix as usize], 0)?;
        done += prefix;
    }
    target.flush()?;
    ensure!(done == total, "Incomplete USB write");
    report(stage, done, total);
    Ok(())
}

pub(super) fn write<T: Target>(
    source: &mut (impl Read + Seek),
    size: u64,
    expected: &str,
    mut open: impl FnMut(bool) -> Result<T>,
    report: &mut Report,
) -> Result<()> {
    ensure!(size > 0 && size % 512 == 0, "Invalid image size");
    source.rewind()?;
    let original = hash(source, size, "check", report)?;
    ensure!(
        original.full == expected,
        "The image changed after verification"
    );
    for retry in [false, true] {
        let mut target = open(retry)?;
        if let Err(e) = write_ranges(source, &mut target, size, None, report) {
            let code = e
                .downcast_ref::<ShortWrite>()
                .and_then(|e| e.1.raw_os_error());
            match code {
                Some(433 | 1167) if !retry => report("reopen-usb", 0, size),
                Some(1 | 5 | 87) if !retry => {
                    report("recover-usb", 0, size);
                    target.reset()?;
                }
                _ => return Err(e),
            }
            continue;
        }
        target.rewind()?;
        let bad = different(&original, hash(&mut target, size, "verify-usb", report)?)?;
        if bad.is_empty() {
            // Windows can rescan a successfully verified stick on reinsertion.
            let _ = target.refresh();
            return Ok(());
        }
        drop(target);
        report("reopen-usb", 0, size);
        let mut target = open(true)?;
        write_ranges(source, &mut target, size, Some(&bad), report)?;
        target.rewind()?;
        let remaining = different(&original, hash(&mut target, size, "verify-usb", report)?)?;
        if let Some(first) = remaining.first() {
            bail!("The USB drive returned corrupted data after rewriting. Bad blocks: {}. First offset: {first}. Try another stick or USB port.",remaining.len());
        }
        let _ = target.refresh();
        return Ok(());
    }
    bail!("USB write failed")
}
