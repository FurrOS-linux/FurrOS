use super::{json, plan::device, Result, Value};

const MNT: &str = "/mnt/furros";

// Check the fixed path before partitioning. mount --mkdir can fail after mkfs
// when /mnt belongs to a read-only live medium or a shared folder.
#[cfg(any(test, target_os = "linux"))]
fn ensure_empty_dir(path: &std::path::Path) -> Result<()> {
    use std::{fs, io::ErrorKind};
    let parent = path.parent().ok_or("missing installation directory")?;
    if !parent.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("invalid installation directory parent");
    }
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(_) => return Err("cannot create installation mount point before partitioning"),
    }
    if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("installation mount point must be a directory, not a link");
    }
    if fs::read_dir(path)
        .map_err(|_| "cannot inspect installation mount point")?
        .next()
        .is_some()
    {
        return Err("installation mount point is not empty");
    }
    Ok(())
}

pub fn prepare_mountpoint() -> Result<Value> {
    #[cfg(target_os = "linux")]
    {
        ensure_empty_dir(std::path::Path::new(MNT))?;
        Ok(json!(MNT))
    }
    #[cfg(not(target_os = "linux"))]
    Err("Linux required")
}

#[test]
fn requires_empty_mountpoint_before_partitioning() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("furros-mount-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let target = root.join("target");
    ensure_empty_dir(&target).unwrap();
    ensure_empty_dir(&target).unwrap();
    fs::write(target.join("keep"), "original").unwrap();
    assert!(ensure_empty_dir(&target).is_err());
    assert!(ensure_empty_dir(&target.join("keep")).is_err());
    assert_eq!(fs::read_to_string(target.join("keep")).unwrap(), "original");
    #[cfg(unix)]
    {
        let link = root.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(ensure_empty_dir(&link).is_err());
    }
    fs::remove_dir_all(root).unwrap();
}

pub fn whole(input: &Value) -> Result<Value> {
    let disk = device(&input["disk"])?;
    let uefi = input["uefi"].as_bool().ok_or("missing firmware mode")?;
    let separator = if disk.ends_with(|c: char| c.is_ascii_digit()) {
        "p"
    } else {
        ""
    };
    let part = |n| format!("{disk}{separator}{n}");
    let boot_bytes = crate::space::boot_bytes(crate::ubuntu::active());
    let gib = boot_bytes >> 30;
    let (bios, name) = if uefi {
        ("", "EFI")
    } else {
        (
            "size=1M, type=21686148-6449-6E6F-744E-656564454649, name=BIOS\n",
            "FurrOS-boot",
        )
    };
    let layout =
        format!("label: gpt\n{bios}size={gib}G, type=uefi, name={name}\ntype=linux, name=FurrOS\n");
    let boot = if uefi { 1 } else { 2 };
    if let Some(table) = input.get("table") {
        let unit = table["sectorsize"]
            .as_u64()
            .ok_or("missing logical sector size")?;
        let rows = table["partitions"]
            .as_array()
            .ok_or("missing partition list")?;
        if table["device"] != disk
            || table["label"] != "gpt"
            || !matches!(unit, 512 | 1024 | 2048 | 4096)
            || rows.len() != boot + 1
        {
            return Err("unexpected GPT disk layout");
        }
        let mut end = 0;
        for (index, row) in rows.iter().enumerate() {
            let (guid, bytes) = if index + 1 == boot {
                ("c12a7328-f81f-11d2-ba4b-00a0c93ec93b", boot_bytes)
            } else if index == boot {
                ("0fc63daf-8483-4772-8e79-3d69d8477de4", 0)
            } else {
                ("21686148-6449-6e6f-744e-656564454649", 1 << 20)
            };
            let size = row["size"].as_u64().ok_or("missing partition size")?;
            let start = row["start"].as_u64().ok_or("missing partition start")?;
            if row["node"] != part(index + 1)
                || !row["type"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(guid))
                || start == 0
                || start < end
                || size == 0
                || (bytes != 0 && size != bytes / unit)
            {
                return Err("unexpected GPT partition");
            }
            end = start.checked_add(size).ok_or("partition size overflow")?;
        }
    }
    Ok(
        json!({"layout":layout,"bios":(!uefi).then(||part(1)), "boot":part(boot),"root":part(boot+1)}),
    )
}

