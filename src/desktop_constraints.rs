//! Arch package constraints shared by Control Center and the profile installer.

pub const XORG_GUARD: &str = "/usr/lib/furros/update-center/xorg_guard";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conflict {
    PlasmaInstalled,
    DeepinInstalled,
}

pub fn conflict(target: &str, installed: &str) -> Option<Conflict> {
    match target {
        "kde" if installed.lines().any(|name| name == "deepin-kwin") => {
            Some(Conflict::DeepinInstalled)
        }
        "deepin"
            if installed
                .lines()
                .any(|name| matches!(name, "kwin" | "kwin-x11")) =>
        {
            Some(Conflict::PlasmaInstalled)
        }
        _ => None,
    }
}

pub fn hook_dirs(flags: &str) -> Option<Vec<&'static str>> {
    let system = "--hookdir=/etc/pacman.d/hooks";
    let guard = "--hookdir=/usr/lib/furros/update-center";
    match flags.lines().collect::<Vec<_>>().as_slice() {
        [a] if *a == guard => Some(vec![guard]),
        [a, b] if *a == system && *b == guard => Some(vec![system, guard]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_both_window_managers() {
        assert_eq!(
            conflict("deepin", "kwin-x11\n"),
            Some(Conflict::PlasmaInstalled)
        );
        assert_eq!(
            conflict("kde", "deepin-kwin\n"),
            Some(Conflict::DeepinInstalled)
        );
        assert_eq!(conflict("xfce", "kwin\n"), None);
        assert!(hook_dirs("--hookdir=/etc/pacman.d/hooks\n").is_none());
        assert_eq!(
            hook_dirs("--hookdir=/etc/pacman.d/hooks\n--hookdir=/usr/lib/furros/update-center\n")
                .unwrap()
                .len(),
            2
        );
    }
}
