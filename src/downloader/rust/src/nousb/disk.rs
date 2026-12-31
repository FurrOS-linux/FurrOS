use super::*;

pub(super) fn present(s: &Value) -> (Option<&Value>, Check) {
    let unknown = (None, Check::new("disk", Unknown, "disk_inventory"));
    let (Some(disks), Some(physical)) = (s["disks"].as_array(), s["physical_disks"].as_array())
    else {
        return unknown;
    };
    let discovered: BTreeSet<_> = disks.iter().filter_map(|d| d["number"].as_u64()).collect();
    let reported: BTreeSet<_> = physical.iter().filter_map(Value::as_u64).collect();
    if disks.is_empty()
        || discovered.len() != disks.len()
        || reported.len() != physical.len()
        || discovered != reported
    {
        return unknown;
    }
    let mut fixed = vec![];
    let mut other = false;
    for d in disks {
        match fold(&d["bus"]).as_str() {
            "ata" | "sata" | "nvme" | "sas" => fixed.push(d),
            "usb" | "sd" => {}
            _ => other = true,
        }
    }
    if fixed.len() <= 1 && other {
        return (None, Check::new("disk", Unknown, "disk_bus"));
    }
    let count = Check::exactly_one("disk", fixed.len(), "disk_count");
    (if fixed.len() == 1 { fixed.pop() } else { None }, count)
}

pub(super) fn style(disk: Option<&Value>) -> Check {
    let Some(d) = disk else {
        return Check::new("gpt", Unknown, "");
    };
    match (d["is_offline"].as_bool(), d["is_readonly"].as_bool()) {
        (Some(true), _) | (_, Some(true)) => Check::new("gpt", Fail, "disk_unavailable"),
        (Some(false), Some(false)) => Check::new(
            "gpt",
            match fold(&d["style"]).as_str() {
                "gpt" => Pass,
                "mbr" | "raw" => Fail,
                _ => Unknown,
            },
            "",
        ),
        _ => Check::new("gpt", Unknown, ""),
    }
}

pub(super) fn partitions<'a>(s: &'a Value, disk: &Value) -> Option<Vec<&'a Value>> {
    let id = disk["number"].as_u64()?;
    let rows = s["partitions"].as_array()?;
    if rows.iter().any(|r| !r.is_object()) {
        return None;
    }
    let parts: Vec<_> = rows
        .iter()
        .filter(|r| r["disk"].as_u64() == Some(id))
        .collect();
    let ids: BTreeSet<_> = parts
        .iter()
        .filter_map(|p| positive(&p["number"]))
        .collect();
    if ids.len() != parts.len() || positive(&disk["partitions"])? != parts.len() as u64 {
        return None;
    }
    Some(parts)
}

pub(super) fn extent(parts: &[&Value], disk: &Value) -> Option<u64> {
    let claimed = disk["largest_free"].as_u64()?;
    let capacity = positive(&disk["size"])?;
    let mut entries = Vec::new();
    for p in parts {
        entries.push((p["offset"].as_u64()?, positive(&p["size"])?));
    }
    entries.sort_unstable();
    let (mut end, mut max) = (0, 0);
    for (offset, len) in entries {
        let gap = offset.checked_sub(end)?;
        end = offset.checked_add(len)?;
        if end > capacity {
            return None;
        }
        max = max.max(gap);
    }
    (claimed <= max.max(capacity - end)).then_some(claimed)
}

fn guid(v: &Value) -> String {
    fold(v).trim_matches(['{', '}']).to_owned()
}
fn valid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
pub(super) fn esp(parts: Option<&[&Value]>, vol: &Value) -> (Check, Check) {
    let unavailable = || Check::minimum("esp_free", None, Some(MIN_ESP_FREE), "");
    let Some(rows) = parts.filter(|p| p.iter().all(|v| valid(&guid(&v["type"])))) else {
        return (Check::new("esp", Unknown, ""), unavailable());
    };
    let candidates: Vec<_> = rows
        .iter()
        .filter(|v| guid(&v["type"]) == EFI_GUID)
        .collect();
    if candidates.len() != 1 {
        return (
            Check::exactly_one("esp", candidates.len(), "esp_count"),
            unavailable(),
        );
    }
    let partition = candidates[0];
    let flag = Check::flag("esp", partition["system"].as_bool(), "esp_system");
    if flag.state != Pass {
        return (flag, unavailable());
    }
    if vol["disk"].as_u64() == partition["disk"].as_u64()
        && vol["number"].as_u64() == partition["number"].as_u64()
    {
        let fs = fold(&vol["fs"]);
        if !fs.is_empty() && fs != "fat32" {
            return (Check::new("esp", Fail, "esp_format"), unavailable());
        }
        if fs == "fat32" {
            if let (Some(free), Some(size)) = (vol["free"].as_u64(), positive(&partition["size"])) {
                if free <= size {
                    return (
                        flag,
                        Check::minimum("esp_free", Some(free), Some(MIN_ESP_FREE), ""),
                    );
                }
            }
        }
    }
    (
        flag,
        Check::minimum("esp_free", None, Some(MIN_ESP_FREE), "esp_unreadable"),
    )
}

