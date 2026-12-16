//! Build requests from validated choices, never from arbitrary worker commands.
use super::{configure, defaults, json, preflight::CATALOG, users, Result, Value};
use std::io::Write;

pub fn desktop(p: &Value) -> Result<&'static Value> {
    CATALOG["desktops"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["id"] == p["desktop"]))
        .ok_or("unknown desktop")
}
fn windows(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.contains("e3c9e316-0b5c-4db8-817d-f92df00215ae") || t.contains("bitlocker")
}
fn system(p: &Value, rtc: bool) -> Result<Value> {
    let loc = p
        .get("locale")
        .and_then(Value::as_str)
        .unwrap_or("ru_RU.UTF-8");
    let loc = if CATALOG["locales"]
        .as_array()
        .is_some_and(|rows| rows.iter().any(|r| r[0] == loc))
    {
        loc
    } else {
        "en_US.UTF-8"
    };
    let engine = CATALOG["system_languages"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r[0] == loc))
        .and_then(|row| row[3].as_str())
        .map(|key| &CATALOG["inputs"][key]["ibus"][1]);
    let de = desktop(p)?;
    Ok(json!({
        "timezone":p.get("timezone").unwrap_or(&json!("Europe/Moscow")),
        "rtc_local":p["mode"]=="alongside"||rtc,
        "shared":matches!(p["mode"].as_str(),Some("alongside"|"manual")),
        "locale":loc, "layouts":p.get("layouts").unwrap_or(&json!(["us","ru"])),
        "toggle":p.get("layout_toggle").unwrap_or(&json!("grp:alt_shift_toggle")),
        "desktop":de["id"], "engine":engine, "x11":de["x11"]==true,
        "swap":p.get("swap").unwrap_or(&json!("zram")),
        "size":p.get("swap_size_mb").unwrap_or(&json!(4096)),
        "filesystem":p.get("filesystem").unwrap_or(&json!("ext4"))
    }))
}

