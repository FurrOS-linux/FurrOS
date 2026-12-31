//! Execute only internally generated storage recipes. Never accept commands from the UI.
pub mod live_resize;
mod shared;
mod shrink;
use super::{
    identity::Targets, inventory, json, keep_windows, partition, plan::device, probe, probe::table,
    storage, strings, Result, Value,
};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn run(args: &[&str], secret: Option<&str>) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Err("Linux required");
    }
    let (program, rest) = args.split_first().ok_or("missing storage command")?;
    let mut child = Command::new(format!("/usr/bin/{program}"))
        .args(rest)
        .env("LC_ALL", "C")
        .stdin(if secret.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .spawn()
        .map_err(|_| "cannot start storage command")?;
    let written = if let Some(pass) = secret {
        child
            .stdin
            .take()
            .is_some_and(|mut pipe| pipe.write_all(pass.as_bytes()).is_ok())
    } else {
        true
    };
    if !child.wait().is_ok_and(|s| s.success()) || !written {
        return Err(match *program {
            "cryptsetup" => "LUKS setup failed",
            "mount" | "umount" => "mount operation failed",
            "sgdisk" => "GPT update failed",
            "ntfs-3g.probe" => "Windows volume is busy or hibernated. Fully shut down Windows.",
            _ => "storage command failed",
        });
    }
    Ok(())
}

