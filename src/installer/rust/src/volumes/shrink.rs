//! Resize only a confirmed NTFS partition. First rehearse both writes; after
//! ntfsresize, require the entire GPT to match except for one partition size.
use super::*;
use crate::disk;

fn geometry(before: &Value, path: &str, give: &Value, min: u64) -> Result<(Value, u64, u64)> {
    let ss = before["sectorsize"]
        .as_u64()
        .filter(|v| matches!(v, 512 | 1024 | 2048 | 4096))
        .ok_or("invalid sector size")?;
    let mut expected = before.clone();
    let rows = expected["partitions"].as_array_mut().ok_or("missing GPT")?;
    let mut matches = rows.iter_mut().filter(|r| r["node"] == path);
    let row = matches.next().ok_or("missing NTFS partition")?;
    if matches.next().is_some() || row["uuid"].as_str().is_none_or(str::is_empty) {
        return Err("ambiguous NTFS partition");
    }
    let start = row["start"]
        .as_u64()
        .filter(|v| *v > 0)
        .ok_or("invalid partition start")?;
    let old = row["size"]
        .as_u64()
        .and_then(|n| n.checked_mul(ss))
        .ok_or("invalid partition length")?;
    let amount = give
        .as_u64()
        .filter(|n| *n % (1 << 20) == 0)
        .ok_or("NTFS request must use whole MiB")?;
    let new = disk::shrink(&json!({"size":old,"min":min,"bytes":give}))?["new"]
        .as_u64()
        .ok_or("invalid resize amount")?;
    let last = start
        .checked_add(old / ss)
        .ok_or("partition end overflow")?
        - 1;
    let gap = disk::largest_gap(&json!({"unit":ss,"gaps":[[start+new/ss,last]]}))?;
    if gap["bytes"].as_u64().unwrap_or(0) < amount {
        return Err("less than the selected space after alignment");
    }
    row["size"] = json!(new / ss);
    Ok((expected, old, new))
}
pub(super) fn minimum(path: &str, force: bool) -> Result<u64> {
    let flags = ["--force", "--info-mb-only", path];
    let min = probe::read("/usr/bin/ntfsresize", &flags[usize::from(!force)..])?
        .lines()
        .find(|line| line.contains("Minsize"))
        .and_then(|line| line.split_once(':'))
        .and_then(|(_, v)| v.trim().parse::<u64>().ok())
        .and_then(|v| v.checked_mul(1 << 20))
        .ok_or("cannot determine NTFS minimum")?;
    Ok(min)
}
fn rehearse(
    disk: &str,
    path: &str,
    number: &str,
    bytes: &str,
    input: &str,
    mut execute: impl FnMut(&[&str], Option<&str>) -> Result<()>,
) -> Result<()> {
    execute(&["ntfsresize", "--no-action", "--size", bytes, path], None)?;
    execute(&["sfdisk", "-N", number, "--no-act", disk], Some(input))
}
pub(super) fn resize(
    p: &Value,
    targets: &mut Targets,
    report: &mut impl Write,
    source: Option<&Value>,
) -> Result<()> {
    let disk = device(&p["disk"])?;
    let path = device(&p["shrink"]["part"])?;
    if path == disk || path == p["esp"] || keep_windows::detect()?.as_ref() != source {
        return Err("invalid NTFS resize target");
    }
    child(&p["shrink"]["part"], disk)?;
    let volume = probe::info(&p["shrink"]["part"])?;
    if volume["fstype"] != "ntfs" || inventory::windows_reserved(&volume) {
        return Err("expected a non-reserved NTFS data partition");
    }
    unused(path)?;
    run(&["ntfs-3g.probe", "--readwrite", path], None)?;
    let before = table(disk)?;
    if before["device"] != disk || before["label"] != "gpt" {
        return Err("invalid NTFS disk geometry");
    }
    let number = std::fs::read_to_string(format!("/sys/class/block/{}/partition", &path[5..]))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|n| *n > 0)
        .ok_or("missing partition number")?
        .to_string();
    let min = minimum(path, source.is_none())?;
    let (expected, old, new) = geometry(&before, path, &p["shrink"]["bytes"], min)?;
    if let Some(ctx) = source {
        if ctx["disk"] != disk
            || ctx["source"] != path
            || ctx["size"] != old
            || new < min.saturating_add(20 << 30)
            || p["shrink"]["bytes"] != old - new
        {
            return Err("unsafe Windows source resize");
        }
    }
    let next = targets.resized(path, old, new)?;
    let bytes = new.to_string();
    let input = format!(
        ",{}\n",
        new / before["sectorsize"].as_u64().ok_or("missing sector size")?
    );
    rehearse(disk, path, &number, &bytes, &input, run)?;
    targets.verify()?;
    unused(path)?;
    if table(disk)? != before || keep_windows::detect()?.as_ref() != source {
        return Err("disk changed before NTFS resize");
    }
    let _ = writeln!(
        report,
        "@@P 42.5 {}",
        if p["ui_lang"] == "en" {
            "Shrinking Windows. Keep power connected."
        } else {
            "Сжимаю раздел Windows. Не выключай компьютер."
        }
    );
    super::super::recovery::begin(source.is_some())?;
    run(&["ntfsresize", "--force", "--size", &bytes, path], None)?;
    targets.verify()?;
    unused(path)?;
    if table(disk)? != before || keep_windows::detect()?.as_ref() != source {
        return Err("GPT or Live source changed after shrinking NTFS; stop and inspect disk");
    }
    run(&["sfdisk", "-N", &number, disk], Some(&input))
        .map_err(|_| "NTFS shrunk but GPT update failed; inspect disk before retrying")?;
    settle(disk, &next)?;
    if table(disk)? != expected {
        return Err("unexpected GPT after shrinking NTFS; stop and inspect disk");
    }
    run(&["ntfsresize", "--force", "--info", path], None)?;
    next.verify()?;
    *targets = next;
    Ok(())
}
#[test]
fn trial_failure_stops_without_a_write() {
    for stop in 1..=3 {
        let mut count = 0;
        let result = rehearse(
            "/dev/vda",
            "/dev/vda3",
            "3",
            "4096",
            ",8\n",
            |args, input| {
                count += 1;
                assert!(args.contains(&if count == 1 {
                    "--no-action"
                } else {
                    "--no-act"
                }));
                assert!(!args.contains(&"--force"));
                assert_eq!(input.is_some(), count == 2);
                if count == stop {
                    Err("simulation failed")
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(count, stop.min(2));
        assert_eq!(result.is_err(), stop <= 2);
    }
}
#[test]
fn aligned_shrink_only_changes_size() {
    let mut before = json!({"sectorsize":512,"partitions":[{"node":"/dev/vda3","start":2048,"size":80u64<<21,"uuid":"abc","type":"basic"}]});
    let (mut after, _, new) = geometry(&before, "/dev/vda3", &json!(24u64 << 30), 1 << 30).unwrap();
    assert_eq!(new, 56u64 << 30);
    after["partitions"][0]["size"] = before["partitions"][0]["size"].clone();
    assert_eq!(after, before);
    before["partitions"][0]["start"] = json!(2049);
    assert!(geometry(&before, "/dev/vda3", &json!(24u64 << 30), 1 << 30).is_err());
    assert!(geometry(&before, "/dev/vda3", &json!(20u64 << 30), 1 << 30).is_err());
    assert!(geometry(&before, "/dev/vda3", &json!(24u64 << 30), 50u64 << 30).is_err());
}
