//! Diagnostic counts only. Raw logs, paths, display names and EDID stay local.
use furros_system_tools::capture;
use regex::Regex;
use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, SystemTime},
};

const BOOT_EVENTS: &[(&str, &str)] = &[
    (
        r#"nvidia-signature-warning"#,
        r#"nvidia: module verification failed:.*tainting"#,
    ),
    (r#"nvidia-drm-ready"#, r#"Initialized nvidia-drm\b"#),
    (
        r#"nvidia-framebuffer"#,
        r#"nvidia-drmdrmfb.*frame buffer device"#,
    ),
    (
        r#"kernel-rejected-key"#,
        r#"Key was rejected by service|Loading of unsigned module is rejected"#,
    ),
    (r#"no-screens"#, r#"no screens found|no devices detected"#),
    (
        r#"xorg-failed"#,
        r#"Failed to read display number|Could not start Display server|Display server failed"#,
    ),
    (
        r#"greeter-started"#,
        r#"Greeter session started successfully|Greeter started successfully"#,
    ),
    (
        r#"greeter-failed"#,
        r#"Greeter failed|Could not start greeter|greeter.*segfault"#,
    ),
    (
        r#"theme-failed"#,
        r#"Failed to load theme|QQmlApplicationEngine failed to load component"#,
    ),
    (r#"session-started"#, r#"Session started successfully"#),
    (
        r#"session-failed"#,
        r#"Failed to start session|Session failed to start|Auth: sddm-helper exited with [1-9]"#,
    ),
    (
        r#"hdmi-link-error"#,
        r#"HDMI.*(?:link training failed|link failure|EDID.*invalid)"#,
    ),
];
const XORG_ERRORS: &[(&str, &str)] = &[
    (
        r#"no-screens"#,
        r#"no screens found|no devices detected|no usable configuration"#,
    ),
    (
        r#"nvidia-init"#,
        r#"failed to (?:initialize|load) the NVIDIA kernel module|failed to initialize the NVIDIA GPU"#,
    ),
    (
        r#"nvidia-version"#,
        r#"API mismatch|driver/library version mismatch"#,
    ),
    (
        r#"nvidia-module"#,
        r#"failed to load module "nvidia"|unable to load (?:the )?nvidia driver"#,
    ),
    (
        r#"gpu-unavailable"#,
        r#"no GPUs found|failed to open DRM device|cannot open /dev/dri|open /dev/dri/.*failed"#,
    ),
    (
        r#"server-permission"#,
        r#"cannot open virtual console|xf86OpenConsole:|permission denied"#,
    ),
    (
        r#"configuration"#,
        r#"parse error on line|problem parsing the config file|error parsing the config file"#,
    ),
    (
        r#"nvidia-xorg-abi"#,
        r#"NVIDIA:\s*(?:Use the -ignoreABI option|This server has a video driver ABI version)|failed to load module "nvidia"\s*\(module requirement mismatch"#,
    ),
    (r#"screen-init"#, r#"AddScreen/ScreenInit failed"#),
    (
        r#"driver-abi"#,
        r#"module ABI major version|module requirement mismatch|undefined symbol"#,
    ),
    (r#"server-crash"#, r#"segmentation fault|caught signal"#),
];
const EVENTS: &[(&str, &str)] = &[
    (r#"NVRM: Xid"#, r#"NVRM: Xid"#),
    (r#"API mismatch"#, r#"API mismatch"#),
    (r#"failed to modeset"#, r#"failed to modeset"#),
    (r#"flip event timeout"#, r#"flip event timeout"#),
    (r#"pageflip timed out"#, r#"pageflip timed out"#),
    (r#"atomic commit failed"#, r#"atomic commit failed"#),
    (
        r#"GPU has fallen off the bus"#,
        r#"GPU has fallen off the bus"#,
    ),
    (
        r#"failed to create a drm framebuffer"#,
        r#"failed to create a drm framebuffer"#,
    ),
    (r#"llvmpipe"#, r#"llvmpipe"#),
    (r#"kwin_wayland.*segfault"#, r#"kwin_wayland.*segfault"#),
    (
        r#"Hyprland.*(?:crash|segfault)"#,
        r#"Hyprland.*(?:crash|segfault)"#,
    ),
    (r#"failed to initialize EGL"#, r#"failed to initialize EGL"#),
];

fn run(program: &str, args: &[&str]) -> String {
    capture(
        Command::new(program)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null()),
        8,
    )
    .unwrap_or_default()
    .trim()
    .to_owned()
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read(path)
        .map(|s| String::from_utf8_lossy(&s).trim().to_owned())
        .unwrap_or_default()
}

fn token(s: &str) -> &str {
    if (1..=96).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:+@~-".contains(&c))
    {
        s
    } else {
        "?"
    }
}

fn packages(raw: &str) -> BTreeMap<&str, &str> {
    let names = Regex::new(concat!(
        r"^(?:(?:lib32-)?(?:nvidia(?:-.*)?|egl-wayland|mesa|vulkan-nouveau)|",
        r"linux(?:-zen|-lts|-cachyos|-furros)?(?:-headers)?|kwin|plasma-workspace|",
        r"hyprland|aquamarine|sddm|xorg-server(?:-common)?|xf86-input-libinput|xfce4-session|xfwm4|kitty|waybar|dkms)$"
    )).unwrap();
    raw.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name = fields.next()?;
            let version = fields.next()?;
            (fields.next().is_none() && names.is_match(name)).then(|| (token(name), token(version)))
        })
        .collect()
}

fn hint(pkgs: &BTreeMap<&str, &str>, flags: &str) -> Option<&'static str> {
    if flags
        .split_whitespace()
        .any(|arg| arg == "systemd.volatile=overlay")
    {
        return Some("Temporary snapshot. Save files elsewhere and boot the regular FurrOS entry before changing packages.");
    }
    let affected = [
        ("nvidia-580xx-utils", "580.196.11-1"),
        ("xorg-server", "26.1.0-4"),
        ("xorg-server-common", "26.1.0-4"),
        ("xf86-input-libinput", "1.5.0-3"),
    ];
    affected
        .iter()
        .all(|(k, v)| pkgs.get(k) == Some(v))
        .then_some(
            "X11 driver mismatch. Check recovery options with furros-drivers --repair-x11 --check.",
        )
}

fn counts<'a>(raw: &str, rules: &'a [(&'a str, &'a str)]) -> Vec<(&'a str, usize)> {
    rules
        .iter()
        .filter_map(|(event, re)| {
            let n = Regex::new(&format!("(?i){re}"))
                .unwrap()
                .find_iter(raw)
                .count();
            (n > 0).then_some((*event, n))
        })
        .collect()
}

fn xorg_errors(raw: &str) -> Vec<(&'static str, usize)> {
    let errors = raw
        .lines()
        .filter(|l| l.contains("(EE)") && !l.contains("(WW) warning"))
        .collect::<Vec<_>>()
        .join("\n");
    counts(&errors, XORG_ERRORS)
}

fn xorg_log(path: &Path, since: SystemTime) -> Option<String> {
    const LIMIT: u64 = 512 * 1024;
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.modified().ok()? < since {
        return None;
    }
    file.seek(SeekFrom::Start(info.len().saturating_sub(LIMIT)))
        .ok()?;
    let mut raw = Vec::new();
    file.take(LIMIT).read_to_end(&mut raw).ok()?;
    Some(String::from_utf8_lossy(&raw).into_owned())
}

fn xorg_logs() {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // CLOCK_BOOTTIME includes time spent in suspend.
    unsafe {
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now);
    }
    let since = SystemTime::now() - Duration::new(now.tv_sec as u64, now.tv_nsec as u32);
    let mut logs = vec![("system", Path::new("/var/log").to_path_buf())];
    if let Some(home) = env::home_dir() {
        logs.push(("user", home.join(".local/share/xorg")));
    }
    let mut total = 0;
    for (label, dir) in logs {
        for index in 0..8 {
            let Some(raw) = xorg_log(&dir.join(format!("Xorg.{index}.log")), since) else {
                continue;
            };
            total += 1;
            let problems = xorg_errors(&raw);
            if problems
                .iter()
                .any(|(event, _)| *event == "nvidia-xorg-abi")
            {
                println!("NVIDIA Xorg module rejected the server ABI. Check xorg-server and NVIDIA driver versions.");
            }
            for (event, n) in problems {
                println!("xorg {label} {index} {event} {n}");
            }
        }
    }
    println!("xorg readable logs since boot {total}");
}

fn journal(previous: bool) {
    let (boot, name) = if previous {
        ("-1", "previous")
    } else {
        ("0", "current")
    };
    println!("journal boot {name} {boot}");
    let sources: &[(&str, &[&str])] = &[
        ("kernel", &["--system", "-k"]),
        (
            "display-manager",
            &[
                "--system",
                "-u",
                "sddm.service",
                "-u",
                "gdm.service",
                "-u",
                "cosmic-greeter.service",
                "-u",
                "display-manager.service",
            ],
        ),
        ("user", &["--user"]),
        ("system", &["--system"]),
    ];
    for &(label, base) in sources {
        let mut args = base.to_vec();
        args.extend(["-b", boot, "--no-pager", "-q", "-o", "cat", "-n", "4000"]);
        let text = run("journalctl", &args);
        if text.is_empty() || text == "-- No entries --" {
            println!("{label} no readable entries");
            continue;
        }
        println!("{label} journal available");
        for (event, n) in counts(&text, EVENTS) {
            println!("{event} {n}");
        }
        if label != "system" {
            for (event, n) in counts(&text, BOOT_EVENTS) {
                println!("{event} {n}");
            }
        }
    }
}

fn manager() {
    println!(
        "default target {}",
        token(&run("systemctl", &["get-default"]))
    );
    let fields = [
        "Id",
        "LoadState",
        "ActiveState",
        "SubState",
        "Result",
        "NRestarts",
    ];
    let result = run(
        "systemctl",
        &[
            "show",
            "display-manager.service",
            &format!("--property={}", fields.join(",")),
        ],
    );
    let values: BTreeMap<_, _> = result
        .lines()
        .filter_map(|row| row.split_once('='))
        .collect();
    for field in fields {
        println!(
            "display-manager {field} {}",
            token(values.get(field).copied().unwrap_or_default())
        );
    }
}

fn connections(root: &Path) {
    let mut cards: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path())
        .collect();
    cards.sort();
    for card in cards {
        let Some(name) = card.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name
            .strip_prefix("card")
            .and_then(|s| s.as_bytes().first())
            .is_some_and(u8::is_ascii_digit)
        {
            continue;
        }
        if name.contains('-') {
            let state = read(card.join("status"));
            if state == "connected" || name.contains("-HDMI-") {
                println!(
                    "{} {} {}",
                    token(name),
                    token(&state),
                    token(&read(card.join("enabled")))
                );
            }
        } else {
            let path = card.join("device/driver");
            let driver = path
                .is_symlink()
                .then(|| path.canonicalize().ok())
                .flatten();
            let driver = driver
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            println!(
                "{} {} {} {}",
                token(name),
                token(&read(card.join("device/vendor"))),
                token(&read(card.join("device/device"))),
                token(driver)
            );
        }
    }
}

fn outputs(raw: &str) -> Vec<String> {
    let ansi = Regex::new(r"\x1b\[[0-9;]*m").unwrap();
    let modes = Regex::new(r"(\d{3,5}x\d{3,5}@[\d.]+)!*\*").unwrap();
    let feature = Regex::new(r"(?i)\b(Vrr|HDR|Scale|enabled|disabled):?\s+([\w.]+)").unwrap();
    let mut result = Vec::new();
    for line in ansi.replace_all(raw, "").lines() {
        if line.trim_start().starts_with("Output:") {
            result.push("output".to_owned());
        }
        for item in modes.captures_iter(line) {
            result.push(format!("mode {}", &item[1]));
        }
        for item in feature.captures_iter(line) {
            if matches!(
                item[1].to_ascii_lowercase().as_str(),
                "vrr" | "hdr" | "scale"
            ) {
                result.push(format!("{} {}", &item[1], token(&item[2])));
            }
        }
    }
    result
}

fn report() {
    println!(
        "FurrOS {} kernel {}",
        token(&read("/usr/share/furros/build-version")),
        token(&read("/proc/sys/kernel/osrelease"))
    );
    println!(
        "session {} {}",
        token(&env::var("XDG_SESSION_TYPE").unwrap_or_default()),
        token(&env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
    );
    let listing = run("pacman", &["-Q"]);
    let pkgs = packages(&listing);
    for (name, version) in &pkgs {
        println!("{name} {version}");
    }
    manager();
    connections(Path::new("/sys/class/drm"));
    let loaded = read("/sys/module/nvidia/version");
    let disk = run("modinfo", &["-F", "version", "nvidia"]);
    println!("nvidia loaded {} disk {}", token(&loaded), token(&disk));
    if !loaded.is_empty() && !disk.is_empty() && disk != loaded {
        println!("WARNING: loaded NVIDIA module differs from module on disk");
    }
    for option in ["modeset", "fbdev"] {
        println!(
            "nvidia_drm.{option} {}",
            token(&read(format!("/sys/module/nvidia_drm/parameters/{option}")))
        );
    }
    let flags = read("/proc/cmdline");
    if let Some(message) = hint(&pkgs, &flags) {
        println!("{message}");
    }
    let allowed = Regex::new(concat!(
        r"^(?:nomodeset|furros\.live=safe|systemd\.unit=multi-user\.target|",
        r"nvidia[-_]drm\.(modeset|fbdev)=[01YNyn])$"
    ))
    .unwrap();
    for flag in flags.split_whitespace().filter(|s| allowed.is_match(s)) {
        println!("cmdline {flag}");
    }
    for key in [
        "KWIN_DRM_DEVICES",
        "AQ_DRM_DEVICES",
        "GBM_BACKEND",
        "LIBGL_ALWAYS_SOFTWARE",
        "__GLX_VENDOR_LIBRARY_NAME",
        "WLR_DRM_DEVICES",
    ] {
        if env::var_os(key).is_some() {
            println!("override present {key}");
        }
    }
    if ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|key| env::var_os(key).is_some_and(|s| !s.is_empty()))
    {
        for item in outputs(&run("kscreen-doctor", &["-o"])) {
            println!("{item}");
        }
    }
    xorg_logs();
    journal(false);
}

fn main() {
    furros_system_tools::show_version!();
    let args: Vec<_> = env::args().skip(1).collect();
    let usage = "usage: furros-drivers --display-report [-h] [--previous]";
    if args.is_empty() {
        report();
    } else if args == ["--previous"] {
        journal(true);
    } else if args == ["--help"] || args == ["-h"] {
        println!("{usage}\n\nRead-only graphics report. Run in a desktop terminal or TTY, without sudo.\n\noptions:\n  -h, --help  show this help message and exit\n  --previous  Only journal counts for the previous boot");
    } else {
        eprintln!(
            "{usage}\nfurros-drivers --display-report: error: unrecognized arguments: {}",
            args.join(" ")
        );
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognize_abi_rejection_without_conflating_it_with_dkms() {
        let log = r#"(WW) warning, (EE) error
(EE) NVIDIA: Use the -ignoreABI option to override this check.
(EE) Failed to load module "nvidia" (module requirement mismatch, 0)
(EE) AddScreen/ScreenInit failed for driver 0"#;
        assert_eq!(
            xorg_errors(log),
            [
                ("nvidia-module", 1),
                ("nvidia-xorg-abi", 2),
                ("screen-init", 1),
                ("driver-abi", 1)
            ]
        );
        assert!(xorg_errors("(II) Failed to load module \"nvidia\"").is_empty());
    }
    #[test]
    fn hints_depend_on_complete_package_set_and_boot_mode() {
        let raw = "nvidia-580xx-utils 580.196.11-1\nxorg-server 26.1.0-4\nxorg-server-common 26.1.0-4\nxf86-input-libinput 1.5.0-3\nunknown 4.7";
        let mut pkgs = packages(raw);
        assert_eq!(pkgs.len(), 4);
        assert!(hint(&pkgs, "quiet")
            .unwrap()
            .contains("--repair-x11 --check"));
        assert!(!hint(&pkgs, "systemd.volatile=overlay")
            .unwrap()
            .contains("--repair"));
        for k in pkgs.clone().keys() {
            let removed = pkgs.remove(k).unwrap();
            assert!(hint(&pkgs, "quiet").is_none());
            pkgs.insert(k, removed);
        }
    }
    #[test]
    fn kernel_variants() {
        for name in [
            "linux",
            "linux-zen",
            "linux-lts",
            "linux-cachyos",
            "linux-furros",
        ] {
            let raw = format!("{name} 7.3.10-3\n{name}-headers 7.3.10-3");
            assert_eq!(packages(&raw).len(), 2);
        }
    }
    #[test]
    fn private_fields_are_not_printed() {
        assert_eq!(
            outputs("Output: 1 Private-name\n 2560x1440@144!*\nVrr: Automatic\nEDID secret"),
            ["output", "mode 2560x1440@144", "Vrr Automatic"]
        );
        assert_eq!(token("/home/private"), "?");
        assert_eq!(token("a\nb"), "?");
        assert_eq!(
            counts("NVRM: Xid secret\nnvrm: xid /home/name", EVENTS),
            [("NVRM: Xid", 2)]
        );
        assert_eq!(counts("nvidia: module verification failed: key missing - tainting\nInitialized nvidia-drm",BOOT_EVENTS),
            [("nvidia-signature-warning",1),("nvidia-drm-ready",1)]);
    }
    #[test]
    fn ignore_stale_or_non_regular_logs_and_limit_the_tail() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("Xorg.0.log");
        let alias = dir.path().join("Xorg.1.log");
        fs::write(&log, format!("old{}", "a".repeat(512 * 1024))).unwrap();
        std::os::unix::fs::symlink(&log, &alias).unwrap();
        assert!(xorg_log(&alias, SystemTime::UNIX_EPOCH).is_none());
        assert!(xorg_log(&log, SystemTime::now() + Duration::from_secs(3)).is_none());
        let raw = xorg_log(&log, SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(raw.len(), 512 * 1024);
        assert!(!raw.contains("old"));
    }
}
