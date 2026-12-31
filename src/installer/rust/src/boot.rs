use super::{json, Result, Value};

pub fn config(p: &Value) -> Result<Value> {
    let uuid = p["uuid"].as_str().ok_or("missing UUID")?;
    if uuid != "DRYRUN"
        && (uuid.len() != 36
            || !uuid.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            }))
    {
        return Err("invalid boot UUID");
    }
    let kernel = p["kernel"]
        .as_str()
        .filter(|k| crate::kernels::ALL.contains(k))
        .ok_or("unsupported boot kernel")?;
    let kernel = format!("GRUB_TOP_LEVEL=\"/boot/vmlinuz-{kernel}\"\n");
    let encrypted = p["encrypt"].as_bool().ok_or("missing encryption mode")?;
    let linux = if encrypted {
        format!("rd.luks.name={uuid}=cryptroot root=/dev/mapper/cryptroot")
    } else {
        String::new()
    };
    let root = if encrypted {
        linux.clone()
    } else {
        format!("root=UUID={uuid}")
    };
    let cmd = if p["swap"] == "zram" {
        "loglevel=3 quiet splash zswap.enabled=0"
    } else {
        "loglevel=3 quiet splash"
    };
    let protected = p["keep_windows"] == true;
    let defaults = format!(
        r#"GRUB_DEFAULT=0
GRUB_TIMEOUT=5
GRUB_DISTRIBUTOR="FurrOS"
GRUB_CMDLINE_LINUX_DEFAULT="{cmd}"
GRUB_CMDLINE_LINUX="{linux}"
GRUB_PRELOAD_MODULES="part_gpt part_msdos"
GRUB_TIMEOUT_STYLE=menu
GRUB_TERMINAL_INPUT=console
GRUB_GFXMODE=auto
GRUB_GFXPAYLOAD_LINUX=keep
GRUB_DISABLE_RECOVERY=true
GRUB_DISABLE_OS_PROBER={protected}
GRUB_DISABLE_BOOTNEXT=true
GRUB_THEME="/boot/grub/themes/furros/theme.txt"
{kernel}"#
    );
    let shared = p["shared"].as_bool().ok_or("missing ESP policy")?;
    if protected && (!shared || p["uefi"] != true) {
        return Err("Windows protection requires a shared EFI partition");
    }
    let windows_menu = if let Some(id) = p["windows_efi_uuid"].as_str() {
        if !protected
            || id.len() != 9
            || !id.bytes().enumerate().all(|(i, b)| {
                if i == 4 {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            return Err("invalid Windows EFI filesystem UUID");
        }
        Some(format!(
            r#"#!/bin/sh
cat <<'EOF'
menuentry 'Windows Boot Manager' --class windows --id furros-windows {{
    insmod part_gpt
    insmod fat
    insmod chain
    search --no-floppy --fs-uuid --set=root {id}
    chainloader /EFI/Microsoft/Boot/bootmgfw.efi
}}
EOF
"#
        ))
    } else {
        None
    };
    let dir = if shared || p["inside"] == true {
        "/boot/efi"
    } else {
        "/boot"
    };
    let mut efi = Vec::new();
    if p["uefi"] == true {
        let target = match p.get("efi_bits") {
            None => "--target=x86_64-efi",
            Some(v) if *v == 64 => "--target=x86_64-efi",
            Some(v) if *v == 32 => "--target=i386-efi",
            _ => return Err("unsupported EFI firmware width"),
        };
        let path = format!("--efi-directory={dir}");
        efi.push(json!([
            "grub-install",
            target,
            path,
            "--bootloader-id=FurrOS"
        ]));
        // Missing information about another OS's fallback must never authorize replacement.
        if !protected && (!shared || p["fallback_exists"] == false) {
            efi.push(json!(["grub-install", target, path, "--removable"]));
        }
    } else if shared {
        return Err("shared EFI requires UEFI");
    }
    Ok(
        json!({"defaults":defaults,"cmdline":format!("{root} rw {cmd}\n"),"efi":efi,"directory":dir,"windows_menu":windows_menu}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_boot_only_writes_furros_and_finds_windows_on_its_esp() {
        let mut p = json!({"uuid":"DRYRUN","kernel":"linux","encrypt":false,"uefi":true,"shared":true,
                           "keep_windows":true,"fallback_exists":false,"windows_efi_uuid":"BEEF-1234"});
        let boot = config(&p).unwrap();
        assert_eq!(
            boot["efi"],
            json!([[
                "grub-install",
                "--target=x86_64-efi",
                "--efi-directory=/boot/efi",
                "--bootloader-id=FurrOS"
            ]])
        );
        assert!(boot["defaults"]
            .as_str()
            .unwrap()
            .contains("GRUB_DISABLE_OS_PROBER=true"));
        let menu = boot["windows_menu"].as_str().unwrap();
        assert!(menu.contains("--fs-uuid --set=root BEEF-1234"));
        assert!(menu.contains("/EFI/Microsoft/Boot/bootmgfw.efi"));
        p["windows_efi_uuid"] = json!(null);
        assert!(config(&p).unwrap()["windows_menu"].is_null());
        p["windows_efi_uuid"] = json!("BAD;UUID!");
        assert!(config(&p).is_err());
        p["windows_efi_uuid"] = json!(null);
        p["shared"] = json!(false);
        assert!(config(&p).is_err());
    }

    #[test]
    fn fallback_is_opt_in_for_shared_esp() {
        let mut p =
            json!({"uuid":"DRYRUN","kernel":"linux-lts","encrypt":true,"uefi":true,"shared":true});
        let r = config(&p).unwrap();
        assert_eq!(r["efi"].as_array().unwrap().len(), 1);
        assert!(r["cmdline"]
            .as_str()
            .unwrap()
            .starts_with("rd.luks.name=DRYRUN=cryptroot"));
        assert!(r["defaults"]
            .as_str()
            .unwrap()
            .contains("/boot/vmlinuz-linux-lts"));
        p["fallback_exists"] = json!(false);
        assert_eq!(config(&p).unwrap()["efi"][1][3], "--removable");
        p["fallback_exists"] = json!(true);
        assert_eq!(
            config(&p).unwrap()["efi"][0][2],
            "--efi-directory=/boot/efi"
        );
        assert_eq!(config(&p).unwrap()["efi"].as_array().unwrap().len(), 1);
        for mode in ["file", "none", "zram"] {
            p["swap"] = json!(mode);
            let menu = config(&p).unwrap();
            for key in ["defaults", "cmdline"] {
                assert_eq!(
                    menu[key].as_str().unwrap().contains("zswap.enabled=0"),
                    mode == "zram"
                );
            }
        }
        p["uuid"] = json!("");
        assert!(config(&p).is_err());
    }
}

#[test]
fn grub_prefers_the_requested_kernel_even_when_linux_sorts_last() {
    for kernel in crate::kernels::ALL {
        let cfg = config(
            &json!({"uuid":"DRYRUN","kernel":kernel,"encrypt":false,"uefi":false,"shared":false}),
        )
        .unwrap();
        assert!(cfg["defaults"]
            .as_str()
            .unwrap()
            .lines()
            .any(|line| line == format!("GRUB_TOP_LEVEL=\"/boot/vmlinuz-{kernel}\"")));
    }
}
