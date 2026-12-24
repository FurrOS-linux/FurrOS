//! Only install missing user files. No root privileges or display-manager changes.
use super::*;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
#[path = "../../../../rust/src/awesome.rs"]
mod awesome;

pub(super) fn verify(
    root: &Path,
    session: &str,
    x11: bool,
    base: Base,
    id: &str,
) -> io::Result<String> {
    let path = |x: bool| {
        root.join(if x {
            "usr/share/xsessions"
        } else {
            "usr/share/wayland-sessions"
        })
        .join(format!("{session}.desktop"))
    };
    let _ = base;
    let mut error = io::Error::from(io::ErrorKind::NotFound);
    for stem in std::iter::once(session).chain(
        match id {
            "kde" => &["plasmax11", "plasmawayland", "plasma-x11"][..],
            "gnome" => &["gnome-xorg", "gnome-wayland", "ubuntu", "ubuntu-xorg"],
            "xfce" => &["xfce-wayland", "xfce-wayland-software"],
            "lxqt" => &["lxqt-wayland"],
            "hyprland" => &["hyprland-uwsm"],
            "cinnamon" => &["cinnamon-wayland"],
            "qtile" => &["qtile-wayland"],
            _ => &[],
        }
        .iter()
        .copied(),
    ) {
        for x in [x11, !x11] {
            let file = path(x).with_file_name(format!("{stem}.desktop"));
            if !file.exists() {
                continue;
            }
            match verify_file(root, &file, id, "") {
                Ok(name) => return Ok(name),
                Err(e) => error = e,
            }
        }
    }
    Err(error)
}
pub(super) fn verify_file(
    root: &Path,
    file: &Path,
    id: &str,
    protocol: &str,
) -> io::Result<String> {
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 262144 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let text = fs::read_to_string(&file)?;
    let name = session_name(&text, i18n::locale(), protocol)
        .ok_or_else(|| io::Error::other(file.display().to_string()))?;
    let mut launchers = vec![];
    for line in text
        .lines()
        .map(str::trim)
        .skip_while(|s| *s != "[Desktop Entry]")
        .skip(1)
        .take_while(|s| !s.starts_with('['))
    {
        if let Some(("TryExec" | "Exec", cmd)) = line.split_once('=') {
            let mut args = shlex::split(cmd)
                .ok_or(io::ErrorKind::InvalidData)?
                .into_iter();
            let exe = args.next().ok_or(io::ErrorKind::InvalidData)?;
            if matches!(exe.as_str(), "env" | "/usr/bin/env" | "/bin/env") {
                let target = args
                    .find(|v| !v.contains('=') && v != "--" && v != "-i")
                    .ok_or(io::ErrorKind::InvalidData)?;
                launchers.push(target);
            }
            launchers.push(exe);
        }
    }
    if launchers.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if id == "deepin" {
        launchers.extend(["dde-session".to_string(), "kwin_x11".to_string()]);
    }
    for exe in launchers {
        let executable = |p: PathBuf| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        };
        let ok = if let Some(path) = exe.strip_prefix('/') {
            executable(root.join(path))
        } else {
            !exe.contains('/')
                && ["usr/local/bin", "usr/bin"]
                    .iter()
                    .any(|dir| executable(root.join(dir).join(&exe)))
        };
        if !ok {
            return Err(io::Error::other(format!("{} · {exe}", file.display())));
        }
    }
    Ok(name)
}

