//! Execute the fixed system-configuration stages on the mounted target.
use super::{defaults, json, locale, system, Result, Value};

const SD_VOLATILE_HOOK: &str = r#"#!/bin/bash
# Let systemd.volatile=overlay boot a read-only Btrfs snapshot with a writable overlay.
build() {
    add_module overlay
    add_binary /usr/lib/systemd/systemd-volatile-root
    add_systemd_unit systemd-volatile-root.service
}

help() {
    echo "Boot read-only snapshots with a writable overlay (systemd.volatile=overlay)."
}
"#;
const NVIDIA_MODULES: &str = "MODULES=(nvidia nvidia_modeset nvidia_uvm nvidia_drm)\n";
const NVIDIA_SLEEP: &str = "options nvidia NVreg_PreserveVideoMemoryAllocations=1\n";
const AMDGPU_LTS: &str =
    "options amdgpu si_support=1 cik_support=1\noptions radeon si_support=0 cik_support=0\n";

pub(super) fn fields(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.as_object()
        .is_none_or(|o| o.keys().any(|k| !allowed.contains(&k.as_str())))
    {
        return Err("unknown system-configuration field");
    }
    Ok(())
}

pub(super) fn flag(v: &Value, name: &str) -> Result<bool> {
    v[name]
        .as_bool()
        .ok_or("missing or invalid configuration switch")
}

fn timezone(name: &Value) -> Result<&str> {
    let name = name.as_str().ok_or("invalid time zone")?;
    if name.len() > 128
        || name.split('/').any(|piece| {
            piece.is_empty()
                || !piece
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b))
        })
    {
        return Err("invalid time zone");
    }
    Ok(name)
}

fn files(v: &Value) -> Result<Vec<(&str, String)>> {
    v.as_object()
        .ok_or("missing configuration files")?
        .iter()
        .map(|(name, body)| {
            let path = name.strip_prefix('/').unwrap_or(name);
            let text = body.as_str().ok_or("invalid configuration content")?;
            Ok((path, text.to_owned()))
        })
        .collect()
}

pub fn system(p: &Value, config: &Value) -> Result<Value> {
    fields(p, &["hostname", "target", "dry_run", "system"])?;
    fields(
        config,
        &[
            "timezone",
            "rtc_local",
            "shared",
            "locale",
            "layouts",
            "toggle",
            "desktop",
            "engine",
            "x11",
            "swap",
            "size",
            "filesystem",
        ],
    )?;
    flag(config, "rtc_local")?;
    flag(config, "shared")?;
    flag(config, "x11")?;
    let zone = timezone(&config["timezone"])?;
    let locale = locale::settings(config)?;
    let swap = system::swap(config)?;
    if config["swap"] == "file"
        && config["size"]
            .as_u64()
            .and_then(|n| n.checked_mul(1 << 20))
            .is_none()
    {
        return Err("invalid swap size");
    }
    let mut entries = defaults::files(p["hostname"].as_str().ok_or("missing hostname")?)?;
    entries.push((
        "etc/udisks2/mount_options.conf",
        "[defaults]\nntfs_drivers=ntfs\n".into(),
    ));
    entries.extend(files(&locale["files"])?);
    entries.extend(files(&swap["files"])?);
    if !flag(p, "dry_run")? {
        #[cfg(target_os = "linux")]
        linux::system(p, config, zone, &locale, &swap, &entries)?;
        #[cfg(not(target_os = "linux"))]
        return Err("Linux required");
    }
    Ok(json!({
        "timezone": zone,
        "files": entries.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        "swap": swap["entry"]
    }))
}

