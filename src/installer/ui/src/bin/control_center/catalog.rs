use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

pub(super) struct Item {
    pub name: String,
    pub id: String,
    pub arch: Vec<String>,
    pub ubuntu: Vec<String>,
}
impl Item {
    // These are the only optional signed desktop archives in the Ubuntu image.
    // Derive the choice from the package set, never from localized UI text.
    pub fn archive(&self) -> Option<(&'static str, &'static str)> {
        match self.ubuntu.first()?.as_str() {
            "niri" => Some((
                "niri",
                "Dux Labs · ppa.launchpadcontent.net/duxlabs/dux-repo",
            )),
            "cosmic-session" => Some(("cosmic", "System76 · apt.pop-os.org/release")),
            _ => None,
        }
    }
}
const CATALOG: &str = include_str!(concat!(env!("OUT_DIR"), "/center-catalog.json"));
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
    ("Btrfs Assistant", "btrfs-assistant", "btrfs-assistant"),
    ("Blender", "blender", "blender"),
    // Ubuntu's transitional .deb installs snapd, which is intentionally disabled.
    ("Thunderbird", "thunderbird", "@org.mozilla.Thunderbird"),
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
            for package in packages(&group["packages"]) {
                apps.insert(
                    package.clone(),
                    Item {
                        id: String::new(),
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
                    id: String::new(),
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
                if id == "console" {
                    return None;
                }
                let data = &*super::personal::DATA;
                let profile = data["profiles"]
                    .as_array()?
                    .iter()
                    .find(|p| p["id"] == id)?;
                arch.retain(|p| p != "sddm-kcm" && p != "cosmic-greeter");
                if profile["x11"] == true {
                    arch.extend(packages(&data["x11"]));
                }
                if id == "kde" {
                    arch.extend(words("qt6-multimedia qt6-multimedia-ffmpeg"));
                } else if data["video"].as_array()?.iter().any(|v| v == id) {
                    arch.push("mpv".into());
                }
                let mut seen = BTreeSet::new();
                arch.retain(|p| seen.insert(p.clone()));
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
                    id: id.to_owned(),
                    name: entry["name"].as_str()?.into(),
                    arch,
                    ubuntu,
                })
            })
            .collect();
        (apps.into_values().collect(), sessions)
    })
}

#[derive(Default)]
pub(super) struct Inventory {
    packages: BTreeSet<String>,
    flatpaks: BTreeSet<String>,
    queued: BTreeSet<String>,
    flatpak_read: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Status {
    Checking,
    Missing,
    Partial,
    Installed,
    Queued,
    Unknown,
}
impl Inventory {
    pub fn healthy(&self) -> bool {
        !self.packages.is_empty()
    }

    pub fn pending(&self) -> usize {
        self.queued.difference(&self.flatpaks).count()
    }

