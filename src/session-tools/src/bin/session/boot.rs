//! Brief, local comparison between the Live session and the first installed boot.
//! Do not query EFI variables. Some mixed-mode firmware stalls on that operation.
use super::{read_value, token};
use std::fmt::Write;
use std::fs;
use std::path::Path;

fn firmware(root: &Path) -> &'static str {
    let dir = root.join("sys/firmware/efi");
    match read_value(&dir.join("fw_platform_size")).as_str() {
        "32" => "UEFI-32",
        "64" => "UEFI-64",
        _ if dir.is_dir() => "UEFI",
        _ if root.join("sys/firmware").is_dir() => "no-efi-sysfs",
        _ => "unknown",
    }
}

pub(super) fn medium(root: &Path, args: &[&str]) -> &'static str {
    if root.join("run/archiso").is_dir() || root.join("usr/share/furros/ubuntu-live").is_file() {
        "live"
    } else if args.contains(&"systemd.volatile=overlay") {
        "temporary"
    } else if root.join("etc/furros/settings.conf").is_file() {
        "installed"
    } else {
        "unknown"
    }
}

fn pci_id(path: &Path) -> Option<String> {
    let text = read_value(path);
    let id = text.strip_prefix("0x")?;
    (id.len() == 4 && id.bytes().all(|c| c.is_ascii_hexdigit())).then(|| id.to_ascii_lowercase())
}

fn active_driver(device: &Path) -> String {
    match fs::read_link(device.join("driver")) {
        Ok(link) => token(link.file_name().and_then(|v| v.to_str()).unwrap_or("")).to_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && device.is_dir() => "unbound".into(),
        Err(_) => "unknown".into(),
    }
}

fn pci(root: &Path) -> Vec<String> {
    let Ok(devices) = fs::read_dir(root.join("sys/bus/pci/devices")) else {
        return vec!["pci unavailable".into()];
    };
    let mut cards = Vec::new();
    for entry in devices.flatten() {
        let path = entry.path();
        let kind = match read_value(&path.join("class")).get(..4) {
            Some("0x03") => "gpu",
            Some("0x02") => "net",
            _ => continue,
        };
        let (Some(vendor), Some(device)) =
            (pci_id(&path.join("vendor")), pci_id(&path.join("device")))
        else {
            continue;
        };
        cards.push(format!(
            "{kind} {vendor}:{device} driver={}",
            active_driver(&path)
        ));
    }
    cards.sort();
    cards
}

// Only count interfaces attached to a wireless device. A link state is not
// evidence of Internet access. Never print interface names, SSIDs or addresses.
fn wireless(root: &Path) -> Vec<String> {
    let Ok(devices) = fs::read_dir(root.join("sys/class/net")) else {
        return vec!["wifi unavailable".into()];
    };
    let mut links = Vec::new();
    for entry in devices.flatten() {
        let dev = entry.path();
        if !dev.join("phy80211").is_dir() && !dev.join("wireless").is_dir() {
            continue;
        }
        let state = read_value(&dev.join("operstate"));
        let link = match state.as_str() {
            "up" | "down" | "dormant" | "lowerlayerdown" | "notpresent" | "testing" => &state,
            _ => "unknown",
        };
        links.push(format!(
            "wifi driver={} link={link}",
            active_driver(&dev.join("device"))
        ));
    }
    if links.is_empty() {
        links.push("wifi no-interface".into())
    }
    links.sort();
    links
}

