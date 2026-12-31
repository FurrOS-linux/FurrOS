//! Windows USB devices are identified by more than their drive number.
//! Discovery and I/O are separate so replacement, short-write and readback
//! behaviour can be tested using only in-memory media on any platform.
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod media;
#[cfg(windows)]
mod native;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod worker;

#[cfg(windows)]
pub use native::disks;
#[cfg(windows)]
pub use worker::{run_worker, write_desktop};

#[derive(Clone, Debug, Deserialize)]
struct Partition {
    number: u32,
    paths: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Record {
    bus: String,
    number: u32,
    size: u64,
    sector: u64,
    model: Option<String>,
    identity: String,
    serial: Option<String>,
    unique_id: Option<String>,
    boot: bool,
    system: bool,
    offline: bool,
    readonly: bool,
    count: u32,
    partitions: Vec<Partition>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Disk {
    pub size: u64,
    pub logical: u64,
    pub path: String,
    pub model: String,
    number: u32,
    identity: String,
    serial: String,
    unique_id: String,
}
impl Record {
    fn candidate(&self) -> Option<Disk> {
        if self.bus != "USB"
            || self.boot
            || self.system
            || self.offline
            || self.readonly
            || self.size == 0
            || !matches!(self.sector, 512 | 4096)
            || self.identity.trim().is_empty()
            || self.count as usize != self.partitions.len()
        {
            return None;
        }
        let serial = self.serial.clone().unwrap_or_default();
        let unique_id = self.unique_id.clone().unwrap_or_default();
        if serial.trim().is_empty() && unique_id.trim().is_empty() {
            return None;
        }
        let mut path = format!("Disk {}", self.number);
        let letters = self
            .partitions
            .iter()
            .flat_map(|p| &p.paths)
            .filter_map(|s| letter(s))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if !letters.is_empty() {
            path.push_str(" · ");
            path.push_str(&letters.join(", "));
        }
        Some(Disk {
            size: self.size,
            logical: self.sector,
            path,
            model: self.model.as_deref().unwrap_or("USB").trim().to_owned(),
            number: self.number,
            identity: self.identity.clone(),
            serial,
            unique_id,
        })
    }

    fn volumes(&self) -> Result<BTreeSet<String>> {
        let mut volumes = BTreeSet::new();
        let mut numbers = BTreeSet::new();
        for part in &self.partitions {
            ensure!(
                part.number > 0 && numbers.insert(part.number),
                "Invalid partition list"
            );
            if part.paths.is_empty() {
                volumes.insert(format!(
                    r"\\?\GLOBALROOT\Device\Harddisk{}\Partition{}",
                    self.number, part.number
                ));
                continue;
            }
            let guids = part
                .paths
                .iter()
                .filter(|s| volume_path(s))
                .map(|s| s.trim_end_matches('\\').to_owned())
                .collect::<Vec<_>>();
            if !guids.is_empty() {
                volumes.extend(guids);
                continue;
            }
            let drives = part
                .paths
                .iter()
                .filter_map(|s| letter(s))
                .map(|s| format!(r"\\.\{s}"))
                .collect::<Vec<_>>();
            ensure!(!drives.is_empty(), "Could not identify a USB volume path");
            volumes.extend(drives);
        }
        Ok(volumes)
    }
}

fn letter(s: &str) -> Option<&str> {
    if s.len() == 3 && s.as_bytes()[0].is_ascii_alphabetic() && s.ends_with(":\\") {
        Some(&s[..2])
    } else {
        None
    }
}

fn volume_path(s: &str) -> bool {
    let upper = s.to_ascii_uppercase();
    let Some(id) = upper
        .strip_prefix(r"\\?\VOLUME{")
        .and_then(|v| v.strip_suffix("}\\"))
    else {
        return false;
    };
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

impl Disk {
    pub fn check(&self, size: u64) -> Result<()> {
        ensure!(
            self.logical == 512,
            "This ISO needs 512-byte logical sectors. Choose a different USB drive."
        );
        ensure!(
            size > 0 && size <= self.size,
            "The image does not fit the USB device"
        );
        ensure!(
            size.is_multiple_of(self.logical),
            "The ISO size is not aligned to the USB sector size"
        );
        Ok(())
    }
    fn confirm(&self, records: Vec<Record>, selection: bool) -> Result<Record> {
        let mut live = records
            .into_iter()
            .filter(|r| r.number == self.number)
            .filter_map(|r| r.candidate().map(|d| (d, r)));
        let Some((disk, record)) = live.next() else {
            bail!(Removed);
        };
        // Drive letters can change during the one retry after partition refresh.
        ensure!(live.next().is_none() && disk.identity==self.identity && disk.serial==self.serial &&
            disk.unique_id==self.unique_id&&disk.size==self.size && disk.logical==self.logical &&
            disk.model==self.model && (!selection||disk.path==self.path),
            "Windows returned a different device. Refresh the list and select the intended USB stick again.");
        Ok(record)
    }
}

#[derive(Debug)]
struct Removed;
impl std::fmt::Display for Removed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "Windows no longer lists the selected USB drive. Reconnect it and refresh the list.",
        )
    }
}
impl std::error::Error for Removed {}

fn records(data: &[u8]) -> Result<Vec<Record>> {
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data))
            .context("Windows could not list USB disks")?;
    Ok(rows
        .into_iter()
        .filter_map(|r| serde_json::from_value(r).ok())
        .collect())
}
