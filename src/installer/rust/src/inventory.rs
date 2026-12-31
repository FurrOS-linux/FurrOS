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

// The root image stays attached to its loop device even after bootmnt
// disappears. The file's device number distinguishes the boot medium from
// loop aliases and hybrid partitions with the very same ISO identifier.
fn live_backing(source: &str) -> Option<String> {
    let n = source.strip_prefix("/dev/loop")?;
    if n.is_empty() || !n.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    output("losetup", &["-lnO", "BACK-MAJ:MIN", source])
}

fn block_number(value: &str) -> bool {
    value.split_once(':').is_some_and(|(major, minor)| {
        major.parse::<u32>().is_ok_and(|n| n != 0)
            && minor.parse::<u32>().is_ok()
            && [major, minor]
                .iter()
                .all(|s| s.bytes().all(|c| c.is_ascii_digit()))
    })
}

// Only recover a direct ISO boot with an identifier supplied by the
// bootloader. Loop and mapped boots need their actual backing disk identified.
fn direct_iso_source<'a>(
    cmdline: &str,
    devices: &'a Value,
    backing: Option<&str>,
) -> Option<&'a str> {
    if backing.is_some_and(|id| !block_number(id)) {
        return None;
    }
    let mut hints = Vec::new();
    for arg in cmdline.split_ascii_whitespace() {
        let Some((key, value)) = arg.split_once('=') else {
            if matches!(arg, "toram" | "copytoram") {
                return None;
            }
            continue;
        };
        let (field, identity) = match key {
            "img_dev" | "img_loop" | "iso-scan/filename" | "furros_keep_windows" | "toram" => {
                return None;
            }
            "copytoram" if !matches!(value, "n" | "no" | "0") => return None,
            "archisosearchuuid" => ("uuid", value),
            "archisolabel" => ("label", value),
            "archisodevice" => {
                if let Some(label) = value.strip_prefix("/dev/disk/by-label/") {
                    ("label", label)
                } else if let Some(uuid) = value.strip_prefix("/dev/disk/by-uuid/") {
                    ("uuid", uuid)
                } else {
                    ("path", value)
                }
            }
            _ => continue,
        };
        if identity.is_empty() || hints.iter().any(|&(known, _)| known == field) {
            return None;
        }
        hints.push((field, identity));
    }
    if hints.is_empty() {
        return None;
    }
    let mut matching = devices["blockdevices"].as_array()?.iter().filter(|row| {
        row["fstype"] == "iso9660"
            && backing.is_none_or(|id| row["maj:min"] == id)
            && hints.iter().all(|&(key, expected)| row[key] == expected)
    });
    let row = matching.next()?;
    if matching.next().is_some() || !matches!(row["type"].as_str(), Some("disk" | "part" | "rom")) {
        return None;
    }
    super::plan::device(&row["path"]).ok()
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
    let in_ram = output(
        "findmnt",
        &["-nro", "FSTYPE", "--mountpoint", "/run/archiso/copytoram"],
    )
    .is_some_and(|fstype| {
        output("losetup", &["-lnO", "BACK-FILE"])
            .is_some_and(|backing| copied_to_ram(&cmdline, &fstype, &backing))
    });
    if in_ram {
        return Some("tmpfs".into());
    }
    let root = output(
        "findmnt",
        &["-nro", "SOURCE", "--mountpoint", "/run/archiso/airootfs"],
    )?;
    let backing = live_backing(&root);
    let raw = output(
        "lsblk",
        &["-Jlp", "-o", "PATH,TYPE,FSTYPE,LABEL,UUID,MAJ:MIN"],
    )?;
    let devices = serde_json::from_str(&raw).ok()?;
    direct_iso_source(&cmdline, &devices, backing.as_deref()).map(str::to_owned)
}

use crate::efi::windows as windows_boot_entry;

const ESP: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const MSR: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
const WINDOWS_RECOVERY: &str = "de94bba4-06d1-4d40-a16a-bfd50179d6ac";

fn part_type(part: &Value, kind: &str) -> bool {
    part["type"] == "part"
        && part["parttype"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(kind))
}

pub(super) fn windows_reserved(part: &Value) -> bool {
    [ESP, MSR, WINDOWS_RECOVERY, "0x27"]
        .iter()
        .any(|kind| part_type(part, kind))
}

