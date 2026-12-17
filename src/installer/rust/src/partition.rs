//! Whole disk only. Derive the GPT internally, validate before a single write.
use super::{configure, json, plan::device, probe, storage, Result, Value};
use std::io::Write;
use std::process::{Command, Stdio};

fn validate(expected: &Value, actual: &Value, seq: u64) -> Result<()> {
    if actual["type"] != "disk"
        || actual["size"].as_u64().unwrap_or_default() < (20u64 << 30)
        || expected["size"] != actual["size"]
        || actual["maj:min"].as_str().is_none_or(str::is_empty)
        || expected["number"] != actual["maj:min"]
        || expected["sequence"].as_u64() != Some(seq)
    {
        return Err("target disk changed or is too small");
    }
    if actual["ro"] != false && actual["ro"] != 0 {
        return Err("target disk is read-only or its write status is unknown");
    }
    Ok(())
}

fn inspect(p: &Value, disk: &str) -> Result<()> {
    let seq = probe::read("/usr/bin/blockdev", &["--getdiskseq", disk])?;
    validate(
        p,
        &probe::info(&p["disk"])?,
        seq.trim().parse().map_err(|_| "invalid disk sequence")?,
    )?;
    let mounts = probe::read("/usr/bin/lsblk", &["-ln", "-o", "MOUNTPOINTS", "--", disk])?;
    if !mounts.trim().is_empty() {
        return Err("target disk is mounted or in use as swap");
    }
    Ok(())
}

fn arguments(write: bool) -> &'static [&'static str] {
    if write {
        &[
            "--lock=no",
            "--wipe",
            "always",
            "--wipe-partitions",
            "always",
        ]
    } else {
        &[
            "--lock=no",
            "--no-act",
            "--wipe",
            "never",
            "--wipe-partitions",
            "never",
        ]
    }
}

// Hold one flock across both calls. Releasing it after --no-act can
// let udev take a shared lock just before sfdisk starts the write.
fn lock_disk(disk: &str) -> Result<std::fs::File> {
    use std::{
        fs::{File, TryLockError},
        time::{Duration, Instant},
    };
    let file = File::open(disk).map_err(|_| "cannot open target disk")?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if start.elapsed() < Duration::from_secs(4) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(_) => return Err("target disk locked or unavailable before writing"),
        }
    }
}

fn partition(_guard: &std::fs::File, disk: &str, layout: &str, write: bool) -> Result<()> {
    let mut cmd = Command::new("/usr/bin/sfdisk");
    cmd.args(arguments(write))
        .arg(disk)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
    eprintln!("$ {cmd:?}");
    let mut child = cmd.spawn().map_err(|_| "cannot start sfdisk")?;
    let sent = child
        .stdin
        .take()
        .ok_or("missing sfdisk input")?
        .write_all(layout.as_bytes());
    let status = child.wait().map_err(|_| "cannot wait for sfdisk")?;
    if !status.success() || sent.is_err() {
        return Err(if write {
            "partition write failed; verify the disk layout before retrying"
        } else {
            "partition check failed before writing the disk"
        });
    }
    Ok(())
}

pub fn apply(p: &Value) -> Result<Value> {
    configure::fields(
        p,
        &[
            "disk", "uefi", "mode", "size", "number", "sequence", "dry_run",
        ],
    )?;
    if p["mode"] != "whole" {
        return Err("whole disk mode required");
    }
    let disk = device(&p["disk"])?;
    let table = storage::whole(p)?;
    let layout = table["layout"].as_str().ok_or("missing GPT layout")?;
    if !configure::flag(p, "dry_run")? {
        inspect(p, disk)?;
        let guard = lock_disk(disk)?;
        inspect(p, disk)?;
        partition(&guard, disk, layout, false)?;
        inspect(p, disk)?;
        super::recovery::begin(false)?;
        partition(&guard, disk, layout, true)?;
    }
    Ok(json!({"boot":table["boot"],"root":table["root"]}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_unknown_or_replaced_devices() {
        let expected = json!({"size":32u64<<30,"number":"8:0","sequence":25});
        let disk = json!({"type":"disk","size":32u64<<30,"maj:min":"8:0","ro":false});
        assert!(validate(&expected, &disk, 25).is_ok());
        assert!(validate(&expected, &disk, 26).is_err());
        for (key, bad) in [
            ("ro", json!(true)),
            ("ro", Value::Null),
            ("size", json!(123)),
            ("maj:min", json!("8:1")),
            ("type", json!("part")),
        ] {
            let mut other = disk.clone();
            other[key] = bad;
            assert!(validate(&expected, &other, 25).is_err());
        }
    }

    #[test]
    fn only_whole_disk_accepts_fixed_recipe() {
        let mut p = json!({"disk":"/dev/vda","mode":"whole","uefi":false,"dry_run":true});
        assert_eq!(apply(&p).unwrap()["root"], "/dev/vda3");
        p["mode"] = json!("alongside");
        assert!(apply(&p).is_err());
        p["mode"] = json!("whole");
        p["layout"] = json!("custom");
        assert!(apply(&p).is_err());
        assert!(arguments(false).contains(&"--no-act"));
        assert!(!arguments(false).contains(&"always"));
        assert!(arguments(true).contains(&"--lock=no"));
    }
}
