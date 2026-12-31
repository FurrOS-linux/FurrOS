use furros_system_tools::{capture, status};
use regex::Regex;
use std::{collections::BTreeMap, env, fs, path::Path, process::Command, thread, time::Duration};
const CONTROLLER: &str = "/usr/local/bin/furros-wallpaper";
fn read(args: &[&str]) -> Option<String> {
    capture(Command::new(args[0]).args(&args[1..]).env("LC_ALL", "C"), 2)
}
fn session_hidden(text: Option<&str>) -> Option<bool> {
    let fields = text?
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect::<BTreeMap<_, _>>();
    Some(fields.get("Active") == Some(&"no") || fields.get("LockedHint") == Some(&"yes"))
}
fn session_visibility(sid: &str) -> Option<bool> {
    let info = if sid.is_empty() {
        None
    } else {
        read(&[
            "loginctl",
            "show-session",
            sid,
            "-p",
            "Active",
            "-p",
            "LockedHint",
        ])
    };
    let hidden = session_hidden(info.as_deref());
    if hidden == Some(true) {
        return hidden;
    }
    if env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase()
        .split(':')
        .any(|s| s == "xfce")
    {
        if let Some(first) = read(&["xfce4-screensaver-command", "-q"])
            .and_then(|s| s.lines().next().map(str::to_owned))
        {
            match first.trim().trim_end_matches('.') {
                "The screensaver is active" => return Some(true),
                "The screensaver is inactive" => return Some(false),
                _ => (),
            }
        }
    }
    hidden
}
fn x_hidden(states: Option<&str>) -> bool {
    states.is_some_and(|s| {
        s.contains("_NET_WM_STATE_FULLSCREEN")
            || (s.contains("_NET_WM_STATE_MAXIMIZED_HORZ")
                && s.contains("_NET_WM_STATE_MAXIMIZED_VERT"))
    })
}
fn x_cover() -> Option<bool> {
    let root = read(&["xprop", "-root", "_NET_ACTIVE_WINDOW"])?;
    static WINDOW: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\b0x[0-9a-fA-F]+\b").unwrap());
    let Some(m) = WINDOW.find(&root) else {
        return Some(false);
    };
    if u64::from_str_radix(&m.as_str()[2..], 16).ok() == Some(0) {
        return Some(false);
    }
    Some(x_hidden(
        read(&["xprop", "-id", m.as_str(), "_NET_WM_STATE"]).as_deref(),
    ))
}
fn x_monitors(text: Option<&str>) -> Option<Vec<String>> {
    let s = text?;
    if !s.starts_with("Monitors:") {
        return None;
    }
    let mut rows: Vec<_> = s
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    rows.sort();
    Some(rows)
}
fn outputs(root: &Path) -> Option<Vec<String>> {
    let mut ports = Vec::new();
    let mut observed = false;
    for entry in fs::read_dir(root).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("card") || !name.contains('-') {
            continue;
        }
        let p = entry.path();
        if !p.join("status").exists() {
            continue;
        }
        let c = fs::read_to_string(p.join("status")).ok()?;
        if !matches!(c.trim(), "connected" | "disconnected") {
            continue;
        }
        observed = true;
        if c.trim() == "connected"
            && (!p.join("dpms").is_file()
                || !matches!(
                    fs::read_to_string(p.join("dpms"))
                        .ok()?
                        .trim()
                        .to_lowercase()
                        .as_str(),
                    "off" | "standby" | "suspend"
                ))
        {
            ports.push(name)
        }
    }
    ports.sort();
    observed.then_some(ports)
}
type Visibility = (&'static str, Option<bool>);
fn visibility(wayland: bool, sid: &str) -> (Vec<Visibility>, Option<Vec<String>>) {
    let mut state = vec![("session", session_visibility(sid))];
    if wayland {
        let monitors = outputs(Path::new("/sys/class/drm"));
        state.push(("display", monitors.as_ref().map(Vec::is_empty)));
        (state, monitors)
    } else {
        let monitors = x_monitors(read(&["xrandr", "--listactivemonitors"]).as_deref());
        let power = read(&["xset", "-q"]);
        state.push((
            "display",
            monitors.as_ref().map(|m| {
                m.is_empty()
                    || power.as_ref().is_some_and(|p| {
                        ["Off", "Standby", "Suspend"]
                            .iter()
                            .any(|v| p.contains(&format!("Monitor is {v}")))
                    })
            }),
        ));
        state.push(("covered", x_cover()));
        (state, monitors)
    }
}
fn reconcile(
    prev: &mut BTreeMap<&'static str, bool>,
    desired: &[Visibility],
    mut request: impl FnMut(&str, &str) -> bool,
) {
    let mut pause_failed = false;
    for hidden in [true, false] {
        if !hidden && pause_failed {
            break;
        }
        for &(reason, value) in desired {
            if value == Some(hidden) && prev.get(reason) != Some(&hidden) {
                if request(if hidden { "--pause" } else { "--resume" }, reason) {
                    prev.insert(reason, hidden);
                } else if hidden {
                    // Keep the older hold until its replacement has succeeded.
                    pause_failed = true;
                }
            }
        }
    }
}
// A transient unit can be active before mpv decodes the first frame.
fn probe_player(
    socket: &Path,
    video: &Path,
    deadline: std::time::Instant,
) -> std::io::Result<bool> {
    use serde_json::{json, Value};
    use std::{
        io::{self, BufRead, BufReader, Read, Write},
        os::unix::net::UnixStream,
    };
    let mut pipe = BufReader::new(UnixStream::connect(socket)?);
    let mut next = 0u32;
    let mut query = |key: &str| -> io::Result<Value> {
        next += 1;
        let msg = json!({"command":["get_property",key],"request_id":next});
        let remaining = || {
            deadline
                .saturating_duration_since(std::time::Instant::now())
                .min(Duration::from_millis(500))
        };
        pipe.get_ref().set_write_timeout(Some(remaining()))?;
        writeln!(pipe.get_mut(), "{msg}")?;
        // A notification can arrive before the matching reply.
        for _ in 0..32 {
            pipe.get_ref().set_read_timeout(Some(remaining()))?;
            let mut line = Vec::new();
            (&mut pipe).take(8192).read_until(b'\n', &mut line)?;
            if line.last() != Some(&b'\n') {
                break;
            }
            let reply: Value = serde_json::from_slice(&line)?;
            if reply["request_id"] == next && reply["error"] == "success" {
                return Ok(reply["data"].clone());
            }
        }
        Err(io::Error::other("no player response"))
    };
    let Some(video) = video.to_str() else {
        return Ok(false);
    };
    Ok(
        query("path")? == video
            && query("time-pos")?.is_number()
            && query("vo-configured")? == true,
    )
}

fn wait_for_video(socket: &Path, video: &Path) -> bool {
    use std::time::Instant;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if probe_player(socket, video, deadline).unwrap_or(false) {
            return true;
        }
        thread::sleep(
            Duration::from_millis(120).min(deadline.saturating_duration_since(Instant::now())),
        );
    }
    false
}

