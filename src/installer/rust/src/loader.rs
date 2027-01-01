//! Install the boot menu only after revalidating the target, its mounted
//! firmware partition and the original Windows-hosted Live source.
use crate::{boot, firmware::Firmware, json, Result, Value};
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
    for invalid in [
        "",
        "0",
        "01",
        "-1",
        "3\n4",
        "1/../../home",
        "99999999999999",
    ] {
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
fn fallback_file(platform: Firmware) -> &'static str {
    match platform {
        Firmware::Ia32 => "EFI/BOOT/BOOTIA32.EFI",
        _ => "EFI/BOOT/BOOTX64.EFI",
    }
}
fn recipe(
    p: &Value,
    uuid: &str,
    platform: Firmware,
    protected: bool,
    fallback: bool,
    windows: Option<String>,
) -> Result<Value> {
    boot::config(
        &json!({"uuid":uuid,"kernel":p["kernel"].as_str().unwrap_or("linux"),"encrypt":p["encrypt"]==true,
        "shared":p["mode"]!="whole","inside":nested(p),"uefi":platform!=Firmware::Bios,
        "efi_bits":if platform==Firmware::Ia32 {32} else {64},"keep_windows":protected,
        "swap":p.get("swap").unwrap_or(&json!("zram")),"fallback_exists":fallback,"windows_efi_uuid":windows}),
    )
}
#[cfg(any(test, target_os = "linux"))]
fn install_efi(
    cfg: &Value,
    platform: Firmware,
    dedicated: bool,
    check: impl Fn() -> Result<()>,
    run: impl Fn(&[&str]) -> Result<String>,
    report: &mut impl std::io::Write,
) -> Result<()> {
    let (kind, file) = match platform {
        Firmware::Ia32 => ("--is-i386-efi", "EFI/FurrOS/grubia32.efi"),
        Firmware::X64 => ("--is-x86_64-efi", "EFI/FurrOS/grubx64.efi"),
        Firmware::Bios => return Ok(()),
    };
    let dir = cfg["directory"].as_str().ok_or("missing EFI directory")?;
    let commands = cfg["efi"].as_array().ok_or("missing EFI actions")?;
    let mut primary = crate::strings(commands.first().ok_or("missing EFI action")?)?;
    let fallback = commands.get(1).map(crate::strings).transpose()?;
    let removable = fallback_file(platform);
    let verify = |path: &str| {
        run(&["grub-file", kind, &format!("{dir}/{path}")])
            .map(|_| ())
            .map_err(|_| "missing or incompatible EFI boot file")
    };

    check()?;
    let nvram_failed = if let Err(error) = run(&primary) {
        // A shared ESP may already have another OS at the removable path.
        if !dedicated {
            return Err("cannot register the shared EFI boot entry");
        }
        if fallback.is_none() {
            return Err(error);
        }
        check()?;
        primary.push("--no-nvram");
        run(&primary)?;
        true
    } else {
        false
    };
    verify(file)?;
    if let Some(args) = fallback {
        check()?;
        let result = run(&args).and_then(|_| verify(removable));
        if dedicated {
            result?;
        } else if let Err(e) = result {
            let _ = writeln!(report, "@@W GRUB {removable}: {e}");
        }
        if nvram_failed {
            let _ = writeln!(
                report,
                "@@W GRUB: could not register the firmware entry. Use {removable} on the installation disk."
            );
        }
    }
    Ok(())
}

