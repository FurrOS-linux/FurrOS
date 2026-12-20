//! Both the Live UI and the privileged installer resolve exactly this list.
//! Tokens without a prefix are downloaded through APT before disk changes.
//! Flatpaks are queued. Empty sets are already in the Casper filesystem.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Image,
    FirstLogin,
    Archive,
}

// Both sessions and their display manager are in Casper. Other desktops
// require a package transaction before any disk operation.
pub fn offline_desktop(id: &str) -> bool {
    matches!(id, "xfce" | "kde")
}

pub fn selection(id: &str) -> Option<(Source, &'static str)> {
    let packages = match id {
        "browser-firefox" | "a11y" | "bluetooth" => "",
        "snapshots" => "enable-snapper",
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
        "printing" => "cups system-config-printer",
        _ => return None,
    };
    let mut origin = Source::Image;
    for item in packages.split_ascii_whitespace() {
        if matches!(item, "enable-snapper" | "no-firefox") {
            continue;
        }
        if item.starts_with("fp:") {
            origin = Source::FirstLogin;
        } else {
            origin = Source::Archive;
            break;
        }
    }
    Some((origin, packages))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_programs_match_the_live_image() {
        let image = include_str!("../../../ubuntu/packages");
        for id in ["xfce", "kde", "gnome", "niri", "unknown"] {
            assert_eq!(offline_desktop(id), matches!(id, "xfce" | "kde"));
        }
        for package in [
            "xfce4-session",
            "plasma-session-wayland",
            "plasma-desktop",
            "snapper",
            "btrfs-assistant",
            "blueman",
            "bluez",
            "orca",
            "flatpak",
        ] {
            assert!(
                image.lines().any(|line| line.trim() == package),
                "{package} missing from ISO"
            );
        }
        for (app, origin) in [
            ("snapshots", Source::Image),
            ("a11y", Source::Image),
            ("bluetooth", Source::Image),
            ("chat", Source::FirstLogin),
            ("gaming", Source::Archive),
            ("office", Source::Archive),
            ("browser-chromium", Source::FirstLogin),
        ] {
            assert_eq!(selection(app).unwrap().0, origin);
        }
        for app in ["unknown", "--help", "dev --help", "aur", "fp:malformed"] {
            assert_eq!(selection(app), None);
        }
    }
}
