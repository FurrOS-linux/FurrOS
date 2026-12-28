//! Install the boot menu only after revalidating the target, its mounted
//! firmware partition and the original Windows-hosted Live source.
use crate::{boot, json, Result, Value};
#[cfg(any(test, target_os = "linux"))]
fn snapshot_path(output: &str) -> Result<String> {
    let n = output.trim();
    if n.starts_with('0') || !n.bytes().all(|b| b.is_ascii_digit()) || n.parse::<u32>().is_err() {
        return Err("invalid Snapper snapshot number");
    }
    Ok(format!("/.snapshots/{n}/snapshot"))
}

#[test]
fn accepts_only_a_single_positive_snapshot_id() {
    assert_eq!(snapshot_path("12\n").unwrap(), "/.snapshots/12/snapshot");
    for invalid in ["", "0", "01", "-1", "3\n4", "1/../../home", "99999999999999"] {
        assert!(snapshot_path(invalid).is_err());
    }
}

fn nested(p: &Value) -> bool {
    p["mode"] != "whole" || (p["filesystem"] == "btrfs" && p["encrypt"] != true)
}
fn supports_menu(p: &Value) -> bool {
    p["mode"] == "whole" || (p["filesystem"] == "btrfs" && p["encrypt"] != true)
}
fn bios_command<'a>(menu: bool, disk: &'a str, dir: &'a str) -> Vec<&'a str> {
    if menu {
        vec!["furrboot-install", "--bios", disk, "--esp", dir]
    } else {
        vec!["grub-install", "--target=i386-pc", disk]
    }
}
fn same_parent(root: &Value, esp: &Value) -> bool {
    root["pkname"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && esp["pkname"] == s)
}
fn recipe(
    p: &Value,
    uuid: &str,
    uefi: bool,
    protected: bool,
    fallback: bool,
    windows: Option<String>,
) -> Result<Value> {
    boot::config(
        &json!({"uuid":uuid,"kernel":p["kernel"].as_str().unwrap_or("linux"),"encrypt":p["encrypt"]==true,
        "shared":p["mode"]!="whole","inside":nested(p),"uefi":uefi,"keep_windows":protected,
        "swap":p.get("swap").unwrap_or(&json!("zram")),"fallback_exists":fallback,"windows_efi_uuid":windows}),
    )
}
#[cfg(not(target_os = "linux"))]
pub fn install(
    _: &Value,
    _: &crate::volumes::Volumes,
    _: &crate::identity::Targets,
    _: bool,
    _: &mut impl std::io::Write,
) -> Result<bool> {
    Err("Linux required")
}

