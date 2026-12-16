//! Validate session launchers, activate desktop services and configure login.
use super::{desktop, json, postinstall, Result, Value};
use std::io::Write;

#[cfg(any(test, target_os = "linux"))]
fn launchers(text: &str) -> Result<Vec<String>> {
    let mut entry = false;
    let (mut exec, mut attempt) = (None, None);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            entry = line == "[Desktop Entry]";
            continue;
        }
        if !entry || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let dest = match key.trim() {
                "Exec" => &mut exec,
                "TryExec" => &mut attempt,
                _ => continue,
            };
            if dest.replace(value.trim()).is_some() {
                return Err("duplicate desktop launcher");
            }
        }
    }
    let mut result = vec![exec
        .and_then(shlex::split)
        .and_then(|v| v.into_iter().next())
        .filter(|s| !s.is_empty())
        .ok_or("missing session executable")?];
    if let Some(other) = attempt.filter(|s| !s.is_empty()) {
        result.push(other.into())
    }
    Ok(result)
}
#[cfg(any(test, target_os = "linux"))]
fn cosmic(original: &str, user: &str) -> Result<String> {
    use toml_edit::{table, value, DocumentMut};
    let mut doc = original
        .parse::<DocumentMut>()
        .map_err(|_| "invalid COSMIC greeter configuration")?;
    if !doc
        .get("default_session")
        .is_some_and(|s| s.is_table_like())
    {
        return Err("missing COSMIC default session");
    }
    doc["initial_session"] = table();
    doc["initial_session"]["command"] = value("/usr/bin/start-cosmic");
    doc["initial_session"]["user"] = value(user);
    Ok(doc.to_string())
}
fn options(p: &Value, de: &Value, session: &str, virt: &str) -> Result<Value> {
    desktop::setup(&json!({"dm":de["dm"],"desktop":de["id"],"session":session,
        "default_session":de["session"],"apps":p.get("apps").unwrap_or(&json!([])),"virt":virt,
        "username":p["username"],"autologin":p["autologin"]==true,
        "kdeconnect":de["packages"].as_array().is_some_and(|a|a.iter().any(|x|x=="kdeconnect"))}))
}

