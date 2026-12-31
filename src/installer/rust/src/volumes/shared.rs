//! Manual and free-space installs always preserve the shared Windows ESP.
use super::*;
use crate::{alongside, disk, preflight::CATALOG};
use std::collections::BTreeSet;

const EFI: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";

fn parent(row: &Value) -> Result<String> {
    if row["type"] != "part" || !(row["ro"] == false || row["ro"] == 0) {
        return Err("expected writable partition");
    }
    let path = format!(
        "/dev/{}",
        row["pkname"].as_str().ok_or("missing disk name")?
    );
    device(&json!(path))?;
    Ok(path)
}
pub(super) fn windows(disk: &str, skip: Option<&str>, report: &mut impl Write) -> Result<()> {
    check_disk(disk)?;
    let listing = probe::read("/usr/bin/lsblk", &["-lnpo", "PATH,FSTYPE", "--", disk])?;
    check_windows_volumes(&listing, skip, report, |path| {
        run(&["ntfs-3g.probe", "--readwrite", path], None)
    })
}
fn check_windows_volumes(
    listing: &str,
    skip: Option<&str>,
    report: &mut impl Write,
    mut probe: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    if listing.trim().is_empty() {
        return Err("empty Windows disk inventory");
    }
    for row in listing.lines() {
        let mut fields = row.split_whitespace();
        let path = fields.next().ok_or("missing filesystem path")?;
        if Some(path) == skip {
            continue;
        }
        match fields.next().unwrap_or("").to_ascii_lowercase().as_str() {
            "ntfs" => probe(path)?,
            "bitlocker" => {
                let _ = writeln!(
                    report,
                    "@@W BitLocker: Windows shutdown state could not be verified."
                );
            }
            _ => (),
        }
    }
    Ok(())
}
fn inactive(path: &str) -> Result<()> {
    unused(path)?;
    if probe::read("/usr/bin/lsblk", &["-ln", "-o", "TYPE", "--", path])?.trim() != "part" {
        return Err("partition has active mappings");
    }
    Ok(())
}
fn check_esp(path: &str, row: &Value) -> Result<()> {
    inspect_esp(path, row, false)
}
pub(super) fn inspect_esp(path: &str, row: &Value, windows: bool) -> Result<()> {
    if !row["parttype"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(EFI))
        || row["fstype"] != "vfat"
    {
        return Err("select a FAT EFI System Partition");
    }
    inactive(path)?;
    let dir = format!("/run/furros-esp-check-{}", std::process::id());
    let builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder
        .create(&dir)
        .map_err(|_| "cannot create private EFI check directory")?;
    let result = (|| {
        run(
            &[
                "mount",
                "-o",
                "ro,nosuid,nodev,noexec",
                "-t",
                "vfat",
                path,
                &dir,
            ],
            None,
        )?;
        let space = probe::read("/usr/bin/df", &["-B1", "--output=avail", &dir]);
        let boot = Path::new(&dir)
            .join("EFI/Microsoft/Boot/bootmgfw.efi")
            .is_file();
        run(&["umount", &dir], None)?;
        if windows && !boot {
            return Err("Windows Boot Manager not found");
        }
        let free = space?
            .lines()
            .nth(1)
            .and_then(|s| s.trim().parse::<u64>().ok())
            .ok_or("cannot determine EFI free space")?;
        if free < 4 << 20 {
            return Err("less than 4 MiB available on EFI partition");
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir(&dir);
    result
}
fn validate_linux(row: &Value, boot: bool, encrypted: bool) -> Result<()> {
    let kind = row["parttype"].as_str().unwrap_or("").to_ascii_lowercase();
    let fs = row["fstype"].as_str().unwrap_or("").to_ascii_lowercase();
    if inventory::windows_reserved(row) || matches!(fs.as_str(), "ntfs" | "ntfs3" | "bitlocker") {
        return Err("Windows partition cannot be formatted in manual mode");
    }
    let minimum = if boot {
        crate::space::boot_bytes(crate::ubuntu::active())
    } else {
        disk::MIN
    };
    if row["size"].as_u64().unwrap_or(0) < minimum {
        return Err("invalid or undersized Linux partition");
    }
    if encrypted
        && (!strings(&CATALOG["linux_parts"])?.contains(&kind.as_str())
            || !(matches!(fs.as_str(), "" | "ext2" | "ext3" | "ext4")
                || !boot && matches!(fs.as_str(), "btrfs" | "xfs" | "f2fs" | "crypto_luks")))
    {
        return Err("manual LUKS requires Linux partitions");
    }
    Ok(())
}
pub(super) fn manual(
    p: &Value,
    targets: &Targets,
    dry: bool,
    report: &mut impl Write,
) -> Result<Value> {
    let encrypted = p["encrypt"] == true;
    let root = device(&p["root_part"])?;
    let esp = device(&p["esp"])?;
    let boot = if encrypted {
        Some(device(&p["boot_part"])?)
    } else {
        None
    };
    if encrypted && p["manual_luks_format"] != json!([root, boot]) {
        return Err("missing LUKS format confirmation");
    }
    let layout = json!({"root":root,"boot":boot,"esp":esp});
    if dry {
        return Ok(layout);
    }
    let e = probe::info(&p["esp"])?;
    let mut parents = BTreeSet::from([parent(&e)?]);
    let mut ids = std::collections::HashSet::from([e["maj:min"].clone()]);
    for path in [Some(root), boot].into_iter().flatten() {
        let info = probe::info(&json!(path))?;
        parents.insert(parent(&info)?);
        if !ids.insert(info["maj:min"].clone()) {
            return Err("manual targets overlap");
        }
        validate_linux(&info, Some(path) == boot, encrypted)?;
        if encrypted {
            inactive(path)?
        }
    }
    for disk in parents {
        windows(&disk, None, report)?
    }
    check_esp(esp, &e)?;
    targets.verify()?;
    if !encrypted {
        let _ = run(&["swapoff", root], None);
        let _ = run(&["umount", "--all-targets", root], None);
    }
    run(&["udevadm", "settle"], None)?;
    inactive(root)?;
    targets.verify()?;
    Ok(layout)
}

// The barrier must survive every error starting with the first destructive call.
pub(super) fn begin_manual(
    begin: impl FnOnce() -> Result<()>,
    wipe: impl FnOnce() -> Result<()>,
) -> Result<()> {
    begin()?;
    wipe()
}

#[test]
fn manual_records_before_wiping_and_keeps_interrupted_state() {
    assert_eq!(
        begin_manual(|| Err("journal unavailable"), || panic!()),
        Err("journal unavailable")
    );
    let marked = std::cell::Cell::new(false);
    let result = begin_manual(
        || {
            marked.set(true);
            Ok(())
        },
        || {
            assert!(marked.get());
            Err("interrupted wipe")
        },
    );
    assert_eq!(result, Err("interrupted wipe"));
    assert!(marked.get());
}
// Never include old trailing free space in a size chosen on the NTFS slider.
// A different free gap, even if larger, is not the confirmed shrink target.
fn confirmed_gap(p: &Value, table: &Value, mut gap: Value) -> Result<Value> {
    let shrink = &p["shrink"];
    if shrink.is_null() {
        if let Some(expected) = p.get("confirmed_gap") {
            if expected != &gap {
                return Err("free space changed; refresh the disk selection");
            }
        }
        if let Some(requested) = p.get("allocation_bytes") {
            let unit = gap["unit"]
                .as_u64()
                .filter(|n| matches!(n, 512 | 1024 | 2048 | 4096))
                .ok_or("invalid sector size")?;
            let first = gap["range"][0].as_u64().ok_or("missing gap start")?;
            let size = requested
                .as_u64()
                .filter(|n| *n >= disk::MIN && n % (1 << 20) == 0)
                .ok_or("invalid requested size")?;
            let last = first
                .checked_add(size / unit - 1)
                .ok_or("invalid gap end")?;
            if gap["range"][1].as_u64().is_none_or(|end| end < last)
                || gap["bytes"]
                    .as_u64()
                    .is_none_or(|available| available < size)
            {
                return Err("insufficient free space for selected size");
            }
            gap["range"][1] = json!(last);
            gap["bytes"] = json!(size);
        }
        return Ok(gap);
    }
    let unit = gap["unit"]
        .as_u64()
        .filter(|n| matches!(n, 512 | 1024 | 2048 | 4096))
        .ok_or("invalid sector size")?;
    if table["sectorsize"] != unit {
        return Err("sector size changed");
    }
    let row = table["partitions"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["node"] == shrink["part"]))
        .ok_or("missing resized Windows partition")?;
    let end = row["start"]
        .as_u64()
        .and_then(|n| n.checked_add(row["size"].as_u64()?))
        .ok_or("invalid NTFS boundary")?;
    let align = (1 << 20) / unit;
    let first = end
        .div_ceil(align)
        .checked_mul(align)
        .ok_or("invalid gap start")?;
    let size = shrink["bytes"]
        .as_u64()
        .filter(|n| *n >= disk::MIN && n % (1 << 20) == 0)
        .ok_or("invalid requested size")?;
    let last = first
        .checked_add(size / unit - 1)
        .ok_or("invalid gap end")?;
    if gap["range"][0] != first || gap["range"][1].as_u64().is_none_or(|v| v < last) {
        return Err("expected free space after NTFS not found");
    }
    gap["range"] = json!([first, last]);
    gap["bytes"] = json!(size);
    Ok(gap)
}
pub(super) fn free(
    p: &Value,
    targets: &mut Targets,
    dry: bool,
    mut protected: Option<&mut Value>,
    report: &mut impl Write,
) -> Result<Value> {
    let disk = device(&p["disk"])?;
    let esp = device(&p["esp"])?;
    let inside = p["filesystem"] == "btrfs" && p["encrypt"] != true;
    if dry {
        let sep = if disk.ends_with(|c: char| c.is_ascii_digit()) {
            "p"
        } else {
            ""
        };
        let part = |n| format!("{disk}{sep}{n}");
        return Ok(
            json!({"root":part(if inside{3}else{4}),"boot":(!inside).then(||part(3)),"esp":esp}),
        );
    }
    let e = probe::info(&p["esp"])?;
    if parent(&e)? != disk
        || probe::read("/usr/bin/lsblk", &["-ndo", "PTTYPE", disk])?.trim() != "gpt"
    {
        return Err("expected GPT disk with its own EFI partition");
    }
    windows(disk, protected.as_deref().and_then(|s| s["source"].as_str()), report)?;
    check_esp(esp, &e)?;
    if !p["shrink"].is_null() {
        if protected.is_some() {
            return Err("cannot resize Windows source");
        }
        let current = probe::free(&p["disk"])?;
        if current["bytes"].as_u64().ok_or("missing free space")? >= disk::MIN {
            return Err("unallocated space available; refresh the disk selection before shrinking");
        }
        super::shrink::resize(p, targets, report, None)?;
    }
    let preserved = table(disk)?;
    let gap = confirmed_gap(p, &preserved, probe::free(&p["disk"])?)?;
    let mut request = json!({"disk":disk,"first":gap["range"][0],"last":gap["range"][1],
        "unit":gap["unit"],"inside":inside,"preserve":preserved,"esp":esp});
    if let Some(ctx) = protected.as_deref() {
        targets.pin_source(ctx)?;
        request["windows_uuid"] = ctx["partuuid"].clone();
        request["windows_node"] = ctx["source"].clone();
    }
    let recipe = alongside::layout(&request)?;
    targets.verify_gpt(disk, &request["preserve"])?;
    if keep_windows::detect()?.as_ref() != protected.as_deref() {
        return Err("Windows source changed");
    }
    inactive(esp)?;
    if table(disk)? != request["preserve"] {
        return Err("partition table changed before creating Linux partitions");
    }
    if p["shrink"].is_null() {
        super::super::recovery::begin(false)?;
    } else {
        super::super::recovery::layout_after_resize()?;
    }
    run(&strings(&recipe["cmd"])?, None)?;
    settle(disk)?;
    request["table"] = table(disk)?;
    let result = alongside::layout(&request)?;
    let parts = strings(&result["devices"])?;
    if parts.len() != if inside { 1 } else { 2 } {
        return Err("unexpected partition count");
    }
    targets.reconcile_gpt(disk, &request["table"], &parts)?;
    if let Some(ctx) = protected.as_deref_mut() {
        ctx["device"] = json!(targets.source_number(ctx)?);
    }
    if keep_windows::detect()?.as_ref() != protected.as_deref() {
        return Err("Windows source changed");
    }
    for path in &parts {
        child(&json!(path), disk)?
    }
    Ok(json!({"root":parts.last(),"boot":(!inside).then(||parts[0]),"esp":esp}))
}
#[test]
fn mountability_skips_only_protected_source_and_propagates_failures() {
    let listing = "/dev/vda\n/dev/vda1 vfat\n/dev/vda2 ntfs\n/dev/vda3 ntfs\n/dev/vda4 BitLocker";
    let mut checked = vec![];
    let mut warnings = vec![];
    check_windows_volumes(listing, Some("/dev/vda3"), &mut warnings, |path| {
        checked.push(path.to_owned());
        Ok(())
    })
    .unwrap();
    assert_eq!(checked, ["/dev/vda2"]);
    assert!(String::from_utf8(warnings).unwrap().contains("BitLocker"));
    assert!(check_windows_volumes(listing, None, &mut vec![], |_| Err("probe missing")).is_err());
    assert!(check_windows_volumes("", None, &mut vec![], |_| Ok(())).is_err());
}
#[test]
fn limits_allocation_to_the_selected_free_region() {
    for unit in [512u64, 4096] {
        let start = (80u64 << 30) / unit;
        let gap = json!({"range":[start,start+(30u64<<30)/unit-1],"unit":unit,"bytes":30u64<<30});
        let mut plan = json!({"confirmed_gap":gap,"allocation_bytes":22u64<<30});
        let result = confirmed_gap(&plan, &Value::Null, gap.clone()).unwrap();
        assert_eq!(
            result["range"],
            json!([start, start + (22u64 << 30) / unit - 1])
        );
        assert_eq!(result["bytes"], 22u64 << 30);
        assert_eq!(
            confirmed_gap(&json!({}), &Value::Null, gap.clone()).unwrap(),
            gap
        );
        for size in [0, (22u64 << 30) + 1, 31u64 << 30] {
            plan["allocation_bytes"] = json!(size);
            assert!(confirmed_gap(&plan, &Value::Null, gap.clone()).is_err());
        }
        plan["allocation_bytes"] = json!(22u64 << 30);
        plan["confirmed_gap"]["range"][0] = json!(start + 1);
        assert!(confirmed_gap(&plan, &Value::Null, gap).is_err());
    }
}

#[test]
fn uses_only_confirmed_ntfs_space() {
    for unit in [512u64, 4096] {
        let first = (80u64 << 30) / unit;
        let size = 24u64 << 30;
        let plan = json!({"shrink":{"part":"/dev/vda3","bytes":size}});
        let table = json!({"sectorsize":unit,"partitions":[{"node":"/dev/vda3","start":2048,"size":first-2048}]});
        let gap = |a: u64, b: u64| json!({"unit":unit,"range":[a,b]});
        let last = first + size / unit - 1;
        let extra = confirmed_gap(&plan, &table, gap(first, last + 1024 * 1024)).unwrap();
        assert_eq!(extra["range"], json!([first, last]));
        assert!(confirmed_gap(&plan, &table, gap(first, last - 1)).is_err());
        assert!(confirmed_gap(&plan, &table, gap(first + 2048, last + 2048)).is_err());
    }
}
#[test]
fn manual_protects_reserved_and_windows() {
    let mut row = json!({"type":"part","parttype":EFI,"size":disk::MIN});
    assert!(validate_linux(&row, false, false).is_err());
    row["parttype"] = json!("E3C9E316-0B5C-4DB8-817D-F92DF00215AE");
    assert!(validate_linux(&row, false, false).is_err());
    row["parttype"] = json!("de94bba4-06d1-4d40-a16a-bfd50179d6ac");
    assert!(validate_linux(&row, false, false).is_err());
    row["parttype"] = json!("0fc63daf-8483-4772-8e79-3d69d8477de4");
    for fs in ["ntfs", "ntfs3", "BitLocker"] {
        row["fstype"] = json!(fs);
        assert!(validate_linux(&row, false, false).is_err());
        assert!(validate_linux(&row, false, true).is_err());
    }
    row["fstype"] = json!("btrfs");
    assert!(validate_linux(&row, false, true).is_ok());
    assert!(validate_linux(&row, true, true).is_err());
    row["fstype"] = json!("ext4");
    row["size"] = json!((2u64 << 30) - 1);
    assert!(validate_linux(&row, true, true).is_err());
    row["size"] = json!(2u64 << 30);
    assert!(validate_linux(&row, true, true).is_ok());
}
#[test]
fn free_space_preserves_shared_efi() {
    for encrypted in [true, false] {
        let p = json!({"mode":"alongside","filesystem":"btrfs","disk":"/dev/nvme0n1","esp":"/dev/nvme0n1p1","encrypt":encrypted});
        let v = create(&p, &mut Targets::default(), true, &mut Vec::new())
            .unwrap()
            .unwrap();
        assert_eq!(v.state["boot"].is_null(), !encrypted);
        assert_eq!(v.state["esp"], p["esp"]);
    }
}