pub(super) fn summary(root: &Path, session: &str) -> String {
    let version = read_value(&root.join("usr/share/furros/build-version"));
    let kernel = read_value(&root.join("proc/sys/kernel/osrelease"));
    let cmdline = read_value(&root.join("proc/cmdline"));
    let args: Vec<_> = cmdline.split_ascii_whitespace().collect();
    let session = match session {
        "x11" | "wayland" | "tty" => session,
        _ => "unknown",
    };
    let boot = firmware(root);
    let mut out = format!(
        "FurrOS {} {} kernel={}\nboot {} session={session}",
        token(&version),
        medium(root, &args),
        token(&kernel),
        boot
    );
    // The Live boot service records the firmware failure before logs rotate.
    if boot == "UEFI-32" && root.join("run/furros-ia32-runtime-error").is_file() {
        out.push_str(" efivars=enumeration-failed");
    }
    for flag in ["nomodeset", "furros.live=safe", "systemd.volatile=overlay"] {
        if args.contains(&flag) {
            write!(out, " {flag}").unwrap();
        }
    }
    if args.iter().any(|a| {
        a.strip_prefix("efi=")
            .is_some_and(|s| s.split(',').any(|p| p == "noruntime"))
    }) {
        out.push_str(" efi=noruntime");
    }
    for line in pci(root).into_iter().chain(wireless(root)) {
        write!(out, "\n{line}").unwrap();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn put(root: &Path, path: &str, s: &str) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, s).unwrap()
    }
    fn device(root: &Path, path: &str, class: &str, vendor: &str, id: &str, driver: Option<&str>) {
        let path = root.join("sys/bus/pci/devices").join(path);
        put(&path, "class", class);
        put(&path, "vendor", vendor);
        put(&path, "device", id);
        if let Some(name) = driver {
            symlink(format!("../../drivers/{name}"), path.join("driver")).unwrap()
        }
    }

    #[test]
    fn live_pascal_and_missing_broadcom_interface() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        fs::create_dir_all(root.join("run/archiso")).unwrap();
        fs::create_dir_all(root.join("sys/class/net/lo")).unwrap();
        put(root, "sys/firmware/efi/fw_platform_size", "32\n");
        put(
            root,
            "proc/cmdline",
            "quiet root=UUID=secret efi=debug,noruntime nomodeset furros.live=safe",
        );
        put(root, "usr/share/furros/build-version", "1.0-beta.4.7-rc2");
        put(root, "proc/sys/kernel/osrelease", "7.3.11-arch1-2");
        device(root, "a", "0x030000", "0x10de", "0x1C81", Some("nouveau"));
        device(root, "b", "0x028000", "0x14e4", "0x4365", None);
        device(root, "c", "0x010000", "0x1234", "0x5678", Some("nvme"));
        assert_eq!(summary(root,"tty"),"FurrOS 1.0-beta.4.7-rc2 live kernel=7.3.11-arch1-2\nboot UEFI-32 session=tty nomodeset furros.live=safe efi=noruntime\ngpu 10de:1c81 driver=nouveau\nnet 14e4:4365 driver=unbound\nwifi no-interface");
    }
    #[test]
    fn firmware_warning_only_for_affected_ia32_boot() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let width = "sys/firmware/efi/fw_platform_size";
        put(root, width, "32\n");
        assert!(!summary(root, "x11").contains("efivars="));
        put(root, "run/furros-ia32-runtime-error", "private");
        let s = summary(root, "x11");
        assert!(s.contains("boot UEFI-32 session=x11 efivars=enumeration-failed\n"));
        assert!(!s.contains("private"));
        put(root, width, "64\n");
        assert!(!summary(root, "tty").contains("efivars="));
    }

    #[test]
    fn installed_hybrid_with_usb_wifi() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        put(root, "etc/furros/settings.conf", "HOSTNAME=private");
        put(root, "sys/firmware/efi/fw_platform_size", "64\n");
        put(
            root,
            "proc/cmdline",
            "secret=efi=noruntime efi=noruntime-other",
        );
        let wireless = root.join("sys/class/net/wlx00aabbccddff");
        fs::create_dir_all(wireless.join("phy80211")).unwrap();
        fs::create_dir_all(wireless.join("device")).unwrap();
        put(&wireless, "address", "00:aa:bb:cc:dd:ff");
        put(&wireless, "operstate", "up");
        symlink("../../drivers/rtl8xxxu", wireless.join("device/driver")).unwrap();
        device(root, "b", "0x030200", "0x10de", "0x2503", Some("nvidia"));
        device(root, "a", "0x030000", "0x8086", "0x9a49", Some("i915"));
        assert_eq!(summary(root,"wayland"),"FurrOS unknown installed kernel=unknown\nboot UEFI-64 session=wayland\ngpu 10de:2503 driver=nvidia\ngpu 8086:9a49 driver=i915\nwifi driver=rtl8xxxu link=up");
    }
    #[test]
    fn snapshot_and_partial_sysfs() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        put(
            root,
            "proc/cmdline",
            "systemd.volatile=overlay host=private",
        );
        assert_eq!(summary(root,"private"),"FurrOS unknown temporary kernel=unknown\nboot unknown session=unknown systemd.volatile=overlay\npci unavailable\nwifi unavailable");
        put(root, "usr/share/furros/ubuntu-live", "1");
        put(root, "sys/class/net/wlan-private/wireless/level", "3");
        put(root, "sys/class/net/wlan-private/operstate", "private");
        device(root, "a", "0x030000", "0x1002", "0x68e0", Some("radeon"));
        let report = summary(root, "x11");
        assert!(report.contains("live kernel=unknown"));
        assert!(report.contains("gpu 1002:68e0 driver=radeon"));
        assert!(report.ends_with("wifi driver=unknown link=unknown"));
        assert!(!report.contains("private"));
    }
}