fn main() {
    furros_system_tools::show_version!();
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let [mode, socket, video] = args.as_slice() {
        if mode == "--wait-for-video" {
            if wait_for_video(Path::new(socket), Path::new(video)) {
                return;
            }
            eprintln!("FurrOS: video playback was not confirmed. Check the wallpaper service log.");
            std::process::exit(1)
        }
    }
    if !args.is_empty() {
        std::process::exit(2)
    }
    let sid = env::var("XDG_SESSION_ID").unwrap_or_default();
    let wayland = env::var("WAYLAND_DISPLAY").is_ok_and(|s| !s.is_empty());
    let mut prev = BTreeMap::new();
    let mut attached = None;
    loop {
        let (desired, monitors) = visibility(wayland, &sid);
        reconcile(&mut prev, &desired, |action, reason| {
            status(Command::new(CONTROLLER).args([action, reason]), 20.0)
        });
        if let Some(m) = monitors.filter(|v| !v.is_empty()) {
            if !wayland && attached.as_ref().is_some_and(|v| v != &m) {
                let names = [
                    "DISPLAY",
                    "WAYLAND_DISPLAY",
                    "XAUTHORITY",
                    "XDG_CURRENT_DESKTOP",
                    "XDG_SESSION_TYPE",
                    "XDG_SESSION_ID",
                    "XDG_CONFIG_HOME",
                    "LIBGL_ALWAYS_SOFTWARE",
                ];
                let mut cmd = Command::new("systemd-run");
                cmd.args(["--user", "--quiet", "--collect"]);
                for name in names {
                    cmd.arg(format!(
                        "--setenv={name}={}",
                        env::var(name).unwrap_or_default()
                    ));
                }
                cmd.args(["--", CONTROLLER, "--reflow"]);
                let _ = capture(&mut cmd, 2);
            }
            attached = Some(m)
        }
        thread::sleep(Duration::from_secs(3))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_without_releasing_previous_hold() {
        let desired = [
            ("session", Some(false)),
            ("display", Some(true)),
            ("covered", None),
        ];
        let mut prev = BTreeMap::from([("session", true)]);
        let mut events = Vec::new();
        let mut deny = true;
        for _ in 0..3 {
            reconcile(&mut prev, &desired, |a, r| {
                events.push(format!("{a} {r}"));
                !std::mem::take(&mut deny)
            });
        }
        assert_eq!(
            events,
            ["--pause display", "--pause display", "--resume session"]
        );
        assert_eq!(prev.get("display"), Some(&true));
        assert_eq!(prev.get("session"), Some(&false));
    }
    #[test]
    fn connector_and_dpms_states() {
        let dir = tempfile::tempdir().unwrap();
        let card = dir.path().join("card0-HDMI-A-1");
        fs::create_dir(&card).unwrap();
        assert_eq!(outputs(dir.path()), None);
        fs::write(card.join("status"), "connected\n").unwrap();
        assert_eq!(outputs(dir.path()).unwrap(), ["card0-HDMI-A-1"]);
        for state in ["Off", "Standby", "suspend"] {
            fs::write(card.join("dpms"), state).unwrap();
            assert!(outputs(dir.path()).unwrap().is_empty());
        }
        fs::remove_file(card.join("dpms")).unwrap();
        fs::write(card.join("status"), "disconnected\n").unwrap();
        assert!(outputs(dir.path()).unwrap().is_empty());
    }
    #[test]
    fn player_must_have_a_frame_for_the_correct_file() {
        use serde_json::{json, Value};
        use std::{
            io::{BufRead, BufReader, Write},
            os::unix::net::UnixListener,
            time::Instant,
        };
        let root = tempfile::tempdir().unwrap();
        let name = root.path().join("mpv.sock");
        let listener = UnixListener::bind(&name).unwrap();
        for (path, pos, vo, ok) in [
            ("/фильм 1", json!(0.0), true, true),
            ("/other", json!(3), true, false),
            ("/фильм 1", json!(null), true, false),
            ("/фильм 1", json!(9), false, false),
        ] {
            let client = thread::spawn({
                let name = name.clone();
                move || {
                    probe_player(
                        &name,
                        Path::new("/фильм 1"),
                        Instant::now() + Duration::from_secs(2),
                    )
                    .unwrap()
                }
            });
            let (mut stream, _) = listener.accept().unwrap();
            let mut messages = BufReader::new(stream.try_clone().unwrap()).lines();
            for key in ["path", "time-pos", "vo-configured"] {
                let Some(line) = messages.next() else {
                    break;
                };
                let cmd: Value = serde_json::from_str(&line.unwrap()).unwrap();
                assert_eq!(cmd["command"], json!(["get_property", key]));
                writeln!(stream, "{}", json!({"event":"idle"})).unwrap();
                let data = match key {
                    "path" => json!(path),
                    "time-pos" => pos.clone(),
                    _ => json!(vo),
                };
                writeln!(
                    stream,
                    "{}",
                    json!({"data":data,"request_id":cmd["request_id"],"error":"success"})
                )
                .unwrap();
            }
            assert_eq!(client.join().unwrap(), ok);
        }
    }
    #[test]
    fn states() {
        assert_eq!(session_hidden(None), None);
        assert_eq!(session_hidden(Some("Active=no\nLockedHint=no")), Some(true));
        assert!(x_hidden(Some(
            "_NET_WM_STATE_MAXIMIZED_VERT, _NET_WM_STATE_MAXIMIZED_HORZ"
        )));
        assert!(!x_hidden(Some("_NET_WM_STATE_MAXIMIZED_VERT")));
        assert_eq!(
            x_monitors(Some("Monitors: 2\n b\n a")),
            Some(vec!["a".into(), "b".into()])
        );
    }
    #[test]
    fn holds_first() {
        let mut prev = BTreeMap::from([("session", true)]);
        let mut calls = Vec::new();
        reconcile(
            &mut prev,
            &[
                ("session", Some(false)),
                ("display", Some(true)),
                ("covered", None),
            ],
            |a, r| {
                calls.push((a.to_owned(), r.to_owned()));
                true
            },
        );
        assert_eq!(
            calls,
            [
                ("--pause".into(), "display".into()),
                ("--resume".into(), "session".into())
            ]
        );
    }
}
