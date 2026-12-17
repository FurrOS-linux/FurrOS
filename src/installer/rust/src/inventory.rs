use super::{disk, json, probe, Result, Value};
use std::process::Command;

pub(super) fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new("/usr/bin/timeout")
        .arg("120s")
        .arg(format!("/usr/bin/{cmd}"))
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
pub(super) fn live(node: &Value, source: &str) -> bool {
    node["path"] == source
        || node["mountpoint"].as_str().is_some_and(|s| {
            s.starts_with("/run/archiso")
                || matches!(s, "/cdrom" | "/isodevice" | "/run/live/medium")
        })
        || node["fstype"] == "iso9660"
        || node["label"] == "VTOYEFI"
        || node["children"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|c| live(c, source)))
}

fn copied_to_ram(cmdline: &str, fstype: &str, backing: &str) -> bool {
    cmdline
        .split_ascii_whitespace()
        .any(|arg| arg == "copytoram=y")
        && fstype == "tmpfs"
        && backing.lines().any(|line| {
            matches!(
                line.trim(),
                "/run/archiso/copytoram/airootfs.sfs" | "/run/archiso/copytoram/airootfs.erofs"
            )
        })
}

pub(super) fn live_source() -> Option<String> {
    if super::ubuntu::active() {
        let medium = super::ubuntu::medium()?;
        let source = output("findmnt", &["-nro", "SOURCE", "--mountpoint", medium])?;
        return source.starts_with("/dev/").then_some(source);
    }
    let boot = "/run/archiso/bootmnt";
    if let Some(source) = output("findmnt", &["-nro", "SOURCE", "--mountpoint", boot]) {
        return (!source.is_empty()).then_some(source);
    }
    // Archiso unmounts both the ISO and the volume containing it after copytoram.
    // A missing mount alone is not evidence that the disk is safe to offer.
    let cmdline = std::fs::read_to_string("/proc/cmdline").ok()?;
    let fstype = output(
        "findmnt",
        &["-nro", "FSTYPE", "--mountpoint", "/run/archiso/copytoram"],
    )?;
    let backing = output("losetup", &["-lnO", "BACK-FILE"])?;
    copied_to_ram(&cmdline, &fstype, &backing).then(|| "tmpfs".to_owned())
}

fn windows_boot_entry(entries: &str, partuuid: &str) -> bool {
    if partuuid.is_empty() {
        return false;
    }
    let marker = format!(",gpt,{},", partuuid.to_ascii_lowercase());
    entries.lines().any(|entry| {
        let entry = entry.to_ascii_lowercase();
        entry.starts_with("boot")
            && entry.split_once("hd(").is_some_and(|(_, device)| {
                device.split_once(')').is_some_and(|(hd, loader)| {
                    hd.contains(&marker)
                        && loader.contains("file(\\efi\\microsoft\\boot\\bootmgfw.efi)")
                })
            })
    })
}