#[cfg(target_os = "linux")]
pub fn install(
    p: &Value,
    vol: &crate::volumes::Volumes,
    targets: &crate::identity::Targets,
    snapshots: bool,
    report: &mut impl std::io::Write,
) -> Result<bool> {
    use crate::{
        bootstrap::capture,
        defaults, keep_windows, probe, strings,
        transaction::{self, ROOT},
    };
    use std::{fs, path::Path};
    let root = Path::new(ROOT);
    let state = &vol.state;
    let esp = state["esp"].as_str().ok_or("missing EFI partition")?;
    let firmware = root.join(if nested(p) { "boot/efi" } else { "boot" });
    let uefi = Path::new("/sys/firmware/efi").is_dir();
    let protected = vol.protected.is_some();
    let check = || -> Result<()> {
        transaction::check_mount(state)?;
        transaction::check_device_mount(&firmware, Some(esp))?;
        if let Some(device) = state["boot"].as_str() {
            transaction::check_device_mount(&root.join("boot"), Some(device))?;
        }
        if keep_windows::detect()? != vol.protected {
            return Err("Windows source changed before boot configuration");
        }
        // Formatting a manually selected filesystem must preserve its PARTUUID.
        targets.verify()
    };
    check()?;
    let uuid = |path: &str| {
        capture("/usr/bin/blkid", &["-s", "UUID", "-o", "value", path]).map(|s| s.trim().to_owned())
    };
    let windows = if protected
        && firmware
            .join("EFI/Microsoft/Boot/bootmgfw.efi")
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        Some(uuid(esp)?)
    } else {
        None
    };
    // FAT lookup is case insensitive. Treat any error except ENOENT as occupied.
    let fallback = !matches!(
        firmware.join("EFI/BOOT/BOOTX64.EFI").try_exists(),
        Ok(false)
    );
    let raw = state["root"].as_str().ok_or("unknown physical root")?;
    let cfg = recipe(p, &uuid(raw)?, uefi, protected, fallback, windows)?;
    let dir = cfg["directory"].as_str().ok_or("missing EFI directory")?;
    let en = p["ui_lang"] == "en";
    let _ = writeln!(
        report,
        "@@S boot\n@@P 92.0 {}",
        if en {
            "Installing the boot menu"
        } else {
            "Устанавливаю загрузчик"
        }
    );
    let chroot = |args: &[&str]| capture("/usr/bin/arch-chroot", &[&[ROOT][..], args].concat());
    fs::create_dir_all(root.join("boot/grub/themes"))
        .map_err(|_| "cannot create GRUB theme directory")?;
    capture(
        "/usr/bin/cp",
        &[
            "-r",
            "/mnt/furros/usr/share/grub/themes/furros",
            "/mnt/furros/boot/grub/themes",
        ],
    )?;
    for (field, path, mode) in [
        ("defaults", "etc/default/grub", None),
        ("windows_menu", "etc/grub.d/30_furros_windows", Some(0o755)),
        ("cmdline", "etc/kernel/cmdline", None),
    ] {
        if let Some(text) = cfg[field].as_str() {
            defaults::write_file(root, path, text.as_bytes(), mode)
                .map_err(|_| "cannot write boot configuration")?;
        }
    }
    for entry in cfg["efi"].as_array().ok_or("missing EFI actions")? {
        check()?;
        let args = strings(entry)?;
        if let Err(e) = chroot(&args) {
            if !args.contains(&"--removable") {
                return Err(e);
            }
            let _ = writeln!(report, "@@W GRUB EFI/BOOT/BOOTX64.EFI: {e}");
        }
    }
    let have_menu = root.join("usr/bin/furrboot-install").is_file();
    let limine = !uefi && have_menu;
    let selected = p["kernel"].as_str().unwrap_or("linux");
    let generate = || {
        chroot(&["grub-mkconfig", "-o", "/boot/grub/grub.cfg"])?;
        let menu = fs::read_to_string(root.join("boot/grub/grub.cfg"))
            .map_err(|_| "cannot read GRUB configuration")?;
        validate_kernels(&menu, selected, false)
    };
    if !uefi {
        check()?;
        let disk = crate::plan::device(&p["disk"])?;
        chroot(&bios_command(limine, disk, dir))?;
    }
    if !limine {
        for script in ["11_furros_safe_graphics", "45_furros_power"] {
            let path = root.join("etc/grub.d").join(script);
            if path.is_file() {
                capture(
                    "/usr/bin/chmod",
                    &["755", path.to_str().ok_or("invalid GRUB script")?],
                )?;
            }
        }
        generate()?;
    }
    if snapshots && p["filesystem"] == "btrfs" {
        let number = chroot(&[
            "snapper",
            "--no-dbus",
            "-c",
            "root",
            "create",
            "--print-number",
            "-c",
            "number",
            "--userdata",
            "important=yes",
            "-d",
            "FurrOS: fresh install",
        ])?;
        let path = snapshot_path(&number)?;
        chroot(&["btrfs", "subvolume", "show", &path])
            .map_err(|_| "Snapper did not create a Btrfs subvolume for the initial snapshot")?;
        if !limine {
            generate()?;
        }
    }
    check()?;
    if limine {
        chroot(&["furrboot-update", "--boot", dir])?;
        let menu = fs::read_to_string(firmware.join("limine/limine.conf"))
            .map_err(|_| "cannot read Limine configuration")?;
        validate_kernels(&menu, selected, true)?;
    } else if uefi
        && !protected
        && have_menu
        && supports_menu(p)
        && (p["mode"] != "manual"
            || same_parent(&probe::info(&p["root_part"])?, &probe::info(&p["esp"])?))
    {
        let _ = writeln!(report, "@@P 96.0 FurrBoot");
        if let Err(e) = crate::furrboot::install(
            &json!({"target":state["target"],"esp":esp,"nested":nested(p),
            "kernel":p["kernel"].as_str().unwrap_or("linux"),"dry_run":false}),
        ) {
            let _ = writeln!(report, "@@W FurrBoot: {e}. GRUB remains available.");
        }
    }
    check()?;
    Ok(!limine)
}
#[test]
fn firmware_layout_and_driver_rules() {
    for mode in ["whole", "alongside", "manual"] {
        for fs in ["btrfs", "ext4"] {
            for encrypted in [true, false] {
                let p = json!({"mode":mode,"filesystem":fs,"encrypt":encrypted});
                let cfg = recipe(&p, "DRYRUN", true, false, true, None).unwrap();
                assert_eq!(
                    cfg["directory"] == "/boot/efi",
                    mode != "whole" || (fs == "btrfs" && !encrypted)
                );
                assert_eq!(
                    supports_menu(&p),
                    mode == "whole" || (fs == "btrfs" && !encrypted)
                );
                if mode != "whole" {
                    assert_eq!(cfg["efi"].as_array().unwrap().len(), 1)
                }
            }
        }
    }
}

