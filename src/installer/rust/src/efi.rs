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

pub fn verify_entry(esp: &Value, path: &str) -> Result<()> {
    if crate::firmware::runtime_failed() {
        return Err(crate::firmware::IA32_VARIABLE_ERROR);
    }
    let device = probe::info(esp)?;
    let id = device["partuuid"]
        .as_str()
        .ok_or("missing EFI partition UUID")?;
    let entries = inventory::output("efibootmgr", &["-v"]).ok_or("cannot read EFI boot entries")?;
    if !active(&entries, id, path) {
        return Err("no active boot entry for FurrOS on the selected EFI partition");
    }
    Ok(())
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
