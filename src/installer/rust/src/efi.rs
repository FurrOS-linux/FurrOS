//! Match the loader and the ESP, not its translated or user-defined label.
//! efibootmgr prints both HD(...)/File(\EFI\...) and HD(...)/\EFI\... forms.
use crate::{inventory, probe, Result, Value};

fn matches_path(entry: &str, partuuid: &str, path: &str) -> bool {
    if partuuid.is_empty() || path.is_empty() {
        return false;
    }
    let lower = entry.to_ascii_lowercase();
    let Some((device, file)) = lower
        .split_once("hd(")
        .and_then(|(_, hd)| hd.split_once(")/"))
    else {
        return false;
    };
    let mut fields = device.split(',');
    if fields.nth(1) != Some("gpt")
        || !fields
            .next()
            .is_some_and(|id| id.eq_ignore_ascii_case(partuuid))
    {
        return false;
    }
    let loader = file
        .strip_prefix("file(")
        .and_then(|value| value.split_once(')').map(|(name, _)| name))
        .or_else(|| file.split_ascii_whitespace().next());
    loader.is_some_and(|name| name.eq_ignore_ascii_case(path))
}

pub fn windows(entries: &str, partuuid: &str) -> bool {
    entries.lines().any(|entry| {
        entry.starts_with("Boot")
            && matches_path(entry, partuuid, r"\EFI\Microsoft\Boot\bootmgfw.efi")
    })
}

fn active(entries: &str, partuuid: &str, path: &str) -> bool {
    let Some(order) = entries
        .lines()
        .find_map(|line| line.strip_prefix("BootOrder:"))
    else {
        return false;
    };
    entries.lines().any(|line| {
        let Some((id, entry)) = line.strip_prefix("Boot").and_then(|s| s.split_once('*')) else {
            return false;
        };
        id.len() == 4
            && id.bytes().all(|c| c.is_ascii_hexdigit())
            && order.split(',').any(|n| n.trim().eq_ignore_ascii_case(id))
            && matches_path(entry, partuuid, path)
    })
}

const NO_ENTRY: &str = "no active boot entry for FurrOS on the selected EFI partition";

fn read_entries() -> Result<String> {
    if crate::firmware::runtime_failed() {
        return Err(crate::firmware::IA32_VARIABLE_ERROR);
    }
    inventory::output("efibootmgr", &["-v"]).ok_or("cannot read EFI boot entries")
}

pub fn verify_entry(esp: &Value, path: &str) -> Result<()> {
    let device = probe::info(esp)?;
    let id = device["partuuid"]
        .as_str()
        .ok_or("missing EFI partition UUID")?;
    if !active(&read_entries()?, id, path) {
        return Err(NO_ENTRY);
    }
    Ok(())
}

// Some grub-install versions reuse a matching label/path on a *different*
// disk after a reinstall. Never delete or retarget that other disk's entry.
#[cfg(any(test, target_os = "linux"))]
fn needs_registration(entries: &str, id: &str, path: &str) -> Result<bool> {
    if active(entries, id, path) {
        return Ok(false);
    }
    // Do not keep duplicating an existing entry hidden by firmware policy.
    if !crate::keep_windows::guid(id)
        || !entries.lines().any(|entry| entry.starts_with("BootOrder:"))
        || entries
            .lines()
            .any(|entry| entry.starts_with("Boot") && matches_path(entry, id, path))
    {
        return Err(NO_ENTRY);
    }
    Ok(true)
}

#[cfg(any(test, target_os = "linux"))]
fn registration_args(row: &Value, number: &str, loader: &str) -> Result<Vec<String>> {
    const ESP: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
    if row["type"] != "part"
        || !(row["ro"] == false || row["ro"] == 0)
        || !row["parttype"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(ESP))
        || !matches!(loader, r"\EFI\FurrOS\grubia32.efi" | r"\EFI\FurrOS\grubx64.efi")
    {
        return Err("invalid EFI partition");
    }
    let parent = format!(
        "/dev/{}",
        row["pkname"].as_str().ok_or("missing disk name")?
    );
    crate::plan::device(&Value::String(parent.clone()))?;
    let partition = number
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("missing partition number")?
        .to_string();
    Ok(["-q", "-c", "-d", &parent, "-p", &partition, "-L", "FurrOS", "-l", loader]
        .into_iter()
        .map(str::to_owned)
        .collect())
}

