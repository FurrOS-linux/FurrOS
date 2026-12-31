//! Exercise the public CLI with deterministic, unprivileged package queries.
#![cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn tool(folder: &Path, name: &str, body: &str) {
    let path = folder.join(name);
    fs::write(&path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    tool(
        dir,
        "lspci",
        r#"
case "$1" in
 -nnk|-nn) ;;
 *) exit 2 ;;
esac
printf '%s\n' '01:00.0 VGA [0300]: NVIDIA Corporation GP107 [GeForce GTX 1050] [10de:1c81]' \
    '    Kernel driver in use: nvidia' '    Kernel modules: nouveau, nvidia' \
    '02:00.0 Network [0280]: Broadcom [14e4:4365]' '    Kernel modules: wl'"#,
    );
    tool(
        dir,
        "pacman",
        r#"
printf '%s\n' "$*" >>"$LOG"
case "$*" in
 -Qq) printf '%s\n' linux-lts linux-zen mesa nvidia-580xx-utils ;;
 '-Q linux-lts'|'-Q linux-zen') exit 0 ;;
 *) exit 1 ;;
esac"#,
    );
    tool(dir, "systemd-detect-virt", "echo none");
    tool(dir, "pacman-conf", "echo core");
    tool(dir, "dpkg", "exit 0");
    tool(
        dir,
        "dpkg-query",
        r#"
test "$1" = -W
printf 'libgl1-mesa-dri\tamd64\tinstalled\nmesa-vulkan-drivers\ti386\tinstalled\nmesa-utils\tamd64\tconfig-files\n'"#,
    );
    tool(dir, "apt-cache", "echo '    Candidate: (none)'");
    for name in ["sudo", "apt-get", "dkms", "mkinitcpio"] {
        tool(dir, name, "echo unexpected >>\"$LOG\"\nexit 42");
    }
    root
}

fn cli(dir: &Path, lang: &str, flags: &[&str], code: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_furros-hardware"))
        .env_clear()
        .env("PATH", dir)
        .env("LOG", dir.join("calls"))
        .env("LANGUAGE", lang)
        .env("LANG", "ru_RU.UTF-8")
        .args(flags)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    assert!(out.stderr.is_empty(), "{:?}", out.stderr);
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn pascal_and_broadcom_report_is_read_only_and_queries_the_database_once() {
    let root = fixture();
    let dir = root.path();
    let body = cli(dir, "en_GB.UTF-8", &[], 0);
    let first = body.lines().next().unwrap();
    assert!(
        first.contains("broadcom-wl-dkms")
            && first.contains("linux-lts-headers")
            && first.contains("linux-zen-headers")
            && !first.contains("linux-headers")
    );
    assert!(body.contains("01:00.0 · nvidia") && body.contains("02:00.0 · unknown"));
    assert!(body.contains("NVIDIA 580 compatibility") && body.contains("Ethernet"));
    assert!(!body.contains("nvidia-utils package disables"));
    assert_eq!(fs::read_to_string(dir.join("calls")).unwrap(), "-Qq\n");
    let names = cli(dir, "en", &["--gpu-names"], 0);
    assert_eq!(names.trim(), "NVIDIA GeForce GTX 1050");
    assert_eq!(fs::read_to_string(dir.join("calls")).unwrap(), "-Qq\n");
    let json = cli(dir, "en", &["--json"], 0);
    assert_eq!(json, cli(dir, "de", &["--json"], 0));
    let plan: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(plan["nvidia"], "legacy");
    assert_eq!(plan["broadcom"][0], "Broadcom");
}

#[test]
fn query_failures_do_not_produce_installation_claims() {
    let root = fixture();
    let dir = root.path();
    tool(dir, "pacman", "printf 'mesa\\n'\nexit 1");
    let report = cli(dir, "de_AT", &[], 1);
    assert!(report.contains("nicht geprüft") && report.contains("01:00.0 · nvidia"));
    assert!(!report.contains("--install") && !report.contains("Fehlende"));
    tool(dir, "lspci", "exit 1");
    let report = cli(dir, "pl_PL", &[], 1);
    assert!(report.contains("PCI") && !report.contains("--install"));
}

#[test]
fn ubuntu_reports_unavailable_nvidia_without_installing() {
    let root = fixture();
    let dir = root.path();
    let report = cli(dir, "es_MX", &["--ubuntu"], 1);
    assert!(report.contains("no hay paquete NVIDIA disponible"));
    assert!(report.contains("Ya instalados · libgl1-mesa-dri"));
    assert!(report
        .lines()
        .next()
        .unwrap()
        .contains("mesa-vulkan-drivers"));
    assert!(!report.contains("--install"));
    assert!(!dir.join("calls").exists());
}
