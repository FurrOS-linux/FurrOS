//! ISO9660 level 3 stores one large file in multiple sections. xorriso
//! reports the whole file size on every row, and section sizes in sectors.
use crate::{command_text, regular};
use anyhow::{ensure, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

const IMAGE: &str = "/arch/x86_64/airootfs.sfs";
pub fn xorriso(iso: &Path) -> Command {
    let mut cmd = Command::new("xorriso");
    cmd.env("LC_ALL", "C")
        .args(["-abort_on", "FAILURE", "-osirrox", "on", "-indev"])
        .arg(iso);
    cmd
}

pub fn squashfs() -> Command {
    let mut cmd = Command::new("unsquashfs");
    cmd.args([
        "-no-progress",
        "-processors",
        "2",
        "-data-queue",
        "64",
        "-frag-queue",
        "64",
    ]);
    cmd
}

pub struct LiveRoot {
    pub file: PathBuf,
    pub offset: u64,
    pub size: u64,
}

pub fn live_root(iso: &Path, dir: &Path) -> Result<LiveRoot> {
    let report =
        command_text(xorriso(iso).args(["-find", IMAGE, "-exec", "report_lba", "--", "-end"]))?;
    let layout = locate(&report, iso.metadata()?.len())?;
    if layout.contiguous {
        return Ok(LiveRoot {
            file: iso.to_owned(),
            offset: layout.offset,
            size: layout.size,
        });
    }
    let extracted = dir.join("airootfs.sfs");
    command_text(
        xorriso(iso)
            .args(["-extract", IMAGE])
            .arg(&extracted)
            .arg("-end"),
    )?;
    regular(&extracted)?;
    ensure!(
        extracted.metadata()?.len() == layout.size,
        "Unexpected extracted SquashFS length"
    );
    Ok(LiveRoot {
        file: extracted,
        offset: 0,
        size: layout.size,
    })
}

const SECTOR: u64 = 2048;

#[derive(Debug, PartialEq, Eq)]
struct FileRange {
    pub offset: u64,
    pub size: u64,
    pub contiguous: bool,
}

fn locate(report: &str, media_size: u64) -> Result<FileRange> {
    let mut first = None;
    let mut end = 0;
    let mut size = None;
    let mut count = 0;
    let mut total: u64 = 0;
    let mut contiguous = true;
    for line in report.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("Report layout:") {
            continue;
        }
        let fields: Vec<_> = line
            .strip_prefix("File data lba:")
            .context("Expected xorriso file layout")?
            .split(',')
            .map(str::trim)
            .collect();
        let [seq, sector, blocks, bytes, "'/arch/x86_64/airootfs.sfs'"] = fields.as_slice() else {
            anyhow::bail!("Unexpected SquashFS layout: {line}");
        };
        let sector: u64 = sector.parse()?;
        let blocks: u64 = blocks.parse()?;
        let bytes: u64 = bytes.parse()?;
        ensure!(
            seq.parse::<u64>()? == count,
            "Missing or out-of-order extent"
        );
        ensure!(
            blocks > 0 && bytes > 0 && bytes == *size.get_or_insert(bytes),
            "Inconsistent SquashFS length"
        );
        if first.is_some() {
            ensure!(sector >= end, "Overlapping SquashFS extents");
            contiguous &= sector == end;
        }
        first.get_or_insert(sector);
        end = sector.checked_add(blocks).context("ISO range overflow")?;
        ensure!(
            end <= media_size / SECTOR,
            "SquashFS extends past the end of the ISO"
        );
        total = total
            .checked_add(blocks)
            .context("Section length overflow")?;
        count += 1;
    }
    let size = size.context("Missing SquashFS")?;
    let first = first.context("Missing SquashFS offset")?;
    ensure!(
        first > 0 && total == size.div_ceil(SECTOR),
        "SquashFS sector count does not match the file size"
    );
    Ok(FileRange {
        offset: first * SECTOR,
        size,
        contiguous,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(i: u64, sector: u64, count: u64, size: u64) -> String {
        format!("File data lba:  {i} , {sector} , {count} , {size} , '/arch/x86_64/airootfs.sfs'\n")
    }
    #[test]
    fn level_three_uses_whole_size_once() {
        let report = "Report layout: xt , Startlba ,   Blocks , Filesize , ISO image path\n\
            File data lba:  0 ,       33 ,  2097151 , 4295421025 , '/arch/x86_64/airootfs.sfs'\n\
            File data lba:  1 ,  2097184 ,      223 , 4295421025 , '/arch/x86_64/airootfs.sfs'\n";
        assert_eq!(
            locate(report, 5 << 30).unwrap(),
            FileRange {
                offset: 33 * 2048,
                size: 4295421025,
                contiguous: true
            }
        );
        assert!(locate(report, 4 << 30).is_err());
    }
    #[test]
    fn skip_padding_and_detect_a_gap() {
        assert_eq!(
            locate(&row(0, 32, 1, 1537), 33 * SECTOR).unwrap().size,
            1537
        );
        let gap = row(0, 32, 1, 2050) + &row(1, 34, 1, 2050);
        assert!(!locate(&gap, 35 * SECTOR).unwrap().contiguous);
    }
    #[test]
    fn reject_ambiguous_or_incomplete_layouts() {
        let line = row(0, 32, 1, 2050);
        for bad in [
            "".into(),
            line.clone(),
            row(1, 32, 2, 2050),
            row(0, 0, 2, 2050),
            row(0, 32, 0, 0),
            row(0, u64::MAX, 1, 100),
            line.clone() + &row(1, 33, 1, 2049),
            line.clone() + &row(1, 32, 1, 2050),
            line.clone() + &row(0, 33, 1, 2050),
            line.clone() + &row(1, 33, 2, 2050),
            line.replace("airootfs", "other"),
        ] {
            assert!(locate(&bad, u64::MAX).is_err(), "{bad}");
        }
    }
}
