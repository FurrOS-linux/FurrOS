//! Read-only session diagnostics. Never launch applications from desktop files.
use furros_session_tools::{command, executable, home, read_value};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[path = "session/apps.rs"]
mod apps;
#[path = "session/boot.rs"]
mod boot;

type Item = BTreeMap<String, String>;
fn field<'a>(item: &'a Item, key: &str) -> &'a str {
    item.get(key).map(String::as_str).unwrap_or("")
}
fn bool_value(s: &str) -> Option<bool> {
    match s.to_ascii_lowercase().as_str() {
        "1" | "yes" | "true" | "on" => Some(true),
        "0" | "no" | "false" | "off" => Some(false),
        _ => None,
    }
}
fn ini(path: &Path) -> Option<Item> {
    let m = path.metadata().ok()?;
    if !m.is_file() || m.len() > 1024 * 1024 {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let mut selected = false;
    let mut found = false;
    let mut item = Item::new();
    let mut last = None::<String>;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            selected = &line[1..line.len() - 1] == "Desktop Entry";
            found |= selected;
            last = None;
            continue;
        }
        if selected {
            if raw.starts_with([' ', '\t']) && !line.contains(['=', ':']) {
                let v = item.get_mut(last.as_ref()?)?;
                v.push('\n');
                v.push_str(line);
                continue;
            }
            let pos = line.find(['=', ':'])?;
            let key = line[..pos].trim().to_ascii_lowercase();
            if key.is_empty() {
                return None;
            }
            item.insert(key.clone(), line[pos + 1..].trim().to_owned());
            last = Some(key);
        }
    }
    found.then_some(item)
}
fn data_dirs() -> Vec<PathBuf> {
    let first = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"));
    let other = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or("/usr/local/share:/usr/share".into());
    let mut out = vec![];
    for p in std::iter::once(first).chain(other.split(':').map(PathBuf::from)) {
        if p.is_absolute() && !out.contains(&p) {
            out.push(p)
        }
    }
    out
}
fn entries(roots: &[PathBuf]) -> Vec<(String, PathBuf, Option<Item>)> {
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    for root in roots {
        let apps = root.join("applications");
        let mut paths: Vec<_> = WalkDir::new(&apps)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
            .map(|e| e.into_path())
            .filter(|p| p.extension().and_then(|v| v.to_str()) == Some("desktop"))
            .collect();
        paths.sort();
        for path in paths {
            let key = path
                .strip_prefix(&apps)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("-");
            if !seen.insert(key.clone()) {
                continue;
            }
            if let Ok(m) = path.metadata() {
                if !m.is_file() || m.len() > 1024 * 1024 {
                    continue;
                }
            }
            let mut val = ini(&path);
            if let Some(item) = &val {
                let hidden = field(item, "hidden");
                if !hidden.is_empty() && bool_value(hidden).is_none() {
                    val = None;
                } else if field(item, "type") != "Application" || bool_value(hidden) == Some(true) {
                    continue;
                }
            }
            out.push((key, path, val));
        }
    }
    out
}
fn icons(roots: &[PathBuf]) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for folder in std::iter::once(home().join(".icons")).chain(
        roots
            .iter()
            .flat_map(|r| [r.join("icons"), r.join("pixmaps")]),
    ) {
        for e in WalkDir::new(folder)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            let path = e.path();
            if (e.file_type().is_file() || e.file_type().is_symlink())
                && matches!(
                    path.extension().and_then(|v| v.to_str()),
                    Some("png" | "svg" | "xpm" | "svgz")
                )
            {
                if let Some(stem) = path.file_stem() {
                    result.insert(stem.to_string_lossy().into_owned());
                }
            }
        }
    }
    result
}
fn inspect(
    key: &str,
    item: Option<&Item>,
    known: &BTreeSet<String>,
) -> (Vec<String>, Option<String>) {
    let Some(item) = item else {
        return (vec!["unreadable desktop entry".into()], None);
    };
    let mut problems = vec![];
    let args = shlex::split(field(item, "exec")).unwrap_or_default();
    let exec_ok = args.first().map(|x| executable(x)).unwrap_or(false);
    if !field(item, "dbusactivatable").eq_ignore_ascii_case("true") && !exec_ok {
        problems.push("Exec missing or unavailable".into());
    }
    let tryexec = field(item, "tryexec");
    if !tryexec.is_empty() && !executable(tryexec) {
        problems.push("TryExec unavailable".into());
    }
    let icon = field(item, "icon");
    if !icon.is_empty() {
        if icon.starts_with('/') && !Path::new(icon).is_file() {
            problems.push("missing icon file".into());
        } else if !icon.starts_with('/')
            && !known.contains(icon)
            && !known.contains(
                Regex::new(r"\.(png|svg|xpm)$")
                    .unwrap()
                    .replace(icon, "")
                    .as_ref(),
            )
        {
            problems.push(format!("icon not found in scanned directories ({icon})"));
        }
    }
    let game = Regex::new(r"^steam://rungameid/([0-9]+)$").unwrap();
    let games: Vec<_> = args
        .iter()
        .filter_map(|a| game.captures(a).map(|m| m[1].to_owned()))
        .collect();
    let startup = field(item, "startupwmclass");
    let candidate = if startup.is_empty()
        && games.len() == 1
        && args.iter().any(|a| {
            matches!(
                Path::new(a).file_name().and_then(|n| n.to_str()),
                Some("steam" | "com.valvesoftware.Steam")
            )
        }) {
        Some(format!("steam_app_{}", games[0]))
    } else if key == "opencode.desktop" && startup.is_empty() {
        Some("ai.opencode.desktop".into())
    } else {
        None
    };
    (problems, candidate)
}
fn ascii(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut o = String::new();
    o.push(quote);
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c == quote => {
                o.push('\\');
                o.push(c)
            }
            c if c.is_ascii() && !c.is_control() => o.push(c),
            c if (c as u32) <= 0xff => o.push_str(&format!("\\x{:02x}", c as u32)),
            c if (c as u32) <= 0xffff => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push_str(&format!("\\U{:08x}", c as u32)),
        }
    }
    o.push(quote);
    o
}
fn owner(path: &Path) -> String {
    if !executable("pacman") {
        return "unknown".into();
    }
    let p = path.to_string_lossy();
    match command("pacman", &["-Qqo", "--", &p], 1, 65536) {
        Some((true, out)) => out.trim().to_owned(),
        Some((false, _)) => "no pacman owner reported".into(),
        None => "unknown".into(),
    }
}
fn catalog() {
    let roots = data_dirs();
    let known = icons(&roots);
    let mut issues = BTreeMap::new();
    let mut classes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut total = 0;
    for (key, path, item) in entries(&roots) {
        if item
            .as_ref()
            .is_some_and(|i| field(i, "nodisplay").eq_ignore_ascii_case("true"))
        {
            continue;
        }
        total += 1;
        let (problems, candidate) = inspect(&key, item.as_ref(), &known);
        if let Some(v) = &candidate {
            classes.entry(v.clone()).or_default().insert(key.clone());
        }
        if let Some(v) = item
            .as_ref()
            .map(|i| field(i, "startupwmclass"))
            .filter(|v| !v.is_empty())
        {
            classes.entry(v.into()).or_default().insert(key.clone());
        }
        classes
            .entry(key.strip_suffix(".desktop").unwrap_or(&key).into())
            .or_default()
            .insert(key.clone());
        if !problems.is_empty() || candidate.is_some() {
            issues.insert(key, (path, problems, candidate));
        }
    }
    println!(
        "Visible desktop IDs (before desktop-specific filters): {total}. Entries to review: {}.",
        issues.len()
    );
    println!("Icon lookup uses XDG files. Check class suggestions against a running window before editing.");
    for (key, (path, problems, candidate)) in issues.iter().take(80) {
        let mut problems = problems.clone();
        if let Some(v) = candidate {
            if classes[v].len() == 1 {
                problems.push(format!("verify StartupWMClass={v}"));
            } else {
                problems.push(format!("ambiguous window ID {v}"));
            }
        }
        let safe = problems
            .iter()
            .map(|p| {
                let a = ascii(p);
                a[1..a.len() - 1].to_owned()
            })
            .collect::<Vec<_>>()
            .join(", ");
        println!("{} ({}) - {}", ascii(key), owner(path), safe);
    }
    if issues.len() > 80 {
        println!("Showing the first 80 entries.");
    }
}
fn token(s: &str) -> &str {
    if !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._@+-".contains(&c))
    {
        s
    } else {
        "unknown"
    }
}
fn session_files(share: &Path) -> Vec<(String, String, String)> {
    let mut out = vec![];
    for folder in ["xsessions", "wayland-sessions"] {
        let mut files: Vec<_> = fs::read_dir(share.join(folder))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|v| v.to_str()) == Some("desktop"))
            .collect();
        files.sort();
        for p in files {
            if let Ok(m) = p.metadata() {
                if !m.is_file() || m.len() > 1024 * 1024 {
                    continue;
                }
            }
            let state = match ini(&p) {
                None => "unreadable",
                Some(i) => {
                    let b = field(&i, "hidden");
                    if !b.is_empty() && bool_value(b).is_none() {
                        "unreadable"
                    } else if bool_value(b) == Some(true) {
                        continue;
                    } else {
                        match shlex::split(field(&i, "exec")) {
                            None => "unreadable",
                            Some(a) if !a.first().map(|v| executable(v)).unwrap_or(false) => {
                                "Exec unavailable"
                            }
                            _ if !field(&i, "tryexec").is_empty()
                                && !executable(field(&i, "tryexec")) =>
                            {
                                "TryExec unavailable"
                            }
                            _ => "available",
                        }
                    }
                }
            };
            out.push((
                folder.into(),
                token(&p.file_stem().unwrap_or_default().to_string_lossy()).into(),
                state.into(),
            ));
        }
    }
    out
}
fn systemctl(args: &[&str]) -> String {
    let a = [&["--no-pager"][..], args].concat();
    command("/usr/bin/systemctl", &a, 4, 65536)
        .map(|(_, x)| x.trim().to_owned())
        .unwrap_or_default()
}
fn login_hint(
    desktop: &str,
    target: &str,
    dm: &Item,
    sessions: &[(String, String, String)],
) -> String {
    let load = field(dm, "LoadState");
    let active = field(dm, "ActiveState");
    if desktop == "console" && target == "multi-user.target" && load != "loaded" {
        "Console-only install. No graphical login was requested.".into()
    } else if active == "failed" {
        format!(
            "Display manager failed. Check journalctl -b -u {}",
            token(
                dm.get("Id")
                    .map(String::as_str)
                    .unwrap_or("display-manager.service")
            )
        )
    } else if sessions.is_empty() {
        "No desktop sessions found in /usr/share. Check the installed desktop packages.".into()
    } else if !sessions.iter().any(|(_, _, s)| s == "available") {
        "No usable session launcher. Check the desktop packages shown above.".into()
    } else if target == "multi-user.target" {
        "The default boot target is text mode.".into()
    } else if matches!(load, "not-found" | "masked") {
        "A desktop is installed, but its display manager is missing, disabled or masked.".into()
    } else if active == "inactive" {
        "A desktop is installed. Its display manager is inactive.".into()
    } else if active == "active" {
        "Display manager running. This does not confirm the desktop started.".into()
    } else {
        "Could not confirm a graphical login. Check systemctl status display-manager.".into()
    }
}
fn cosmic_login_hint(root: &Path, desktop: &str, manager: &str, mismatch: bool) -> String {
    if !mismatch
        && !(desktop == "cosmic" && matches!(manager, "cosmic-greeter.service" | "greetd.service"))
    {
        return String::new();
    }
    let config = read_value(&root.join("etc/greetd/cosmic-greeter.toml"));
    let initial = config.parse::<toml::Value>().ok().and_then(|v| {
        v.get("initial_session")
            .and_then(|v| v.get("command"))
            .and_then(|x| x.as_str())
            .map(str::to_owned)
    });
    if initial.as_deref() == Some("/usr/bin/start-cosmic") {
        "COSMIC autologin can inherit a TTY session type. Check [initial_session] in /etc/greetd/cosmic-greeter.toml for the Wayland launcher.".into()
    } else if mismatch {
        "COSMIC reports XDG_SESSION_TYPE=tty with a Wayland display. Check the session launcher."
            .into()
    } else {
        String::new()
    }
}
fn login(root: &Path) {
    let settings = read_value(&root.join("etc/furros/settings.conf"));
    let select = Regex::new(r"(?m)^DESKTOP=([a-z0-9_-]+)$").unwrap();
    let desktop = select
        .captures(&settings)
        .and_then(|m| m.get(1))
        .map(|m| m.as_str())
        .unwrap_or("unknown");
    let target_raw = systemctl(&["get-default"]);
    let target = token(&target_raw);
    let fields = ["Id", "LoadState", "ActiveState", "SubState", "Result"];
    let raw = systemctl(&[
        "show",
        "display-manager.service",
        "--property=Id,LoadState,ActiveState,SubState,Result",
    ]);
    let dm: Item = raw
        .lines()
        .filter_map(|s| s.split_once('='))
        .filter(|(k, _)| fields.contains(k))
        .map(|(k, v)| (k.into(), token(v).into()))
        .collect();
    println!("Installer selection: {desktop} | Default target: {target}");
    println!(
        "Display manager: {}",
        fields
            .iter()
            .map(|k| format!(
                "{k}={}",
                dm.get(*k).map(String::as_str).unwrap_or("unknown")
            ))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let sessions = session_files(&root.join("usr/share"));
    for (f, n, s) in &sessions {
        println!("{f}/{n}: {s}");
    }
    println!("{}", login_hint(desktop, target, &dm, &sessions));
    let mismatch = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase()
        .split(':')
        .any(|s| s == "cosmic")
        && std::env::var("WAYLAND_DISPLAY").is_ok_and(|s| !s.is_empty())
        && std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("tty");
    let hint = cosmic_login_hint(root, desktop, field(&dm, "Id"), mismatch);
    if !hint.is_empty() {
        println!("{hint}");
    }
    let cmdline = read_value(&root.join("proc/cmdline"));
    let options: Vec<_> = cmdline.split_whitespace().collect();
    if options.contains(&"systemd.volatile=overlay") {
        println!("Temporary snapshot. Save files elsewhere and boot the regular FurrOS entry before changing packages.");
    } else if sessions.is_empty()
        && !root.join("run/archiso").exists()
        && !root.join("usr/share/furros/ubuntu-live").exists()
    {
        println!("List desktop installation options: furros-de --list");
    }
    if options.contains(&"nomodeset") {
        println!("nomodeset is active. Check whether Safe Graphics was selected.");
    }
    let drm = root.join("sys/module/nvidia_drm/parameters/modeset");
    if drm.exists() {
        println!("nvidia_drm modeset: {}", token(&read_value(&drm)));
    }
    let mut cards: Vec<_> = fs::read_dir(root.join("sys/class/drm"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    cards.sort();
    let re = Regex::new(r"^card[0-9].*-.*$").unwrap();
    for card in cards {
        let n = card.file_name().unwrap_or_default().to_string_lossy();
        let p = card.join("status");
        if re.is_match(&n) && p.exists() {
            println!("{} {}", token(&n), token(&read_value(&p)));
        }
    }
}
fn memory() {
    println!("Values in KiB. PSS apportions shared pages between processes.\nPID       PSS   Pss_Anon   SwapPss    Process");
    let re = Regex::new(r"(?m)^(Pss|Pss_Anon|SwapPss):\s+(\d+)").unwrap();
    let mut records = vec![];
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::getuid() };
    for p in fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
    {
        let path = p.path();
        let pid = p.file_name().to_string_lossy().into_owned();
        if !pid.chars().all(|c| c.is_ascii_digit())
            || !path.metadata().is_ok_and(|m| m.uid() == uid)
        {
            continue;
        }
        let data = read_value(&path.join("smaps_rollup"));
        let vals: BTreeMap<String, String> = re
            .captures_iter(&data)
            .map(|m| (m[1].into(), m[2].to_owned()))
            .collect();
        let Some(pss) = vals.get("Pss").and_then(|x| x.parse::<u64>().ok()) else {
            continue;
        };
        records.push((pss, pid, vals, read_value(&path.join("comm"))));
    }
    records.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    for (pss, pid, v, name) in records.iter().take(30) {
        println!(
            "{pid:>6} {pss:>8} {:>10} {:>9}    {}",
            v.get("Pss_Anon").map(String::as_str).unwrap_or("?"),
            v.get("SwapPss").map(String::as_str).unwrap_or("?"),
            ascii(name)
        );
    }
    for p in [
        "/proc/pressure/memory",
        "/proc/sys/vm/swappiness",
        "/sys/module/zswap/parameters/enabled",
    ] {
        match fs::read_to_string(p) {
            Ok(v) => println!("{p} {}", v.trim()),
            Err(_) => println!("{p} unavailable"),
        }
    }
    for (p, a) in [
        ("swapon", vec!["--show=TYPE,SIZE,USED,PRIO"]),
        ("oomctl", vec!["--no-pager"]),
        ("journalctl", vec!["--disk-usage"]),
    ] {
        match command(p, &a, 4, 5000) {
            Some((true, v)) => println!("{}", v.trim()),
            _ => println!("{p} unavailable"),
        }
    }
}
fn previous() -> i32 {
    let pattern="systemd-oomd|oom-kill|out of memory|killed process|gpu reset|gpu hang|(cosmic-comp|kwin_wayland|gnome-shell|Xorg).*(segfault|dumped core|exited|failed)|session .* logged out|removed session";
    println!("Previous boot, last matching events visible to this user. An event alone does not establish cause.");
    match command(
        "journalctl",
        &[
            "-b",
            "-1",
            "--no-pager",
            "-o",
            "short-monotonic",
            "-n",
            "80",
            "--case-sensitive=no",
            "--grep",
            pattern,
        ],
        12,
        24000,
    ) {
        Some((true, v)) if !v.trim().is_empty() && !v.contains("-- No entries --") => {
            println!("{}", v.trim_end());
            0
        }
        Some(_) => {
            println!("No matching events visible. The previous journal may be absent or access restricted.");
            0
        }
        None => {
            eprintln!("Previous journal unavailable.");
            1
        }
    }
}
const USAGE: &str = "usage: furros-session-report [-h] {login,catalog,memory,previous,boot,apps}";

fn run(args: &[String]) -> i32 {
    if args
        .iter()
        .take_while(|a| a.as_str() != "--")
        .any(|x| x == "-h" || x == "--help")
    {
        println!("{USAGE}\n\nRead-only session diagnostics. Never launch applications from desktop files.\n\npositional arguments:\n  {{login,catalog,memory,previous,boot,apps}}\n\noptions:\n  -h, --help            show this help message and exit");
        return 0;
    }
    let fail = |message: &str| {
        eprintln!("{USAGE}\nfurros-session-report: error: {message}");
        2
    };
    let args = if args.first().is_some_and(|s| s == "--") {
        &args[1..]
    } else {
        args
    };
    let Some((name, rest)) = args.split_first() else {
        return fail("the following arguments are required: report");
    };
    if !matches!(
        name.as_str(),
        "login" | "previous" | "catalog" | "memory" | "boot" | "apps"
    ) {
        if name.starts_with('-') && rest.is_empty() {
            return fail("the following arguments are required: report");
        }
        return fail(&format!("argument report: invalid choice: {} (choose from 'login', 'catalog', 'memory', 'previous', 'boot', 'apps')",ascii(name)));
    }
    if !rest.is_empty() {
        return fail(&format!("unrecognized arguments: {}", rest.join(" ")));
    }
    match name.as_str() {
        "apps" => return apps::report(),
        "boot" => println!(
            "{}",
            boot::summary(
                Path::new("/"),
                &std::env::var("XDG_SESSION_TYPE").unwrap_or_default()
            )
        ),
        "login" => login(Path::new("/")),
        "catalog" => catalog(),
        "memory" => memory(),
        "previous" => return previous(),
        _ => unreachable!(),
    }
    0
}

fn main() {
    furros_session_tools::show_version!();
    std::process::exit(run(&std::env::args().skip(1).collect::<Vec<_>>()));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steam_and_tombstones() {
        let mut i = Item::from([("exec".into(), "steam steam://rungameid/2400160".into())]);
        assert_eq!(
            inspect("Glyphica.desktop", Some(&i), &BTreeSet::new())
                .1
                .as_deref(),
            Some("steam_app_2400160")
        );
        i.insert(
            "exec".into(),
            "steam steam://rungameid/2400160-extra".into(),
        );
        assert_eq!(
            inspect("Glyphica.desktop", Some(&i), &BTreeSet::new()).1,
            None
        );
        let tmp = tempfile::tempdir().unwrap();
        let roots = [tmp.path().join("local"), tmp.path().join("system")];
        for r in &roots {
            fs::create_dir_all(r.join("applications")).unwrap();
        }
        fs::write(
            roots[1].join("applications/test.desktop"),
            "[Desktop Entry]\nType=Application\nExec=true\n",
        )
        .unwrap();
        assert_eq!(entries(&roots).len(), 1);
        fs::write(
            roots[0].join("applications/test.desktop"),
            "[Desktop Entry]\nType=Application\nHidden=true\nExec=true\n",
        )
        .unwrap();
        assert!(entries(&roots).is_empty());
    }
    #[test]
    fn login_outcomes_distinguish_installed_and_working() {
        let sessions = [("xsessions".into(), "xfce".into(), "available".into())];
        let target = "graphical.target";
        for (desktop, target, key, value, needle) in [
            ("xfce", "multi-user.target", "", "", "text mode"),
            ("xfce", target, "ActiveState", "inactive", "inactive"),
            ("xfce", target, "LoadState", "not-found", "disabled"),
            ("xfce", target, "ActiveState", "failed", "sddm.service"),
            (
                "console",
                target,
                "ActiveState",
                "active",
                "does not confirm",
            ),
            ("xfce", target, "", "", "Could not confirm"),
        ] {
            let dm = Item::from([
                ("Id".into(), "sddm.service".into()),
                (key.into(), value.into()),
            ]);
            assert!(login_hint(desktop, target, &dm, &sessions).contains(needle));
        }
        assert!(login_hint("xfce", target, &Item::new(), &[]).contains("No desktop sessions"));
    }

    #[test]
    fn unavailable_launchers_and_user_supplied_window_class() {
        let mut item = Item::from([
            ("exec".into(), "/opt/incy/bin/incy".into()),
            ("icon".into(), "incy".into()),
        ]);
        assert_eq!(
            inspect("incy.desktop", Some(&item), &BTreeSet::new())
                .0
                .len(),
            2
        );
        item.insert("startupwmclass".into(), "preferred".into());
        assert_eq!(
            inspect("opencode.desktop", Some(&item), &BTreeSet::new()).1,
            None
        );
    }

    #[test]
    fn login_privacy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("etc/greetd")).unwrap();
        let p = root.join("etc/greetd/cosmic-greeter.toml");
        let s = "[initial_session]\nuser='private'\ncommand='/usr/bin/start-cosmic'\n";
        fs::write(&p, s).unwrap();
        let h = cosmic_login_hint(root, "cosmic", "greetd.service", false);
        assert!(h.contains("initial_session"));
        assert!(!h.contains("private"));
        assert_eq!(fs::read_to_string(p).unwrap(), s);
        assert!(
            login_hint("console", "multi-user.target", &Item::new(), &[]).contains("Console-only")
        );
        assert_eq!(token("bad name"), "unknown");
    }
}