pub struct Volumes {
    pub state: Value,
    pub protected: Option<Value>,
    mounted: bool,
    crypt: bool,
}
impl Drop for Volumes {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
impl Volumes {
    pub fn release(&mut self) -> Result<()> {
        #[cfg(target_os = "linux")]
        {
            if self.mounted {
                super::transaction::check_mount(&self.state)?;
                let _ = run(
                    &[
                        "gpgconf",
                        "--homedir",
                        "/mnt/furros/etc/pacman.d/gnupg",
                        "--kill",
                        "all",
                    ],
                    None,
                );
                if run(&["umount", "-R", "/mnt/furros"], None).is_err() {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    super::transaction::check_mount(&self.state)?;
                    run(&["umount", "-R", "/mnt/furros"], None)?;
                    eprintln!("Installer: /mnt/furros unmounted successfully on retry.");
                }
                self.mounted = false;
            }
            if self.crypt {
                run(&["cryptsetup", "close", "cryptroot"], None)?;
                self.crypt = false;
            }
        }
        Ok(())
    }
}

fn unused(path: &str) -> Result<()> {
    if !probe::read("/usr/bin/lsblk", &["-ln", "-o", "MOUNTPOINTS", "--", path])?
        .trim()
        .is_empty()
    {
        return Err("target is still mounted");
    }
    Ok(())
}
fn check_disk(path: &str) -> Result<()> {
    let source = inventory::live_source().ok_or("cannot identify live medium")?;
    let rows: Value = serde_json::from_str(&probe::read(
        "/usr/bin/lsblk",
        &[
            "-Jb",
            "--tree",
            "-o",
            "PATH,FSTYPE,LABEL,MOUNTPOINT",
            "--",
            path,
        ],
    )?)
    .map_err(|_| "invalid disk tree")?;
    let tree = &rows["blockdevices"][0];
    if tree["path"] != path || inventory::live(tree, &source) {
        return Err("cannot overwrite live medium");
    }
    Ok(())
}
fn settle(path: &str, targets: &Targets) -> Result<()> {
    run(&["partprobe", path], None)?;
    run(&["udevadm", "settle"], None)?;
    targets.verify_after_reread()
}
fn child(part: &Value, disk: &str) -> Result<()> {
    let name = disk.strip_prefix("/dev/").ok_or("invalid disk path")?;
    let info = probe::info(part)?;
    if info["type"] != "part" || info["pkname"] != name || !(info["ro"] == false || info["ro"] == 0)
    {
        return Err("unexpected partition after GPT update");
    }
    Ok(())
}
fn whole(p: &Value, targets: &Targets, dry: bool) -> Result<Value> {
    let disk = device(&p["disk"])?;
    let uefi = dry || Path::new("/sys/firmware/efi").is_dir();
    let mut request = json!({"disk":disk,"uefi":uefi});
    let layout = storage::whole(&request)?;
    if dry {
        return Ok(layout);
    }
    let write = targets.whole(disk, uefi)?;
    check_disk(disk)?;
    let list = probe::read("/usr/bin/lsblk", &["-lnpo", "PATH,TYPE", "--", disk])?;
    let mut parts = Vec::new();
    for row in list.lines() {
        let mut fields = row.split_whitespace();
        match (fields.next(), fields.next()) {
            (Some(d), Some("disk")) if d == disk => (),
            (Some(part), Some("part")) => {
                child(&json!(part), disk)?;
                parts.push(part)
            }
            _ => return Err("close mapped or RAID devices before installing"),
        }
    }
    for part in parts.into_iter().rev() {
        let _ = run(&["swapoff", part], None);
        let _ = run(&["umount", "--all-targets", part], None);
    }
    run(&["udevadm", "settle"], None)?;
    unused(disk)?;
    targets.verify()?;
    partition::apply(&write)?;
    settle(disk, targets)?;
    request["table"] = table(disk)?;
    storage::whole(&request)?;
    for part in ["boot", "root", "bios"] {
        if !layout[part].is_null() {
            child(&layout[part], disk)?
        }
    }
    if let Some(bios) = layout["bios"].as_str() {
        unused(bios)?;
        run(
            &[
                "dd",
                "if=/dev/zero",
                &format!("of={bios}"),
                "bs=1M",
                "count=1",
                "conv=fsync",
                "status=none",
            ],
            None,
        )?;
    }
    Ok(layout)
}
fn format(p: &Value, layout: &Value, targets: &Targets, dry: bool) -> Result<Volumes> {
    let encrypted = p["encrypt"] == true;
    let fs = p["filesystem"].as_str().unwrap_or("ext4");
    let recipe = storage::filesystems(
        &json!({"mode":p["mode"],"filesystem":fs,"encrypt":encrypted,
        "swap":p["swap"].as_str().unwrap_or("zram"),"root":layout["root"],"boot":layout["boot"],"esp":layout["esp"]}),
    )?;
    let shared = !layout["esp"].is_null();
    let mut guard = Volumes {
        protected: None,
        mounted: false,
        crypt: false,
        state: json!({"target":recipe["target"],"root":layout["root"],
        "boot":if shared || fs!="btrfs" || encrypted {&layout["boot"]}else{&Value::Null},
        "esp":if shared {&layout["esp"]}else{&layout["boot"]},"crypt":encrypted}),
    };
    if dry {
        return Ok(guard);
    }
    targets.verify()?;
    for name in ["root", "boot"] {
        if let Some(path) = layout[name].as_str() {
            unused(path)?;
            if probe::read("/usr/bin/lsblk", &["-ln", "-o", "TYPE", "--", path])?.trim() != "part" {
                return Err("partition has active mappings");
            }
        }
    }
    // Do not remove any signature until the complete recipe and all targets pass.
    if p["mode"] == "manual" {
        let root = device(&layout["root"])?;
        targets.verify()?;
        shared::begin_manual(
            || super::recovery::begin(false),
            || run(&["wipefs", "-af", root], None),
        )?;
    }
    apply_recipe(p, &recipe, &mut guard.crypt, &mut guard.mounted, run)?;
    #[cfg(target_os = "linux")]
    super::transaction::check_mount(&guard.state)?;
    Ok(guard)
}
fn apply_recipe(
    p: &Value,
    recipe: &Value,
    crypt: &mut bool,
    mounted_root: &mut bool,
    mut execute: impl FnMut(&[&str], Option<&str>) -> Result<()>,
) -> Result<()> {
    for action in recipe["steps"]
        .as_array()
        .ok_or("missing filesystem steps")?
    {
        let args = strings(&action["cmd"])?;
        let pass = if action["input"] == "luks" {
            Some(
                p["encrypt_password"]
                    .as_str()
                    .ok_or("missing LUKS passphrase")?,
            )
        } else {
            None
        };
        execute(&args, pass)?;
        if action["crypt"] == true {
            *crypt = true
        }
        if let Some(mounted) = action["mount"].as_bool() {
            *mounted_root = mounted
        }
    }
    if !*mounted_root {
        return Err("root was not mounted");
    }
    Ok(())
}
fn check_mapper(p: &Value, busy: bool) -> Result<()> {
    if p["encrypt"] == true && busy {
        return Err("cryptroot already open");
    }
    Ok(())
}
pub fn create(
    p: &Value,
    targets: &mut Targets,
    dry: bool,
    report: &mut impl Write,
) -> Result<Option<Volumes>> {
    if dry && p["mode"].is_null() {
        return Ok(None);
    }
    let protected = if dry { None } else { keep_windows::detect()? };
    if !dry {
        targets.verify()?;
        let fw = crate::firmware::for_install()?;
        if let Some(ctx) = protected.as_ref() {
            keep_windows::validate(ctx, p, fw != crate::firmware::Firmware::Bios)?
        }
        if p["mode"] != "whole" {
            fw.require_shared()?;
        }
        storage::prepare_mountpoint()?;
        check_mapper(p, Path::new("/dev/mapper/cryptroot").exists())?;
    }
    let en = p["ui_lang"] == "en";
    let _ = writeln!(
        report,
        "@@S disk\n@@P 42.0 {}",
        if en {
            "Partitioning disk"
        } else {
            "Размечаю диск"
        }
    );
    let layout = match p["mode"].as_str() {
        Some("whole") => whole(p, targets, dry)?,
        Some("manual") => shared::manual(p, targets, dry, report)?,
        Some("alongside") => shared::free(p, targets, dry, protected.as_ref(), report)?,
        _ => return Err("unknown storage mode"),
    };
    if !dry && p["mode"] != "manual" {
        super::recovery::completed(crate::installation_step::Step::Layout)?;
    }
    let _ = writeln!(
        report,
        "@@P 44.0 {}",
        if en {
            "Creating filesystems"
        } else {
            "Создаю файловые системы"
        }
    );
    let mut guard = format(p, &layout, targets, dry)?;
    if !dry {
        super::recovery::completed(crate::installation_step::Step::Mounted)?;
    }
    guard.protected = protected;
    Ok(Some(guard))
}

#[test]
fn mount_state_records_the_boot_partition() {
    for (mode, fs, encrypt, boot, esp, expected) in [
        ("whole", "btrfs", false, Some("/dev/vda1"), None, None),
        (
            "whole",
            "ext4",
            false,
            Some("/dev/vda1"),
            None,
            Some("/dev/vda1"),
        ),
        ("alongside", "btrfs", false, None, Some("/dev/vda1"), None),
        (
            "alongside",
            "btrfs",
            true,
            Some("/dev/vda4"),
            Some("/dev/vda1"),
            Some("/dev/vda4"),
        ),
        ("manual", "ext4", false, None, Some("/dev/vda1"), None),
    ] {
        let p = json!({"mode":mode,"filesystem":fs,"encrypt":encrypt});
        let layout = json!({"boot":boot,"root":"/dev/vda6","esp":esp});
        let guard = format(&p, &layout, &Targets::default(), true).unwrap();
        assert_eq!(guard.state["boot"], json!(expected));
        assert_eq!(guard.state["esp"], json!(esp.or(boot)));
    }
}
#[test]
fn dry_whole_state_is_minimal() {
    for encrypted in [true, false] {
        let p = json!({"disk":"/dev/nvme0n1","mode":"whole","filesystem":"btrfs","encrypt":encrypted,"encrypt_password":"private"});
        let guard = create(&p, &mut Targets::default(), true, &mut Vec::new())
            .unwrap()
            .unwrap();
        assert!(!guard.state.to_string().contains("private"));
        assert_eq!(guard.state["esp"], "/dev/nvme0n1p1");
        assert_eq!(guard.state["boot"].is_null(), !encrypted);
        assert!(!guard.mounted && !guard.crypt);
        assert_eq!(guard.state["root"], "/dev/nvme0n1p2");
    }
}

#[test]
fn failed_recipe_preserves_only_acquired_resources() {
    let config = json!({"mode":"whole","filesystem":"btrfs","swap":"zram","encrypt":true,"root":"/dev/vda2","boot":"/dev/vda1"});
    assert!(check_mapper(&config, true).is_err());
    let recipe = storage::filesystems(&config).unwrap();
    assert_eq!(recipe["target"], "/dev/mapper/cryptroot");
    let p = json!({"encrypt_password":"unused-value"});
    for (stop, expected) in [
        ("cryptsetup", (false, false)),
        ("mount", (true, false)),
        ("btrfs", (true, true)),
    ] {
        let (mut crypt, mut mounted) = (false, false);
        let result = apply_recipe(&p, &recipe, &mut crypt, &mut mounted, |args, input| {
            assert!(!args.join(" ").contains("unused-value"));
            assert_ne!(args[0], "mkfs.fat");
            if args[0] == "cryptsetup" {
                assert_eq!(input, Some("unused-value"));
            }
            if args[0] == stop {
                Err("fixture stopped")
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err("fixture stopped"));
        assert_eq!((crypt, mounted), expected);
    }
}