fn windows_layout(disk: &Value) -> bool {
    let Some(parts) = disk["children"].as_array() else {
        return false;
    };
    let windows_volume = parts.iter().any(|part| {
        part["type"] == "part"
            && part["fstype"].as_str().is_some_and(|fs| {
                fs.eq_ignore_ascii_case("ntfs") || fs.eq_ignore_ascii_case("bitlocker")
            })
            && part["size"].as_u64().unwrap_or_default() >= disk::MIN
    });
    windows_volume
        && match disk["pttype"].as_str() {
            Some("gpt") => parts
                .iter()
                .any(|part| part_type(part, MSR) || part_type(part, WINDOWS_RECOVERY)),
            Some("dos") => parts.iter().any(|part| part_type(part, "0x27")),
            _ => false,
        }
}

fn furros_signatures(disk: &Value) -> bool {
    disk["children"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|part| part["type"] == "part" && crate::installation_step::labeled(part))
}

fn disk_path(row: &Value) -> Option<&str> {
    if row["type"] != "disk" || row["size"].as_u64().unwrap_or(0) == 0 {
        return None;
    }
    super::plan::device(&row["path"]).ok()
}

// The CLI keeps full scans by default. The wizard first lists disks without
// opening NTFS volumes, then requests analysis only for a selected disk.
fn analyze(request: &Value, path: &str) -> bool {
    request["quick"] != true && request.get("analyze_disk").is_none_or(|v| v == path)
}

#[test]
fn analysis_is_opt_in_for_quick_inventory() {
    assert!(analyze(&json!({}), "/dev/sda"));
    assert!(!analyze(&json!({"quick":true}), "/dev/sda"));
    let selected = json!({"analyze_disk":"/dev/sda"});
    assert!(analyze(&selected, "/dev/sda"));
    assert!(!analyze(&selected, "/dev/sdb"));
}

