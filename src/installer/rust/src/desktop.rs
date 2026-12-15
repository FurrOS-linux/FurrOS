use super::{json, strings, Result, Value};

pub fn setup(p: &Value) -> Result<Value> {
    let dm = match p["dm"].as_str() {
        Some(s @ ("gdm" | "sddm" | "cosmic-greeter")) => Some(s),
        None if p["dm"].is_null() => None,
        _ => return Err("unknown display manager"),
    };
    let mut services = vec![
        "NetworkManager",
        "fstrim.timer",
        "systemd-timesyncd",
        "paccache.timer",
        "systemd-oomd",
        "power-profiles-daemon",
        "reflector.timer",
    ];
    services.extend(dm);
    let apps = strings(&p["apps"])?;
    if apps.contains(&"bluetooth") {
        services.push("bluetooth");
    }
    if apps.contains(&"printing") {
        services.push("cups.socket");
    }
    match p["virt"].as_str() {
        Some("oracle") => services.push("vboxservice"),
        Some("kvm" | "qemu") => services.push("qemu-guest-agent"),
        Some("vmware") => services.push("vmtoolsd"),
        Some("microsoft") => services.extend(["hv_kvp_daemon", "hv_vss_daemon"]),
        _ => {}
    }
    services.push("ufw");
    let units: Vec<_> = services
        .iter()
        .map(|&name| {
            (
                name,
                Some(name) == dm || matches!(name, "NetworkManager" | "ufw"),
            )
        })
        .collect();
    let mut rules = Vec::new();
    if p["kdeconnect"] == true {
        for net in [
            "192.168.0.0/16",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "fe80::/10",
            "fc00::/7",
        ] {
            for proto in ["tcp", "udp"] {
                rules.push([
                    "ufw",
                    "allow",
                    "from",
                    net,
                    "to",
                    "any",
                    "port",
                    "1714:1764",
                    "proto",
                    proto,
                ]);
            }
        }
    }
    let user = p["username"].as_str().ok_or("missing account")?;
    let auto = p["autologin"] == true;
    let mut files = json!({});
    if dm == Some("sddm") {
        let path = p["session"].as_str().ok_or("invalid session")?;
        let name = if path.is_empty() {
            p["default_session"].as_str().ok_or("missing session")?
        } else {
            files["/var/lib/sddm/state.conf"] =
                json!(format!("[Last]\nUser={user}\nSession={path}\n"));
            path.rsplit('/').next().ok_or("missing session name")?
        };
        let login = if auto {
            format!("[Autologin]\nUser={user}\nSession={name}\n\n")
        } else {
            String::new()
        };
        let server = if p["desktop"] == "deepin" {
            "DisplayServer=x11\n"
        } else {
            ""
        };
        files["/etc/sddm.conf.d/furros.conf"]=json!(format!("{login}[Theme]\nCurrent=furros\nCursorTheme=Breeze_Light\nCursorSize=24\n\n[General]\n{server}Numlock=on\n"));
    } else if dm == Some("gdm") && auto {
        files["/etc/gdm/custom.conf"] = json!(format!(
            "[daemon]\nAutomaticLoginEnable=True\nAutomaticLogin={user}\n"
        ));
    }
    Ok(
        json!({"units":units,"rules":rules,"files":files,"cosmic":dm==Some("cosmic-greeter") && auto}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xfce_uses_verified_session() {
        let p = json!({"dm":"sddm","username":"tester","apps":["printing"],"desktop":"xfce","virt":"qemu","session":"/usr/share/xsessions/xfce.desktop","autologin":true});
        let r = setup(&p).unwrap();
        assert!(r["files"]["/etc/sddm.conf.d/furros.conf"]
            .as_str()
            .unwrap()
            .contains("Session=xfce.desktop\n"));
        assert!(r["files"]["/var/lib/sddm/state.conf"]
            .as_str()
            .unwrap()
            .contains("/usr/share/xsessions/xfce.desktop"));
        let units = r["units"].as_array().unwrap();
        for unit in ["NetworkManager", "ufw", "sddm"] {
            assert!(units.contains(&json!([unit, true])));
        }
        assert!(units.contains(&json!(["qemu-guest-agent", false])));
        assert!(units.contains(&json!(["cups.socket", false])));
        assert_eq!(r["rules"], json!([]));
    }
}