pub fn configure_system(
    p: &Value,
    devices: &Value,
    gpu: &Value,
    dry: bool,
    out: &mut impl Write,
) -> Result<()> {
    let english = p["ui_lang"] == "en";
    let _ = writeln!(
        out,
        "@@S system\n@@P 74.0 {}",
        if english {
            "Setting language, time and hostname"
        } else {
            "Настраиваю язык, время и имя компьютера"
        }
    );
    let rtc = !dry
        && p["mode"] != "alongside"
        && windows(&super::probe::read(
            "/usr/bin/lsblk",
            &["-lnpo", "PARTTYPE,FSTYPE"],
        )?);
    let params = system(p, rtc)?;
    defaults::configure(
        &json!({"hostname":p.get("hostname").unwrap_or(&json!("furros")), "target":devices["target"],"dry_run":dry,"system":params}),
    )?;
    let _ = writeln!(
        out,
        "@@P 77.0 {}",
        if english {
            "Building initramfs"
        } else {
            "Собираю initramfs с заставкой Лапы"
        }
    );
    configure::initramfs(&initramfs_request(p, devices, gpu, dry))?;
    Ok(())
}
fn initramfs_request(p: &Value, devices: &Value, gpu: &Value, dry: bool) -> Value {
    let snapshots = p["filesystem"] == "btrfs"
        && p["apps"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == "snapshots"));
    json!({"target":devices["target"],"boot":devices["boot"],"dry_run":dry,
        "encrypt":p["encrypt"]==true,"snapshots":snapshots,"drop_kms":gpu["drop_kms"]==true,
        "early_nvidia":gpu["early_nvidia"]==true,"legacy_amdgpu":gpu["legacy_amdgpu"]==true})
}
pub fn account(p: &Value, devices: &Value, dry: bool, out: &mut impl Write) -> Result<()> {
    let _ = writeln!(
        out,
        "@@S user\n@@P 80.0 {}",
        if p["ui_lang"] == "en" {
            "Creating user account"
        } else {
            "Создаю пользователя"
        }
    );
    users::create(&json!({
        "username":p["username"],"fullname":p.get("fullname").unwrap_or(&p["username"]),
        "lock_root":p.get("lock_root").unwrap_or(&Value::Bool(true)),
        "password":p["password"],"desktop":p["desktop"],"target":devices["target"],"dry_run":dry
    }))?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locale_and_clock() {
        assert!(!windows("ntfs\n"));
        assert!(windows("E3C9E316-0B5C-4DB8-817D-F92DF00215AE"));
        assert!(windows("BitLocker"));
        let mut p = json!({"desktop":"xfce","mode":"alongside","locale":"ja_JP.UTF-8"});
        let s = system(&p, false).unwrap();
        assert_eq!(s["rtc_local"], true);
        assert_eq!(s["shared"], true);
        assert!(s["engine"].is_string());
        p["mode"] = json!("whole");
        p["locale"] = json!("invalid");
        let s = system(&p, false).unwrap();
        assert_eq!(s["locale"], "en_US.UTF-8");
        assert_eq!(s["shared"], false);
        assert_eq!(s["rtc_local"], false);
    }
    #[test]
    fn configuration_handoff() {
        let mut p = json!({"mode":"alongside","desktop":"xfce","hostname":"furros-test","filesystem":"btrfs","kernel":"linux","locale":"ja_JP.UTF-8","layouts":["us","jp"],"timezone":"Asia/Tokyo","swap":"file","swap_size_mb":1024,"apps":["snapshots"],"encrypt":true});
        let d = json!({"target":"/dev/mapper/cryptroot","boot":"/dev/vda4"});
        let gpu = json!({"drop_kms":true,"early_nvidia":true,"legacy_amdgpu":true});
        let params = system(&p, false).unwrap();
        assert_eq!(params["timezone"], "Asia/Tokyo");
        assert_eq!(params["engine"], "anthy");
        assert_eq!(params["layouts"], json!(["us", "jp"]));
        assert_eq!(params["rtc_local"], true);
        let config = |params: Value| {
            defaults::configure(&json!({"hostname":"furros-test","target":d["target"],"dry_run":true,"system":params})).unwrap()
        };
        let result = config(params);
        assert!(result["files"]
            .as_array()
            .unwrap()
            .contains(&json!("etc/vconsole.conf")));
        assert_eq!(result["swap"], "/swap/swapfile none swap defaults 0 0\n");
        let req = initramfs_request(&p, &d, &gpu, true);
        assert_eq!(req["target"], d["target"]);
        assert_eq!(req["boot"], d["boot"]);
        for key in [
            "encrypt",
            "drop_kms",
            "snapshots",
            "early_nvidia",
            "legacy_amdgpu",
        ] {
            assert_eq!(req[key], true)
        }
        assert!(configure::initramfs(&req)
            .unwrap()
            .as_array()
            .unwrap()
            .contains(&json!("etc/initcpio/install/sd-volatile")));
        p["mode"] = json!("whole");
        p["locale"] = json!("unsupported");
        p["swap"] = json!("zram");
        p["apps"] = json!([]);
        let params = system(&p, false).unwrap();
        assert!(params["engine"].is_null());
        assert_eq!(params["shared"], false);
        assert!(config(params)["files"]
            .as_array()
            .unwrap()
            .contains(&json!("etc/systemd/zram-generator.conf")));
        assert_eq!(
            initramfs_request(&p, &Value::Null, &Value::Null, true)["snapshots"],
            false
        );
    }
    #[test]
    fn configure_and_user_dry() {
        let mut out = vec![];
        let p = json!({"desktop":"xfce","username":"tester","password":"testing-only","mode":"whole","locale":"en_US.UTF-8","layouts":["us"]});
        configure_system(&p, &Value::Null, &Value::Null, true, &mut out).unwrap();
        account(&p, &Value::Null, true, &mut out).unwrap();
        assert!(!String::from_utf8(out).unwrap().contains("testing-only"))
    }
}
