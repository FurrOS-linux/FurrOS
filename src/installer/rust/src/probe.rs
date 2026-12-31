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

pub(super) fn table(path: &str) -> Result<Value> {
    let mut data: Value = serde_json::from_str(&read("/usr/bin/sfdisk", &["-J", path])?)
        .map_err(|_| "invalid disk layout")?;
    data.get_mut("partitiontable")
        .filter(|table| table.is_object() && table["device"] == path)
        .map(Value::take)
        .ok_or("missing disk layout")
}

// A read-only listing with parted can still flush each partition. Use the same
// GPT view as the transaction and count only complete MiB within usable LBAs.
fn free_ranges(table: &Value, unit: u64, bytes: u64) -> Result<Value> {
    if !matches!(unit, 512 | 1024 | 2048 | 4096)
        || table["label"] != "gpt"
        || table["unit"] != "sectors"
        || table["sectorsize"].as_u64() != Some(unit)
        || !bytes.is_multiple_of(unit)
    {
        return Err("unexpected sector size or partition table");
    }
    let mut cursor = table["firstlba"]
        .as_u64()
        .filter(|&n| n >= 3)
        .ok_or("missing first usable sector")?;
    let limit = table["lastlba"]
        .as_u64()
        .and_then(|last| last.checked_add(1))
        .filter(|&n| n > cursor && n < bytes / unit)
        .ok_or("invalid last usable sector")?;
    // util-linux omits the array on an empty GPT. Reusing an ESP always
    // requires an actual partition list in the transaction checks.
    let parts: &[Value] = match table.get("partitions") {
        None => &[],
        Some(Value::Array(rows)) => rows,
        _ => return Err("invalid partition list"),
    };
    let mut occupied = Vec::with_capacity(parts.len());
    for row in parts {
        let start = row["start"].as_u64().ok_or("missing partition start")?;
        let end = row["size"]
            .as_u64()
            .and_then(|length| start.checked_add(length))
            .filter(|&n| n > start && n <= limit)
            .ok_or("invalid partition boundary")?;
        occupied.push((start, end));
    }
    occupied.sort_unstable();
    let mut gaps = Vec::new();
    for (start, end) in occupied {
        if start < cursor {
            return Err("overlapping or out-of-range partitions");
        }
        if start > cursor {
            gaps.push([cursor, start - 1]);
        }
        cursor = end;
    }
    if cursor < limit {
        gaps.push([cursor, limit - 1]);
    }
    let mut result = disk::largest_gap(&json!({"unit":unit,"gaps":gaps}))?;
    result["unit"] = json!(unit);
    Ok(result)
}

pub fn free(p: &Value) -> Result<Value> {
    let path = device(p)?;
    let measure = |flag: &str| {
        read("/usr/bin/blockdev", &[flag, path])?
            .trim()
            .parse::<u64>()
            .map_err(|_| "invalid disk geometry")
    };
    let unit = measure("--getss")?;
    let bytes = measure("--getsize64")?;
    free_ranges(&table(path)?, unit, bytes)
}

#[cfg(test)]
mod gpt_tests;
