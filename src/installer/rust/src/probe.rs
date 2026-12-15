//! Read-only Linux probes. Do not guess the sector size if a tool fails.
use super::{disk, json, plan::device, Result, Value};
use std::process::{Command, Stdio};

pub(super) fn read(program: &str, args: &[&str]) -> Result<String> {
    if !cfg!(target_os = "linux") {
        return Err("Linux required");
    }
    let output = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "cannot start disk probe")?;
    if !output.status.success() {
        return Err("disk probe failed");
    }
    String::from_utf8(output.stdout).map_err(|_| "invalid disk probe output")
}

pub fn info(p: &Value) -> Result<Value> {
    let path = device(p)?;
    let raw = read(
        "/usr/bin/lsblk",
        &[
            "-Jbd",
            "-o",
            "TYPE,SIZE,PARTTYPE,FSTYPE,PKNAME,RO,MAJ:MIN,PARTUUID",
            "--",
            path,
        ],
    )?;
    let data: Value = serde_json::from_str(&raw).map_err(|_| "invalid block device list")?;
    let rows = data["blockdevices"]
        .as_array()
        .ok_or("missing block device list")?;
    if rows.len() != 1
        || rows[0]["maj:min"].as_str().is_none_or(str::is_empty)
        || rows[0]["size"].as_u64().unwrap_or(0) == 0
    {
        return Err("missing or ambiguous block device");
    }
    Ok(rows[0].clone())
}

fn free_ranges(text: &str, unit: u64) -> Result<Value> {
    let mut gaps = Vec::new();
    let sector = |s: &str| {
        s.strip_suffix('s')
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or("invalid partition boundary")
    };
    let mut geometry = false;
    for line in text.lines() {
        let f: Vec<_> = line.trim_end_matches(';').split(':').collect();
        if f.len() >= 6 && f[0].starts_with("/dev/") {
            if f[3].parse::<u64>() != Ok(unit) || f[5] != "gpt" {
                return Err("unexpected sector size or partition table");
            }
            geometry = true;
        }
        if f.get(4) == Some(&"free") {
            let (a, b) = (sector(f[1])?, sector(f[2])?);
            if b.checked_sub(a).and_then(|n| n.checked_add(1)) != Some(sector(f[3])?) {
                return Err("inconsistent free range");
            }
            gaps.push([a, b]);
        }
    }
    if !geometry {
        return Err("missing disk geometry");
    }
    let mut result = disk::largest_gap(&json!({"unit":unit,"gaps":gaps}))?;
    result["unit"] = json!(unit);
    Ok(result)
}

pub fn free(p: &Value) -> Result<Value> {
    let path = device(p)?;
    let ss = read("/usr/bin/blockdev", &["--getss", path])?
        .trim()
        .parse::<u64>()
        .map_err(|_| "invalid logical sector size")?;
    let raw = read(
        "/usr/bin/parted",
        &["-sm", path, "unit", "s", "print", "free"],
    )?;
    free_ranges(&raw, ss)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_parted_units() {
        let raw = "BYT;\n/dev/vda:99999s:virtblk:4096:4096:gpt:Virtio:;\n1:34s:1023s:990s:free;\n";
        assert_eq!(free_ranges(raw, 4096).unwrap()["range"], json!([256, 1023]));
        assert!(free_ranges(raw, 512).is_err());
        assert!(free_ranges(&raw.replace("990s", "989s"), 4096).is_err());
        assert!(free_ranges(&raw.replace("34s", "34B"), 4096).is_err());
        assert!(free_ranges("", 4096).is_err());
    }
}
