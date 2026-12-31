//! Checked files for historical, split-package and native releases.
//! Section launchers are enumerated from the checkout in layout.rs.
pub(super) const VERSION: &str = "usr/share/furros/build-version";
pub(super) const REPOSITORY_VERSION: &str = "usr/share/furros/repository-version";
pub(super) const REPO: &str = "usr/share/furros/repo";
pub(super) const BACKEND: &str = "usr/lib/furros/installer/furros-installer-backend";
pub(super) const CENTER_EXE: &str = "usr/local/bin/furros-control-center";
pub(super) const CENTER_SOURCES: [(&str, &str); 5] = [
    (
        "usr/share/applications/furros-control-center.desktop",
        "src/update-center/furros-control-center.desktop",
    ),
    (
        "usr/share/applications/furros-update-center.desktop",
        "src/update-center/furros-update-center.desktop",
    ),
    (
        "usr/lib/furros/update-center/center.py",
        "src/update-center/center.py",
    ),
    (
        "etc/pacman.d/hooks/05-furros-snapshot.hook",
        "profile/airootfs/etc/pacman.d/hooks/05-furros-snapshot.hook",
    ),
    (
        "usr/lib/furros/snapshot-before-upgrade",
        "profile/airootfs/usr/lib/furros/snapshot-before-upgrade",
    ),
];
pub(super) const RELEASE_CHANNEL: &str = "usr/lib/furros/update-center/release_channel.py";
pub(super) const LIVE_PROGRAMS: [&str; 10] = [
    "usr/local/bin/furros-control-center",
    "usr/lib/furros/update-center/center.py",
    "usr/lib/furros/snapshot-before-upgrade",
    "usr/local/bin/furros-brand",
    "usr/local/bin/furros-update",
    "usr/local/bin/furros-installer",
    "usr/lib/furros/installer/furros-installer-backend",
    "usr/local/bin/furros-liveuser",
    "usr/local/bin/furros-academy",
    "usr/local/bin/furros-drivers",
];
pub(super) const CORE_DEFAULTS: [&str; 6] = [
    "usr/lib/systemd/journald.conf.d/20-furros.conf",
    "usr/lib/systemd/system/-.slice.d/20-furros-oomd.conf",
    "usr/lib/systemd/system/user@.service.d/20-furros-oomd.conf",
    "usr/lib/systemd/user/-.slice.d/20-furros-oomd.conf",
    "usr/lib/systemd/user/app.slice.d/20-furros-oomd.conf",
    "usr/lib/systemd/user/session.slice.d/20-furros-oomd.conf",
];
pub(super) const SPLIT_SOURCES: [(&str, &str); 26] = [
    (
        "usr/lib/furros/academy/furros_achievements.py",
        "src/academy/furros_achievements.py",
    ),
    (
        "usr/lib/furros/academy/furros_ssh_setup.py",
        "src/academy/furros_ssh_setup.py",
    ),
    (
        "usr/lib/furros/academy/refresh_tray.py",
        "src/academy/refresh_tray.py",
    ),
    (
        "usr/lib/furros/academy/furros_academy.py",
        "src/academy/furros_academy.py",
    ),
    (
        "usr/lib/furros/academy/furros_lapa.py",
        "src/academy/furros_lapa.py",
    ),
    (
        "usr/lib/furros/furros_language.py",
        "src/furros_language.py",
    ),
    (
        "usr/lib/furros/wallpapers/furros_wallpaper_guard.py",
        "src/wallpapers/furros_wallpaper_guard.py",
    ),
    (
        "usr/lib/furros/update-center/update_safety.sh",
        "src/update-center/update_safety.sh",
    ),
    (
        "usr/lib/furros/update-center/update_journal.py",
        "src/update-center/update_journal.py",
    ),
    (
        "usr/lib/furros/update-center/update_keys.py",
        "src/update-center/update_keys.py",
    ),
    (
        "usr/lib/furros/update-center/xorg_guard.py",
        "src/update-center/xorg_guard.py",
    ),
    (
        "usr/lib/furros/update-center/03-furros-xorg.hook",
        "src/update-center/03-furros-xorg.hook",
    ),
    (
        "usr/lib/furros/update-center/update_sources.py",
        "src/update-center/update_sources.py",
    ),
    (
        "usr/local/bin/furros-clipboard",
        "profile/airootfs/usr/local/bin/furros-clipboard",
    ),
    (
        "usr/local/bin/furros-drivers",
        "profile/airootfs/usr/local/bin/furros-drivers",
    ),
    (
        "usr/local/bin/furros-lapa",
        "profile/airootfs/usr/local/bin/furros-lapa",
    ),
    (
        "usr/local/bin/furros-session-report",
        "profile/airootfs/usr/local/bin/furros-session-report",
    ),
    (
        "usr/share/libalpm/hooks/98-furros-lapa.hook",
        "profile/airootfs/usr/share/libalpm/hooks/98-furros-lapa.hook",
    ),
    (
        "usr/lib/furros/deepin_lock.py",
        "profile/airootfs/usr/lib/furros/deepin_lock.py",
    ),
    (
        "usr/share/libalpm/hooks/62-furros-deepin-lock.hook",
        "profile/airootfs/usr/share/libalpm/hooks/62-furros-deepin-lock.hook",
    ),
    (
        "usr/local/bin/furros-report-gui",
        "profile/airootfs/usr/local/bin/furros-report-gui",
    ),
    (
        "usr/local/bin/furros-pacman-hint",
        "profile/airootfs/usr/local/bin/furros-pacman-hint",
    ),
    (
        "usr/lib/furros/update-center/furros-update-v1",
        "profile/airootfs/usr/local/bin/furros-update",
    ),
    (
        "usr/lib/furros/drivers/display_report.py",
        "tools/display_report.py",
    ),
    (
        "usr/lib/furros/drivers/furros_hw.py",
        "src/drivers/furros_hw.py",
    ),
    (
        "usr/lib/furros/drivers/repair_x11.py",
        "src/drivers/repair_x11.py",
    ),
];
pub(super) const SPLIT_PROGRAMS: [&str; 17] = [
    "usr/local/bin/furros-clipboard",
    "usr/local/bin/furros-lapa",
    "usr/local/bin/furros-session-report",
    "usr/local/bin/furros-report-gui",
    "usr/local/bin/furros-pacman-hint",
    "usr/lib/furros/academy/furros_academy.py",
    "usr/lib/furros/academy/furros_lapa.py",
    "usr/lib/furros/academy/furros_achievements.py",
    "usr/lib/furros/academy/furros_ssh_setup.py",
    "usr/lib/furros/academy/refresh_tray.py",
    "usr/lib/furros/drivers/display_report.py",
    "usr/lib/furros/drivers/repair_x11.py",
    "usr/lib/furros/update-center/furros-update-v1",
    "usr/lib/furros/update-center/update_journal.py",
    "usr/lib/furros/update-center/update_keys.py",
    "usr/lib/furros/update-center/update_sources.py",
    "usr/lib/furros/wallpapers/furros_wallpaper_guard.py",
];
pub(super) const CENTER_ALIASES: [(&str, &str); 4] = [
    ("usr/local/bin/furros-about", "furros-control-center"),
    (
        "usr/local/bin/furros-customization",
        "furros-control-center",
    ),
    ("usr/local/bin/furros-de", "furros-control-center"),
    (
        "usr/local/bin/furros-wallpapers-app",
        "furros-control-center",
    ),
];
pub(super) const BRANDING_FILES: [&str; 6] = [
    "usr/local/bin/furros-brand",
    "usr/local/bin/furros-update",
    "etc/furros/bashrc",
    "etc/pacman.d/hooks/60-furros-branding.hook",
    "etc/systemd/user/furros-update-check.service",
    "etc/systemd/user/furros-update-check.timer",
];
pub(super) const LOCALES: [&str; 3] = [
    "usr/share/locale/es/LC_MESSAGES/furros-update.mo",
    "usr/share/locale/pl/LC_MESSAGES/furros-update.mo",
    "usr/share/locale/ru/LC_MESSAGES/furros-update.mo",
];
pub(super) const GERMAN: &str = "usr/share/locale/de/LC_MESSAGES/furros-update.mo";
pub(super) const FURRBOOT_FILES: [(&str, &str); 10] = [
    ("usr/bin/furrboot-install", "furrboot-install"),
    ("usr/bin/furrboot-update", "furrboot-update"),
    ("usr/bin/furrboot-theme", "furrboot-theme"),
    ("usr/lib/furrboot/drivers/btrfs_x64.efi", "btrfs_x64.efi"),
    ("usr/lib/furrboot/limine/furros.png", "limine-furros.png"),
    (
        "usr/share/libalpm/hooks/95-furrboot.hook",
        "95-furrboot.hook",
    ),
    (
        "usr/share/libalpm/hooks/96-furrboot-limine.hook",
        "96-furrboot-limine.hook",
    ),
    (
        "usr/lib/snapper/plugins/50-furrboot",
        "50-furrboot.snapper-plugin",
    ),
    (
        "usr/lib/systemd/system/furrboot-update.service",
        "furrboot-update.service",
    ),
    (".INSTALL", "furrboot.install"),
];
pub(super) const FURRBOOT_EFI: &str = "usr/lib/furrboot/furrboot.efi";
pub(super) const UPDATE_INDEX: [&str; 2] = ["furros.db", "furros.db.sig"];
pub(super) const PACKAGE_INPUTS: [&str; 3] = ["furros-branding", "furros-mirrorlist", "furrboot"];
pub(super) const REPO_METADATA: [&str; 6] = [
    "furros.fingerprint",
    "furros.gpg",
    "furros.db",
    "furros.db.sig",
    "furros.files",
    "furros.files.sig",
];
pub(super) const INSTALL_ARCHIVES: [&str; 3] = [
    "furros-*.pkg.tar.zst*",
    "furrboot-*.pkg.tar.zst*",
    "linux-cachyos-*.pkg.tar.zst*",
];
pub(super) const NATIVE_REPLACEMENTS: [(&str, &str); 21] = [
    (
        "usr/share/furros/artists.py",
        "usr/lib/furros/furros-artists",
    ),
    (
        "usr/lib/furros/academy/furros_achievements.py",
        "usr/lib/furros/academy/furros-achievements",
    ),
    (
        "usr/lib/furros/academy/furros_academy.py",
        "usr/lib/furros/academy/furros-academy",
    ),
    (
        "usr/lib/furros/academy/furros_lapa.py",
        "usr/lib/furros/academy/furros-lapa",
    ),
    (
        "usr/lib/furros/academy/furros_ssh_setup.py",
        "usr/lib/furros/academy/furros-ssh-setup",
    ),
    (
        "usr/lib/furros/academy/furros_welcome.py",
        "usr/lib/furros/academy/furros-welcome",
    ),
    (
        "usr/lib/furros/academy/refresh_tray.py",
        "usr/lib/furros/academy/furros-tray-refresh",
    ),
    (
        "usr/lib/furros/academy/academy_native.py",
        "usr/lib/furros/academy/furros-academy",
    ),
    (
        "usr/lib/furros/furros_language.py",
        "usr/lib/furros/academy/furros-achievements",
    ),
    (
        "usr/lib/furros/deepin_lock.py",
        "usr/lib/furros/furros-deepin-lock",
    ),
    (
        "usr/lib/furros/wallpapers/furros_wallpaper_guard.py",
        "usr/lib/furros/wallpapers/furros-wallpaper-guard",
    ),
    (
        "usr/lib/furros/wallpapers/furros_wallpaper_assets.py",
        "usr/lib/furros/wallpapers/furros-wallpaper-assets",
    ),
    (
        "usr/lib/furros/wallpapers/furros_profiles.py",
        "usr/lib/furros/wallpapers/furros-profiles",
    ),
    (
        "usr/lib/furros/drivers/furros_hw.py",
        "usr/lib/furros/drivers/furros-hardware",
    ),
    (
        "usr/lib/furros/drivers/display_report.py",
        "usr/lib/furros/drivers/furros-display-report",
    ),
    (
        "usr/lib/furros/drivers/repair_x11.py",
        "usr/lib/furros/drivers/furros-repair-x11",
    ),
    (
        "usr/lib/furros/update-center/center.py",
        "usr/lib/furros/update-center/center",
    ),
    (
        "usr/lib/furros/update-center/release_channel.py",
        "usr/lib/furros/update-center/release_channel",
    ),
    (
        "usr/lib/furros/update-center/update_keys.py",
        "usr/lib/furros/update-center/update_keys",
    ),
    (
        "usr/lib/furros/update-center/xorg_guard.py",
        "usr/lib/furros/update-center/xorg_guard",
    ),
    (
        "usr/lib/furros/update-center/update_sources.py",
        "usr/lib/furros/update-center/update_sources",
    ),
];
pub(super) const NATIVE_GROUPS: [(&str, &[&str]); 4] = [
    (
        "academy/rust",
        &[
            "usr/lib/furros/furros-artists",
            "usr/lib/furros/ssh-setup",
            "usr/lib/furros/academy/furros-academy",
            "usr/lib/furros/academy/furros-web-reader",
            "usr/lib/furros/academy/furros-welcome",
            "usr/lib/furros/academy/furros-lapa",
            "usr/lib/furros/academy/furros-ssh-setup",
            "usr/lib/furros/academy/furros-tray-refresh",
            "usr/lib/furros/academy/furros-achievements",
        ],
    ),
    (
        "session-tools",
        &[
            "usr/local/bin/furros-session-report",
            "usr/local/bin/furros-report-gui",
            "usr/local/bin/furros-labwc-fix",
            "usr/local/bin/furros-dde-wm-guard",
            "usr/lib/furros/furros-dde-dialog",
        ],
    ),
    (
        "system-tools",
        &[
            "usr/lib/furros/furros-deepin-lock",
            "usr/lib/furros/drivers/furros-hardware",
            "usr/lib/furros/drivers/furros-repair-x11",
            "usr/lib/furros/drivers/furros-display-report",
            "usr/lib/furros/wallpapers/furros-profiles",
            "usr/lib/furros/wallpapers/furros-wallpaper-guard",
            "usr/lib/furros/wallpapers/furros-wallpaper-assets",
        ],
    ),
    (
        "update-center/rust",
        &[
            "usr/lib/furros/update-center/center",
            "usr/lib/furros/update-center/furros-update-dialog",
            "usr/lib/furros/update-center/release_channel",
            "usr/lib/furros/update-center/update_sources",
            "usr/lib/furros/update-center/update_journal",
            "usr/lib/furros/update-center/update_keys",
            "usr/lib/furros/update-center/xorg_guard",
            "usr/lib/furros/update-center/repair_mirrors",
        ],
    ),
];
pub(super) const REVOKED: &str = "usr/share/furros/revoked-signers";
pub(super) fn binaries() -> impl Iterator<Item = &'static str> {
    NATIVE_GROUPS
        .into_iter()
        .flat_map(|(_, values)| values.iter().copied())
}
pub(super) fn replacement(name: &str) -> Option<&'static str> {
    NATIVE_REPLACEMENTS
        .into_iter()
        .find(|&(key, _)| key == name)
        .map(|(_, value)| value)
}
