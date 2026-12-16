//! Casper media use the same validated plan, disk identity checks and volume guard.
pub fn active() -> bool {
    std::path::Path::new("/usr/share/furros/ubuntu-live").is_file()
}
pub fn medium() -> Option<&'static str> {
    ["/cdrom", "/run/live/medium"].into_iter().find(|p| {
        std::path::Path::new(p)
            .join("casper/filesystem.squashfs")
            .is_file()
    })
}

#[cfg(target_os = "linux")]
pub use linux::{deploy, prepare};
#[cfg(target_os = "linux")]
mod linux {
    use crate::{strings, transaction, Result, Value};
    use std::{
        io::Write,
        path::Path,
        process::{Command, Stdio},
    };
    const HELPER: &str = "/usr/lib/furros/ubuntu-target";
    pub struct Prepared {
        image: String,
        session: &'static str,
        packages: Vec<&'static str>,
    }
    fn run(cmd: &mut Command, err: &'static str) -> Result<()> {
        if cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            Ok(())
        } else {
            Err(err)
        }
    }
    fn selection(p: &Value) -> Result<(&'static str, Vec<&'static str>)> {
        let id = p["desktop"].as_str().ok_or("missing Ubuntu desktop")?;
        let (session, desktop) = include_str!("../ubuntu-desktops.tsv")
            .lines()
            .filter_map(|row| row.split_once('\t'))
            .find(|(name, _)| *name == id)
            .and_then(|(_, rest)| rest.split_once('\t'))
            .ok_or("unknown Ubuntu desktop")?;
        let mut packages: Vec<_> = desktop
            .split_ascii_whitespace()
            .filter(|v| *v != "-")
            .collect();
        for app in strings(
            &p[if p["offline"] == true {
                "live_apps"
            } else {
                "apps"
            }],
        )? {
            packages.extend(
                match app {
                    "browser-firefox" => "",
                    "browser-none" => "no-firefox",
                    "browser-chromium" => "no-firefox fp:org.chromium.Chromium",
                    "office" => "libreoffice",
                    "media" => "vlc mpv audacity",
                    "graphics" => "gimp inkscape krita",
                    "gaming" => "gamemode mangohud lutris wine gamescope fp:com.valvesoftware.Steam",
                    "chat" => "fp:org.telegram.desktop fp:com.discordapp.Discord",
                    "stream" => "obs-studio",
                    "dev" => "build-essential git cmake python3-pip npm rustup fp:com.visualstudio.code",
                    "flatpak" => "fp:com.github.tchx84.Flatseal fp:io.github.flattool.Warehouse",
                    "bluetooth" => "bluez blueman",
                    "printing" => "cups system-config-printer",
                    "a11y" => "orca",
                    "snapshots" => "snapper",
                    _ => return Err("bundle unavailable on Ubuntu"),
                }
                .split_ascii_whitespace(),
            );
        }
        Ok((session, packages))
    }
    pub fn prepare(p: &Value, out: &mut impl Write) -> Result<Prepared> {
        let _ = writeln!(out, "@@S prepare\n@@P 3.0 Ubuntu · Casper");
        if p["layouts"].as_array().is_none_or(|a| a.is_empty())
            || p["timezone"].as_str().is_none_or(str::is_empty)
            || p["locale"].as_str().is_none_or(str::is_empty)
            || p["hostname"].as_str().is_none_or(str::is_empty)
            || !matches!(p["ui_lang"].as_str(), Some("ru" | "en" | "es" | "pl"))
        {
            return Err("missing Ubuntu settings");
        }
        if p["kernel"] != "linux" {
            return Err("Ubuntu kernel unavailable");
        }
        if p["mode"] == "whole" && p["encrypt"] == true && !Path::new("/sys/firmware/efi").is_dir() {
            return Err("encrypted BIOS installs require a separate unencrypted /boot");
        }
        let (session, packages) = selection(p)?;
        let image = format!(
            "{}/casper/filesystem.squashfs",
            super::medium().ok_or("missing Ubuntu medium")?
        );
        for f in [
            HELPER,
            "/usr/bin/unsquashfs",
            "/usr/bin/chroot",
            "/usr/bin/unshare",
            "/usr/bin/furrboot-install",
        ] {
            if !Path::new(f).is_file() {
                return Err("incomplete Ubuntu image");
            }
        }
        run(
            Command::new("/usr/bin/unsquashfs").args(["-s", &image]),
            "cannot read Ubuntu filesystem",
        )?;
        if !packages.is_empty() {
            let _ = writeln!(out, "@@S download\n@@P 8.0 APT");
            run(
                Command::new(HELPER).args(["fetch", session]).args(&packages),
                "APT download failed before partitioning",
            )?;
        }
        Ok(Prepared {
            image,
            session,
            packages,
        })
    }
    pub fn deploy(p: &Value, d: &Value, prepared: Prepared, out: &mut impl Write) -> Result<()> {
        transaction::check_mount(d)?;
        let esp = "/boot/efi";
        transaction::check_device_mount(
            &Path::new(transaction::ROOT).join(&esp[1..]),
            Some(d["esp"].as_str().ok_or("missing ESP")?),
        )?;
        let _ = writeln!(out, "@@S packages\n@@P 50.0 Ubuntu · SquashFS");
        run(
            Command::new("/usr/bin/unsquashfs").args([
                "-no-progress",
                "-f",
                "-d",
                transaction::ROOT,
                "-exclude-list",
                "boot/efi",
                "dev",
                "proc",
                "sys",
                "run",
                ";",
                &prepared.image,
            ]),
            "cannot unpack Ubuntu filesystem",
        )?;
        transaction::check_mount(d)?;
        let _ = writeln!(out, "@@S configure\n@@P 66.0 Ubuntu");
        let text = |key: &str| p[key].as_str().unwrap_or("");
        let layouts = strings(&p["layouts"])?.join(",");
        let mut setup = Command::new("/usr/bin/unshare");
        setup
            .args([
                "--mount",
                "--propagation",
                "private",
                HELPER,
                "configure",
                esp,
                d["root"].as_str().ok_or("missing root")?,
                text("hostname"),
                text("timezone"),
                text("locale"),
                text("desktop"),
                text("swap"),
                &p["swap_size_mb"].as_u64().unwrap_or(4096).to_string(),
                text("wallpaper"),
                text("ui_lang"),
                &layouts,
                text("layout_toggle"),
            ])
            .args(&prepared.packages);
        run(&mut setup, "Ubuntu configuration failed")?;
        crate::branding::apply(p, d, out)?;
        crate::postinstall::account(p, d, false, out)?;
        transaction::check_mount(d)?;
        let login = match prepared.session {
            "gnome" => "GDM",
            "console" => "TTY",
            _ => "SDDM",
        };
        let boot = if Path::new("/sys/firmware/efi").is_dir() {
            "FurrBoot"
        } else {
            "GRUB"
        };
        let _ = writeln!(
            out,
            "@@S desktop\n@@P 84.0 {login}\n@@S boot\n@@P 90.0 {boot}"
        );
        run(
            Command::new("/usr/bin/unshare").args([
                "--mount",
                "--propagation",
                "private",
                HELPER,
                "boot",
                esp,
                prepared.session,
                text("username"),
                if p["autologin"] == true { "yes" } else { "no" },
                text("disk"),
                text("mode"),
            ]),
            "Ubuntu boot configuration failed",
        )
    }
    #[test]
    fn gnome_installs_its_lock_screen_provider() {
        let p = crate::json!({"desktop":"gnome","offline":false,"apps":[]});
        let (session, packages) = selection(&p).unwrap();
        assert_eq!(session, "gnome");
        assert!(packages.contains(&"gdm3"));
    }
    #[test]
    fn apt_selection_is_closed() {
        let mut p = crate::json!({"desktop":"xfce","offline":true,"live_apps":[]});
        assert!(selection(&p).unwrap().1.is_empty());
        for desktop in crate::preflight::CATALOG["desktops"].as_array().unwrap() {
            p["desktop"] = desktop["id"].clone();
            assert_eq!(selection(&p).is_ok(), desktop["id"] != "deepin", "{desktop}");
        }
        p["desktop"] = crate::json!("xfce");
        p["live_apps"] = crate::json!(["office", "stream"]);
        assert_eq!(selection(&p).unwrap().1, ["libreoffice", "obs-studio"]);
        p["live_apps"] = crate::json!(["chat", "browser-chromium"]);
        assert_eq!(selection(&p).unwrap().1, [
            "fp:org.telegram.desktop", "fp:com.discordapp.Discord",
            "no-firefox", "fp:org.chromium.Chromium"
        ]);
        p["live_apps"] = crate::json!(["--option"]);
        assert!(selection(&p).is_err());
    }
}