#[test]
fn menu_needs_confirmed_parent_on_manual_install() {
    let root = json!({"pkname":"vda"});
    assert!(same_parent(&root, &root));
    assert!(!same_parent(&root, &json!({"pkname":"vdb"})));
    assert!(!same_parent(&json!({}), &json!({})));
    assert_eq!(
        bios_command(true, "/dev/vda", "/boot"),
        ["furrboot-install", "--bios", "/dev/vda", "--esp", "/boot"]
    );
    assert_eq!(
        bios_command(false, "/dev/vda", "/boot"),
        ["grub-install", "--target=i386-pc", "/dev/vda"]
    );
}

// Check the generated menu, not just the input to grub-mkconfig or furrboot-update.
// The first Linux entry must use the chosen image and its matching initramfs.
#[cfg(any(test, target_os = "linux"))]
fn validate_kernels(menu: &str, selected: &str, limine: bool) -> Result<()> {
    use crate::kernels::ALL;
    let mut pending = None;
    let mut found = std::collections::BTreeSet::new();
    for line in menu.lines() {
        let mut words = line.split_whitespace();
        let Some(key) = words.next() else { continue };
        if (limine && key == "path:") || (!limine && matches!(key, "linux" | "linuxefi")) {
            if found.is_empty() && pending.is_some() {
                return Err("missing initramfs at top of boot menu");
            }
            let path = words.next().unwrap_or_default();
            pending = ALL.into_iter().find_map(|k| {
                if limine && path == format!("boot():/furrboot/kernels/{k}/vmlinuz") {
                    return Some((k, format!("boot():/furrboot/kernels/{k}/initramfs.img")));
                }
                let prefix = path.strip_suffix(&format!("/vmlinuz-{k}"))?;
                Some((k, format!("{prefix}/initramfs-{k}.img")))
            });
            if found.is_empty() && pending.as_ref().map(|(k, _)| *k) != Some(selected) {
                return Err("wrong kernel at top of boot menu");
            }
        } else if (limine && key == "module_path:")
            || (!limine && matches!(key, "initrd" | "initrdefi"))
        {
            let Some((k, initrd)) = pending.take() else {
                continue;
            };
            if words.any(|path| path == initrd) {
                found.insert(k);
            } else if found.is_empty() {
                return Err("wrong initramfs at top of boot menu");
            }
        } else if key == "}" || (limine && key.starts_with('/')) {
            if found.is_empty() && pending.is_some() {
                return Err("missing initramfs at top of boot menu");
            }
            pending = None;
        }
    }
    if found.len() != ALL.len() {
        return Err("incomplete kernel selection in boot menu");
    }
    Ok(())
}

#[test]
fn grub_and_limine_require_each_kernel_and_its_own_initramfs() {
    for selected in crate::kernels::ALL {
        let order = std::iter::once(selected)
            .chain(crate::kernels::ALL.into_iter().filter(|k| *k != selected));
        let mut grub = String::new();
        let mut limine = String::new();
        for kernel in order {
            grub += &format!("\tlinux /@/boot/vmlinuz-{kernel} root=/dev/sda2\n\tinitrd /amd-ucode.img /@/boot/initramfs-{kernel}.img\n");
            limine += &format!("/FurrOS\n  path: boot():/furrboot/kernels/{kernel}/vmlinuz\n  module_path: boot():/furrboot/kernels/{kernel}/initramfs.img\n");
        }
        let incomplete = format!("linux /@/boot/vmlinuz-{selected} root=/dev/sda2\n{grub}");
        assert!(validate_kernels(&incomplete, selected, false).is_err());
        let mismatched = grub.replacen("/@/boot/initramfs-", "/@old/boot/initramfs-", 1);
        assert!(validate_kernels(&mismatched, selected, false).is_err());
        for (text, bios) in [(grub, false), (limine, true)] {
            validate_kernels(&text, selected, bios).unwrap();
            assert!(validate_kernels(&text.replace("linux-lts", "linux"), selected, bios).is_err());
            assert!(
                validate_kernels(&text.replacen("initramfs", "wrong", 1), selected, bios).is_err()
            );
            for other in crate::kernels::ALL {
                if other != selected {
                    assert!(validate_kernels(&text, other, bios).is_err());
                }
            }
        }
    }
}