pub(super) fn volume(s: &Value, parts: Option<&[&Value]>) -> (Check, Check, Check, Option<u64>) {
    let v = &s["windows_volume"];
    let drive = fold(&s["os_drive"]);
    let fs = fold(&v["fs"]);
    let c: Vec<_> = parts
        .unwrap_or_default()
        .iter()
        .filter(|p| fold(&p["drive"]) == "c")
        .collect();
    let win = if (!drive.is_empty() && drive != "c:") || (!fs.is_empty() && fs != "ntfs") {
        Check::new("windows_ntfs", Fail, "wrong_windows_volume")
    } else if parts.is_none() || drive.is_empty() || fs.is_empty() {
        Check::new("windows_ntfs", Unknown, "")
    } else {
        Check::flag("windows_ntfs", Some(c.len() == 1), "windows_partition")
    };
    if win.state != Pass {
        return (
            win,
            Check::new("dirty_bit", Unknown, ""),
            Check::new("encryption", Unknown, ""),
            None,
        );
    }
    let dirty = Check::flag("dirty_bit", v["dirty"].as_bool().map(|b| !b), "");
    let free = match (
        v["free"].as_u64(),
        positive(&v["size"]),
        positive(&c[0]["size"]),
    ) {
        (Some(f), Some(size), Some(part)) if f <= size && size <= part => Some(f),
        _ => None,
    };
    (win, dirty, encryption(&s["encryption"]), free)
}

// Still show the disk containing Windows when a second drive blocks Live.
pub(super) fn layout(s: &Value) -> (Option<u64>, Vec<Partition>) {
    let none = (None, Vec::new());
    let drive = fold(&s["os_drive"]);
    if !matches!(drive.as_bytes(), [b'a'..=b'z', b':']) {
        return none;
    }
    let Some(rows) = s["partitions"].as_array() else {
        return none;
    };
    if !rows.iter().all(Value::is_object) {
        return none;
    }
    let mut windows = rows.iter().filter(|p| fold(&p["drive"]) == drive[..1]);
    let Some(win) = windows.next() else {
        return none;
    };
    if windows.next().is_some() {
        return none;
    }
    let Some(id) = win["disk"].as_u64() else {
        return none;
    };
    let mut matching = s["disks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["number"].as_u64() == Some(id));
    let Some(disk) = matching.next() else {
        return none;
    };
    if matching.next().is_some() {
        return none;
    }
    let Some(mut rows) = partitions(s, disk).filter(|p| extent(p, disk).is_some()) else {
        return (Some(id), Vec::new());
    };
    rows.sort_by_key(|r| r["offset"].as_u64());
    let details = rows
        .into_iter()
        .map(|p| {
            let letter = fold(&p["drive"]);
            let drive = if matches!(letter.as_bytes(), [b'a'..=b'z']) {
                format!("{}:", letter.to_ascii_uppercase())
            } else {
                String::new()
            };
            let role = if std::ptr::eq(p, win) {
                "windows"
            } else {
                match guid(&p["type"]).as_str() {
                    EFI_GUID => "efi",
                    "e3c9e316-0b5c-4db8-817d-f92df00215ae" => "reserved",
                    "de94bba4-06d1-4d40-a16a-bfd50179d6ac" => "recovery",
                    _ => "other",
                }
            };
            Partition {
                number: p["number"].as_u64().unwrap(),
                drive,
                role,
                offset: p["offset"].as_u64().unwrap(),
                size: p["size"].as_u64().unwrap(),
            }
        })
        .collect();
    (Some(id), details)
}
