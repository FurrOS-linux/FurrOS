//! Linux USB selection and verification. The UI confirms the selected device
//! before calling write. Only the small writer runs with elevated privileges.
use crate::{transfer::hash_reader, validate_hash};
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::{
    fs::{self, File},
    io::{Read, Seek},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub path: String,
    pub size: u64,
    pub model: String,
    pub logical: u64,
    device: String,
    serial: String,
    sequence: String,
}

impl Disk {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or("")
    }
    pub fn check(&self, size: u64) -> Result<()> {
        ensure!(
            self.logical == 512,
            "This ISO needs 512-byte logical sectors. Choose a different USB drive."
        );
        ensure!(
            size > 0 && self.size >= size,
            "The image does not fit the USB device"
        );
        Ok(())
    }
    fn confirm(&self, drives: &[Disk], size: u64) -> Result<()> {
        ensure!(
            drives.iter().any(|d| d == self),
            "The selected USB device changed"
        );
        self.check(size)
    }
}

#[derive(Deserialize)]
struct Report {
    blockdevices: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    tran: Option<String>,
    size: serde_json::Value,
    model: Option<String>,
    serial: Option<String>,
    #[serde(rename = "maj:min")]
    id: String,
    #[serde(rename = "log-sec")]
    logical: Option<serde_json::Value>,
    #[serde(default)]
    ro: serde_json::Value,
}

fn number(n: &serde_json::Value) -> Option<u64> {
    n.as_u64().or_else(|| n.as_str()?.parse().ok())
}

fn devices(out: &[u8], sys: &Path) -> Result<Vec<Disk>> {
    let mut disks = vec![];
    for e in serde_json::from_slice::<Report>(out)?.blockdevices {
        if e.kind != "disk"
            || e.tran.as_deref() != Some("usb")
            || !(e.ro == false || number(&e.ro) == Some(0))
        {
            continue;
        }
        let Some(name) = e.path.strip_prefix("/dev/") else {
            continue;
        };
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            continue;
        }
        let Some((major, minor)) = e.id.split_once(':') else {
            continue;
        };
        if major.parse::<u32>().is_err() || minor.parse::<u32>().is_err() {
            continue;
        }
        let size = number(&e.size).unwrap_or_default();
        if size == 0 {
            continue;
        }
        let sequence = fs::read_to_string(sys.join(name).join("diskseq"))
            .unwrap_or_default()
            .trim()
            .to_owned();
        disks.push(Disk {
            path: e.path,
            size,
            model: e.model.unwrap_or_default().trim().to_owned(),
            device: e.id,
            logical: e.logical.as_ref().and_then(number).unwrap_or_default(),
            serial: e.serial.unwrap_or_default(),
            sequence,
        });
    }
    Ok(disks)
}

pub fn disks() -> Result<Vec<Disk>> {
    ensure!(
        cfg!(target_os = "linux"),
        "Writing to a USB stick is Linux-only for now. Use Rufus (DD mode) or Ventoy"
    );
    let out = Command::new("lsblk")
        .args([
            "-J",
            "-b",
            "-d",
            "-o",
            "PATH,SIZE,MODEL,TRAN,MAJ:MIN,TYPE,LOG-SEC,SERIAL,RO",
        ])
        .output()?;
    ensure!(out.status.success(), "Could not list USB drives");
    devices(&out.stdout, Path::new("/sys/class/block"))
}

fn checked_source(
    path: &Path,
    disk: &Disk,
    expected: &str,
    stop: &AtomicBool,
    mut report: impl FnMut(u64, u64),
) -> Result<(File, u64, String)> {
    let want = validate_hash(expected)?;
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "Not an ordinary file"
    );
    let mut source = File::open(path)?;
    let size = source.metadata()?.len();
    disk.check(size)?;
    let mut done = 0;
    let digest = hash_reader(&mut source, stop, |n| {
        done = n;
        report(n, size)
    })?;
    ensure!(
        want == digest && done == size,
        "The image changed after verification"
    );
    source.rewind()?;
    Ok((source, size, want))
}

fn readback(mut reader: impl Read, size: u64, mut report: impl FnMut(u64)) -> Result<String> {
    let mut digest = None;
    let mut buf = [0; 512];
    let mut line = vec![];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &c in &buf[..n] {
            if matches!(c, b'\r' | b'\n') {
                let text = String::from_utf8_lossy(&line);
                let mut words = text.split_whitespace();
                match (words.next(), words.next()) {
                    (Some("SUM"), Some(value)) => digest = Some(value.to_owned()),
                    (Some(value), Some("bytes")) => {
                        if let Ok(bytes) = value.parse::<u64>() {
                            report(bytes.min(size))
                        }
                    }
                    _ => {}
                }
                line.clear();
            } else if line.len() < 2048 {
                line.push(c)
            }
        }
    }
    digest.context("USB readback failed")
}