const BSPWM: &str = include_str!(
    "../../../../../../profile/airootfs/usr/share/furros/skel/bspwm/.config/bspwm/bspwmrc"
);
fn collect(dir: &Path, base: &Path, out: &mut Vec<(PathBuf, Vec<u8>, u32)>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&p, base, out)?
        } else if kind.is_file() {
            out.push((
                p.strip_prefix(base).unwrap().to_owned(),
                fs::read(&p)?,
                0o644 | (entry.metadata()?.permissions().mode() & 0o111),
            ));
        }
    }
    Ok(())
}
pub(super) fn install(root: &Path, config: &Path, id: &str) -> io::Result<usize> {
    let Some(p) = profile(id) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let source = root.join("usr/share/furros/skel").join(id).join(".config");
    let required = DATA["templates"][id].as_array();
    if required.is_none() && p["id"] != "lxqt" {
        return Ok(0);
    }
    let mut files = vec![];
    collect(&source, &source, &mut files)?;
    for name in required.into_iter().flatten().filter_map(Value::as_str) {
        if !files
            .iter()
            .any(|(path, data, _)| path == Path::new(name) && !data.is_empty())
        {
            return Err(io::Error::other(source.join(name).display().to_string()));
        }
    }
    if id == "niri" {
        let keys = fs::read_to_string(root.join("etc/vconsole.conf")).unwrap_or_default();
        if let Some((_, data, _)) = files
            .iter_mut()
            .find(|(path, _, _)| path == Path::new("niri/config.kdl"))
        {
            let mut text = String::from_utf8_lossy(data).into_owned();
            for (name, stock) in [
                ("XKBLAYOUT=", "us,ru"),
                ("XKBOPTIONS=", "grp:alt_shift_toggle"),
            ] {
                if let Some(v) = keys.lines().find_map(|s| s.strip_prefix(name)) {
                    let v = v.trim_matches('"');
                    if !v.is_empty()
                        && v.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b",:_-".contains(&c))
                    {
                        text = text.replacen(&format!("\"{stock}\""), &format!("\"{v}\""), 1);
                    }
                }
            }
            *data = text.into_bytes();
        }
    }
    if id == "awesome" {
        let stock = fs::read_to_string(root.join("etc/xdg/awesome/rc.lua"))?;
        files.push((
            "awesome/rc.lua".into(),
            awesome::awesome_config(&stock).into_bytes(),
            0o644,
        ));
    }
    fs::create_dir_all(config)?;
    let mut preserved = 0;
    'files: for (rel, mut data, mode) in files {
        let mut dir = config.to_path_buf();
        for component in rel.parent().unwrap().components() {
            dir.push(component);
            if dir.is_symlink() || (dir.exists() && !dir.is_dir()) {
                preserved += 1;
                continue 'files;
            }
            if !dir.exists() {
                fs::create_dir(&dir)?
            }
        }
        let target = config.join(&rel);
        if id == "bspwm" && rel == Path::new("bspwm/bspwmrc") {
            // Older branding packages ship a guard that skips the first invocation (argument 0).
            const STOCK: &str = r###"#!/bin/sh
bspc monitor -d 1 2 3 4 5 6 7 8 9
bspc config border_width 2
bspc config window_gap 8
bspc config focused_border_color '#73e4e7'

if [ "$#" -eq 0 ]; then
    sxhkd &
    polybar furros &
    dunst &
    furros-picom &
    nm-applet &
    /usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1 &
    furros-wallpaper &
    furros-firstrun &
fi
"###;
            let previous = STOCK.replace(r##""$#" -eq 0"##, r#""${1:-0}" = 0"#);
            let stock = |v: &[u8]| v == STOCK.as_bytes() || v == previous.as_bytes();
            if stock(&data) {
                data = BSPWM.as_bytes().to_vec();
            }
            if !target.is_symlink() && target.is_file() && stock(&fs::read(&target)?) {
                let tmp = dir.join(format!(".bspwmrc-{}", std::process::id()));
                let mut out = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o755)
                    .open(&tmp)?;
                out.write_all(BSPWM.as_bytes())?;
                out.sync_all()?;
                fs::rename(tmp, &target)?;
                continue;
            }
        }
        match fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(mode)
            .open(&target)
        {
            Ok(mut f) => {
                if let Err(error) = f.write_all(&data) {
                    let _ = fs::remove_file(target);
                    return Err(error);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => preserved += 1,
            Err(e) => return Err(e),
        }
    }
    Ok(preserved)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_shipped_profiles_install_twice() {
        let root = env::temp_dir().join(format!("furros-all-profiles-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("usr/share/furros")).unwrap();
        std::os::unix::fs::symlink(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../profile/airootfs/usr/share/furros/skel"),
            root.join("usr/share/furros/skel"),
        )
        .unwrap();
        fs::create_dir_all(root.join("etc/xdg/awesome")).unwrap();
        fs::write(root.join("etc/xdg/awesome/rc.lua"), "-- fixture").unwrap();
        for entry in &catalog::items().1 {
            let config = root.join("user").join(&entry.id);
            for _ in 0..2 {
                install(&root, &config, &entry.id).unwrap_or_else(|e| panic!("{} {e}", entry.id));
            }
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn preserve_files_and_reject_missing_session() {
        let tmp = env::temp_dir().join(format!("furros-profile-test-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let template = tmp.join("usr/share/furros/skel/i3/.config/i3");
        fs::create_dir_all(&template).unwrap();
        fs::write(template.join("config"), "FurrOS").unwrap();
        let cfg = tmp.join("user");
        assert_eq!(install(&tmp, &cfg, "i3").unwrap(), 0);
        fs::write(cfg.join("i3/config"), "mine").unwrap();
        assert_eq!(install(&tmp, &cfg, "i3").unwrap(), 1);
        assert_eq!(fs::read_to_string(cfg.join("i3/config")).unwrap(), "mine");
        assert!(install(&tmp, &cfg, "../i3").is_err());
        let other = tmp.join("other");
        fs::create_dir(&other).unwrap();
        std::os::unix::fs::symlink(&template, other.join("i3")).unwrap();
        assert_eq!(install(&tmp, &other, "i3").unwrap(), 1);
        let sessions = tmp.join("usr/share/xsessions");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(
            sessions.join("i3.desktop"),
            "[Desktop Entry]\nName=i3\nExec=i3",
        )
        .unwrap();
        assert!(verify(&tmp, "i3", true, Base::Arch, "i3").is_err());
        fs::create_dir_all(tmp.join("usr/bin")).unwrap();
        fs::write(tmp.join("usr/bin/i3"), "").unwrap();
        fs::set_permissions(tmp.join("usr/bin/i3"), fs::Permissions::from_mode(0o755)).unwrap();
        verify(&tmp, "i3", true, Base::Arch, "i3").unwrap();
        let other = tmp.join("usr/share/wayland-sessions");
        fs::create_dir_all(&other).unwrap();
        let file = other.join("plasmawayland.desktop");
        fs::write(
            &file,
            "[Desktop Entry]\nName=Plasma\nExec=i3\nTryExec=missing",
        )
        .unwrap();
        assert!(verify(&tmp, "plasma", true, Base::Arch, "kde").is_err());
        fs::write(&file, "[Desktop Entry]\nName=Plasma\nExec=i3").unwrap();
        assert_eq!(
            verify(&tmp, "plasma", true, Base::Arch, "kde").unwrap(),
            "Plasma"
        );
        fs::write(
            &file,
            "[Desktop Entry]\nName=Plasma\nExec=env FOO=1 missing",
        )
        .unwrap();
        assert!(verify(&tmp, "plasma", true, Base::Arch, "kde").is_err());
        fs::remove_dir_all(tmp).unwrap();
    }
}

#[test]
fn bspwm_starts_services_only_on_first_launch() {
    let guard = BSPWM.lines().find(|line| line.starts_with("if ")).unwrap();
    for (args, expected) in [(vec![], true), (vec!["0"], true), (vec!["3"], false)] {
        let ok = Command::new("/bin/sh")
            .args(["-c", &format!("{guard} exit 0; fi; exit 1"), "bspwmrc"])
            .args(args)
            .status()
            .unwrap()
            .success();
        assert_eq!(ok, expected);
    }
}
