use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

pub(super) struct Item {
    pub name: String,
    pub arch: Vec<String>,
    pub ubuntu: Vec<String>,
}
const CATALOG: &str = include_str!("../../../resources/catalog.json");
const UBUNTU_DESKTOPS: &str = include_str!("../../../../rust/ubuntu-desktops.tsv");

fn packages(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|value| {
            value
                .as_str()
                .filter(|name| package_name(name))
                .map(str::to_owned)
        })
        .collect()
}

fn package_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
}

fn words(names: &str) -> Vec<String> {
    names
        .split_ascii_whitespace()
        .filter(|name| package_name(name))
        .map(str::to_owned)
        .collect()
}

// Ubuntu package names and Flathub IDs follow the installer's Ubuntu resolver.
const UBUNTU_APPS: &[(&str, &str, &str)] = &[
    ("Firefox", "firefox", "firefox"),
    ("Chromium", "chromium", "@org.chromium.Chromium"),
    ("LibreOffice", "libreoffice-fresh", "libreoffice"),
    ("Wine", "wine", "wine"),
    ("Telegram", "telegram-desktop", "@org.telegram.desktop"),
    ("Discord", "discord", "@com.discordapp.Discord"),
    ("Steam", "steam", "@com.valvesoftware.Steam"),
    (
        "Protontricks",
        "protontricks",
        "@com.github.Matoking.protontricks",
    ),
    ("OBS Studio", "obs-studio", "obs-studio"),
    ("VS Code", "code", "@com.visualstudio.code"),
    ("Средства сборки", "base-devel", "build-essential"),
    ("Python pip", "python-pip", "python3-pip"),
    ("Flatseal", "flatseal", "@com.github.tchx84.Flatseal"),
    ("Warehouse", "warehouse", "@io.github.flattool.Warehouse"),
    ("VLC", "vlc", "vlc"),
    ("mpv", "mpv", "mpv"),
    ("FFmpeg", "ffmpeg", "ffmpeg"),
    ("Audacity", "audacity", "audacity"),
    ("Krita", "krita", "krita"),
    ("GIMP", "gimp", "gimp"),
    ("Inkscape", "inkscape", "inkscape"),
    ("Lutris", "lutris", "lutris"),
    ("GameMode", "gamemode", "gamemode"),
    ("MangoHud", "mangohud", "mangohud"),
    ("Gamescope", "gamescope", "gamescope"),
    ("Node.js", "nodejs", "nodejs"),
    ("npm", "npm", "npm"),
    ("Rustup", "rustup", "rustup"),
    ("Flatpak", "flatpak", "flatpak"),
    ("BlueZ", "bluez", "bluez"),
    ("Blueman", "blueman", "blueman"),
    ("CUPS", "cups", "cups"),
    ("Принтеры", "system-config-printer", "system-config-printer"),
    ("Orca", "orca", "orca"),
    ("Snapper", "snapper", "snapper"),
    ("Btrfs Assistant", "btrfs-assistant", ""),
    ("Blender", "blender", "blender"),
    ("Thunderbird", "thunderbird", "thunderbird"),
    ("FileZilla", "filezilla", "filezilla"),
    ("Git", "git", "git"),
    (
        "Профили питания",
        "power-profiles-daemon",
        "power-profiles-daemon",
    ),
];

pub(super) fn items() -> &'static (Vec<Item>, Vec<Item>) {
    static ITEMS: OnceLock<(Vec<Item>, Vec<Item>)> = OnceLock::new();
    ITEMS.get_or_init(|| {
        let catalog: serde_json::Value = serde_json::from_str(CATALOG).expect("installer catalog");
        let mut apps = BTreeMap::new();
        for group in catalog["apps"].as_array().into_iter().flatten() {
            if group.get("aur").is_some() {
                continue;
            }
            for package in packages(&group["packages"]) {
                apps.insert(
                    package.clone(),
                    Item {
                        name: package.clone(),
                        arch: vec![package],
                        ubuntu: vec![],
                    },
                );
            }
        }
        for &(name, arch, ubuntu) in UBUNTU_APPS {
            let ubuntu = if let Some(id) = ubuntu.strip_prefix('@').filter(|id| package_name(id)) {
                vec![format!("@{id}")]
            } else {
                words(ubuntu)
            };
            apps.insert(
                arch.into(),
                Item {
                    name: name.into(),
                    arch: words(arch),
                    ubuntu,
                },
            );
        }
        let sessions = catalog["desktops"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let id = entry["id"].as_str()?;
                let mut arch = packages(&entry["packages"]);
                // Keep the installed display manager and its configuration.
                const MANAGERS: &[&str] = &[
                    "sddm",
                    "gdm",
                    "gdm3",
                    "lightdm",
                    "lightdm-gtk-greeter",
                    "lxdm",
                    "ly",
                ];
                arch.retain(|name| !MANAGERS.contains(&name.as_str()));
                if arch.is_empty() {
                    return None;
                }
                let ubuntu = match id {
                    "xfce" => words("xfce4 xfce4-terminal"),
                    "kde" => words("plasma-desktop plasma-nm konsole dolphin"),
                    "gnome" => words("gnome-session gnome-shell nautilus gnome-terminal"),
                    _ => UBUNTU_DESKTOPS
                        .lines()
                        .find_map(|line| {
                            let mut fields = line.split('\t');
                            let key = fields.next()?;
                            let _session = fields.next()?;
                            let names = fields.next()?;
                            (key == id).then(|| words(names))
                        })
                        .unwrap_or_default(),
                };
                Some(Item {
                    name: entry["name"].as_str()?.into(),
                    arch,
                    ubuntu,
                })
            })
            .collect();
        (apps.into_values().collect(), sessions)
    })
}

pub(super) fn installed(base: super::Base) -> (BTreeSet<String>, BTreeSet<String>) {
    let parse = |text: String| {
        text.lines()
            .filter_map(|line| line.split_whitespace().next().map(str::to_owned))
            .collect()
    };
    let system = match base {
        super::Base::Arch => parse(super::output("/usr/bin/pacman", &["-Qq"])),
        super::Base::Ubuntu => super::output(
            "/usr/bin/dpkg-query",
            &["-W", "-f=${db:Status-Status}\t${Package}\n"],
        )
        .lines()
        .filter_map(|line| line.strip_prefix("installed\t").map(str::to_owned))
        .collect(),
        super::Base::Unknown => BTreeSet::new(),
    };
    (
        system,
        parse(super::output(
            "/usr/bin/flatpak",
            &["list", "--app", "--columns=application"],
        )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_packages_and_safe_sessions() {
        let (apps, sessions) = items();
        assert!(apps.len() > 35);
        assert!(sessions.len() >= 15);
        assert!(apps
            .iter()
            .any(|a| a.ubuntu == ["@com.valvesoftware.Steam"]));
        assert!(sessions.iter().all(|item| {
            item.arch.iter().chain(&item.ubuntu).all(|p| {
                package_name(p) && !["sddm", "gdm", "gdm3", "lightdm"].contains(&p.as_str())
            })
        }));
        for input in ["--help", "../wheel", "package; reboot", "abc/def"] {
            assert!(!package_name(input));
        }
    }
}