// Only describe actions. The executor records successful mounts immediately so
// even a failed subvolume creation can be unwound without touching other disks.
pub fn filesystems(p: &Value) -> Result<Value> {
    let root = device(&p["root"])?;
    let optional = |key: &str| p.get(key).filter(|v| !v.is_null()).map(device).transpose();
    let boot = optional("boot")?;
    let esp = optional("esp")?;
    let encrypted = p["encrypt"].as_bool().ok_or("missing encryption choice")?;
    let btrfs = match p["filesystem"].as_str() {
        Some("btrfs") => true,
        Some("ext4") => false,
        _ => return Err("invalid filesystem"),
    };
    let inside = match p["mode"].as_str() {
        Some("whole") if esp.is_none() && boot.is_some() => btrfs && !encrypted,
        Some("manual") if esp.is_some() && boot.is_some() == encrypted => !encrypted,
        Some("alongside") if esp.is_some() && boot.is_some() == (!btrfs || encrypted) => {
            boot.is_none()
        }
        _ => return Err("unexpected boot layout"),
    };
    if boot == Some(root) || esp == Some(root) || (boot.is_some() && boot == esp) {
        return Err("filesystem targets overlap");
    }
    let mut steps = Vec::new();
    let target = if encrypted {
        steps.push(json!({"cmd":["cryptsetup","-q","luksFormat","--type","luks2",root,"-"],"input":"luks"}));
        steps.push(
            json!({"cmd":["cryptsetup","open",root,"cryptroot","-"],"input":"luks","crypt":true}),
        );
        "/dev/mapper/cryptroot"
    } else {
        root
    };
    let settle = json!({"cmd":["udevadm","settle"]});
    let mkfs = if btrfs { "mkfs.btrfs" } else { "mkfs.ext4" };
    let force = if btrfs { "-f" } else { "-F" };
    steps.push(json!({"cmd":[mkfs,force,"-L","FurrOS",target]}));
    steps.push(settle.clone());
    if btrfs {
        let mut subs = vec![
            ("@", ""),
            ("@home", "/home"),
            ("@log", "/var/log"),
            (
                "@pkg",
                if super::ubuntu::active() {
                    "/var/cache/apt/archives"
                } else {
                    "/var/cache/pacman/pkg"
                },
            ),
            ("@snapshots", "/.snapshots"),
        ];
        if p["swap"] == "file" {
            subs.push(("@swap", "/swap"));
        }
        steps.push(json!({"cmd":["mount","--mkdir","-t","btrfs",target,MNT],"mount":true}));
        for (name, _) in &subs {
            steps.push(json!({"cmd":["btrfs","subvolume","create",format!("{MNT}/{name}")]}));
        }
        steps.push(json!({"cmd":["umount",MNT],"mount":false}));
        for (name, path) in subs {
            let opts = format!("noatime,compress=zstd:1,space_cache=v2,subvol={name}");
            let mut action = json!({"cmd":["mount","--mkdir","-t","btrfs","-o",opts,target,format!("{MNT}{path}")]});
            if path.is_empty() {
                action["mount"] = json!(true);
            }
            steps.push(action);
        }
    } else {
        steps.push(json!({"cmd":["mount","--mkdir","-t","ext4",target,MNT],"mount":true}));
    }
    let efi = if let Some(shared) = esp {
        if let Some(b) = boot {
            steps.push(json!({"cmd":["mkfs.ext4","-F","-L","FurrOS-boot",b]}));
            steps.push(settle);
            steps.push(json!({"cmd":["mount","--mkdir","-t","ext4",b,format!("{MNT}/boot")]}));
        }
        shared
    } else {
        let b = boot.ok_or("missing boot partition")?;
        steps.push(json!({"cmd":["mkfs.fat","-F32","-n","FURROS",b]}));
        steps.push(settle);
        b
    };
    let path = if esp.is_some() || inside || super::ubuntu::active() {
        "/boot/efi"
    } else {
        "/boot"
    };
    steps.push(json!({"cmd":["mount","--mkdir","-t","vfat",efi,format!("{MNT}{path}")]}));
    Ok(json!({"steps":steps,"target":target}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_whole_disk() {
        let mut p = json!({"disk":"/dev/vda","uefi":true,"table":{"label":"gpt","device":"/dev/vda","sectorsize":512,"partitions":[
            {"node":"/dev/vda1","start":2048,"size":4194304,"type":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b"},
            {"node":"/dev/vda2","start":4196352,"size":45000000,"type":"0fc63daf-8483-4772-8e79-3d69d8477de4"}
        ]}});
        assert!(whole(&p).unwrap()["layout"]
            .as_str()
            .unwrap()
            .contains("size=2G, type=uefi"));
        p["table"]["partitions"][0]["size"] = json!(2097152);
        assert!(whole(&p).is_err());
        p["table"]["partitions"][0]["size"] = json!(4194304);
        p["table"]["partitions"][1]["start"] = json!(4096);
        assert!(whole(&p).is_err());
    }
    #[test]
    fn gpt_names() {
        let r = whole(&json!({"disk":"/dev/nvme0n1","uefi":false})).unwrap();
        assert_eq!(r["bios"], "/dev/nvme0n1p1");
        assert!(r["layout"].as_str().unwrap().contains("size=2G, type=uefi"));
        assert_eq!(r["root"], "/dev/nvme0n1p3");
        assert_eq!(
            whole(&json!({"disk":"/dev/vda","uefi":true})).unwrap()["root"],
            "/dev/vda2"
        );
    }
    #[test]
    fn all_layouts() {
        for mode in ["manual", "alongside", "whole"] {
            for fs in ["btrfs", "ext4"] {
                for enc in [true, false] {
                    let boot = mode == "whole" || enc || (mode == "alongside" && fs == "ext4");
                    let mut p = json!({"mode":mode,"filesystem":fs,"encrypt":enc,"root":"/dev/vda4","swap":"file"});
                    if boot {
                        p["boot"] = json!("/dev/vda3");
                    }
                    if mode != "whole" {
                        p["esp"] = json!("/dev/vda1");
                    }
                    let r = filesystems(&p).unwrap();
                    let steps = r["steps"].as_array().unwrap();
                    assert_eq!(
                        steps
                            .iter()
                            .filter(|s| s.to_string().contains("/dev/vda1"))
                            .count(),
                        usize::from(mode != "whole")
                    );
                    let mounts: Vec<_> = steps
                        .iter()
                        .filter_map(|s| s["cmd"].as_array())
                        .filter(|cmd| cmd[0] == "mount")
                        .map(|cmd| {
                            cmd.last()
                                .unwrap()
                                .as_str()
                                .unwrap()
                                .strip_prefix(MNT)
                                .unwrap()
                        })
                        .collect();
                    let separate = mode != "whole" && boot;
                    let nested =
                        mode != "whole" || (fs == "btrfs" && !enc) || crate::ubuntu::active();
                    let expected = if nested { "/boot/efi" } else { "/boot" };
                    assert_eq!(mounts.last(), Some(&expected));
                    assert_eq!(mounts.contains(&"/home"), fs == "btrfs");
                    let boot_mounts: Vec<_> = mounts
                        .into_iter()
                        .filter(|m| m.starts_with("/boot"))
                        .collect();
                    assert_eq!(
                        boot_mounts,
                        if separate {
                            vec!["/boot", "/boot/efi"]
                        } else {
                            vec![expected]
                        }
                    );
                    let efi = &steps.last().unwrap()["cmd"];
                    assert_eq!(efi[3], "vfat");
                    assert_eq!(
                        efi[4],
                        if mode == "whole" {
                            "/dev/vda3"
                        } else {
                            "/dev/vda1"
                        }
                    );
                    if mode != "whole" {
                        assert!(steps.iter().all(|s| {
                            s["cmd"][0] == "mount" || !s.to_string().contains("/dev/vda1")
                        }));
                    }
                    assert_eq!(r.to_string().contains("@swap"), fs == "btrfs");
                    assert_eq!(
                        steps.iter().filter(|s| s["input"] == "luks").count(),
                        if enc { 2 } else { 0 }
                    );
                    p["root"] = json!(if boot { "/dev/vda3" } else { "/dev/vda1" });
                    assert!(filesystems(&p).is_err());
                }
            }
        }
    }
}
