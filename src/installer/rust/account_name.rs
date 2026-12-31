//! A new local account gets a same-named group. Check both namespaces before
//! the installation starts, including system accounts added by the Live image.
use std::{collections::HashSet, fs, path::Path, sync::LazyLock};

static SERVICES: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let mut names = HashSet::new();
    if Path::new("/run/archiso").is_dir() || Path::new("/usr/share/furros/ubuntu-live").is_file() {
        for path in ["/etc/passwd", "/etc/group"] {
            if let Ok(rows) = fs::read_to_string(path) {
                for row in rows.lines() {
                    if let Some((name, _)) = row.split_once(':') {
                        names.insert(name.to_owned());
                    }
                }
            }
        }
    }
    names
});

pub fn available(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 32
        || !name.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_lowercase() || b == b'_' || (i > 0 && (b.is_ascii_digit() || b == b'-'))
        })
    {
        return false;
    }
    // Some accounts are present only after the target packages run sysusers.
    const RESERVED: &str = "root bin daemon mail ftp http nobody dbus systemd-network sddm \
        gdm polkitd git furry-live uucp avahi colord rtkit adm alpm audio clock disk empower \
        floppy games input kmem kvm lock log lp mem network optical pcscd power proc render \
        rfkill scanner seat sgx smmsp storage sys systemd-coredump systemd-imds systemd-journal \
        systemd-journal-remote systemd-oom systemd-resolve systemd-timesync tss tty users utmp \
        uuidd video wheel sudo";
    !RESERVED.split_ascii_whitespace().any(|n| n == name) && !SERVICES.contains(name)
}

#[test]
fn check_system_users_and_group_names_before_install() {
    for name in [
        "audio",
        "video",
        "users",
        "games",
        "root",
        "wheel",
        "systemd-network",
        "123",
        "",
    ] {
        assert!(!available(name), "{name}");
    }
    for name in ["audio-47", "gamer_1", "alex"] {
        assert!(available(name), "{name}");
    }
}
