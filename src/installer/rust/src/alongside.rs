use super::{disk, json, plan::device, Result, Value};

const ROOT_TYPE: &str = "4f68bce3-e8cd-4db1-96e7-fbcaf984b709";
const LINUX_TYPE: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";
const EFI_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const WINDOWS_TYPE: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";

fn has_id(entry: &Value, field: &str, value: &str) -> bool {
    entry[field]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(value))
}

fn table_rows<'a>(table: &'a Value, disk: &str, unit: u64) -> Result<&'a [Value]> {
    if table["sectorsize"] != unit || table["label"] != "gpt" || table["device"] != disk {
        return Err("partition table changed");
    }
    table["partitions"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or("missing partition list")
}

fn preserved_layout<'a>(
    p: &'a Value,
    disk: &str,
    unit: u64,
    first: u64,
    last: u64,
) -> Result<Option<&'a [Value]>> {
    let Some(table) = p.get("preserve") else {
        if p.get("windows_node").is_some() || p.get("windows_uuid").is_some() {
            return Err("missing original Windows partition table");
        }
        return Ok(None);
    };
    let rows = table_rows(table, disk, unit)?;
    let esp = device(&p["esp"])?;
    if p.get("windows_node").is_some() || p.get("windows_uuid").is_some() {
        let source = device(&p["windows_node"])?;
        let uuid = p["windows_uuid"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing protected Windows GUID")?;
        if source == esp
            || rows
                .iter()
                .filter(|row| {
                    row["node"] == source
                        && has_id(row, "uuid", uuid)
                        && has_id(row, "type", WINDOWS_TYPE)
                })
                .count()
                != 1
        {
            return Err("Protected Windows partition is missing from the GPT");
        }
    }
    if table["id"].as_str().is_none_or(str::is_empty)
        || rows
            .iter()
            .filter(|row| row["node"] == esp && has_id(row, "type", EFI_TYPE))
            .count()
            != 1
    {
        return Err("Protected Windows or EFI partition is missing from the GPT");
    }
    for row in rows {
        let start = row["start"]
            .as_u64()
            .ok_or("missing existing partition start")?;
        let size = row["size"]
            .as_u64()
            .filter(|&n| n > 0)
            .ok_or("invalid existing partition size")?;
        let end = start
            .checked_add(size)
            .ok_or("existing partition size overflow")?;
        if start <= last && end > first {
            return Err("FurrOS cannot be placed over an existing partition");
        }
    }
    Ok(Some(rows))
}