#[test]
fn validate_the_actual_grub_image_for_both_firmware_widths() {
    for (platform, flag, primary, fallback) in [
        (
            Firmware::Ia32,
            "--is-i386-efi",
            "grubia32.efi",
            "BOOTIA32.EFI",
        ),
        (
            Firmware::X64,
            "--is-x86_64-efi",
            "grubx64.efi",
            "BOOTX64.EFI",
        ),
    ] {
        let p = json!({"mode":"whole","filesystem":"btrfs"});
        let cfg = recipe(&p, "DRYRUN", platform, false, false, None).unwrap();
        let checked = std::cell::RefCell::new(Vec::new());
        let run = |args: &[&str]| {
            if args[0] == "grub-file" {
                assert_eq!(args[1], flag);
                checked.borrow_mut().push(args[2].to_owned());
            }
            Ok(String::new())
        };
        install_efi(&cfg, platform, true, || Ok(()), run, &mut Vec::new()).unwrap();
        assert_eq!(
            *checked.borrow(),
            [
                format!("/boot/efi/EFI/FurrOS/{primary}"),
                format!("/boot/efi/EFI/BOOT/{fallback}")
            ]
        );
        let wrong_arch = |args: &[&str]| {
            if args[0] == "grub-file" {
                Err("wrong machine type")
            } else {
                Ok(String::new())
            }
        };
        assert!(install_efi(&cfg, platform, true, || Ok(()), wrong_arch, &mut Vec::new()).is_err());
    }
}

#[test]
fn no_nvram_retry_requires_a_verified_fallback_on_a_dedicated_esp() {
    let platform = Firmware::Ia32;
    for (dedicated, fail_secondary, pass) in [
        (false, false, false),
        (true, false, true),
        (true, true, false),
    ] {
        let mode = if dedicated { "whole" } else { "manual" };
        let p = json!({"mode":mode,"filesystem":"ext4"});
        let cfg = recipe(&p, "DRYRUN", platform, false, true, None).unwrap();
        let retried = std::cell::Cell::new(false);
        let run = |args: &[&str]| {
            if args.contains(&"--bootloader-id=FurrOS") {
                if !args.contains(&"--no-nvram") {
                    return Err("unavailable firmware variables");
                }
                retried.set(true);
            }
            if fail_secondary && args[0] == "grub-file" && args[2].ends_with("BOOTIA32.EFI") {
                return Err("missing file");
            }
            Ok(String::new())
        };
        let mut report = Vec::new();
        let result = install_efi(&cfg, platform, dedicated, || Ok(()), run, &mut report);
        assert_eq!(retried.get(), dedicated);
        assert_eq!(result.is_ok(), pass);
        assert_eq!(
            String::from_utf8(report).unwrap().contains("BOOTIA32.EFI"),
            pass
        );
    }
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
        defaults, keep_windows, probe,
        transaction::{self, ROOT},
    };
    use std::{fs, path::Path};
    let root = Path::new(ROOT);
    let state = &vol.state;
    let esp = state["esp"].as_str().ok_or("missing EFI partition")?;
    let firmware = root.join(if nested(p) { "boot/efi" } else { "boot" });
    let platform = crate::firmware::for_install()?;
    if p["mode"] != "whole" {
        platform.require_shared()?;
    }
    let uefi = platform != Firmware::Bios;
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
    let fallback_path = fallback_file(platform);
    let fallback = !matches!(firmware.join(fallback_path).try_exists(), Ok(false));
    let raw = state["root"].as_str().ok_or("unknown physical root")?;
    let cfg = recipe(p, &uuid(raw)?, platform, protected, fallback, windows)?;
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
    install_efi(&cfg, platform, p["mode"] == "whole", check, chroot, report)?;
    let have_menu = root.join("usr/bin/furrboot-install").is_file();
    let limine = !uefi && have_menu;
    let selected = p["kernel"].as_str().unwrap_or("linux");
    let mut menu = String::new();
    let generate = || {
        chroot(&["grub-mkconfig", "-o", "/boot/grub/grub.cfg"])?;
        let menu = fs::read_to_string(root.join("boot/grub/grub.cfg"))
            .map_err(|_| "cannot read GRUB configuration")?;
        validate_kernels(&menu, selected, false)?;
        Ok::<String, &'static str>(menu)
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
        menu = generate()?;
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
            menu = generate()?;
        }
    }
    check()?;
    // Verify the actual GRUB backup on shared disks before registering
    // FurrBoot, so the primary menu still gets the first boot slot.
    let shared_grub = match (p["mode"] == "whole", platform) {
        (true, _) => None,
        (false, Firmware::Ia32) => Some(r"\EFI\FurrOS\grubia32.efi"),
        (false, Firmware::X64) => Some(r"\EFI\FurrOS\grubx64.efi"),
        (false, Firmware::Bios) => return Err("UEFI is required for shared installs"),
    };
    if let Some(path) = shared_grub {
        crate::efi::ensure_shared_grub(&state["esp"], path, check)?;
    }
    if limine {
        chroot(&["furrboot-update", "--boot", dir])?;
        let menu = fs::read_to_string(firmware.join("limine/limine.conf"))
            .map_err(|_| "cannot read Limine configuration")?;
        validate_kernels(&menu, selected, true)?;
    } else if platform == Firmware::X64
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
    if platform == Firmware::Ia32 {
        let entry = ia32_recovery(&menu, selected);
        let mut preferred = false;
        if let Some(id) = entry {
            let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
            if prefer_ia32(platform, p["mode"] == "whole" && !protected, &cmdline) {
                let base = cfg["defaults"].as_str().ok_or("missing GRUB defaults")?;
                preferred = activate_ia32(base, id, selected, |settings| {
                    check()?;
                    defaults::write_file(root, "etc/default/grub", settings.as_bytes(), None)
                        .map_err(|_| "cannot write GRUB defaults")?;
                    generate()
                })?;
            }
        }
        let tip = if preferred {
            "GRUB: 32-bit UEFI compatibility selected by default (efi=noruntime)."
        } else if entry.is_some() {
            "GRUB: if startup stalls, select 32-bit UEFI compatibility (efi=noruntime)."
        } else {
            "GRUB: 32-bit UEFI compatibility entry not confirmed. If startup stalls, try efi=noruntime."
        };
        let _ = writeln!(report, "@@W {tip}");
    }
    if let Some(path) = shared_grub {
        crate::efi::verify_entry(&state["esp"], path)?;
    }
    Ok(!limine)
}
#[test]
fn ia32_grub_is_used_for_both_paths_and_preserves_a_shared_fallback() {
    assert_eq!(fallback_file(Firmware::Ia32), "EFI/BOOT/BOOTIA32.EFI");
    assert_eq!(fallback_file(Firmware::X64), "EFI/BOOT/BOOTX64.EFI");
    for (mode, keep, occupied, count) in [
        ("whole", false, false, 2),
        ("manual", false, true, 1),
        ("alongside", true, false, 1),
        ("manual", false, false, 2),
    ] {
        let p = json!({"mode":mode, "filesystem":"btrfs"});
        let cfg = recipe(&p, "DRYRUN", Firmware::Ia32, keep, occupied, None).unwrap();
        let commands = cfg["efi"].as_array().unwrap();
        assert_eq!(commands.len(), count);
        for command in commands {
            assert_eq!(command[1], "--target=i386-efi");
            assert_eq!(command[2], "--efi-directory=/boot/efi");
        }
        assert_eq!(commands[0][3], "--bootloader-id=FurrOS");
        if count == 2 {
            assert_eq!(commands[1][3], "--removable");
        }
    }
}