pub fn initramfs(p: &Value) -> Result<Value> {
    fields(
        p,
        &[
            "target",
            "boot",
            "dry_run",
            "encrypt",
            "drop_kms",
            "snapshots",
            "early_nvidia",
            "legacy_amdgpu",
        ],
    )?;
    let mut entries = Vec::new();
    if flag(p, "legacy_amdgpu")? {
        entries.push(("etc/modprobe.d/20-furros-amdgpu.conf", AMDGPU_LTS.into()));
    }
    if flag(p, "early_nvidia")? {
        entries.push((
            "etc/mkinitcpio.conf.d/furros-nvidia.conf",
            NVIDIA_MODULES.into(),
        ));
        entries.push((
            "etc/modprobe.d/80-furros-nvidia-sleep.conf",
            NVIDIA_SLEEP.into(),
        ));
    }
    if flag(p, "snapshots")? {
        entries.push(("etc/initcpio/install/sd-volatile", SD_VOLATILE_HOOK.into()));
    }
    flag(p, "drop_kms")?;
    flag(p, "encrypt")?;
    let hooks = system::hooks(p)?;
    entries.push((
        "etc/mkinitcpio.conf.d/furros.conf",
        hooks.as_str().ok_or("missing initramfs hooks")?.to_owned(),
    ));
    if !p["boot"].is_null() && !p["boot"].is_string() {
        return Err("invalid boot device");
    }
    if !flag(p, "dry_run")? {
        #[cfg(target_os = "linux")]
        linux::initramfs(p, &entries)?;
        #[cfg(not(target_os = "linux"))]
        return Err("Linux required");
    }
    Ok(json!(entries
        .iter()
        .map(|entry| entry.0)
        .collect::<Vec<_>>()))
}