#[cfg(target_os = "linux")]
pub fn ensure_shared_grub(esp: &Value, path: &str, check: impl Fn() -> Result<()>) -> Result<()> {
    let device = crate::plan::device(esp)?;
    let row = probe::info(esp)?;
    let id = row["partuuid"]
        .as_str()
        .ok_or("missing EFI partition UUID")?;
    if !needs_registration(&read_entries()?, id, path)? {
        return Ok(());
    }
    // The ESP can be on a different drive from root. Use its kernel
    // parent and partition number, not the install disk or a suffix guess.
    let number = std::fs::read_to_string(format!("/sys/class/block/{}/partition", &device[5..]))
        .map_err(|_| "missing partition number")?;
    let args = registration_args(&row, &number, path)?;
    let refs: Vec<_> = args.iter().map(String::as_str).collect();
    check()?;
    crate::bootstrap::capture("/usr/bin/efibootmgr", &refs)
        .map_err(|_| "cannot register the shared EFI boot entry")?;
    check()?;
    verify_entry(esp, path)
}

#[test]
fn reinstall_needs_a_grub_entry_on_this_esp_even_when_furrboot_is_active() {
    let old = "2cfb3d68-b78f-4f87-b1f7-81acb9db0100";
    let current = "595be131-4922-443d-b5ef-c0281e1ed4bc";
    let path = r"\EFI\FurrOS\grubx64.efi";
    let stale = format!(
        "BootOrder: 0003,0002,0001,0000,0006\n\
         Boot0001* FurrOS\tHD(1,GPT,{old},0x800,0x32000)/{path}\n\
         Boot0002* FurrBoot\tHD(1,GPT,{old},0x800,0x32000)/\\EFI\\FurrOS\\furrboot.efi\n\
         Boot0003* FurrBoot\tHD(1,GPT,{current},0x800,0x32000)/\\EFI\\FurrOS\\furrboot.efi"
    );
    assert_eq!(needs_registration(&stale, current, path), Ok(true));
    assert_eq!(needs_registration(&stale, old, path), Ok(false));
    let fixed = format!(
        "{stale}\nBoot0004* FurrOS\tHD(1,GPT,{current},0x800,0x32000)/File({path})"
    );
    // Not in BootOrder. Fail without filling NVRAM with duplicate records.
    assert!(needs_registration(&fixed, current, path).is_err());
    let fixed = fixed.replace("0003,0002", "0003,0004,0002");
    assert_eq!(needs_registration(&fixed, current, path), Ok(false));
    assert!(needs_registration(&fixed.replace("0004*", "0004 "), current, path).is_err());
    assert!(needs_registration("", current, path).is_err());
    assert!(needs_registration(&stale, "broken", path).is_err());
}

#[test]
fn grub_repair_only_registers_the_selected_writable_esp() {
    let mut device = crate::json!({
        "type":"part", "parttype":"C12A7328-F81F-11D2-BA4B-00A0C93EC93B",
        "ro":false, "pkname":"nvme1n1"
    });
    for path in [r"\EFI\FurrOS\grubx64.efi", r"\EFI\FurrOS\grubia32.efi"] {
        assert_eq!(
            registration_args(&device, "12\n", path).unwrap(),
            ["-q", "-c", "-d", "/dev/nvme1n1", "-p", "12", "-L", "FurrOS", "-l", path]
        );
    }
    let path = r"\EFI\FurrOS\grubx64.efi";
    for number in ["", "0", "1\n2", "1 -B", "-1"] {
        assert!(registration_args(&device, number, path).is_err());
    }
    assert!(registration_args(&device, "1", r"\EFI\Microsoft\Boot\bootmgfw.efi").is_err());
    for (field, value) in [("pkname", "../sda"), ("parttype", "ntfs"), ("type", "disk")] {
        let mut bad = device.clone();
        bad[field] = Value::from(value);
        assert!(registration_args(&bad, "1", path).is_err());
    }
    device["ro"] = Value::from(true);
    assert!(registration_args(&device, "1", path).is_err());
}

#[test]
fn shared_loader_must_be_active_in_boot_order_on_the_selected_esp() {
    let id = "198129d7-0801-41b4-8828-c200b3a67406";
    for path in [
        r"\EFI\FurrOS\grubia32.efi",
        r"\EFI\FurrOS\grubx64.efi",
        r"\EFI\FurrOS\furrboot.efi",
    ] {
        let hd = format!("HD(1,GPT,{id},0x800,0x32000)");
        let raw = format!("BootOrder: 00ab,0003\nBoot00AB* OS\t{hd}/{path}");
        let wrapped =
            format!("BootOrder: 0003,00ab\nBoot00AB* OS Pci(0x1,0x0)/{hd}/File({path})\t0000");
        for text in [raw, wrapped] {
            assert!(active(&text, &id.to_uppercase(), &path.to_uppercase()));
            for bad in [
                text.replace("AB*", "AB "),
                text.replace("00ab", "0004"),
                text.replace(id, "198129d7"),
                text.replace(".efi", ".efi.old"),
                text.replace("GPT", "MBR"),
                text.replace("BootOrder", "BootNext"),
            ] {
                assert!(!active(&bad, id, path));
            }
        }
    }
}
