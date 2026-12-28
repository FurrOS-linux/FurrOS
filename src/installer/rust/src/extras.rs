//! Optional application bundles are selected by catalog ID. Offline images
//! keep optional network transactions separate from the verified base.
use crate::{
    bootstrap::capture, defaults, json, mirrors, network, packages, preflight::CATALOG, strings,
    transaction::ROOT, Result, Value,
};
use std::{
    fs,
    io::{BufRead, Read, Write},
    path::Path,
};

pub struct Questions<'a> {
    pub interactive: bool,
    pub input: &'a mut dyn BufRead,
}
impl Questions<'_> {
    // A skip response from an older frontend must never authorize disk writes.
    pub fn confirm_download(
        &mut self,
        out: &mut impl Write,
        action: &str,
        detail: &str,
    ) -> Result<()> {
        if !self.interactive {
            return Err("interactive download confirmation unavailable");
        }
        let prompt = json!({"title":"Arch Lite","detail":detail,"action":action});
        writeln!(out, "@@C {prompt}")
            .and_then(|_| out.flush())
            .map_err(|_| "cannot request download confirmation")?;
        let mut answer = String::new();
        Read::take(&mut *self.input, 32)
            .read_line(&mut answer)
            .map_err(|_| "missing download confirmation")?;
        if answer.trim() != action {
            return Err(if action == "retry" {
                "download stopped after partitioning"
            } else {
                "download cancelled before partitioning"
            });
        }
        Ok(())
    }

    pub fn skip(&mut self, report: &mut impl Write, title: &str, detail: &str) -> Result<()> {
        if self.interactive {
            let prompt = json!({"title":title,"detail":detail});
            let mut answer = String::new();
            if writeln!(report, "@@C {prompt}")
                .and_then(|_| report.flush())
                .is_err()
                || Read::take(&mut *self.input, 32)
                    .read_line(&mut answer)
                    .is_err()
                || answer.trim() != "skip"
            {
                return Err("installation cancelled after optional component failure");
            }
        }
        let _ = writeln!(report, "@@W {title}: {detail}");
        Ok(())
    }
}
pub fn selected(p: &Value, key: &str) -> Result<Vec<&'static Value>> {
    let Some(value) = p.get(key) else {
        return Ok(vec![]);
    };
    let names = strings(value)?;
    let choices = CATALOG["apps"].as_array().ok_or("missing bundle catalog")?;
    let result: Vec<_> = choices
        .iter()
        .filter(|row| row["id"].as_str().is_some_and(|s| names.contains(&s)))
        .collect();
    if names
        .iter()
        .any(|id| !result.iter().any(|r| r["id"] == *id))
    {
        return Err("unknown bundle");
    }
    Ok(result)
}
pub fn multilib(p: &Value, key: &str) -> Result<bool> {
    Ok(selected(p, key)?.iter().any(|row| row["multilib"] == true))
}
fn chroot(args: &[&str]) -> Result<String> {
    capture("/usr/bin/arch-chroot", &[&[ROOT][..], args].concat())
}
pub fn live(p: &mut Value, ask: &mut Questions, report: &mut impl Write) -> Result<()> {
    live_with(
        p,
        ask,
        report,
        |multi, cmd, report| {
            mirrors::rank(&Path::new(ROOT).join("etc/pacman.d/mirrorlist"), |_, _| {})?;
            if multi {
                chroot(&[
                    "sed",
                    "-i",
                    r"/^#\[multilib\]/,+1 s/^#//",
                    "/etc/pacman.conf",
                ])?;
            }
            network::download(cmd, true, report)
        },
        |args| chroot(args).map(|_| ()),
    )
}
fn live_with<W: Write>(
    p: &mut Value,
    ask: &mut Questions,
    report: &mut W,
    fetch: impl FnOnce(bool, &[&str], &mut W) -> Result<()>,
    install: impl FnOnce(&[&str]) -> Result<()>,
) -> Result<()> {
    let wanted = selected(p, "live_apps")?;
    if wanted.is_empty() {
        return Ok(());
    }
    let mut list = Vec::<String>::new();
    for row in wanted {
        let packages = packages::bundle(
            &json!({"desktop":p["desktop"],"ui_lang":p["ui_lang"].as_str().unwrap_or("ru"),"packages":row["packages"]}),
        )?;
        for name in strings(&packages)? {
            if !list.iter().any(|s| s == name) {
                list.push(name.to_owned())
            }
        }
    }
    let names: Vec<_> = list.iter().map(String::as_str).collect();
    if !names.is_empty() {
        let _ = writeln!(
            report,
            "@@P 68.0 {}",
            if p["ui_lang"] == "en" {
                "Downloading selected applications"
            } else {
                "Скачиваю выбранные программы"
            }
        );
        let result = fetch(
            multilib(p, "live_apps")?,
            &[&["-Syuw", "--needed", "--noconfirm"][..], &names].concat(),
            report,
        );
        if let Err(e) = result {
            return ask.skip(report, "Optional applications", e);
        }
        install(&[&["pacman", "-Su", "--needed", "--noconfirm"][..], &names].concat())?;
    }
    p["apps"] = p["live_apps"].clone();
    Ok(())
}
const HUD:&str="legacy_layout=false\nfps\nframetime\ncpu_stats\ncpu_temp\ngpu_stats\ngpu_temp\nram\nvram\nposition=top-left\nround_corners=8\nbackground_alpha=0.6\nbackground_color=1E1418\ntext_color=FFF4EC\ngpu_color=7FF0F0\ncpu_color=FF8CBE\nfps_color_change\ntoggle_hud=Shift_R+F12\n";
pub fn setup(p: &Value, devices: &Value, report: &mut impl Write) -> Result<bool> {
    let _ = writeln!(report, "@@S extras");
    #[cfg(target_os = "linux")]
    crate::transaction::check_mount(devices)?;
    let root = Path::new(ROOT);
    let has = |id: &str| {
        p["apps"]
            .as_array()
            .is_some_and(|items| items.iter().any(|x| x == id))
    };
    if has("aur") {
        let _ = writeln!(
            report,
            "@@W AUR helpers can be installed after the first login."
        );
    }
    if has("flatpak")
        || has("gaming")
        || (p["offline"] != true && root.join("usr/bin/flatpak").is_file())
    {
        let _ = writeln!(report, "@@P 88.0 Flathub");
        if chroot(&[
            "timeout",
            "--kill-after=5s",
            "45s",
            "flatpak",
            "remote-add",
            "--if-not-exists",
            "flathub",
            "https://dl.flathub.org/repo/flathub.flatpakrepo",
        ])
        .is_err()
        {
            let _ = writeln!(
                report,
                "@@W Flathub unavailable. Add the remote after the first login."
            );
        }
    }
    if has("gaming") {
        let user = p["username"].as_str().ok_or("missing username")?;
        let _ = chroot(&["usermod", "-aG", "gamemode", user]);
        let hud = format!("home/{user}/.config/MangoHud");
        defaults::write_files(
            root,
            &[
                (
                    "etc/gamemode.ini",
                    "[general]\nrenice=10\nsoftrealtime=auto\nioprio=0\ninhibit_screensaver=1\n\n[custom]\nstart=/usr/local/bin/furros-wallpaper --game-start\nend=/usr/local/bin/furros-wallpaper --game-end\n"
                        .into(),
                ),
                (&format!("{hud}/MangoHud.conf"), HUD.into()),
                ("etc/modules-load.d/furros-ntsync.conf", "ntsync\n".into()),
                (
                    "etc/udev/rules.d/80-furros-ntsync.rules",
                    "KERNEL==\"ntsync\", MODE=\"0666\"\n".into(),
                ),
            ],
        )
        .map_err(|_| "cannot configure gaming tools")?;
        chroot(&["chown", "-R", &format!("{user}:{user}"), &format!("/{hud}")])?;
        let _ = writeln!(
            report,
            "@@W Bottles, Heroic and ProtonPlus are available from Flathub."
        );
    }
    if !has("snapshots") || p["filesystem"] != "btrfs" {
        return Ok(false);
    }
    let _ = writeln!(report, "@@P 89.0 Snapper");
    let device = devices["target"]
        .as_str()
        .ok_or("missing snapshot device")?;
    let path = "/mnt/furros/.snapshots";
    #[cfg(target_os = "linux")]
    crate::transaction::check_device_mount(Path::new(path), Some(device))?;
    capture("/usr/bin/umount", &[path])?;
    fs::remove_dir(path).map_err(|_| "cannot release snapshot directory")?;
    chroot(&["snapper", "--no-dbus", "-c", "root", "create-config", "/"])?;
    chroot(&["btrfs", "subvolume", "delete", "/.snapshots"])?;
    capture(
        "/usr/bin/mount",
        &[
            "--mkdir",
            "-t",
            "btrfs",
            "-o",
            "noatime,compress=zstd:1,subvol=@snapshots",
            device,
            path,
        ],
    )?;
    chroot(&[
        "snapper",
        "--no-dbus",
        "-c",
        "root",
        "set-config",
        "TIMELINE_LIMIT_HOURLY=5",
        "TIMELINE_LIMIT_DAILY=7",
        "TIMELINE_LIMIT_WEEKLY=2",
        "TIMELINE_LIMIT_MONTHLY=0",
        "TIMELINE_LIMIT_YEARLY=0",
        "NUMBER_LIMIT=10",
        "NUMBER_LIMIT_IMPORTANT=5",
        "ALLOW_GROUPS=wheel",
        "SYNC_ACL=yes",
    ])?;
    chroot(&[
        "systemctl",
        "enable",
        "snapper-timeline.timer",
        "snapper-cleanup.timer",
        "grub-btrfsd.service",
    ])?;
    let file = "etc/default/grub-btrfs/config";
    let mut text =
        fs::read_to_string(root.join(file)).map_err(|_| "missing grub-btrfs configuration")?;
    text+="\n# FurrOS\nGRUB_BTRFS_SNAPSHOT_KERNEL_PARAMETERS=\"systemd.volatile=overlay systemd.mask=systemd-remount-fs.service\"\nGRUB_BTRFS_TITLE_FORMAT=(\"date\" \"type\" \"description\")\n";
    defaults::write_file(root, file, text.as_bytes(), None)
        .map_err(|_| "cannot configure grub-btrfs")?;
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interactive_skip_requires_answer() {
        for answer in ["skip\n", "abort\n", ""] {
            let mut input = answer.as_bytes();
            let mut ask = Questions {
                interactive: true,
                input: &mut input,
            };
            assert_eq!(
                ask.skip(&mut Vec::new(), "x", "y").is_ok(),
                answer == "skip\n"
            );
        }
    }
    #[test]
    fn independent_bundle_sets() {
        let p = json!({"apps":["office"],"live_apps":["gaming"]});
        assert!(multilib(&p, "live_apps").unwrap());
        assert!(!multilib(&p, "apps").unwrap());
        assert!(selected(&json!({"apps":["--sysroot"]}), "apps").is_err());
    }
}

#[test]
fn live_apps_are_optional_and_installed_only_after_fetch() {
    let mut ask = Questions {
        interactive: false,
        input: &mut std::io::empty(),
    };
    let mut plan = json!({"apps":[],"desktop":"xfce","offline":true});
    live_with(
        &mut plan,
        &mut ask,
        &mut Vec::new(),
        |_, _, _| panic!(),
        |_| panic!(),
    )
    .unwrap();
    plan["live_apps"] = json!(["office", "chat"]);
    live_with(
        &mut plan,
        &mut ask,
        &mut Vec::new(),
        |_, _, _| Err("lost connection"),
        |_| panic!(),
    )
    .unwrap();
    assert_eq!(plan["apps"], json!([]));
    let check = |args: &[&str]| {
        assert!(args.contains(&"libreoffice-fresh"));
        assert!(args.contains(&"telegram-desktop"));
        assert!(!args.contains(&"linux"));
    };
    live_with(
        &mut plan,
        &mut ask,
        &mut Vec::new(),
        |_, args, _| {
            check(args);
            assert_eq!(args[0], "-Syuw");
            Ok(())
        },
        |args| {
            check(args);
            assert_eq!(args[0], "pacman");
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(plan["apps"], plan["live_apps"]);
}