    pub fn status(&self, names: &[String]) -> Status {
        if let [package] = names {
            if let Some(id) = package.strip_prefix('@') {
                return if self.flatpaks.contains(id) {
                    Status::Installed
                } else if self.queued.contains(id) {
                    Status::Queued
                } else if !self.flatpak_read {
                    Status::Unknown
                } else {
                    Status::Missing
                };
            }
        }
        let count = names
            .iter()
            .filter(|name| self.packages.contains(*name))
            .count();
        if !self.healthy() || names.is_empty() {
            Status::Unknown
        } else if count == names.len() {
            Status::Installed
        } else if count > 0 {
            Status::Partial
        } else {
            Status::Missing
        }
    }
}
pub(super) fn local_query(args: &[&str]) -> Option<String> {
    let reply = std::process::Command::new("/usr/bin/timeout")
        .args(["-k", "2", "20"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    reply
        .status
        .success()
        .then(|| String::from_utf8_lossy(&reply.stdout).into_owned())
}

pub(super) fn installed(base: super::Base) -> Inventory {
    let parse = |text: &str| {
        text.lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let packages = match base {
        super::Base::Arch => {
            let mut names: BTreeSet<String> =
                parse(&local_query(&["/usr/bin/pacman", "-Qq"]).unwrap_or_default());
            // pacman -Qq lists packages, not group names such as cosmic and xfce4.
            if !names.is_empty() {
                let mut groups = BTreeMap::<String, bool>::new();
                for line in local_query(&["/usr/bin/pacman", "-Sg"])
                    .unwrap_or_default()
                    .lines()
                {
                    if let Some((group, pkg)) = line.split_once(' ') {
                        *groups.entry(group.into()).or_insert(true) &= names.contains(pkg.trim());
                    }
                }
                names.extend(groups.into_iter().filter_map(|(g, full)| full.then_some(g)));
            }
            names
        }
        super::Base::Ubuntu => local_query(&[
            "/usr/bin/dpkg-query",
            "-W",
            "-f=${db:Status-Status}\t${Package}\n",
        ])
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.strip_prefix("installed\t").map(str::to_owned))
        .collect(),
        super::Base::Unknown => BTreeSet::new(),
    };
    let flatpaks = local_query(&["/usr/bin/flatpak", "list", "--app", "--columns=application"]);
    let queued = if base == super::Base::Ubuntu {
        parse(&super::read("/var/lib/furros/flatpak-queue"))
    } else {
        BTreeSet::new()
    };
    Inventory {
        packages,
        queued,
        flatpak_read: flatpaks.is_some(),
        flatpaks: parse(&flatpaks.unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn center_embeds_only_shared_package_choices() {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../../../resources/catalog.json")).unwrap();
        let projected: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
        assert_eq!(projected.as_object().unwrap().len(), 2);
        let expected = all["apps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|group| group.get("aur").is_none())
            .map(|group| &group["packages"]);
        let actual = projected["apps"].as_array().unwrap().iter().map(|group| {
            assert_eq!(group.as_object().unwrap().len(), 1);
            &group["packages"]
        });
        assert!(expected.eq(actual));
        let sessions = projected["desktops"].as_array().unwrap();
        let source = all["desktops"].as_array().unwrap();
        assert_eq!(sessions.len(), source.len());
        for (item, original) in sessions.iter().zip(source) {
            assert_eq!(item.as_object().unwrap().len(), 3);
            for key in ["id", "name", "packages"] {
                assert_eq!(item[key], original[key]);
            }
        }
    }

    #[test]
    fn pending_flatpaks_are_not_offered_for_a_duplicate_install() {
        let mut inv = Inventory::default();
        let app = ["@org.chromium.Chromium".into()];
        assert_eq!(inv.status(&app), Status::Unknown);
        inv.queued.insert("org.chromium.Chromium".to_owned());
        assert_eq!(inv.status(&app), Status::Queued);
        assert_eq!(inv.pending(), 1);
        inv.flatpaks.insert("org.chromium.Chromium".to_owned());
        assert_eq!(inv.pending(), 0);
        assert_eq!(inv.status(&app), Status::Installed);
        let set = ["xfce4".into(), "xfce4-terminal".into()];
        assert_eq!(inv.status(&set), Status::Unknown);
        inv.packages.insert("bash".into());
        assert_eq!(inv.status(&set), Status::Missing);
        inv.packages.insert("xfce4".into());
        assert_eq!(inv.status(&set), Status::Partial);
        inv.packages.insert("xfce4-terminal".into());
        assert_eq!(inv.status(&set), Status::Installed);
    }

    #[test]
    fn catalog_has_packages_and_safe_sessions() {
        let (apps, sessions) = items();
        assert!(apps.len() > 35);
        assert!(sessions.len() >= 15);
        assert!(apps
            .iter()
            .any(|a| a.ubuntu == ["@com.valvesoftware.Steam"]));
        assert!(apps
            .iter()
            .any(|a| a.ubuntu == ["@org.mozilla.Thunderbird"]));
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