pub fn write(
    path: &Path,
    disk: &Disk,
    expected: &str,
    stop: &AtomicBool,
    report: impl FnMut(&'static str, u64, u64),
) -> Result<()> {
    write_with(Prompt::Console, path, disk, expected, stop, report)
}

pub enum Prompt {
    Console,
    Desktop,
}

pub fn write_with(
    prompt: Prompt,
    path: &Path,
    disk: &Disk,
    expected: &str,
    stop: &AtomicBool,
    mut report: impl FnMut(&'static str, u64, u64),
) -> Result<()> {
    let (source, size, want) = checked_source(path, disk, expected, stop, |done, total| {
        report("check", done, total)
    })?;
    disk.confirm(&disks()?, size)?;
    ensure!(!stop.load(Ordering::Relaxed), "Stopped");
    // Feed the same verified file handle to dd. Authentication stays with the system prompt.
    report("write", 0, size);
    let mut child = Command::new(match prompt {
        Prompt::Console => "sudo",
        Prompt::Desktop => "pkexec",
    })
    .args([
        "/usr/bin/bash",
        "-c",
        include_str!("../linux-usb.sh"),
        "furros-usb",
        &disk.path,
        &size.to_string(),
        &format!("{} {}", disk.device, disk.size),
        &disk.sequence,
    ])
    .stdin(source)
    .stdout(Stdio::piped())
    .spawn()?;
    let result = readback(
        child.stdout.take().context("Missing USB status pipe")?,
        size,
        |n| report("write", n, size),
    );
    if !child.wait()?.success() || result? != want {
        bail!("Writing to the USB device failed")
    }
    report("write", size, size);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use tempfile::tempdir;
    fn entry() -> serde_json::Value {
        json!({"path":"/dev/sdx","serial":"001","size":"8589934592","model":" Widget ",
            "maj:min":"8:16","type":"disk","tran":"usb","log-sec":"512","ro":false})
    }
    fn disk() -> Disk {
        devices(
            &serde_json::to_vec(&json!({"blockdevices":[entry()]})).unwrap(),
            Path::new("not-used"),
        )
        .unwrap()
        .pop()
        .unwrap()
    }
    #[test]
    fn only_writable_usb_disks() {
        let mut drives = vec![entry()];
        for (k, v) in [
            ("ro", json!(true)),
            ("type", json!("part")),
            ("tran", json!("sata")),
            ("tran", json!(null)),
            ("size", json!(0)),
            ("path", json!("/dev/mapper/root")),
        ] {
            let mut other = entry();
            other[k] = v;
            drives.push(other);
        }
        let d = tempdir().unwrap();
        let data = json!({"blockdevices":drives});
        let found = devices(&serde_json::to_vec(&data).unwrap(), d.path()).unwrap();
        assert_eq!(found, vec![disk()]);
        assert_eq!(found[0].model, "Widget");
    }
    #[test]
    fn reject_swapped_media_and_unknown_geometry() {
        let d = disk();
        assert!(d.confirm(std::slice::from_ref(&d), d.size).is_ok());
        assert!(d.check(d.size + 1).is_err());
        assert!(d.check(0).is_err());
        assert!(d.confirm(&[], 255).is_err());
        for v in [4096, 0, 2048] {
            let mut x = d.clone();
            x.logical = v;
            assert!(x.check(15).is_err());
        }
        let mut x = d.clone();
        x.sequence = "70".to_owned();
        assert!(d.confirm(&[x], 10).is_err());
        let mut x = d.clone();
        x.serial = "002".to_owned();
        assert!(d.confirm(&[x], 10).is_err());
    }
    #[test]
    fn source_is_checked_before_writer_and_rewound() {
        let d = tempdir().unwrap();
        let iso = d.path().join("test.iso");
        fs::write(&iso, b"image").unwrap();
        let hash = format!("{:x}", Sha256::digest(b"image"));
        let stop = AtomicBool::new(false);
        let mut source = checked_source(&iso, &disk(), &hash, &stop, |n, size| assert_eq!(n, size))
            .unwrap()
            .0;
        let mut out = vec![];
        source.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"image");
        fs::write(&iso, b"other").unwrap();
        assert!(checked_source(&iso, &disk(), &hash, &stop, |_, _| {}).is_err());
        assert!(checked_source(
            &iso,
            &disk(),
            &hash,
            &AtomicBool::new(true),
            |_, _| panic!()
        )
        .is_err());
    }
    #[test]
    fn requires_readback_after_dd_progress() {
        let mut progress = vec![];
        let text = b"\r4 bytes (4 B) copied\r8 bytes copied\nSUM 1f44  -\n";
        assert_eq!(
            readback(&text[..], 8, |n| progress.push(n)).unwrap(),
            "1f44"
        );
        assert_eq!(progress, vec![4, 8]);
        assert!(readback(&text[..21], 8, |_| {}).is_err());
    }
}
