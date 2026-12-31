use super::{disk, json, strings, Result, Value};
use std::collections::HashSet;

pub(super) fn device(v: &Value) -> Result<&str> {
    let path = v.as_str().ok_or("missing device")?;
    let name = path.strip_prefix("/dev/").ok_or("invalid device")?;
    if name.is_empty()
        || matches!(name, "." | "..")
        // lsblk reports RAM disks as writable disks. Neither those nor
        // loop images and eMMC firmware areas are installation targets.
        || ["zram", "ram", "loop"].iter().any(|prefix| name.starts_with(prefix))
        || (name.starts_with("mmcblk")
            && (name.ends_with("boot0") || name.ends_with("boot1") || name.ends_with("rpmb")))
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err("invalid device");
    }
    Ok(path)
}

pub fn validate(input: &Value) -> Result<Value> {
    let p = &input["plan"];
    let catalog = &input["catalog"];
    if !input["keep_windows"].is_null() {
        super::keep_windows::validate(&input["keep_windows"], p, input["uefi"] == true)?;
    }
    let selected = p["desktop"].as_str().ok_or("missing desktop")?;
    if !strings(&catalog["desktops"])?.contains(&selected) {
        return Err("unknown desktop");
    }
    for flag in ["encrypt", "offline", "autologin", "allow_deferred_download"] {
        if p.get(flag).is_some_and(|v| !v.is_boolean()) {
            return Err("invalid flag");
        }
    }
    for (field, allowed) in [
        ("filesystem", &["ext4", "btrfs"][..]),
        ("swap", &["zram", "file", "none"][..]),
        ("ui_lang", &["ru", "en", "es", "pl", "de"][..]),
    ] {
        if let Some(value) = p.get(field) {
            if !allowed.contains(&value.as_str().ok_or("invalid option type")?) {
                return Err("unsupported installation option");
            }
        }
    }
    if let Some(layouts) = p.get("layouts") {
        let codes = strings(layouts)?;
        let supported = strings(&catalog["keyboards"])?;
        if codes.is_empty() || codes.iter().any(|c| !supported.contains(c)) {
            return Err("invalid keyboard layouts");
        }
    }
    if p.get("swap_size_mb")
        .is_some_and(|size| size.as_u64().unwrap_or(0) == 0)
    {
        return Err("invalid swap size");
    }
    let manual = p["mode"] == "manual";
    if let Some(size) = p.get("allocation_bytes") {
        if p["mode"] != "alongside"
            || !p["shrink"].is_null()
            || !size
                .as_u64()
                .is_some_and(|n| n >= disk::MIN && n % (1 << 20) == 0)
        {
            return Err("invalid free space allocation");
        }
    }
    let encrypted = p["encrypt"] == true;
    let mut targets = Vec::new();
    match p["mode"].as_str() {
        Some("whole") => targets.push(device(&p["disk"])?),
        Some("alongside") => {
            targets.extend([device(&p["disk"])?, device(&p["esp"])?]);
            if !p["shrink"].is_null() {
                targets.push(device(&p["shrink"]["part"])?);
                if p["shrink"]["bytes"].as_u64().unwrap_or(0) < disk::MIN {
                    return Err("invalid shrink request");
                }
            }
        }
        Some("manual") => {
            targets.push(device(&p["root_part"])?);
            if encrypted {
                targets.push(device(&p["boot_part"])?);
                if strings(&p["manual_luks_format"])? != targets {
                    return Err("format confirmation required");
                }
            }
            targets.push(device(&p["esp"])?);
        }
        _ => return Err("invalid installation mode"),
    }
    if targets.iter().collect::<HashSet<_>>().len() != targets.len() {
        return Err("device selected twice");
    }
    if (manual || p["mode"] == "alongside") && input["uefi"] == false {
        return Err("UEFI required");
    }
    let kernel = match p.get("kernel") {
        None => "linux",
        Some(k) if k == "linux-furros" => "linux",
        Some(k) => k.as_str().ok_or("invalid kernel")?,
    };
    if !strings(&catalog["kernels"])?.contains(&kernel) {
        return Err("unknown kernel");
    }
    let offline = p["offline"] == true;
    for key in ["apps", "live_apps"] {
        if let Some(items) = p.get(key) {
            let choices = strings(items)?;
            if choices.contains(&"snapshots") && p["filesystem"] != "btrfs" {
                return Err("Snapper snapshots require a Btrfs root");
            }
            let valid = strings(&catalog[key])?;
            if !choices.is_empty()
                && ((key == "live_apps") != offline || choices.iter().any(|id| !valid.contains(id)))
            {
                return Err("invalid application selection");
            }
        }
    }
    if offline && p["desktop"] != catalog["offline_desktop"] {
        return Err("incompatible offline profile");
    }
    Ok(json!({"kernel":kernel,"targets":targets}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_snapshots_on_ext4_before_changing_the_disk() {
        for offline in [true, false] {
            let key = if offline { "live_apps" } else { "apps" };
            let mut input = json!({
                "plan":{"mode":"whole","disk":"/dev/vda","desktop":"xfce","offline":offline},
                "catalog":{"desktops":["xfce"],"offline_desktop":"xfce","kernels":["linux"],
                           "apps":["snapshots"],"live_apps":["snapshots"]}
            });
            input["plan"][key] = json!(["snapshots"]);
            input["plan"]["filesystem"] = json!("ext4");
            assert_eq!(
                validate(&input).unwrap_err(),
                "Snapper snapshots require a Btrfs root"
            );
            input["plan"]["filesystem"] = json!("btrfs");
            validate(&input).unwrap();
            input["plan"][key] = json!([]);
            input["plan"]["filesystem"] = json!("ext4");
            validate(&input).unwrap();
        }
    }

    #[test]
    fn refuses_ephemeral_and_firmware_devices_even_in_supplied_plans() {
        for path in [
            "/dev/zram0",
            "/dev/zram127p1",
            "/dev/ram1",
            "/dev/loop10p2",
            "/dev/mmcblk0boot0",
            "/dev/mmcblk10boot1",
            "/dev/mmcblk0rpmb",
        ] {
            assert!(device(&json!(path)).is_err(), "{path}");
        }
        for path in [
            "/dev/vda",
            "/dev/sdaa",
            "/dev/nvme0n1p2",
            "/dev/mmcblk0",
            "/dev/mmcblk1p3",
        ] {
            assert_eq!(device(&json!(path)), Ok(path));
        }
    }
}
