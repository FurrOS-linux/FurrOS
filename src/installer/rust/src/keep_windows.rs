use super::{inventory::output, json, plan::device, Result, Value};
use std::path::Path;

const PARAMETER: &str = "furros_keep_windows";
const PARTUUID_PATH: &str = "/dev/disk/by-partuuid/";
const MICROSOFT_BASIC: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";

fn argument<'a>(cmdline: &'a str, name: &str) -> Result<Option<&'a str>> {
    let mut found = None;
    for word in cmdline.split_ascii_whitespace() {
        let (key, value) = word.split_once('=').unwrap_or((word, ""));
        if key == name {
            if found.is_some() || value.is_empty() {
                return Err("Invalid or repeated protected Windows boot parameter");
            }
            found = Some(value);
        }
    }
    Ok(found)
}

pub(super) fn guid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn source_uuid(cmdline: &str) -> Result<Option<String>> {
    let Some(uuid) = argument(cmdline, PARAMETER)? else {
        return Ok(None);
    };
    let image_device =
        argument(cmdline, "img_dev")?.and_then(|path| path.strip_prefix(PARTUUID_PATH));
    if !guid(uuid)
        || !image_device.is_some_and(|p| p.eq_ignore_ascii_case(uuid))
        || argument(cmdline, "copytoram")? != Some("y")
        || argument(cmdline, "img_loop")? != Some("FurrOS/live.iso")
    {
        return Err("The Windows ISO source and RAM boot parameters do not match");
    }
    Ok(Some(uuid.to_ascii_lowercase()))
}

fn ram_boot(mountinfo: &str, backing: &str) -> bool {
    let ram = "/run/archiso/copytoram";
    let mut tmpfs_mounts = 0;
    for line in mountinfo.lines() {
        let Some((fields, fs)) = line.split_once(" - ") else {
            return false;
        };
        match fields.split_ascii_whitespace().nth(4) {
            Some("/run/archiso/bootmnt" | "/run/archiso/img_dev") | None => return false,
            Some(path) if path == ram => {
                if fs.split_ascii_whitespace().next() != Some("tmpfs") {
                    return false;
                }
                tmpfs_mounts += 1;
            }
            _ => {}
        }
    }
    tmpfs_mounts == 1
        && backing.lines().any(|line| {
            matches!(
                line.trim(),
                "/run/archiso/copytoram/airootfs.sfs" | "/run/archiso/copytoram/airootfs.erofs"
            )
        })
        && !backing.lines().any(|line| {
            let path = line.trim();
            path.starts_with("/run/archiso/img_dev/") || path.starts_with("/run/archiso/bootmnt/")
        })
}

fn has_guid(row: &Value, field: &str, expected: &str) -> bool {
    row[field]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(expected))
}

