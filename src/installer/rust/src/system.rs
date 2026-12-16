use super::{json, Result, Value};

pub fn account(p: &Value) -> Result<Value> {
    let u = p["username"].as_str().ok_or("missing username")?;
    let full = p["fullname"].as_str().ok_or("invalid account name")?;
    let locked = p["lock_root"].as_bool().ok_or("invalid root policy")?;
    if u.is_empty()
        || u.len() > 32
        || matches!(
            u,
            "root"
                | "bin"
                | "daemon"
                | "mail"
                | "ftp"
                | "http"
                | "nobody"
                | "dbus"
                | "systemd-network"
                | "sddm"
                | "gdm"
                | "polkitd"
                | "git"
                | "furry-live"
                | "uucp"
                | "avahi"
                | "colord"
                | "rtkit"
        )
        || !u.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_lowercase() || b == b'_' || (i > 0 && (b.is_ascii_digit() || b == b'-'))
        })
    {
        return Err("invalid username");
    }
    if full.contains(':') || full.chars().any(char::is_control) {
        return Err("invalid account name");
    }
    let avatar = "/usr/share/furros/avatars/furros-danyok.png";
    let icon = format!("/var/lib/AccountsService/icons/{u}");
    Ok(json!({
        "create":["useradd","-m","-G",if super::ubuntu::active() {"sudo,audio,video"}else{"wheel,audio,video,input,storage"},"-s","/bin/bash","-c",full,u],
        "passwords":if locked {vec![u]} else {vec![u,"root"]},
        "lock":locked,
        "avatar":avatar,
        "icons":[["install","-Dm644",avatar,icon],
                 ["install","-Dm644","-o",u,"-g",u,avatar,format!("/home/{u}/.face.icon")],
                 ["install","-Dm644",avatar,format!("/usr/share/sddm/faces/{u}.face.icon")]],
        "profile": [format!("/var/lib/AccountsService/users/{u}"),format!("[User]\nIcon={icon}\n")],
        "sudoers":if super::ubuntu::active() {"%sudo ALL=(ALL:ALL) ALL\n"}else{"%wheel ALL=(ALL:ALL) ALL\nDefaults pwfeedback\nDefaults insults\n"},
        "dirs":["sudo","-u",u,"xdg-user-dirs-update"]
    }))
}

pub fn fstab(p: &Value) -> Result<Value> {
    let text = p["text"].as_str().ok_or("missing fstab")?;
    let shared = p["shared"].as_bool().ok_or("missing EFI mode")?;
    let mut output = String::new();
    let mut root = false;
    let mut esp = false;
    for line in text.lines() {
        let mut fields: Vec<_> = line.split_whitespace().collect();
        if !fields.is_empty() && !fields[0].starts_with('#') {
            if fields.len() < 4 {
                return Err("incomplete fstab entry");
            }
            if fields[1] == "/" && std::mem::replace(&mut root, true) {
                return Err("duplicate root mount");
            }
            if shared && fields[1] == "/boot/efi" {
                if esp || fields[2] != "vfat" {
                    return Err("unexpected shared EFI mount");
                }
                esp = true;
                let mut options: Vec<_> = fields[3].split(',').filter(|s| *s != "auto").collect();
                for opt in [
                    "noauto",
                    "x-systemd.automount",
                    "x-systemd.idle-timeout=1min",
                ] {
                    if !options.contains(&opt) {
                        options.push(opt);
                    }
                }
                let opts = options.join(",");
                fields[3] = &opts;
                output.push_str(&fields.join("\t"));
                output.push('\n');
                continue;
            }
        }
        output.push_str(line);
        output.push('\n');
    }
    if !root || (shared && !esp) {
        return Err("required mount missing from fstab");
    }
    Ok(json!(output))
}

