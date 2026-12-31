#[cfg(target_os = "linux")]
mod linux {
    use fs2::FileExt;
    use std::{
        collections::{BTreeMap, BTreeSet},
        env,
        ffi::{OsStr, OsString},
        fs, io,
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            linux::net::SocketAddrExt,
            unix::{
                ffi::{OsStrExt, OsStringExt},
                fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt},
                net::{SocketAddr, UnixDatagram},
                process::CommandExt,
            },
        },
        path::{Path, PathBuf},
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    const TRAY: &str = "/usr/lib/furros/academy/furros_lapa.py";
    const CENTER: &str = "/usr/local/bin/furros-control-center";
    const REFRESH: &str = "/usr/lib/furros/academy/furros-tray-refresh";
    const SESSION_VARS: [&str; 9] = [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_TYPE",
        "XDG_SESSION_ID",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "LANG",
    ];
    fn uid() -> u32 {
        unsafe { libc::getuid() }
    }
    use furros_academy::session::{session_dir, sid, valid_sid};
    fn socket(path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket())
    }
    fn session_env(path: &Path) -> io::Result<BTreeMap<String, OsString>> {
        let data = fs::read(path.join("environ"))?;
        let mut out = BTreeMap::new();
        for row in data.split(|b| *b == 0) {
            if let Some(i) = row.iter().position(|b| *b == b'=') {
                if let Ok(key) = std::str::from_utf8(&row[..i]) {
                    if SESSION_VARS.contains(&key) {
                        out.insert(key.into(), OsString::from_vec(row[i + 1..].to_vec()));
                    }
                }
            }
        }
        Ok(out)
    }
    fn same_display(data: &BTreeMap<String, OsString>) -> bool {
        let session = sid();
        if let Some(old) = data.get("XDG_SESSION_ID").filter(|s| !s.is_empty()) {
            if !session.is_empty() {
                return old == OsStr::new(&session);
            }
        }
        let key = if env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty()) {
            "WAYLAND_DISPLAY"
        } else {
            "DISPLAY"
        };
        data.get(key)
            .filter(|s| !s.is_empty())
            .is_some_and(|s| env::var_os(key).as_ref() == Some(s))
    }
    fn processes() -> Vec<PathBuf> {
        fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|p| p.bytes().all(|b| b.is_ascii_digit()))
            })
            .map(|e| e.path())
            .collect()
    }
    fn owned(path: &Path) -> bool {
        path.metadata().is_ok_and(|m| m.uid() == uid())
    }
    fn legacy_trays() -> Vec<OwnedFd> {
        processes()
            .into_iter()
            .filter_map(|path| {
                if !owned(&path) {
                    return None;
                }
                let pid = path.file_name()?.to_str()?.parse::<i32>().ok()?;
                // Open a pidfd before examining argv, avoiding an unsafe PID-reuse kill.
                let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
                if fd < 0 {
                    return None;
                }
                let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
                let args = fs::read(path.join("cmdline")).ok()?;
                let args: Vec<_> = args.split(|b| *b == 0).collect();
                if !matches!(
                    args.first().copied(),
                    Some(b"python3" | b"/usr/bin/python3")
                ) || !matches!(args.get(1),Some(p) if *p==TRAY.as_bytes())
                    || !(args.len() == 3 && args[2].is_empty()
                        || args.len() == 4 && args[2] == b"--center-tray" && args[3].is_empty())
                {
                    return None;
                }
                same_display(&session_env(&path).ok()?).then_some(fd)
            })
            .collect()
    }
    fn disabled() -> bool {
        let config = env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| furros_academy::home().join(".config"));
        fs::symlink_metadata(config.join("autostart/furros-lapa.desktop")).is_ok()
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Probe {
        Absent,
        Unknown,
        Waiting,
        Ready,
    }
    fn probe(runtime: &Path) -> Probe {
        match fs::symlink_metadata(runtime.join("furros-lapa-ready")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Probe::Absent,
            Ok(m) if m.file_type().is_socket() => (),
            _ => return Probe::Unknown,
        }
        let result = || -> io::Result<Vec<u8>> {
            // Use an abstract namespace endpoint; leave no file in runtime.
            let name = format!(
                "furros-probe-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            );
            let addr = SocketAddr::from_abstract_name(name.as_bytes())?;
            let channel = UnixDatagram::bind_addr(&addr)?;
            channel.set_write_timeout(Some(Duration::from_millis(300)))?;
            channel.set_read_timeout(Some(Duration::from_millis(300)))?;
            channel.send_to(b"ping", runtime.join("furros-lapa-ready"))?;
            let mut buf = [0; 16];
            let n = channel.recv(&mut buf)?;
            Ok(buf[..n].to_vec())
        };
        match result() {
            Ok(s) if s == b"ready" => Probe::Ready,
            Ok(s) if s == b"waiting" => Probe::Waiting,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                Probe::Absent
            }
            _ => Probe::Unknown,
        }
    }
    fn remove_if_exists(path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    }
    fn tray_command(sid: &str, vars: &BTreeSet<&str>) -> Vec<OsString> {
        let suffix = if sid.is_empty() {
            String::new()
        } else {
            format!("-{sid}")
        };
        let mut cmd = vec![
            "--user".into(),
            "--quiet".into(),
            "--collect".into(),
            format!("--unit=furros-lapa-center{suffix}").into(),
            "--service-type=exec".into(),
            "--property=Restart=on-failure".into(),
            "--property=RestartSec=3s".into(),
            "--property=PartOf=graphical-session.target".into(),
        ];
        let mut missing = Vec::new();
        for key in SESSION_VARS {
            if vars.contains(key) {
                cmd.push(format!("--setenv={key}").into());
            } else {
                missing.push(key);
            }
        }
        if !missing.is_empty() {
            cmd.push(format!("--property=UnsetEnvironment={}", missing.join(" ")).into());
        }
        cmd.extend(["--".into(), CENTER.into(), "--tray".into()]);
        cmd
    }
    fn run_timeout(program: &str, args: &[&str], timeout: Duration) -> io::Result<(bool, String)> {
        // Queries have bounded, small output. Capture in a reader thread so
        // a child cannot block on a full pipe while the timeout is watched.
        use std::io::Read;
        let mut child = Command::new(program)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdout = child.stdout.take().unwrap();
        let reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            stdout.read_to_end(&mut buf).map(|_| buf)
        });
        let start = Instant::now();
        let success = loop {
            if let Some(status) = child.try_wait()? {
                break status.success();
            }
            if start.elapsed() >= timeout {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        let text = reader
            .join()
            .map_err(|_| io::Error::other("stdout reader panicked"))??;
        Ok((success, String::from_utf8_lossy(&text).into_owned()))
    }
    fn local_session(props: &str, uid: &str) -> bool {
        let lines: BTreeSet<_> = props.lines().collect();
        [
            "Active=yes",
            "Remote=no",
            "Class=user",
            &format!("User={uid}"),
        ]
        .into_iter()
        .all(|s| lines.contains(s))
            && (lines.contains("Type=x11") || lines.contains("Type=wayland"))
    }
    fn active_sessions() -> Vec<(String, String)> {
        let Ok((true, out)) = run_timeout(
            "/usr/bin/loginctl",
            &["list-sessions", "--no-legend", "--no-pager"],
            Duration::from_secs(5),
        ) else {
            return Vec::new();
        };
        out.lines()
            .filter_map(|row| {
                let mut fields = row.split_whitespace();
                let sid = fields.next()?;
                let uid = fields.next()?;
                if !valid_sid(sid)
                    || !uid.bytes().all(|b| b.is_ascii_digit())
                    || uid.parse::<u32>().ok()? < 1000
                {
                    return None;
                }
                let (ok, props) = run_timeout(
                    "/usr/bin/loginctl",
                    &[
                        "show-session",
                        sid,
                        "-p",
                        "Type",
                        "-p",
                        "Class",
                        "-p",
                        "Active",
                        "-p",
                        "Remote",
                        "-p",
                        "User",
                    ],
                    Duration::from_secs(4),
                )
                .ok()?;
                (ok && local_session(&props, uid)).then(|| (uid.into(), sid.into()))
            })
            .collect()
    }
    fn adopt_session(sid: &str) -> bool {
        for p in processes() {
            if !owned(&p) {
                continue;
            }
            let Ok(data) = session_env(&p) else {
                continue;
            };
            if !data
                .get("XDG_SESSION_ID")
                .is_some_and(|s| s == OsStr::new(sid))
                || !["DISPLAY", "WAYLAND_DISPLAY"]
                    .iter()
                    .any(|k| data.get(*k).is_some_and(|v| !v.is_empty()))
            {
                continue;
            }
            for key in SESSION_VARS {
                env::remove_var(key);
            }
            for (key, value) in data {
                env::set_var(key, value);
            }
            return true;
        }
        false
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mode {
        Refresh,
        Show,
        Login,
    }
    fn start(runtime: &Path, mode: Mode) -> io::Result<i32> {
        let hidden = runtime.join("furros-lapa-hidden");
        let base = if runtime
            .file_name()
            .is_some_and(|p| p.as_bytes().starts_with(b"furros-session-"))
        {
            runtime.parent().unwrap_or(runtime)
        } else {
            runtime
        };
        let legacy_hidden = base.join("furros-lapa-hidden");
        if mode == Mode::Refresh && (hidden.exists() || legacy_hidden.exists() || disabled()) {
            return Ok(0);
        }
        if mode != Mode::Refresh {
            remove_if_exists(&hidden)?;
            if hidden != legacy_hidden {
                remove_if_exists(&legacy_hidden)?;
            }
        }
        let state = probe(runtime);
        if state == Probe::Unknown {
            return Ok(1);
        }
        // A running 4.7 tray can own the same socket. It is not a
        // replacement for itself. Leave it running until the next login.
        if state == Probe::Ready {
            return Ok(0);
        }
        let legacy = legacy_trays();
        if state == Probe::Absent {
            if !socket(&base.join("systemd/private")) {
                if mode == Mode::Refresh {
                    return Ok(1);
                }
                return Err(Command::new(CENTER).arg("--tray").exec());
            }
            let present = SESSION_VARS
                .into_iter()
                .filter(|k| env::var_os(k).is_some_and(|v| !v.is_empty()))
                .collect();
            if !Command::new("/usr/bin/systemd-run")
                .args(tray_command(&sid(), &present))
                .status()?
                .success()
            {
                return Ok(1);
            }
        }
        if !legacy.is_empty() && state == Probe::Waiting {
            return Ok(1);
        }
        if !legacy.is_empty() {
            // Only retire the old tray if its replacement has actually initialized.
            for _ in 0..40 {
                if probe(runtime) == Probe::Ready {
                    for fd in legacy {
                        unsafe {
                            libc::syscall(
                                libc::SYS_pidfd_send_signal,
                                fd.as_raw_fd(),
                                libc::SIGTERM,
                                std::ptr::null::<libc::siginfo_t>(),
                                0,
                            );
                        }
                    }
                    return Ok(0);
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            return Ok(1);
        }
        Ok(0)
    }
    pub fn run() -> io::Result<i32> {
        let args: Vec<_> = env::args().skip(1).collect();
        let mode = match args.as_slice() {
            [] => Mode::Refresh,
            [a] if a == "--show" => Mode::Show,
            [a] if a == "--login" => Mode::Login,
            [a, s] if a == "--refresh-session" && uid() != 0 && valid_sid(s) => {
                if !adopt_session(s) {
                    return Ok(0);
                }
                Mode::Refresh
            }
            _ => return Ok(2),
        };
        if Path::new("/run/archiso").exists() || Path::new("/usr/share/furros/ubuntu-live").exists()
        {
            return Ok(0);
        }
        if !Path::new(CENTER)
            .metadata()
            .is_ok_and(|m| m.is_file() && (m.mode() & 0o111) != 0)
        {
            return Ok(0);
        }
        if uid() == 0 {
            if mode != Mode::Refresh {
                return Ok(1);
            }
            if !Path::new("/run/systemd/system").is_dir() {
                return Ok(0);
            }
            for (uid, sid) in active_sessions() {
                if socket(&Path::new("/run/user").join(&uid).join("bus")) {
                    let machine = format!("--machine={uid}@.host");
                    let _ = run_timeout(
                        "/usr/bin/systemd-run",
                        &[
                            "--quiet",
                            "--collect",
                            "--no-block",
                            "--user",
                            &machine,
                            REFRESH,
                            "--refresh-session",
                            &sid,
                        ],
                        Duration::from_secs(8),
                    );
                }
            }
            return Ok(0);
        }
        if !["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|k| env::var_os(k).is_some_and(|s| !s.is_empty()))
        {
            return Ok(0);
        }
        let Some(runtime) = env::var_os("XDG_RUNTIME_DIR").filter(|s| !s.is_empty()) else {
            return Ok(1);
        };
        let runtime = session_dir(Path::new(&runtime));
        if !runtime.is_dir() {
            fs::DirBuilder::new().mode(0o700).create(&runtime)?;
        }
        let lock = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(runtime.join("furros-tray-refresh.lock"))?;
        if let Err(e) = lock.try_lock_exclusive() {
            if e.kind() == io::ErrorKind::WouldBlock {
                return Ok(if mode == Mode::Refresh { 0 } else { 1 });
            }
            return Err(e);
        }
        start(&runtime, mode)
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn validates_session() {
            assert!(valid_sid("c1"));
            assert!(!valid_sid("../escape"));
            assert!(!valid_sid(""));
            assert!(!valid_sid("x".repeat(25).as_str()));
        }
        #[test]
        fn only_active_local_graphical_users() {
            let good = "User=1000\nType=x11\nClass=user\nActive=yes\nRemote=no";
            assert!(local_session(good, "1000"));
            assert!(!local_session(
                &good.replace("Type=x11", "Type=tty"),
                "1000"
            ));
            assert!(!local_session(
                &good.replace("Remote=no", "Remote=yes"),
                "1000"
            ));
            assert!(!local_session(good, "1001"));
        }
        #[test]
        fn tray_args_are_isolated() {
            let present = BTreeSet::from(["DISPLAY"]);
            let args = tray_command("123", &present);
            assert!(args.contains(&OsString::from("--unit=furros-lapa-center-123")));
            assert!(args.contains(&OsString::from("--setenv=DISPLAY")));
            assert_eq!(
                args[args.len() - 2..],
                [OsString::from(CENTER), OsString::from("--tray")]
            );
        }
        #[test]
        fn missing_socket_is_absent() {
            let temp = tempfile::tempdir().unwrap();
            assert_eq!(probe(temp.path()), Probe::Absent);
        }
    }
}
#[cfg(target_os = "linux")]
fn main() {
    furros_academy::show_version!();
    match linux::run() {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("furros-tray-refresh: {e}");
            std::process::exit(1)
        }
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {
    furros_academy::show_version!();
    eprintln!("furros-tray-refresh is supported on Linux");
    std::process::exit(1)
}