fn source_partition(uuid: &str, inventory: &Value) -> Result<Value> {
    let mut matches = inventory["blockdevices"]
        .as_array()
        .ok_or("Missing disk inventory for Windows protection")?
        .iter()
        .flat_map(|disk| {
            disk["children"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |part| (disk, part))
        })
        .filter(|(_, part)| has_guid(part, "partuuid", uuid));
    let (disk, part) = matches
        .next()
        .ok_or("Windows ISO partition was not found")?;
    if matches.next().is_some() {
        return Err("Windows ISO partition GUID is ambiguous");
    }
    if disk["type"] != "disk"
        || disk["ro"] != false
        || disk["pttype"] != "gpt"
        || part["type"] != "part"
        || part["fstype"] != "ntfs"
        || !has_guid(part, "parttype", MICROSOFT_BASIC)
    {
        return Err(
            "The Windows ISO partition is not an NTFS data partition on a writable GPT disk",
        );
    }
    if part["mountpoints"].as_array().is_none_or(|rows| {
        rows.iter()
            .any(|path| !path.is_null() && path.as_str() != Some(""))
    }) || part["children"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty())
    {
        return Err("The Windows ISO partition is still mounted or in use");
    }
    let identity = part["maj:min"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing Windows ISO partition device identity")?;
    let size = part["size"]
        .as_u64()
        .filter(|&n| n > 0)
        .ok_or("Missing Windows ISO partition size")?;
    Ok(json!({
        "disk": device(&disk["path"])?,
        "source": device(&part["path"])?,
        "partuuid": uuid,
        "device": identity,
        "size": size
    }))
}

pub fn detect() -> Result<Option<Value>> {
    if !cfg!(target_os = "linux") {
        return Ok(None);
    }
    let cmdline = std::fs::read_to_string("/proc/cmdline")
        .map_err(|_| "Cannot read the Live kernel boot parameters")?;
    let Some(uuid) = source_uuid(&cmdline)? else {
        return Ok(None);
    };
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo")
        .map_err(|_| "Cannot inspect the Live mounts")?;
    let backing = output("losetup", &["-lnO", "BACK-FILE"])
        .ok_or("Cannot inspect the Live image backing storage")?;
    if !ram_boot(&mountinfo, &backing) {
        return Err("The installer must run from RAM with the Windows ISO volume released");
    }
    let raw = output(
        "lsblk",
        &[
            "-Jb",
            "-o",
            "NAME,PATH,SIZE,TYPE,RO,FSTYPE,PTTYPE,PARTTYPE,PARTUUID,MAJ:MIN,MOUNTPOINTS",
        ],
    )
    .ok_or("Cannot inspect the Windows ISO partition")?;
    let disks: Value = serde_json::from_str(&raw).map_err(|_| "Invalid disk inventory")?;
    let result = source_partition(&uuid, &disks)?;
    let source = device(&result["source"])?;
    if std::fs::canonicalize(format!("{PARTUUID_PATH}{uuid}"))
        .ok()
        .as_deref()
        != Some(Path::new(source))
    {
        return Err("The Windows ISO partition GUID no longer resolves to the same device");
    }
    if mountinfo.lines().any(|line| {
        let fields = line.split_ascii_whitespace();
        fields.clone().nth(2) == result["device"].as_str()
            || line.split_once(" - ").is_some_and(|(_, fs)| {
                fs.split_ascii_whitespace().nth(1).is_some_and(|path| {
                    path == source
                        || path
                            .strip_prefix(PARTUUID_PATH)
                            .is_some_and(|id| id.eq_ignore_ascii_case(&uuid))
                })
            })
    }) {
        return Err("The Windows ISO partition is still mounted");
    }
    Ok(Some(result))
}

pub fn validate(context: &Value, plan: &Value, uefi: bool) -> Result<()> {
    if !uefi || plan["mode"] != "alongside" || !plan["shrink"].is_null() {
        return Err(
            "Installation started from Windows can only use unallocated space alongside Windows",
        );
    }
    let source = device(&context["source"])?;
    if device(&context["disk"])? != device(&plan["disk"])? || device(&plan["esp"])? == source {
        return Err(
            "Use the disk containing the Windows ISO partition and a different EFI partition",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const GUID: &str = "86b36e44-ef73-4122-8a3c-3abb1ced6df2";

    fn cmd() -> String {
        format!(
            "quiet furros_keep_windows={GUID} img_dev={PARTUUID_PATH}{GUID} img_loop=FurrOS/live.iso copytoram=y"
        )
    }

    fn inventory() -> Value {
        json!({"blockdevices":[{"path":"/dev/vda","type":"disk","ro":false,"pttype":"gpt",
            "children":[{"path":"/dev/vda3","type":"part","fstype":"ntfs","parttype":MICROSOFT_BASIC,
                         "partuuid":GUID.to_uppercase(),"maj:min":"252:3","size":5000000,
                         "mountpoints":[null]}]}]})
    }

    #[test]
    fn only_explicit_boot_argument_enables_policy() {
        assert_eq!(
            source_uuid("quiet img_dev=/dev/vda3 copytoram=y").unwrap(),
            None
        );
        assert_eq!(source_uuid(&cmd()).unwrap().as_deref(), Some(GUID));
        for invalid in [
            cmd().replace("copytoram=y", "copytoram=n"),
            format!("{} img_dev={PARTUUID_PATH}{GUID}", cmd()),
            format!("{} furros_keep_windows={GUID}", cmd()),
            cmd().replace("img_loop=FurrOS/live.iso", "img_loop=Other/live.iso"),
            cmd().replace(
                "img_dev=/dev/disk/by-partuuid/86",
                "img_dev=/dev/disk/by-partuuid/at",
            ),
            "furros_keep_windows".into(),
            "furros_keep_windows=/dev/vda3".into(),
        ] {
            assert!(source_uuid(&invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn ram_backing_requires_detached_original_media() {
        let ram = "4 1 0:27 / /run/archiso/copytoram rw - tmpfs tmpfs rw\n";
        let backing = "/run/archiso/copytoram/airootfs.sfs\n";
        assert!(ram_boot(ram, backing));
        for path in ["/run/archiso/img_dev", "/run/archiso/bootmnt"] {
            assert!(!ram_boot(
                &format!("{ram}3 1 8:2 / {path} ro - ntfs3 /dev/vda3 ro\n"),
                backing
            ));
        }
        assert!(!ram_boot(&ram.replace("tmpfs", "ext4"), backing));
        assert!(!ram_boot(ram, ""));
        assert!(!ram_boot(ram, "/mnt/airootfs.sfs\n"));
        assert!(!ram_boot(
            ram,
            &format!("{backing}/run/archiso/img_dev/FurrOS/live.iso\n")
        ));
    }

    #[test]
    fn source_is_unique_same_disk_and_not_in_use() {
        let mut d = inventory();
        assert_eq!(source_partition(GUID, &d).unwrap()["disk"], "/dev/vda");
        d["blockdevices"][0]["children"][0]["mountpoints"] = json!(["/run/media/live/Windows"]);
        assert!(source_partition(GUID, &d).is_err());
        let mut d = inventory();
        d["blockdevices"][0]["children"][0]["fstype"] = json!("BitLocker");
        assert!(source_partition(GUID, &d).is_err());
        let mut d = inventory();
        let dup = d["blockdevices"][0].clone();
        d["blockdevices"].as_array_mut().unwrap().push(dup);
        assert!(source_partition(GUID, &d).is_err());
    }

    #[test]
    fn protected_plan_requires_free_space_mode_and_source_disk() {
        let context = source_partition(GUID, &inventory()).unwrap();
        let p = json!({"mode":"alongside","disk":"/dev/vda","esp":"/dev/vda1"});
        assert!(validate(&context, &p, true).is_ok());
        assert!(validate(&context, &p, false).is_err());
        for (field, invalid) in [
            ("mode", json!("whole")),
            ("mode", json!("manual")),
            ("disk", json!("/dev/vdb")),
            ("esp", json!("/dev/vda3")),
            ("shrink", json!({"part":"/dev/vda3","bytes":25u64<<30})),
            ("shrink", json!({})),
        ] {
            let mut altered = p.clone();
            altered[field] = invalid;
            assert!(validate(&context, &altered, true).is_err(), "{altered}");
        }
    }
}