#[cfg(any(target_os = "linux", test))]
fn awesome_config(stock: &str) -> String {
    let source = stock.replace("\r\n", "\n").replace('\r', "\n");
    let mut text = String::new();
    for line in source.split_inclusive('\n') {
        let start = line.trim_start_matches([' ', '\t']);
        let body = start.trim_end_matches([' ', '\t', '\n']);
        let replacement = if body.starts_with("beautiful.init(") && body.ends_with(')') {
            Some(r#"beautiful.init(os.getenv("HOME") .. "/.config/awesome/furros-theme.lua")"#)
        } else if body == r#"terminal = "xterm""# {
            Some(r#"terminal = "alacritty""#)
        } else {
            None
        };
        if let Some(replacement) = replacement {
            text.push_str(&line[..line.len() - start.len()]);
            text.push_str(replacement);
            if line.ends_with('\n') {
                text.push('\n');
            }
        } else {
            text.push_str(line);
        }
    }
    text.truncate(text.trim_end().len());
    text.push_str(
        r#"

awful.spawn.once("furros-firstrun")
awful.spawn.once("furros-picom")
awful.spawn.once("nm-applet")
awful.spawn.once("/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1")
awful.spawn.once("furros-wallpaper")
pcall(dofile, os.getenv("HOME") .. "/.config/awesome/furros-keys.lua")
"#,
    );
    text
}

#[cfg(target_os = "linux")]
pub(super) mod linux {
    use super::*;
    use crate::transaction::{check_device_mount, check_mount, ROOT};
    use std::{
        fs, io,
        os::{
            fd::AsFd,
            unix::fs::{symlink, OpenOptionsExt},
        },
        path::{Component, Path},
        process::{Command, Stdio},
    };

    fn io_step<T>(outcome: io::Result<T>) -> Result<T> {
        outcome.map_err(|error| {
            eprintln!("{error}");
            "cannot configure the installed system"
        })
    }

    fn program(tool: &str, args: &[&str], chroot: bool) -> Command {
        let mut cmd = if chroot {
            let mut cmd = Command::new("/usr/bin/arch-chroot");
            cmd.args([ROOT, tool]);
            cmd
        } else {
            Command::new(tool)
        };
        cmd.args(args)
            .env("LC_ALL", "C")
            .env("PATH", "/usr/bin")
            .stdin(Stdio::null());
        eprintln!("$ {cmd:?}");
        cmd
    }

    pub(crate) fn run(tool: &str, args: &[&str], chroot: bool, required: bool) -> Result<()> {
        let mut cmd = program(tool, args, chroot);
        // Keep the result JSON on stdout and stream command output on stderr.
        let stderr = io::stderr().as_fd().try_clone_to_owned();
        if let Ok(stderr) = stderr {
            let status = io_step(cmd.stdout(Stdio::from(stderr)).status())?;
            if !status.success() {
                eprintln!("{tool} exited with {status}");
                if required {
                    return Err("system configuration command failed");
                }
            }
        } else {
            let output = io_step(cmd.output())?;
            eprint!("{}", String::from_utf8_lossy(&output.stdout));
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
            if required && !output.status.success() {
                return Err("system configuration command failed");
            }
        }
        Ok(())
    }

    pub(crate) fn check_path(name: &str) -> io::Result<()> {
        let mut path = Path::new(ROOT).to_owned();
        let mut parts = Path::new(name).components().peekable();
        while let Some(part) = parts.next() {
            if !matches!(part, Component::Normal(_)) {
                return Err(io::Error::other("invalid configuration path"));
            }
            path.push(part);
            match path.symlink_metadata() {
                Ok(meta) if parts.peek().is_some() && meta.is_dir() => (),
                Ok(meta) if parts.peek().is_none() && meta.is_file() => (),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Ok(_) => {
                    return Err(io::Error::other(format!(
                        "unexpected file type at {}",
                        path.display()
                    )))
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub(crate) fn read(name: &str) -> Result<Option<String>> {
        io_step(check_path(name))?;
        match fs::read_to_string(Path::new(ROOT).join(name)) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => io_step(Err(error)),
        }
    }

    fn write(entries: &[(&str, String)]) -> Result<()> {
        io_step(defaults::write_files(Path::new(ROOT), entries))
    }

    fn set_timezone(name: &str) -> Result<()> {
        let root = Path::new(ROOT);
        let zones = root.join("usr/share/zoneinfo");
        let country = io_step(zones.join(name).canonicalize())?;
        if !country.starts_with(zones) || !country.is_file() {
            return Err("time zone is outside the installed system");
        }
        // Replace localtime itself. Never follow the existing symlink.
        io_step(check_path("etc/.furros-localtime-check"))?;
        let temp = root.join(format!("etc/.furros-localtime-{}", std::process::id()));
        io_step(symlink(format!("/usr/share/zoneinfo/{name}"), &temp))?;
        let result = fs::rename(&temp, root.join("etc/localtime"));
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        io_step(result)
    }

    fn genfstab(p: &Value, shared: bool) -> Result<()> {
        check_mount(p)?;
        let output = io_step(program("/usr/bin/genfstab", &["-U", ROOT], false).output())?;
        if !output.status.success() {
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
            return Err("cannot generate the installed filesystem table");
        }
        let generated = String::from_utf8(output.stdout).map_err(|_| "invalid filesystem table")?;
        let existing = read("etc/fstab")?.unwrap_or_default();
        let text =
            system::fstab(&json!({"text": format!("{existing}\n{generated}"),"shared": shared}))?;
        write(&[(
            "etc/fstab",
            text.as_str().ok_or("invalid filesystem table")?.into(),
        )])
    }

    fn input_method(p: &Value, settings: &Value) -> Result<()> {
        for (path, text) in files(&settings["create"])? {
            if read(path)?.is_none() {
                write(&[(path, text)])?;
            }
        }
        for (path, text) in files(&settings["append"])? {
            if let Some(content) =
                read(path)?.or_else(|| (path == "etc/environment").then(String::new))
            {
                write(&[(path, content + &text)])?;
            }
        }
        if settings["command"]
            .as_array()
            .is_some_and(|c| !c.is_empty())
        {
            check_mount(p)?;
            io_step(check_path("etc/xdg/kwinrc"))?;
            run(
                "/usr/bin/kwriteconfig6",
                &[
                    "--file",
                    "/etc/xdg/kwinrc",
                    "--group",
                    "Wayland",
                    "--key",
                    "InputMethod",
                    "/usr/share/applications/org.fcitx.Fcitx5.desktop",
                ],
                true,
                false,
            )?;
        }
        Ok(())
    }

    fn swap(p: &Value, config: &Value, result: &Value) -> Result<()> {
        if config["swap"] != "file" {
            return Ok(());
        }
        let size = config["size"].as_u64().ok_or("invalid swap size")?;
        let fstab = read("etc/fstab")?.ok_or("missing installed filesystem table")?;
        let root = Path::new(ROOT);
        check_mount(p)?;
        if config["filesystem"] == "btrfs" {
            check_device_mount(&root.join("swap"), p["target"].as_str())?;
            io_step(check_path("swap/swapfile"))?;
            let path = root.join("swap/swapfile");
            if path.symlink_metadata().is_ok() {
                return Err("swap file already exists");
            }
            run(
                "/usr/bin/btrfs",
                &[
                    "filesystem",
                    "mkswapfile",
                    "--size",
                    &format!("{size}m"),
                    "/mnt/furros/swap/swapfile",
                ],
                false,
                true,
            )?;
        } else {
            io_step(check_path("swapfile"))?;
            let path = root.join("swapfile");
            let mut file = io_step(
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&path),
            )?;
            let result = (|| {
                use std::io::Write;
                let block = vec![0; 1 << 20];
                for _ in 0..size {
                    io_step(file.write_all(&block))?;
                }
                io_step(file.sync_all())?;
                drop(file);
                check_mount(p)?;
                run("/usr/bin/mkswap", &["/mnt/furros/swapfile"], false, true)
            })();
            if result.is_err() {
                let _ = fs::remove_file(path);
            }
            result?;
        }
        let entry = result["entry"].as_str().ok_or("missing swap fstab entry")?;
        write(&[("etc/fstab", fstab + entry)])
    }

    fn release_super_space() -> Result<()> {
        // App menus and the Awesome layout selector can consume XKB's layout shortcut.
        for (path, expression) in [
            ("niri/config.kdl", r"/^\s*Mod+Space {/d"),
            ("hypr/hyprland.lua", r#"/^hl\.bind(mod \.\. " + Space"/d"#),
            ("sway/config", r"/^bindsym \$mod+space exec/d"),
            ("i3/config", r"/^bindsym \$mod+space exec/d"),
            ("qtile/config.py", r#"/Key(\[mod\], "space"/d"#),
            ("sxhkd/sxhkdrc", r"s/^super + {d,space}$/super + d/"),
            (
                "awesome/rc.lua",
                r#"/awful\.layout\.inc( *1)/ s/{ *modkey *,\? *}, *"space"/{ modkey, "Mod1" }, "space"/"#,
            ),
        ] {
            let name = format!("etc/skel/.config/{path}");
            if read(&name)?.is_some() {
                let target = format!("{ROOT}/{name}");
                run("/usr/bin/sed", &["-i", expression, &target], false, true)?;
            }
        }
        Ok(())
    }

    pub(super) fn system(
        p: &Value,
        config: &Value,
        zone: &str,
        locale: &Value,
        swap_result: &Value,
        entries: &[(&str, String)],
    ) -> Result<()> {
        genfstab(p, flag(config, "shared")?)?;
        check_mount(p)?;
        set_timezone(zone)?;
        let clock_args = if flag(config, "rtc_local")? {
            &["--systohc", "--localtime"][..]
        } else {
            &["--systohc"][..]
        };
        run("/usr/bin/hwclock", clock_args, true, false)?;
        write(&[(
            "etc/locale.gen",
            locale["generate"]
                .as_str()
                .ok_or("missing locale list")?
                .into(),
        )])?;
        check_mount(p)?;
        run("/usr/bin/locale-gen", &[], true, true)?;
        write(entries)?;
        const NIRI: &str = "etc/skel/.config/niri/config.kdl";
        if read(NIRI)?.is_some() {
            let expression = locale["niri"].as_str().ok_or("missing Niri layout")?;
            run(
                "/usr/bin/sed",
                &[
                    "-i",
                    expression,
                    "/mnt/furros/etc/skel/.config/niri/config.kdl",
                ],
                false,
                true,
            )?;
        }
        if config["desktop"] == "awesome" {
            let stock =
                read("etc/xdg/awesome/rc.lua")?.ok_or("missing stock Awesome configuration")?;
            write(&[("etc/skel/.config/awesome/rc.lua", awesome_config(&stock))])?;
        }
        input_method(p, &locale["input"])?;
        if config["toggle"] == "grp:win_space_toggle" {
            release_super_space()?;
        }
        swap(p, config, swap_result)
    }

    pub(super) fn initramfs(p: &Value, entries: &[(&str, String)]) -> Result<()> {
        check_mount(p)?;
        let boot = Path::new(ROOT).join("boot");
        if !io_step(boot.symlink_metadata())?.is_dir() {
            return Err("the installed boot directory is not a real directory");
        }
        check_device_mount(&boot, p["boot"].as_str())?;
        write(entries)?;
        if flag(p, "early_nvidia")? {
            for unit in [
                "nvidia-suspend.service",
                "nvidia-hibernate.service",
                "nvidia-resume.service",
            ] {
                run("/usr/bin/systemctl", &["enable", unit], true, false)?;
            }
        }
        check_mount(p)?;
        check_device_mount(&boot, p["boot"].as_str())?;
        run("/usr/bin/mkinitcpio", &["-P"], true, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Value {
        json!({"hostname":"furros-test","dry_run":true,"system":{
            "timezone":"Asia/Yekaterinburg","rtc_local":false,"shared":false,"locale":"ja_JP.UTF-8",
            "desktop":"gnome","engine":"anthy","layouts":["us","ru"],"toggle":"grp:alt_shift_toggle",
            "x11":false,"filesystem":"ext4","swap":"zram","size":4096
        }})
    }

    #[test]
    fn awesome_keeps_stock_configuration_and_applies_overrides() {
        let config = awesome_config("local awful = require('awful')\r\n\tbeautiful.init(gears.filesystem.get_themes_dir() .. 'default/theme.lua')\r\n  terminal = \"xterm\" \r\n-- local settings\r\n");
        assert!(config.contains("local awful = require('awful')\n"));
        assert!(config.contains(
            "\tbeautiful.init(os.getenv(\"HOME\") .. \"/.config/awesome/furros-theme.lua\")\n"
        ));
        assert!(config.contains("  terminal = \"alacritty\"\n-- local settings\n\n"));
        assert!(config.contains("awful.spawn.once(\"nm-applet\")\n"));
        assert!(config.ends_with(
            "pcall(dofile, os.getenv(\"HOME\") .. \"/.config/awesome/furros-keys.lua\")\n"
        ));
    }

    #[test]
    fn configuration_has_fixed_files_and_validated_inputs() {
        let base = setup();
        let result = defaults::configure(&base).unwrap();
        for path in [
            "etc/udisks2/mount_options.conf",
            "etc/dconf/db/local.d/20-furros-input-sources",
            "etc/systemd/zram-generator.conf",
            "etc/locale.conf",
        ] {
            assert!(
                result["files"].as_array().unwrap().contains(&json!(path)),
                "{path}"
            );
        }
        for (field, invalid) in [
            ("timezone", json!("../../etc/passwd")),
            ("timezone", json!("/UTC")),
            ("locale", json!("en_US.UTF-8\nLC_ALL=C")),
            ("swap", json!("arbitrary")),
            ("command", json!(["rm", "-rf", "/"])),
            ("x11", json!("false")),
        ] {
            let mut request = base.clone();
            request["system"][field] = invalid;
            assert!(defaults::configure(&request).is_err(), "{field}");
        }
    }

    #[test]
    fn explicit_choices_for_fixed_initramfs_data() {
        let mut p = json!({"dry_run":true,"encrypt":true,"drop_kms":true,"snapshots":true,
                           "early_nvidia":true,"legacy_amdgpu":false});
        let names = initramfs(&p).unwrap();
        assert_eq!(
            names,
            json!([
                "etc/mkinitcpio.conf.d/furros-nvidia.conf",
                "etc/modprobe.d/80-furros-nvidia-sleep.conf",
                "etc/initcpio/install/sd-volatile",
                "etc/mkinitcpio.conf.d/furros.conf"
            ])
        );
        p["script"] = json!("anything");
        assert!(initramfs(&p).is_err());
    }
}