pub fn scan(request: &Value) -> Result<Value> {
    let diagnostics = request["diagnostics"] == true;
    let (recovery, last_completed) = super::recovery::details()?;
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
            "NAME,PATH,SIZE,START,MODEL,TRAN,TYPE,RO,FSTYPE,LABEL,PTTYPE,PARTTYPE,PARTLABEL,PARTUUID,MOUNTPOINT",
        ],
    )
    .ok_or("lsblk failed")?;
    let data: Value = serde_json::from_str(&raw).map_err(|_| "invalid disk inventory")?;
    // Reading a variable invokes the firmware. Only ask for entries if an
    // eligible disk actually contains an ESP we can match against them.
    let boot_entries = std::cell::LazyCell::new(|| {
        if !crate::firmware::runtime_failed() && std::path::Path::new("/sys/firmware/efi").exists()
        {
            output("efibootmgr", &["-v"]).unwrap_or_default()
        } else {
            String::new()
        }
    });
    let mut disks = Vec::new();
    let (mut read_only, mut live_media, mut unavailable) = (false, false, false);
    for row in data["blockdevices"]
        .as_array()
        .ok_or("missing disk inventory")?
    {
        let Some(path) = disk_path(row) else {
            continue;
        };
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
            if !windows && part_type(part, ESP) {
                if let Some(id) = part["partuuid"].as_str().filter(|s| !s.is_empty()) {
                    windows = windows_boot_entry(&boot_entries, id);
                }
            }
            if part["ro"] != false {
                read_only_parts.push(part.clone());
                continue;
            }
            let dev = super::plan::device(&part["path"])?;
            let mut item = part.clone();
            let size = part["size"].as_u64().unwrap_or(0);
            if recovery.is_none()
                && keep_windows.is_none()
                && row["pttype"] == "gpt"
                && part["fstype"] == "ntfs"
                && !windows_reserved(part)
                && gap.is_some()
                && free < disk::MIN
                && size >= 30 << 30
            {
                // lsblk START is in 512-byte sectors even on a 4Kn disk.
                // All slider values differ by whole GiB, so they lose the
                // same amount to MiB alignment at either end of the gap.
                let can_align = part["start"]
                    .as_u64()
                    .and_then(|start| start.checked_mul(512))
                    .is_some_and(|start| {
                        let new = (size - disk::MIN) / (1 << 20) * (1 << 20);
                        disk::check_shrink_gap(start, size, new, disk::MIN).is_ok()
                    });
                if !can_align {
                    item["ntfs_alignment_unavailable"] = json!(true);
                    parts.push(item);
                    continue;
                }
                if !analyze(request, path) {
                    item["ntfs_pending"] = json!(true);
                    parts.push(item);
                    continue;
                }
                if output("ntfs-3g.probe", &["--readwrite", dev]).is_none() {
                    parts.push(item);
                    continue;
                }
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
        disks.push(json!({"path":path,"seq":seq,"model":row["model"],"tran":row["tran"],"size":row["size"],"gpt":row["pttype"]=="gpt","free":free,"gap_unavailable":row["pttype"]=="gpt" && gap.is_none(),"gap":gap,"parts":parts,"read_only_parts":read_only_parts,"windows":windows,"windows_layout":windows_layout(row),"furros_signatures":furros_signatures(row)}));
    }
    if diagnostics {
        Ok(
            json!({"disks":disks,"read_only":read_only,"live_media":live_media,
                  "recovery":recovery, "last_completed":last_completed.map(|s| s.code()), "unavailable":unavailable || (keep_windows.is_some() && disks.is_empty())}),
        )
    } else {
        Ok(json!(disks))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn casper_swap_and_empty_card_readers_do_not_appear_as_install_disks() {
        let rows = json!([
            {"type":"disk","path":"/dev/zram0","size":(48u64 << 30),"fstype":"swap"},
            {"type":"disk","path":"/dev/ram15","size":(48u64 << 30)},
            {"type":"disk","path":"/dev/sda","size":0},
            {"type":"disk","path":"/dev/vda","size":(48u64 << 30)},
            {"type":"part","path":"/dev/vda2","size":(40u64 << 30)}
        ]);
        let paths: Vec<_> = rows
            .as_array()
            .unwrap()
            .iter()
            .filter_map(disk_path)
            .collect();
        assert_eq!(paths, ["/dev/vda"]);
    }

    #[test]
    fn windows_entry_requires_microsoft_loader_on_the_selected_efi_partition() {
        let id = "198129d7-0801-41b4-8828-c200b3a67406";
        let entries = format!(
            r"Boot0001* Windows Boot Manager HD(1,GPT,{id},0x800,0x100000)/File(\EFI\Microsoft\Boot\bootmgfw.efi)"
        );
        assert!(windows_boot_entry(&entries, id));
        let raw = entries
            .replace("/File(", "/")
            .trim_end_matches(')')
            .to_owned();
        assert!(windows_boot_entry(&raw, id));
        assert!(!windows_boot_entry(&format!("{raw}.old"), id));
        assert!(!windows_boot_entry(&entries, ""));
        assert!(!windows_boot_entry(&entries, "198129d7"));
        assert!(!windows_boot_entry(
            &entries.replace("Microsoft", "Linux"),
            id
        ));
    }

    #[test]
    fn windows_layout_requires_a_windows_volume_and_a_reserved_partition() {
        let volume = json!({"type":"part","fstype":"BitLocker","size":80u64<<30});
        for (pttype, partition_type) in [("gpt", MSR), ("gpt", WINDOWS_RECOVERY), ("dos", "0x27")] {
            let reserved = json!({"type":"part","parttype":partition_type.to_uppercase()});
            assert!(windows_reserved(&reserved));
            assert!(!windows_reserved(&volume));
            assert!(windows_layout(
                &json!({"pttype":pttype,"children":[volume, reserved]})
            ));
            assert!(!windows_layout(
                &json!({"pttype":pttype,"children":[volume]})
            ));
            assert!(!windows_layout(
                &json!({"pttype":pttype,"children":[reserved]})
            ));
        }
        assert!(!windows_layout(&json!({"pttype":"gpt","children":[volume,
            {"type":"part","parttype":ESP}]})));
    }

    #[test]
    fn installer_signatures_include_unformatted_partition_tables() {
        for part in [
            json!({"type":"part","partlabel":"FurrOS","fstype":null}),
            json!({"type":"part","partlabel":"data","label":"FurrOS"}),
            json!({"type":"part","partlabel":"FurrOS boot","fstype":"ext4"}),
        ] {
            assert!(furros_signatures(&json!({"children":[part]})));
        }
        assert!(!furros_signatures(&json!({"children":[
            {"type":"part","partlabel":"old FurrOS backup","label":"My Data"}
        ]})));
    }

    #[test]
    fn direct_boot_source_is_identified_without_the_iso_mount() {
        let iso = json!({"path":"/dev/sdb1","type":"part","fstype":"iso9660","label":"FURROS_10","uuid":"2026-12-24-05-00-00-00"});
        let other = json!({"path":"/dev/sda1","type":"part","fstype":"ext4","label":"FURROS_10"});
        let mut inventory = json!({"blockdevices":[iso,other]});
        for args in [
            "archisosearchuuid=2026-12-24-05-00-00-00",
            "archisodevice=/dev/disk/by-label/FURROS_10",
            "archisolabel=FURROS_10",
            "archisodevice=/dev/sdb1",
        ] {
            assert_eq!(direct_iso_source(args, &inventory, None), Some("/dev/sdb1"));
        }
        assert!(live(
            &json!({"path":"/dev/sdb","children":[iso]}),
            "/dev/sdb1"
        ));
        for args in [
            "",
            "archisosearchuuid=wrong archisolabel=FURROS_10",
            "archisolabel=FURROS_10 archisolabel=other",
            "archisolabel=FURROS_10 img_dev=/dev/sda1",
            "archisolabel=FURROS_10 img_loop=FurrOS/live.iso",
            "archisolabel=FURROS_10 copytoram=y",
            "archisolabel=FURROS_10 toram",
            "archisolabel=FURROS_10 toram=y",
        ] {
            assert_eq!(direct_iso_source(args, &inventory, None), None, "{args}");
        }
        inventory["blockdevices"][0]["type"] = json!("loop");
        assert_eq!(
            direct_iso_source("archisolabel=FURROS_10", &inventory, None),
            None
        );
        inventory["blockdevices"][0] = iso.clone();
        let mut duplicate = iso;
        duplicate["path"] = json!("/dev/sdc1");
        inventory["blockdevices"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert_eq!(
            direct_iso_source("archisolabel=FURROS_10", &inventory, None),
            None
        );
    }

    #[test]
    fn missing_boot_mount_uses_the_root_loop_backing_device() {
        let optical = json!({"path":"/dev/sr0","type":"rom","fstype":"iso9660","label":"FURROS_10","uuid":"live","maj:min":"11:0"});
        let alias = json!({"path":"/dev/loop1","type":"loop","fstype":"iso9660","label":"FURROS_10","uuid":"live","maj:min":"7:1"});
        let alias_part = json!({"path":"/dev/loop1p1","type":"part","fstype":"iso9660","label":"FURROS_10","uuid":"live","maj:min":"259:0"});
        let inventory = json!({"blockdevices":[alias, alias_part, optical]});
        for args in ["archisosearchuuid=live", "archisolabel=FURROS_10"] {
            assert_eq!(
                direct_iso_source(args, &inventory, Some("11:0")),
                Some("/dev/sr0")
            );
            // No fallback to a label match when the kernel identity conflicts.
            for id in [
                None,
                Some(""),
                Some("7:1"),
                Some("259:0"),
                Some("11:1"),
                Some("0:23"),
                Some("11:0\n11:1"),
            ] {
                assert_eq!(direct_iso_source(args, &inventory, id), None);
            }
        }
        let one = json!({"blockdevices":[optical]});
        assert_eq!(
            direct_iso_source("archisosearchuuid=other", &one, Some("11:0")),
            None
        );
        assert_eq!(
            direct_iso_source("archisosearchuuid=live", &one, Some("11:1")),
            None
        );
        assert_eq!(
            direct_iso_source(
                "archisosearchuuid=live img_loop=image.iso",
                &one,
                Some("11:0")
            ),
            None
        );
    }

    #[test]
    fn hybrid_iso_recovers_the_actual_device_and_hides_its_disk() {
        let disk = json!({"path":"/dev/sdb","type":"disk","fstype":"iso9660","label":"FURROS_10","uuid":"copy","maj:min":"8:16"});
        let partition = json!({"path":"/dev/sdb1","type":"part","fstype":"iso9660","label":"FURROS_10","uuid":"copy","maj:min":"8:17"});
        let source_tree = json!({"path":"/dev/sdb","children":[partition]});
        let copy = json!({"path":"/dev/sdc","type":"disk","fstype":"iso9660","label":"FURROS_10","uuid":"copy","maj:min":"8:32"});
        let inventory = json!({"blockdevices":[copy,partition,disk]});
        for (number, path) in [("8:16", "/dev/sdb"), ("8:17", "/dev/sdb1")] {
            let actual = direct_iso_source("archisosearchuuid=copy", &inventory, Some(number));
            assert_eq!(actual, Some(path));
            assert!(live(&source_tree, actual.unwrap()));
            assert!(!live(
                &json!({"path":"/dev/sda","fstype":"ext4"}),
                actual.unwrap()
            ));
        }
        assert_eq!(
            direct_iso_source("archisosearchuuid=copy", &inventory, None),
            None
        );
        let duplicate = json!({"blockdevices":[disk,disk]});
        assert_eq!(
            direct_iso_source("archisosearchuuid=copy", &duplicate, Some("8:16")),
            None
        );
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