pub fn layout(p: &Value) -> Result<Value> {
    let disk = device(&p["disk"])?;
    let unit = p["unit"].as_u64().ok_or("missing logical sector size")?;
    if !matches!(unit, 512 | 1024 | 2048 | 4096) {
        return Err("invalid logical sector size");
    }
    let first = p["first"].as_u64().ok_or("missing start")?;
    let last = p["last"].as_u64().ok_or("missing end")?;
    let gap = disk::largest_gap(&json!({"unit":unit,"gaps":[[first,last]]}))?;
    if first == 0
        || gap["range"] != json!([first, last])
        || gap["bytes"].as_u64().unwrap_or(0) < disk::MIN
    {
        return Err("unusable partition range");
    }
    let original = preserved_layout(p, disk, unit, first, last)?;
    let inside = p["inside"].as_bool().ok_or("missing boot policy")?;
    let mut cmd = vec!["sgdisk".to_owned()];
    let mut parts = Vec::new();
    let mut add = |start: u64, end: u64, code: &str, name: &str, guid: &str| {
        cmd.extend([
            "-n".into(),
            format!("0:{start}:{end}"),
            "-t".into(),
            format!("0:{code}"),
            "-c".into(),
            format!("0:{name}"),
        ]);
        parts.push(json!({"start":start,"size":end-start+1,"type":guid}));
    };
    let mut root = first;
    if !inside {
        root += crate::space::boot_bytes(crate::ubuntu::active()) / unit;
        add(first, root - 1, "8300", "FurrOS boot", LINUX_TYPE);
    }
    add(root, last, "8304", "FurrOS", ROOT_TYPE);
    cmd.push(disk.to_owned());
    let mut devices = Vec::new();
    if let Some(table) = p.get("table") {
        let rows = table_rows(table, disk, unit)?;
        if let Some(original) = original {
            if table["id"] != p["preserve"]["id"]
                || rows.len() != original.len() + parts.len()
                || original.iter().any(|old| {
                    rows.iter().filter(|row| row["node"] == old["node"]).count() != 1
                        || !rows.contains(old)
                })
            {
                return Err("An existing GPT partition changed; formatting stopped");
            }
        }
        for part in parts {
            let mut candidates = rows.iter().filter(|v| v["start"] == part["start"]);
            let entry = candidates.next().ok_or("missing new partition")?;
            let ty = entry["type"].as_str().ok_or("missing partition type")?;
            if candidates.next().is_some()
                || entry["size"] != part["size"]
                || part["type"] != ty.to_ascii_lowercase()
            {
                return Err("unexpected new partition geometry or type");
            }
            let node = device(&entry["node"])?;
            let suffix = node.strip_prefix(disk).ok_or("different parent disk")?;
            let number = if disk.ends_with(|c: char| c.is_ascii_digit()) {
                suffix.strip_prefix('p').ok_or("invalid partition path")?
            } else {
                suffix
            };
            if number.parse::<u32>().unwrap_or(0) == 0 || devices.contains(&node) {
                return Err("invalid partition path");
            }
            devices.push(node);
        }
    }
    Ok(json!({"cmd":cmd,"devices":devices}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_layout_preserves_every_original_partition() {
        let unit = 512u64;
        let first = 8_388_608;
        let size = disk::MIN / unit;
        let ntfs = json!({"node":"/dev/vda3","start":2097152,"size":2097152,"type":WINDOWS_TYPE,"uuid":"BA70A398-5646-41D0-A7BE-544A0FC203B1"});
        let esp = json!({"node":"/dev/vda1","start":2048,"size":2095104,"type":EFI_TYPE,"uuid":"198129D7-0801-41B4-8828-C200B3A67406"});
        let before = json!({"device":"/dev/vda","label":"gpt","id":"948BB980-6688-4418-8355-F1CAF28DE351",
                            "sectorsize":unit,"partitions":[esp,ntfs]});
        let p = json!({"disk":"/dev/vda","first":first,"last":first+size-1,"unit":unit,"inside":true,
                       "preserve":before,"windows_uuid":"ba70a398-5646-41d0-a7be-544a0fc203b1",
                       "windows_node":"/dev/vda3","esp":"/dev/vda1"});
        assert!(layout(&p).is_ok());
        let mut overlap = p.clone();
        overlap["first"] = json!(2_097_152);
        assert!(layout(&overlap).is_err());
        let mut wrong_guid = p.clone();
        wrong_guid["windows_uuid"] = json!("invalid");
        assert!(layout(&wrong_guid).is_err());
        let mut after = p["preserve"].clone();
        after["partitions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"node":"/dev/vda4","start":first,"size":size,"type":ROOT_TYPE}));
        let mut done = p.clone();
        done["table"] = after;
        assert_eq!(layout(&done).unwrap()["devices"], json!(["/dev/vda4"]));
        done["table"]["partitions"][1]["size"] = json!(2_097_153);
        assert!(layout(&done).is_err());
        done["table"]["partitions"][1] = p["preserve"]["partitions"][1].clone();
        done["table"]["partitions"][0]["uuid"] = json!("CHANGED");
        assert!(layout(&done).is_err());
        done.as_object_mut().unwrap().remove("windows_uuid");
        assert!(layout(&done).is_err());
        done.as_object_mut().unwrap().remove("windows_node");
        assert!(layout(&done).is_err());
        done["table"]["partitions"][0] = p["preserve"]["partitions"][0].clone();
        assert!(layout(&done).is_ok());
        done["table"]["partitions"][1]["size"] = json!(2_097_153);
        assert!(layout(&done).is_err());
    }

    #[test]
    fn separate_boot_stays_inside_the_confirmed_gap() {
        for unit in [512u64, 4096] {
            let first = (64u64 << 30) / unit;
            let boot = (2u64 << 30) / unit;
            let last = first + disk::MIN / unit - 1;
            let mut p =
                json!({"disk":"/dev/vda","first":first,"last":last,"unit":unit,"inside":false});
            let cmd = layout(&p).unwrap();
            assert_eq!(cmd["cmd"][2], format!("0:{first}:{}", first + boot - 1));
            assert_eq!(cmd["cmd"][8], format!("0:{}:{last}", first + boot));
            p["table"] = json!({"device":"/dev/vda","label":"gpt","sectorsize":unit,"partitions":[
                {"node":"/dev/vda3","start":first,"size":boot,"type":LINUX_TYPE},
                {"node":"/dev/vda4","start":first+boot,"size":last-first+1-boot,"type":ROOT_TYPE}
            ]});
            assert_eq!(
                layout(&p).unwrap()["devices"],
                json!(["/dev/vda3", "/dev/vda4"])
            );
            p["table"]["partitions"][0]["size"] = json!(boot / 2);
            assert!(layout(&p).is_err());
        }
    }

    #[test]
    fn verify_before_formatting() {
        for unit in [512u64, 4096] {
            let first = (1 << 20) / unit;
            let size = disk::MIN / unit;
            let mut p = json!({"disk":"/dev/nvme0n1","first":first,"last":first+size-1,"unit":unit,"inside":true});
            assert_eq!(
                layout(&p).unwrap()["cmd"][2],
                format!("0:{first}:{}", first + size - 1)
            );
            p["table"] = json!({"device":"/dev/nvme0n1","label":"gpt","sectorsize":unit,"partitions":[{"node":"/dev/nvme0n1p4","start":first,"size":size,"type":ROOT_TYPE}]});
            assert_eq!(layout(&p).unwrap()["devices"], json!(["/dev/nvme0n1p4"]));
            p["table"]["partitions"][0]["type"] = json!(LINUX_TYPE);
            assert!(layout(&p).is_err());
            p["first"] = json!(first + 1);
            assert!(layout(&p).is_err());
        }
    }
}
