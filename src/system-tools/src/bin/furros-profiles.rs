#[path = "../../../desktop_constraints.rs"]
mod constraints;
use constraints::{Conflict, XORG_GUARD};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CATALOG: &str = include_str!("../../../installer/ui/resources/catalog.json");
fn catalog() -> Value {
    serde_json::from_str(CATALOG).expect("catalog")
}
fn packages_for(cat: &Value, desktop: &Value) -> Vec<String> {
    let mut out: Vec<_> = desktop["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .filter(|p| desktop["dm"] != *p && *p != "sddm-kcm")
        .map(str::to_owned)
        .collect();
    if desktop["x11"] == true {
        out.extend(
            cat["x11"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
    }
    if desktop["id"] == "kde" {
        out.extend(["qt6-multimedia".into(), "qt6-multimedia-ffmpeg".into()]);
    } else if cat["video"].as_array().unwrap().contains(&desktop["id"]) {
        out.push("mpv".into());
    }
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}
fn session_file(root: &Path, d: &Value) -> PathBuf {
    root.join("usr/share")
        .join(if d["x11"] == true {
            "xsessions"
        } else {
            "wayland-sessions"
        })
        .join(format!("{}.desktop", d["session"].as_str().unwrap()))
}
fn verify_session(root: &Path, desktop: &Value) -> Result<()> {
    let session = session_file(root, desktop);
    let contents = fs::read_to_string(&session)?;
    let result = (|| -> Result<()> {
        let mut entry = BTreeMap::new();
        let mut in_entry = false;
        let mut found = false;
        for line in contents.lines() {
            let l = line.trim();
            if l.starts_with('#') || l.starts_with(';') || l.is_empty() {
                continue;
            }
            if l.starts_with('[') && l.ends_with(']') {
                in_entry = l == "[Desktop Entry]";
                if in_entry && found {
                    return Err("duplicate group".into());
                }
                found |= in_entry;
                continue;
            }
            if in_entry {
                let Some((k, v)) = l.split_once('=').or_else(|| l.split_once(':')) else {
                    return Err("invalid desktop entry".into());
                };
                if entry.insert(k.trim().to_lowercase(), v.trim()).is_some() {
                    return Err("duplicate desktop key".into());
                }
            }
        }
        if !found {
            return Err("missing Desktop Entry".into());
        }
        if let Some(hidden) = entry.get("hidden") {
            match hidden.to_lowercase().as_str() {
                "true" | "yes" | "1" | "on" => {
                    return Err("the session is hidden at sign-in".into())
                }
                "false" | "no" | "0" | "off" => (),
                _ => return Err("invalid Hidden value".into()),
            }
        }
        let exec = entry.get("exec").ok_or("missing Exec command")?;
        let command = shlex::split(exec).ok_or("invalid Exec quoting")?;
        let first = command.first().ok_or("missing Exec command")?;
        let mut launchers = vec![first.as_str()];
        if let Some(v) = entry.get("tryexec").filter(|s| !s.is_empty()) {
            launchers.push(v);
        }
        if desktop["id"] == "deepin" {
            launchers.extend(["/usr/bin/dde-session", "/usr/bin/kwin_x11"]);
        }
        let mut seen = HashSet::new();
        launchers.retain(|s| seen.insert(*s));
        for l in launchers {
            let p = Path::new(l);
            let candidates = if p.is_absolute() {
                vec![root.join(p.strip_prefix("/").unwrap())]
            } else if p.components().count() == 1 {
                vec![
                    root.join("usr/local/bin").join(p),
                    root.join("usr/bin").join(p),
                ]
            } else {
                vec![]
            };
            if !candidates.iter().any(|p| {
                p.is_file() && fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            }) {
                return Err(format!("session executable is unavailable: {l}").into());
            }
        }
        Ok(())
    })();
    result.map_err(|e| format!("{}: {e}", session.display()).into())
}
fn awesome_config(stock: &str) -> String {
    let text = Regex::new(r"(?m)^([ \t]*)beautiful\.init\([^\n]*\)[ \t]*$")
        .unwrap()
        .replace_all(
            stock,
            r#"${1}beautiful.init(os.getenv("HOME") .. "/.config/awesome/furros-theme.lua")"#,
        );
    let text = Regex::new(r#"(?m)^([ \t]*)terminal = "xterm"[ \t]*$"#)
        .unwrap()
        .replace_all(&text, r#"${1}terminal = "alacritty""#);
    format!("{}\n\nawful.spawn.once(\"furros-firstrun\")\nawful.spawn.once(\"furros-picom\")\nawful.spawn.once(\"nm-applet\")\nawful.spawn.once(\"/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1\")\nawful.spawn.once(\"furros-wallpaper\")\npcall(dofile, os.getenv(\"HOME\") .. \"/.config/awesome/furros-keys.lua\")\n",text.trim_end())
}
fn files(source: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for e in fs::read_dir(source)? {
        let e = e?;
        let f = e.file_type()?;
        if f.is_dir() {
            files(&e.path(), out)?
        } else if f.is_file() {
            out.push(e.path())
        }
    }
    Ok(())
}
fn install_templates(root: &Path, config: &Path, cat: &Value, d: &Value) -> Result<Vec<PathBuf>> {
    let id = d["id"].as_str().ok_or("missing desktop ID")?;
    let Some(required) = cat["tiling_configs"].get(id).and_then(Value::as_array) else {
        return Ok(vec![]);
    };
    let source = root.join("usr/share/furros/skel").join(id).join(".config");
    for name in required.iter().filter_map(Value::as_str) {
        let p = source.join(name);
        if !p.is_file() {
            return Err(format!("Missing desktop template: {}", p.display()).into());
        }
    }
    fs::create_dir_all(config)?;
    let mut list = Vec::new();
    files(&source, &mut list)?;
    list.sort();
    let mut list: Vec<_> = list
        .iter()
        .map(|p| {
            (
                p.strip_prefix(&source).unwrap().to_path_buf(),
                Some(p.clone()),
            )
        })
        .collect();
    if id == "awesome" {
        list.push(("awesome/rc.lua".into(), None));
    }
    let mut preserved = Vec::new();
    for (relative, path) in list {
        let target = config.join(&relative);
        if relative
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| config.join(p))
            .any(|p| fs::symlink_metadata(&p).is_ok_and(|m| !m.is_dir()))
        {
            preserved.push(relative);
            continue;
        }
        fs::create_dir_all(target.parent().unwrap())?;
        let mut f = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                preserved.push(relative);
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let result = (|| -> Result<()> {
            let m = if let Some(path) = path {
                io::copy(&mut fs::File::open(&path)?, &mut f)?;
                0o644 | (fs::metadata(path)?.permissions().mode() & 0o111)
            } else {
                f.write_all(
                    awesome_config(&fs::read_to_string(root.join("etc/xdg/awesome/rc.lua"))?)
                        .as_bytes(),
                )?;
                0o644
            };
            f.set_permissions(fs::Permissions::from_mode(m))?;
            Ok(())
        })();
        if let Err(e) = result {
            drop(f);
            let _ = fs::remove_file(target);
            return Err(e);
        }
    }
    Ok(preserved)
}
#[derive(PartialEq, Eq)]
enum Dm {
    Link(PathBuf),
    File(Vec<u8>),
    None,
}
fn display_manager_config(root: &Path) -> Result<Dm> {
    let path = root.join("etc/systemd/system/display-manager.service");
    let m = fs::symlink_metadata(&path);
    if m.as_ref().is_ok_and(|m| m.file_type().is_symlink()) {
        return Ok(Dm::Link(fs::read_link(path)?));
    }
    if path.is_file() {
        return Ok(Dm::File(fs::read(path)?));
    }
    Ok(Dm::None)
}
fn transaction_hooks(id: &str, x11: bool) -> Result<Vec<&'static str>> {
    let output = Command::new("/usr/bin/pacman").arg("-Qq").output()?;
    if !output.status.success() {
        return Err("Cannot list installed packages".into());
    }
    let names = String::from_utf8(output.stdout)?;
    match constraints::conflict(id, &names) {
        Some(Conflict::DeepinInstalled) => {
            return Err("Plasma requires replacing deepin-kwin. Kept Deepin unchanged.".into())
        }
        Some(Conflict::PlasmaInstalled) => {
            return Err("Deepin requires replacing KWin. Kept Plasma unchanged.".into())
        }
        None => (),
    }
    if !names.lines().any(|name| name == "nvidia-580xx-utils") {
        return Ok(Vec::new());
    }
    if x11
        && !Command::new(XORG_GUARD)
            .arg("--check-x11")
            .status()?
            .success()
    {
        return Err("Xorg driver check failed".into());
    }
    let flags = Command::new(XORG_GUARD).arg("--hook-dirs").output()?;
    if !flags.status.success() {
        return Err("Cannot check Xorg hook directories".into());
    }
    constraints::hook_dirs(&String::from_utf8(flags.stdout)?)
        .ok_or_else(|| "Unexpected Xorg hook directories".into())
}

fn main_inner() -> Result<i32> {
    let args: Vec<_> = env::args().skip(1).collect();
    let cat = catalog();
    // Root-only install mode matches the original helper. Template copying is available
    // separately for the existing unprivileged user-config integration.
    let (mode, id) = match args.as_slice() {
        [id] => ("install", id),
        [mode, id, ..]
            if mode == "--packages"
                || mode == "--verify-session"
                || mode == "--install-templates" =>
        {
            (mode.as_str(), id)
        }
        _ => return Ok(2),
    };
    let Some(d) = cat["desktop"]
        .as_array()
        .or_else(|| cat["desktops"].as_array())
        .into_iter()
        .flatten()
        .find(|d| d["id"] == *id && d["session"].is_string())
    else {
        return Ok(2);
    };
    match mode {
        "--packages" => {
            if args.len() != 2 {
                return Ok(2);
            }
            println!("{}", serde_json::to_string(&packages_for(&cat, d))?);
            return Ok(0);
        }
        "--verify-session" => {
            if args.len() != 2 {
                return Ok(2);
            }
            verify_session(Path::new("/"), d)?;
            return Ok(0);
        }
        "--install-templates" => {
            if args.len() != 3 {
                return Ok(2);
            }
            let v = install_templates(Path::new("/"), Path::new(&args[2]), &cat, d)?;
            println!("{}", serde_json::to_string(&v)?);
            return Ok(0);
        }
        _ => (),
    }
    if unsafe { libc::geteuid() } != 0 {
        return Ok(2);
    }
    let root = Path::new("/");
    let before = display_manager_config(root)?;
    let status = Command::new("/usr/bin/pacman")
        .arg("-Syu")
        .args(transaction_hooks(id, d["x11"] == true)?)
        .args(["--needed", "--noconfirm", "--"])
        .args(packages_for(&cat, d))
        .status()?;
    if display_manager_config(root)? != before {
        return Err(
            "The display-manager.service configuration changed during the package transaction."
                .into(),
        );
    }
    if !status.success() {
        return Ok(status.code().unwrap_or(1));
    }
    verify_session(root, d)?;
    Ok(0)
}
fn main() {
    furros_system_tools::show_version!();
    match main_inner() {
        Ok(n) => std::process::exit(n),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config() {
        let s = awesome_config("terminal = \"xterm\"\nbeautiful.init(theme)\n");
        assert!(s.contains("terminal = \"alacritty\""));
        assert!(s.contains("furros-theme.lua"));
    }
    #[test]
    fn catalog_and_session() {
        let cat = catalog();
        let d = cat["desktop"]
            .as_array()
            .or_else(|| cat["desktops"].as_array())
            .unwrap()
            .iter()
            .find(|d| d["id"] == "qtile")
            .unwrap();
        assert!(!packages_for(&cat, d).contains(&"sddm".into()));
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let session = session_file(root, d);
        fs::create_dir_all(session.parent().unwrap()).unwrap();
        fs::create_dir_all(root.join("usr/bin")).unwrap();
        let exe = root.join("usr/bin/qtile");
        fs::write(&exe, b"test").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(&session, "[Desktop Entry]\nExec=qtile start\n").unwrap();
        assert!(verify_session(root, d).is_ok());
        fs::write(&session, "[Desktop Entry]\nExec=qtile start\nHidden=true\n").unwrap();
        assert!(verify_session(root, d).is_err());
    }
}
