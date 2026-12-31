//! Detect a Deepin X11 session without a working window manager. Both the
//! failed unit and the late login check may fire for the same desktop.
use chrono::Local;
use fs2::FileExt;
use furros_session_tools::{command, executable, home};
use serde_json::{json, Value};
#[cfg(test)]
use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::{fs::OpenOptionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

fn wm_name() -> Option<String> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let atom = |name: &[u8]| {
        Some(conn.intern_atom(true, name).ok()?.reply().ok()?.atom).filter(|a| *a != 0)
    };
    let id = atom(b"_NET_SUPPORTING_WM_CHECK")?;
    let check = |win| {
        let reply = conn
            .get_property(false, win, id, AtomEnum::WINDOW, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        let first = reply.value32()?.next()?;
        (first != 0).then_some(first)
    };
    let win = check(root)?;
    if check(win)? != win {
        return None;
    }
    let name = (|| {
        let reply = conn
            .get_property(
                false,
                win,
                atom(b"_NET_WM_NAME")?,
                atom(b"UTF8_STRING")?,
                0,
                1024,
            )
            .ok()?
            .reply()
            .ok()?;
        (reply.format == 8 && !reply.value.is_empty())
            .then(|| String::from_utf8_lossy(&reply.value).into_owned())
    })();
    Some(name.unwrap_or_else(|| "unknown".into()))
}

fn query(tool: &str, args: &[&str]) -> String {
    command(tool, args, 15, 4 * 1024 * 1024)
        .map(|(_, text)| text.trim().to_owned())
        .unwrap_or_default()
}

fn errors(input: &str) -> Vec<&str> {
    let mut list = input
        .lines()
        .rev()
        .filter(|s| {
            s.contains("symbol lookup error")
                || (s.contains("com.deepin.wm") && s.contains("unknown unit"))
        })
        .take(5)
        .collect::<Vec<_>>();
    list.reverse();
    list
}

fn state() -> Value {
    // SAFETY: getuid has no arguments or preconditions.
    let uid = unsafe { libc::getuid() }.to_string();
    let pid = query("pgrep", &["-u", &uid, "-x", "kwin_x11"])
        .split_whitespace()
        .next()
        .and_then(|v| v.parse::<u32>().ok());
    let age = pid.and_then(|pid| {
        let s = query("ps", &["-o", "etimes=", "-p", &pid.to_string()]);
        if s.is_empty() {
            Some(0)
        } else {
            s.parse::<u64>().ok()
        }
    });
    let journal = query(
        "journalctl",
        &[
            "--user",
            "-b",
            "--no-pager",
            "-q",
            "-o",
            "cat",
            "--grep",
            "symbol lookup error|com.deepin.wm.*unknown unit|unknown unit.*com.deepin.wm",
            "-n",
            "5",
        ],
    );
    let status = query(
        "systemctl",
        &["--user", "is-active", "dde-session@x11.service"],
    );
    json!({"wm":wm_name(), "kwin_pid":pid, "kwin_age_s":age, "errors":errors(&journal),
           "dde_session_x11":if status.is_empty() {"unknown"} else {&status}})
}

fn choose(text: &[String; 5]) -> i32 {
    // The core package remains usable on a tty without a Qt dependency.
    let prompt = "/usr/lib/furros/furros-dde-dialog";
    if executable(prompt) {
        if let Ok(result) = Command::new(prompt).output() {
            if result.status.success() {
                return match result.stdout.as_slice() {
                    b"update\n" => 1,
                    b"logout\n" => 2,
                    _ => 0,
                };
            }
        }
    }
    if executable("notify-send") {
        let _ = Command::new("notify-send")
            .args(["-u", "critical", "-a", "FurrOS", &text[0], &text[1]])
            .spawn();
    } else if executable("xmessage") {
        let _ = Command::new("xmessage")
            .arg("-center")
            .arg(format!("{}\n\n{}", text[0], text[1]))
            .spawn();
    }
    0
}

fn detached(command: &mut Command) {
    // SAFETY: setsid is async-signal-safe and does not access process memory.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    if let Err(e) = command.stdin(Stdio::null()).spawn() {
        eprintln!("{}: {e}", command.get_program().to_string_lossy());
    }
}