#[test]
fn firmware_layout_and_driver_rules() {
    for mode in ["whole", "alongside", "manual"] {
        for fs in ["btrfs", "ext4"] {
            for encrypted in [true, false] {
                let p = json!({"mode":mode,"filesystem":fs,"encrypt":encrypted});
                let cfg = recipe(&p, "DRYRUN", Firmware::X64, false, true, None).unwrap();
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

// Carry over the user's explicit Live choice only on a dedicated IA32 disk.
// Changing GRUB_DEFAULT leaves every kernel's normal entry intact.
#[cfg(any(test, target_os = "linux"))]
fn prefer_ia32(platform: Firmware, whole: bool, cmdline: &str) -> bool {
    platform == Firmware::Ia32
        && whole
        && cmdline
            .split_ascii_whitespace()
            .take_while(|arg| *arg != "--")
            .any(|arg| arg == "efi=noruntime")
}

#[cfg(any(test, target_os = "linux"))]
fn activate_ia32(
    defaults: &str,
    id: &str,
    kernel: &str,
    mut regenerate: impl FnMut(&str) -> Result<String>,
) -> Result<bool> {
    let config = defaults
        .strip_prefix("GRUB_DEFAULT=0\n")
        .ok_or("missing GRUB default")?;
    let preferred = format!("GRUB_DEFAULT={id}\n{config}");
    let assignment = format!("set default=\"{id}\"");
    if regenerate(&preferred).is_ok_and(|new_menu| {
        ia32_recovery(&new_menu, kernel) == Some(id)
            && new_menu.lines().any(|line| line.trim() == assignment)
    }) {
        return Ok(true);
    }
    // A changed generator must not leave the target pointing at a missing entry.
    let restored = regenerate(defaults)?;
    if ia32_recovery(&restored, kernel) != Some(id) {
        return Err("cannot restore the verified IA32 menu");
    }
    Ok(false)
}

// A copied GRUB script is not proof that the generated menu contains a
// usable recovery path for the chosen kernel and this particular root.
#[cfg(any(test, target_os = "linux"))]
fn ia32_recovery<'a>(menu: &'a str, selected: &str) -> Option<&'a str> {
    let mut entry = None;
    let mut normal = None;
    let mut recovered = None;
    let mut identifier = None;
    for line in menu.lines() {
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some("menuentry") => {
                let id = words
                    .find(|s| matches!(*s, "--id" | "$menuentry_id_option"))
                    .and_then(|_| words.next())
                    .map(|s| s.trim_matches(['\'', '"']))
                    .filter(|s| s.starts_with("furros-ia32-"));
                if let Some(value) = id {
                    if identifier.replace(value).is_some()
                        || !value
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                        || !line.starts_with("menuentry ")
                    {
                        return None;
                    }
                }
                entry = Some((id.is_some(), None));
            }
            Some("linux" | "linuxefi") => {
                if let Some((recovery, cmd)) = entry.as_mut() {
                    let args: Vec<_> = words.collect();
                    let flags = args.iter().filter(|w| **w == "efi=noruntime").count();
                    if args
                        .first()
                        .is_some_and(|p| p.ends_with(&format!("/vmlinuz-{selected}")))
                        && args.iter().any(|w| w.starts_with("root="))
                        && flags == usize::from(*recovery)
                    {
                        *cmd = Some(
                            args.into_iter()
                                .filter(|w| *w != "efi=noruntime")
                                .collect::<Vec<_>>(),
                        );
                    } else {
                        entry = None;
                    }
                }
            }
            Some("initrd" | "initrdefi") => {
                if let Some((recovery, Some(cmd))) = entry.take() {
                    let initrd: Vec<_> = words.collect();
                    let dir = cmd[0].rsplit_once('/').unwrap().0;
                    let required = format!("{dir}/initramfs-{selected}.img");
                    if initrd.contains(&required.as_str()) {
                        let item = (cmd, initrd);
                        if recovery {
                            recovered = Some(item);
                        } else if normal.is_none() {
                            normal = Some(item);
                        }
                    }
                }
            }
            Some("}") => entry = None,
            _ => {}
        }
    }
    identifier.filter(|_| normal.is_some() && normal == recovered)
}

#[test]
fn keep_only_an_explicit_ia32_live_boot_on_a_dedicated_disk() {
    for platform in [Firmware::Ia32, Firmware::X64, Firmware::Bios] {
        for whole in [true, false] {
            assert_eq!(
                prefer_ia32(platform, whole, "quiet efi=noruntime loglevel=3\n"),
                whole && platform == Firmware::Ia32
            );
            for args in [
                "",
                "efi=debug",
                "noefi",
                "test=efi=noruntime",
                "efi=noruntimeX",
                "splash -- efi=noruntime",
            ] {
                assert!(!prefer_ia32(platform, whole, args));
            }
        }
    }
}

#[test]
fn restore_standard_boot_when_generated_default_changes() {
    let base = "GRUB_DEFAULT=0\nGRUB_TIMEOUT=5\n";
    let id = "furros-ia32-simple-123";
    let menu = format!("menuentry 'Linux' --id gnulinux-simple-123 {{\n linux /vmlinuz-linux root=UUID=123\n initrd /initramfs-linux.img\n}}\nmenuentry 'IA32' $menuentry_id_option '{id}' {{\n linux /vmlinuz-linux root=UUID=123 efi=noruntime\n initrd /initramfs-linux.img\n}}\n");
    for failed in [
        Err("generation failed"),
        Ok(menu.clone()),
        Ok(format!("set default=\"{id}\"\n")),
    ] {
        let mut writes = Vec::new();
        let changed = activate_ia32(base, id, "linux", |settings| {
            writes.push(settings.to_string());
            if settings == base {
                Ok(menu.clone())
            } else {
                failed.clone()
            }
        })
        .unwrap();
        assert!(!changed);
        assert_eq!(
            writes,
            [
                base.replace("DEFAULT=0", &format!("DEFAULT={id}")),
                base.to_string()
            ]
        );
    }
    assert!(activate_ia32(base, id, "linux", |_| Ok(String::new())).is_err());
}

#[test]
fn ia32_entry_must_match_root_kernel_initrd_and_options() {
    for k in crate::kernels::ALL {
        let first=format!("menuentry 'Linux' --id 'gnulinux-simple-123' {{\n linux /@/boot/vmlinuz-{k} root=UUID=123 rootflags=subvol=@ quiet\n initrd /intel-ucode.img /@/boot/initramfs-{k}.img\n}}\n");
        let extra = first
            .replace("gnulinux-", "furros-ia32-")
            .replace("quiet", "quiet efi=noruntime");
        assert_eq!(
            ia32_recovery(&format!("{first}{extra}"), k),
            Some("furros-ia32-simple-123")
        );
        assert!(ia32_recovery(
            &format!("{first}{extra}")
                .replace(" linux ", " linuxefi ")
                .replace(" initrd ", " initrdefi "),
            k
        )
        .is_some());
        for other in [
            extra.replace("furros-ia32-simple", "furros-ia32-$(item)"),
            extra.replace("--id", "--class"),
            format!("  {extra}"),
            String::new(),
            extra.repeat(2),
            extra.replace("efi=noruntime", ""),
            extra.replace("UUID=123", "UUID=000"),
            extra.replace("subvol=@", "subvol=@old"),
            extra.replace("/intel-ucode.img ", ""),
            extra.replace("initramfs-", "missing-"),
            extra.replace("vmlinuz-", "wrong-"),
            extra.replace("quiet", "nomodeset"),
            extra.replace(" initrd ", "}\nmenuentry 'Other' {\n initrd "),
        ] {
            assert!(
                ia32_recovery(&format!("{first}{other}"), k).is_none(),
                "{other}"
            );
        }
    }
}

#[test]
#[ignore = "uses the isolated generator in tools/test-grub-menu.sh"]
fn arch_grub_output() {
    let base = std::path::PathBuf::from(std::env::var("FURROS_GRUB_MENUS").unwrap());
    for layout in ["ia32", "encrypted", "x64", "bios"] {
        for kernel in crate::kernels::ALL {
            let path = base.join(format!("{layout}-{kernel}.cfg"));
            let menu = std::fs::read_to_string(&path).unwrap();
            validate_kernels(&menu, kernel, false).unwrap();
            let ia32 = matches!(layout, "ia32" | "encrypted");
            assert_eq!(
                ia32_recovery(&menu, kernel).is_some(),
                ia32,
                "{path:?}: {menu}"
            );
            assert_eq!(
                menu.matches("efi=noruntime").count(),
                if ia32 { 2 } else { 0 }
            );
            if ia32 {
                let id = ia32_recovery(&menu, kernel).unwrap();
                let base = format!("GRUB_DEFAULT=0\nGRUB_TOP_LEVEL=\"/boot/vmlinuz-{kernel}\"\n");
                let changed = activate_ia32(&base, id, kernel, |settings| {
                    assert_eq!(
                        settings,
                        base.replacen("DEFAULT=0", &format!("DEFAULT={id}"), 1)
                    );
                    Ok(format!("  set default=\"{id}\"\n{menu}"))
                })
                .unwrap();
                assert!(changed);
            }
            if layout == "encrypted" {
                assert!(menu.contains("rd.luks.name=123=cryptroot"));
                assert!(menu.contains("rootflags=subvol=@"));
            }
        }
    }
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