pub fn install(
    p: &Value,
    devices: &Value,
    gpu: &Value,
    dry: bool,
    out: &mut impl Write,
) -> Result<()> {
    let de = postinstall::desktop(p)?;
    let name = de["name"].as_str().ok_or("missing desktop name")?;
    let action = if p["ui_lang"] == "en" {
        "Configuring"
    } else {
        "Настраиваю"
    };
    let _ = writeln!(out, "@@S desktop\n@@P 83.0 {action} {name}");
    if dry {
        options(p, de, "", "")?;
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    return linux::install(p, de, devices, gpu, out);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (devices, gpu);
        Err("Linux required")
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::{
        configure::linux::{read, run},
        defaults, strings,
        transaction::{check_mount, ROOT},
    };
    use std::{path::Path, process::Command};

    fn save(name: &str, data: &str, mode: Option<u32>) -> Result<()> {
        defaults::write_file(Path::new(ROOT), name, data.as_bytes(), mode)
            .map_err(|_| "cannot save desktop configuration")
    }
    fn verify(de: &Value) -> Result<String> {
        if de["dm"].is_null() {
            return Ok(String::new());
        }
        let dir = if de["x11"] == true {
            "xsessions"
        } else {
            "wayland-sessions"
        };
        let name = de["session"].as_str().ok_or("missing session name")?;
        let rel = format!("usr/share/{dir}/{name}.desktop");
        let text = read(&rel)?.ok_or("session file missing")?;
        let mut commands = launchers(&text)?;
        if de["id"] == "deepin" {
            commands.extend([
                "/usr/bin/dde-session".to_owned(),
                "/usr/bin/kwin_x11".to_owned(),
            ]);
        }
        for item in commands {
            run(
                "sh",
                &[
                    "-c",
                    r#"path=$(command -v -- "$1") && test -f "$path" && test -x "$path""#,
                    "sh",
                    &item,
                ],
                true,
                true,
            )
            .map_err(|_| "desktop session executable unavailable")?;
        }
        Ok(format!("/{rel}"))
    }
    fn deepin() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let root = Path::new(ROOT);
        let wrapper = "usr/bin/dde-lock";
        if root.join(wrapper).is_symlink()
            || root.join("usr/libexec/deepin/dde-lock").exists()
            || !root
                .join("usr/lib/deepin/dde-lock")
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        {
            return Ok(());
        }
        let Some(text) = read(wrapper)? else {
            return Ok(());
        };
        let old = r#"REAL_BINARY="/usr/libexec/deepin/dde-lock""#;
        if text.lines().filter(|l| *l == old).count() == 1 {
            let updated = text
                .split_inclusive('\n')
                .map(|l| {
                    if l.trim_end_matches('\n') == old {
                        l.replace("/libexec/", "/lib/")
                    } else {
                        l.to_owned()
                    }
                })
                .collect::<String>();
            save(wrapper, &updated, None)?;
        }
        Ok(())
    }
    fn initial(user: &str) -> Result<()> {
        let file = "etc/greetd/cosmic-greeter.toml";
        if !Path::new(ROOT).join("usr/bin/start-cosmic").is_file() {
            return Err("COSMIC launcher missing");
        }
        let text = read(file)?.ok_or("COSMIC greeter missing")?;
        save(file, &cosmic(&text, user)?, None)
    }
    pub(super) fn install(
        p: &Value,
        de: &Value,
        devices: &Value,
        gpu: &Value,
        out: &mut impl Write,
    ) -> Result<()> {
        check_mount(devices)?;
        let session = verify(de)?;
        let id = de["id"].as_str().ok_or("missing desktop")?;
        if id == "deepin" {
            deepin()?
        }
        run(
            "/usr/bin/systemctl",
            &["--root", ROOT, "disable", "sshd.service"],
            false,
            true,
        )?;
        let virt =
            crate::probe::read("/usr/bin/systemd-detect-virt", &["--vm"]).unwrap_or_default();
        let virt = virt.trim();
        let cfg = options(p, de, &session, virt)?;
        for unit in cfg["units"].as_array().ok_or("missing units")? {
            run(
                "systemctl",
                &["enable", unit[0].as_str().ok_or("invalid service")?],
                true,
                unit[1] == true,
            )?;
        }
        for rule in cfg["rules"].as_array().ok_or("missing firewall rules")? {
            let args = strings(rule)?;
            run("ufw", &args[1..], true, false)?;
        }
        run(
            "sed",
            &["-i", "s/^ENABLED=.*/ENABLED=yes/", "/etc/ufw/ufw.conf"],
            true,
            true,
        )?;
        run(
            "grep",
            &["-qx", "ENABLED=yes", "/etc/ufw/ufw.conf"],
            true,
            true,
        )?;
        check_mount(devices)?;
        if id == "sway" && gpu["nvidia"] == true {
            save(
                "usr/local/bin/sway",
                r#"#!/bin/sh
if [ -d /sys/module/nvidia ]; then exec /usr/bin/sway --unsupported-gpu "$@"; fi
exec /usr/bin/sway "$@"
"#,
                Some(0o755),
            )?
        }
        if !virt.is_empty() && virt != "none" && matches!(id, "hyprland" | "niri" | "sway") {
            save("etc/furros/vm-software-gl", &format!("{virt}\n"), None)?
        }
        if p["wallpaper_video"].as_str().is_some_and(|s| !s.is_empty()) {
            let player = match id {
                "kde" => "plasma6-wallpapers-smart-video-wallpaper-reborn",
                "i3" | "bspwm" | "awesome" | "qtile" => "xwinwrap-git",
                _ => "mpvpaper",
            };
            if !Command::new("/usr/bin/arch-chroot")
                .args([ROOT, "pacman", "-Qq", player])
                .output()
                .is_ok_and(|o| o.status.success())
            {
                let _ = writeln!(
                    out,
                    "@@W Проигрыватель живых обоев недоступен. Будет показан статический кадр."
                );
            }
        }
        for (path, text) in cfg["files"]
            .as_object()
            .ok_or("missing display manager settings")?
        {
            save(
                path.strip_prefix('/').ok_or("invalid configuration path")?,
                text.as_str().ok_or("invalid desktop content")?,
                None,
            )?;
        }
        if cfg["files"].get("/var/lib/sddm/state.conf").is_some() {
            run(
                "chown",
                &["sddm:sddm", "/var/lib/sddm", "/var/lib/sddm/state.conf"],
                true,
                true,
            )?
        }
        if id == "gnome" {
            run("dconf", &["update"], true, false)?
        }
        if de["dm"].is_null() {
            run(
                "systemctl",
                &["set-default", "multi-user.target"],
                true,
                true,
            )?
        }
        if cfg["cosmic"] == true && initial(p["username"].as_str().ok_or("missing user")?).is_err()
        {
            return Err("COSMIC autologin unavailable");
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_exec() {
        assert_eq!(launchers("[Desktop Entry]\nExec=\"/usr/bin/start x\" foo %U\nTryExec=start\n[Action]\nExec=else").unwrap(),["/usr/bin/start x","start"]);
        assert!(launchers("[Desktop Entry]\nExec=a\nExec=b").is_err());
        assert!(launchers("[Other]\nExec=run").is_err());
    }
    #[test]
    fn cosmic_keeps_other_sections() {
        let text="[default_session]\ncommand='greet'\n[initial_session]\nuser='other'\n[settings]\ndelay=3";
        let result = cosmic(text, "tester")
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        assert_eq!(result["settings"]["delay"].as_integer(), Some(3));
        assert_eq!(result["initial_session"]["user"].as_str(), Some("tester"));
        assert!(cosmic("", "a").is_err());
    }
    #[test]
    fn all_desktops() {
        for d in crate::preflight::CATALOG["desktops"].as_array().unwrap() {
            install(
                &json!({"desktop":d["id"],"username":"tester"}),
                &Value::Null,
                &Value::Null,
                true,
                &mut vec![],
            )
            .unwrap()
        }
    }
}