fn dialog() {
    match choose(&furros_session_tools::dde_labels()) {
        1 => {
            if let Some(terminal) = ["deepin-terminal", "alacritty", "konsole", "xterm"]
                .into_iter()
                .find(|app| executable(app))
            {
                detached(Command::new(terminal).args([
                    "-e",
                    "bash",
                    "-c",
                    "furros-update; echo; read -rp '⏎ '",
                ]));
            }
        }
        2 => {
            // The button refers only to the current session, even on a multi-seat machine.
            let session = env::var("XDG_SESSION_ID")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or("self".into());
            let _ = Command::new("loginctl")
                .args(["terminate-session", &session])
                .status();
        }
        _ => (),
    }
}

fn lock(dir: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("furros-dde-wm-guard.lock"))?;
    file.try_lock_exclusive()?;
    Ok(file)
}

fn log(file: &mut File, message: &str) -> io::Result<()> {
    writeln!(file, "{} {message}", Local::now().format("%F %T"))
}

fn guard() -> io::Result<()> {
    if env::var_os("DISPLAY").is_none_or(|v| v.is_empty()) {
        return Ok(());
    }
    let dir = home().join(".cache/furros");
    fs::create_dir_all(&dir)?;
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.clone());
    let _guard = match lock(&runtime) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
        Err(e) => return Err(e),
    };
    for _ in 0..25 {
        if wm_name().is_some() {
            return Ok(());
        }
        sleep(Duration::from_secs(1));
    }
    let snapshot = state();
    if !snapshot["wm"].is_null() {
        return Ok(());
    }
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(dir.join("dde-wm.log"))?;
    log(&mut file, &format!("no window manager: {snapshot}"))?;
    if executable("kwin_x11") {
        detached(
            Command::new("kwin_x11")
                .arg("--replace")
                .stdout(Stdio::null())
                .stderr(file.try_clone()?),
        );
        for _ in 0..8 {
            sleep(Duration::from_secs(1));
            if wm_name().is_some() {
                return log(&mut file, "kwin_x11 started on the second try");
            }
        }
    }
    log(&mut file, "still no window manager, showing the dialog")?;
    dialog();
    Ok(())
}

fn main() -> io::Result<()> {
    furros_session_tools::show_version!();
    if env::args_os().any(|a| a == "--check") {
        let snapshot = state();
        println!("{snapshot}");
        if snapshot["wm"].is_null() {
            std::process::exit(1);
        }
        return Ok(());
    }
    guard()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn five_translations_with_three_actions() {
        let dict: BTreeMap<String, [String; 5]> =
            serde_json::from_str(include_str!("../../resources/dde.json")).unwrap();
        for code in furros_locale::SUPPORTED {
            assert!(dict[code].iter().all(|s| !s.trim().is_empty()));
        }
    }
    #[test]
    fn last_five_relevant_journal_messages_in_order() {
        let journal="noise\n1 symbol lookup error\n2 symbol lookup error\n3 symbol lookup error\n4 symbol lookup error\n5 symbol lookup error\n6 com.deepin.wm unknown unit\nmore noise";
        let result = errors(journal);
        assert_eq!(result.len(), 5);
        assert!(result[0].starts_with('2') && result[4].starts_with('6'));
    }
    #[test]
    fn parallel_triggers_and_restart_after_exit() {
        let temp = tempfile::tempdir().unwrap();
        let held = lock(temp.path()).unwrap();
        assert_eq!(
            lock(temp.path()).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(held);
        assert!(lock(temp.path()).is_ok());
    }
}