pub fn scan(diagnostics: bool) -> Result<Value> {
    let keep_windows = super::keep_windows::detect()?;
    let source = if keep_windows.is_some() {
        "tmpfs".to_owned()
    } else {
        live_source().ok_or("Live medium unavailable")?
    };
    let raw = output(
        "lsblk",
        &[
            "-Jb",
            "-o",
            "NAME,PATH,SIZE,START,MODEL,TRAN,TYPE,RO,FSTYPE,LABEL,PTTYPE,PARTTYPE,PARTUUID,MOUNTPOINT",
        ],
    )
    .ok_or("lsblk failed")?;
    let data: Value = serde_json::from_str(&raw).map_err(|_| "invalid disk inventory")?;
    let boot_entries = if keep_windows.is_none() && std::path::Path::new("/sys/firmware/efi").exists() {
        output("efibootmgr", &["-v"]).unwrap_or_default()
    } else {
        String::new()
    };
    let mut disks = Vec::new();
    let (mut read_only, mut live_media, mut unavailable) = (false, false, false);
    for row in data["blockdevices"]
        .as_array()
        .ok_or("missing disk inventory")?
    {
        if row["type"] != "disk" {
            continue;
        }
        if live(row, &source) {
            live_media = true;
            continue;
        }
        if row["ro"] != false {
            read_only = true;
            continue;
        }
        if keep_windows
            .as_ref()
            .is_some_and(|p| p["disk"] != row["path"])
        {
            continue;
        }
        let path = super::plan::device(&row["path"])?;
        let Some(seq) = output("blockdev", &["--getdiskseq", path]) else {
            unavailable = true;
            continue;
        };
        let gap = if row["pttype"] == "gpt" {
            probe::free(&row["path"]).ok()
        } else {
            None
        };
        let free = gap.as_ref().and_then(|v| v["bytes"].as_u64()).unwrap_or(0);
        let mut parts = Vec::new();
        let mut read_only_parts = Vec::new();
        let mut windows = keep_windows.is_some();
        for part in row["children"].as_array().into_iter().flatten() {
            if part["type"] != "part" {
                continue;
            }
            windows |= part["parttype"].as_str().is_some_and(|kind| {
                kind.eq_ignore_ascii_case("c12a7328-f81f-11d2-ba4b-00a0c93ec93b")
            }) && windows_boot_entry(&boot_entries, part["partuuid"].as_str().unwrap_or(""));
            if part["ro"] != false {
                read_only_parts.push(part.clone());
                continue;
            }
            let dev = super::plan::device(&part["path"])?;
            let mut item = part.clone();
            let size = part["size"].as_u64().unwrap_or(0);
            if keep_windows.is_none()
                && row["pttype"] == "gpt"
                && part["fstype"] == "ntfs"
                && free < disk::MIN
                && size >= 30 << 30
                && output("ntfs-3g.probe", &["--readwrite", dev]).is_some()
            {
                if let Some(text) = output("ntfsresize", &["--force", "--info-mb-only", dev]) {
                    let min = text
                        .lines()
                        .find(|line| line.contains("Minsize"))
                        .and_then(|l| l.split_once(':'))
                        .and_then(|(_, v)| v.trim().parse::<u64>().ok())
                        .and_then(|v| v.checked_mul(1 << 20));
                    if let Some(min) = min {
                        item["room"] =
                            disk::shrink(&json!({"size":size,"min":min}))?["room"].clone();
                    }
                }
            }
            parts.push(item);
        }
        disks.push(json!({"path":path,"seq":seq,"model":row["model"],"tran":row["tran"],"size":row["size"],"gpt":row["pttype"]=="gpt","free":free,"gap":gap,"parts":parts,"read_only_parts":read_only_parts,"windows":windows}));
    }
    if diagnostics {
        Ok(
            json!({"disks":disks,"read_only":read_only,"live_media":live_media,
                  "unavailable":unavailable || (keep_windows.is_some() && disks.is_empty())}),
        )
    } else {
        Ok(json!(disks))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_entry_requires_microsoft_loader_on_the_selected_efi_partition() {
        let id = "198129d7-0801-41b4-8828-c200b3a67406";
        let entries = format!(r"Boot0001* Windows Boot Manager HD(1,GPT,{id},0x800,0x100000)/File(\EFI\Microsoft\Boot\bootmgfw.efi)");
        assert!(windows_boot_entry(&entries, id));
        assert!(!windows_boot_entry(&entries, ""));
        assert!(!windows_boot_entry(&entries, "198129d7"));
        assert!(!windows_boot_entry(&entries.replace("Microsoft", "Linux"), id));
    }

    #[test]
    fn require_ram_backing() {
        let file = "/run/archiso/copytoram/airootfs.sfs";
        assert!(copied_to_ram("quiet copytoram=y", "tmpfs", file));
        assert!(!copied_to_ram("nocopytoram=y", "tmpfs", file));
        assert!(!copied_to_ram("copytoram=y", "ntfs", file));
        assert!(!copied_to_ram("copytoram=y", "tmpfs", "/tmp/airootfs.sfs"));
        assert!(!copied_to_ram("copytoram=y", "tmpfs", ""));
        assert!(live(
            &json!({"children":[{"mountpoint":"/run/archiso/img_dev"}]}),
            "tmpfs"
        ));
    }
    #[test]
    fn protect_live_media() {
        assert!(live(
            &json!({"children":[{"label":"VTOYEFI"}]}),
            "/dev/other"
        ));
        assert!(live(
            &json!({"children":[{"children":[{"mountpoint":"/run/archiso/bootmnt"}]}]}),
            "/dev/other"
        ));
        assert!(!live(&json!({"path":"/dev/vda"}), "/dev/other"));
    }
}