pub fn swap(p: &Value) -> Result<Value> {
    let mut steps = Vec::new();
    let mut files = json!({});
    let mut entry = String::new();
    match p["swap"].as_str() {
        Some("zram") => {
            files["/etc/systemd/zram-generator.conf"] =
                json!("[zram0]\nzram-size = min(ram / 2, 8192)\ncompression-algorithm = zstd\n");
            files["/etc/sysctl.d/80-furros-zram.conf"]=json!("vm.swappiness = 180\nvm.watermark_boost_factor = 0\nvm.watermark_scale_factor = 125\nvm.page-cluster = 0\n");
        }
        Some("file") => {
            let size = p["size"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or("invalid swap size")?;
            let path = match p["filesystem"].as_str() {
                Some("btrfs") => {
                    steps.push(json!([
                        "btrfs",
                        "filesystem",
                        "mkswapfile",
                        "--size",
                        format!("{size}m"),
                        "/mnt/furros/swap/swapfile"
                    ]));
                    "/swap/swapfile"
                }
                Some("ext4") => {
                    let file = "/mnt/furros/swapfile";
                    steps.push(json!(["install", "-m600", "/dev/null", file]));
                    steps.push(json!([
                        "dd",
                        "if=/dev/zero",
                        format!("of={file}"),
                        "bs=1M",
                        format!("count={size}"),
                        "status=none"
                    ]));
                    steps.push(json!(["mkswap", file]));
                    "/swapfile"
                }
                _ => return Err("unknown swap filesystem"),
            };
            entry = format!("{path} none swap defaults 0 0\n");
        }
        Some("none") => {}
        _ => return Err("invalid swap choice"),
    }
    Ok(json!({"files":files,"steps":steps,"entry":entry}))
}

pub fn hooks(p: &Value) -> Result<Value> {
    let mut list = vec![
        "base",
        "systemd",
        "plymouth",
        "autodetect",
        "microcode",
        "modconf",
    ];
    if p["drop_kms"] != true {
        list.push("kms");
    }
    list.extend(["keyboard", "sd-vconsole", "block"]);
    if p["encrypt"] == true {
        list.push("sd-encrypt");
    }
    list.extend(["filesystems", "fsck"]);
    if p["snapshots"] == true {
        list.push("sd-volatile");
    }
    Ok(json!(format!("HOOKS=({})\n", list.join(" "))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_efi() {
        let mut p = json!({"text":"# test\nUUID=1 / ext4 rw 0 1\nUUID=2 /boot/efi vfat rw,auto 0 2","shared":true});
        let text = fstab(&p).unwrap();
        assert!(text
            .as_str()
            .unwrap()
            .contains("rw,noauto,x-systemd.automount,x-systemd.idle-timeout=1min"));
        p["text"] = text.clone();
        assert_eq!(fstab(&p).unwrap(), text);
        for invalid in [
            "",
            "a / ext4 rw",
            "a / ext4 rw\nb / ext4 rw",
            "a / ext4 rw\nb /boot/efi ext4 rw",
        ] {
            p["text"] = json!(invalid);
            assert!(fstab(&p).is_err());
        }
    }
    #[test]
    fn account_policy() {
        let mut p = json!({"username":"alex","fullname":"Алекс","lock_root":true});
        assert_eq!(account(&p).unwrap()["passwords"], json!(["alex"]));
        p["lock_root"] = json!(false);
        assert_eq!(account(&p).unwrap()["passwords"], json!(["alex", "root"]));
        p["fullname"] = json!("invalid:name");
        assert!(account(&p).is_err());
    }
    #[test]
    fn swap_paths() {
        for fs in ["btrfs", "ext4"] {
            let r = swap(&json!({"swap":"file","size":512,"filesystem":fs})).unwrap();
            let path = r["entry"]
                .as_str()
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap();
            assert!(r["steps"]
                .to_string()
                .contains(&format!("/mnt/furros{path}")));
        }
        assert!(swap(&json!({"swap":"file","size":0,"filesystem":"ext4"})).is_err());
        assert_eq!(swap(&json!({"swap":"none"})).unwrap()["steps"], json!([]));
    }
    #[test]
    fn encrypted_snapshots() {
        let r = hooks(&json!({"encrypt":true,"snapshots":true,"drop_kms":true})).unwrap();
        let text = r.as_str().unwrap();
        assert!(!text.contains("kms"));
        assert!(text.ends_with("block sd-encrypt filesystems fsck sd-volatile)\n"));
    }
}
