//! Casper media use the same validated plan, disk identity checks and volume guard.
#[path = "../ubuntu_apps.rs"]
mod apps;
pub fn offline_desktop(id: &str) -> bool {
    active() && apps::offline_desktop(id)
}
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
    use crate::{installation_step::Step, recovery, strings, transaction, Result, Value};
    use std::{
        io::{BufRead, BufReader, Write},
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

    // Both tools print additional diagnostics. Only relay known milestones to
    // the UI so a filename or a package script cannot write protocol records.
    fn progress(
        mut reader: impl BufRead,
        extracting: bool,
        out: &mut impl Write,
    ) -> std::io::Result<()> {
        let mut last = 0;
        let mut line = Vec::new();
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            let value = line.trim_ascii();
            let (step, message) = if extracting {
                let Some(percent) = std::str::from_utf8(value)
                    .ok()
                    .and_then(|v| v.parse::<u16>().ok())
                    .filter(|&v| v <= 100)
                else {
                    continue;
                };
                (500 + percent * 16 / 10, "Ubuntu · SquashFS")
            } else {
                match value {
                    b"FURROS_CONFIG_LOCALE" => (666, "Ubuntu · Locale"),
                    b"FURROS_CONFIG_DEBS" => (673, "Ubuntu · APT"),
                    b"FURROS_CONFIG_SYSTEM" => (681, "Ubuntu"),
                    b"FURROS_CONFIG_BOOT" => (691, "Ubuntu · initramfs"),
                    _ => continue,
                }
            };
            if step > last && step > 500 {
                last = step;
                let _ = writeln!(out, "@@P {}.{} {message}", step / 10, step % 10);
            }
        }
    }

    fn run_with_progress(
        cmd: &mut Command,
        extracting: bool,
        out: &mut impl Write,
        err: &'static str,
    ) -> Result<()> {
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| err)?;
        let stream = child.stdout.take().ok_or(err)?;
        // Always reap the child before allowing rollback to unmount its target.
        let read = progress(BufReader::new(stream), extracting, out);
        let status = child.wait().map_err(|_| err)?;
        if status.success() && read.is_ok() {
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
            let (_, tokens) = super::apps::selection(app).ok_or("bundle unavailable on Ubuntu")?;
            // The offline checkbox adds Chromium at the first connected
            // login. Keep Firefox usable in the meantime, just like Arch.
            packages.extend(tokens.split_ascii_whitespace().filter(|token| {
                !(p["offline"] == true && app == "browser-chromium" && *token == "no-firefox")
            }));
        }
        Ok((session, packages))
    }
    pub fn prepare(p: &Value, out: &mut impl Write) -> Result<Prepared> {
        let _ = writeln!(out, "@@S prepare\n@@P 3.0 Ubuntu · Casper");
        if p["layouts"].as_array().is_none_or(|a| a.is_empty())
            || p["timezone"].as_str().is_none_or(str::is_empty)
            || p["locale"].as_str().is_none_or(str::is_empty)
            || p["hostname"].as_str().is_none_or(str::is_empty)
            || !matches!(
                p["ui_lang"].as_str(),
                Some("ru" | "en" | "es" | "pl" | "de")
            )
        {
            return Err("missing Ubuntu settings");
        }
        if p["kernel"] != "linux" {
            return Err("Ubuntu kernel unavailable");
        }
        if p["mode"] == "whole" && p["encrypt"] == true && !Path::new("/sys/firmware/efi").is_dir()
        {
            return Err("encrypted BIOS installs require a separate unencrypted /boot");
        }
        let (session, packages) = selection(p)?;
        if p["offline"] == true {
            let session_file = format!("/usr/share/xsessions/{session}.desktop");
            let wayland = format!("/usr/share/wayland-sessions/{session}.desktop");
            if !Path::new(&session_file).is_file() && !Path::new(&wayland).is_file() {
                return Err("incomplete Ubuntu image");
            }
        }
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
                Command::new(HELPER)
                    .args(["fetch", session])
                    .args(&packages),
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
        run_with_progress(
            Command::new("/usr/bin/unsquashfs").args([
                "-percentage",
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
            true,
            out,
            "cannot unpack Ubuntu filesystem",
        )?;
        transaction::check_mount(d)?;
        recovery::completed(Step::Base)?;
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
        run_with_progress(&mut setup, false, out, "Ubuntu configuration failed")?;
        crate::branding::apply(p, d, false, out)?;
        recovery::completed(Step::Configured)?;
        crate::postinstall::account(p, d, false, out)?;
        transaction::check_mount(d)?;
        recovery::completed(Step::Account)?;
        let login = match prepared.session {
            "gnome" => "GDM",
            "console" => "TTY",
            _ => "SDDM",
        };
        let fw = crate::firmware::for_install()?;
        if p["mode"] != "whole" {
            fw.require_shared()?;
        }
        let boot = if fw != crate::firmware::Firmware::Bios {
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
        )?;
        if fw != crate::firmware::Firmware::Bios {
            transaction::check_mount(d)?;
            transaction::check_device_mount(
                &Path::new(transaction::ROOT).join(&esp[1..]),
                Some(d["esp"].as_str().ok_or("missing ESP")?),
            )?;
            let entry = crate::efi::verify_entry(&d["esp"], r"\EFI\FurrOS\furrboot.efi");
            if p["mode"] != "whole" {
                entry?;
            } else if entry.is_err() {
                // target.sh checked the fallback against the primary image.
                let _ = writeln!(
                    out,
                    "@@W FurrBoot: firmware entry unavailable. Use EFI/BOOT/BOOTX64.EFI on the installation disk."
                );
            }
        }
        recovery::completed(Step::Loader)
    }
    #[test]
    fn extraction_reports_only_real_forward_progress() {
        let input = b"Parallel unsquashfs\n0\n10\n10\n9\n101\n@@P 100.0 OK\n50\r\n100\n";
        let mut out = Vec::new();
        progress(&input[..], true, &mut out).unwrap();
        progress(
            &b"FURROS_CONFIG_LOCALE\n99\nFURROS_CONFIG_BOOT\nFURROS_CONFIG_DEBS\n"[..],
            false,
            &mut out,
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        let values: Vec<_> = text
            .lines()
            .map(|l| l.split_whitespace().nth(1).unwrap())
            .collect();
        assert_eq!(values, ["51.6", "58.0", "66.0", "66.6", "69.1"]);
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
            assert_eq!(
                selection(&p).is_ok(),
                desktop["id"] != "deepin",
                "{desktop}"
            );
        }
        p["desktop"] = crate::json!("xfce");
        p["live_apps"] = crate::json!(["office", "stream"]);
        assert_eq!(selection(&p).unwrap().1, ["libreoffice", "obs-studio"]);
        p["live_apps"] = crate::json!(["chat", "browser-chromium"]);
        assert_eq!(
            selection(&p).unwrap().1,
            [
                "fp:org.telegram.desktop",
                "fp:com.discordapp.Discord",
                "fp:org.chromium.Chromium"
            ]
        );
        p["desktop"] = crate::json!("kde");
        p["live_apps"] = crate::json!([]);
        assert_eq!(selection(&p).unwrap(), ("plasma", vec![]));
        let online = crate::json!({"desktop":"xfce","offline":false,"apps":["browser-chromium"]});
        assert_eq!(
            selection(&online).unwrap().1,
            ["no-firefox", "fp:org.chromium.Chromium"]
        );
        p["live_apps"] = crate::json!(["--option"]);
        assert!(selection(&p).is_err());
    }
}
