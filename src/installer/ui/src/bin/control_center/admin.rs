// One authenticated worker per GUI. Anonymous pipes are the only endpoint.
// Do not pass through arbitrary executables, package names, paths or environment.
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout};
use std::sync::Mutex;

const SYSTEM: &str = "/usr/local/bin/furros-control-center";
const PREVIEW: &str = "/usr/local/lib/furros-center-preview-admin";
const MODE: &str = "--center-admin-v1";
const FRAME: usize = 512 * 512 * 4;

struct Session {
    child: Child,
    output: BufReader<ChildStdout>,
}
struct Worker {
    session: Option<Session>,
    cleanup: Option<std::thread::JoinHandle<()>>,
}
impl Worker {
    fn available(&mut self) -> io::Result<()> {
        if self.cleanup.as_ref().is_some_and(|job| !job.is_finished()) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.cleanup = None;
        if let Some(s) = &mut self.session {
            if s.child.try_wait()?.is_some() {
                self.session = None;
            }
        }
        Ok(())
    }

    fn disconnect(&mut self) {
        if let Some(Session { mut child, output }) = self.session.take() {
            drop(child.stdin.take());
            drop(output);
            if !matches!(child.try_wait(), Ok(Some(_))) {
                self.cleanup = Some(std::thread::spawn(move || {
                    let _ = child.wait();
                }));
            }
        }
    }
}
static SESSION: Mutex<Worker> = Mutex::new(Worker {
    session: None,
    cleanup: None,
});

#[derive(Debug, PartialEq, Eq)]
enum Operation {
    Sprite,
    Update,
    System(&'static str),
    Package(usize),
}

fn operation(args: &[&str], size: usize, b: Base) -> Option<Operation> {
    if let ["/usr/bin/furrboot-theme", op, slot] = args {
        return (matches!(
            *slot,
            "main" | "snapshots" | "windows" | "safe" | "kernels" | "linux"
        ) && matches!(
            (*op, size),
            ("--sprite", FRAME) | ("--hide-sprite" | "--reset-sprite", 0)
        ))
        .then_some(Operation::Sprite);
    }
    if size != 0 || args.is_empty() {
        return None;
    }
    if let [path, mode] = args {
        if updates::channel_command(mode) && updates::channel_updater() == Some(*path) {
            return Some(Operation::Update);
        }
    }
    if let [p, mode @ ("--center-system" | "--center-full-v2")] = args {
        return (updates::system_updater() == Some(*p)
            && (*mode == "--center-system" || updates::system_update_mode(p) == *mode))
            .then_some(Operation::Update);
    }
    if let Some(id) = firmware::ENTRIES
        .iter()
        .chain(firmware::TIMEOUTS)
        .chain(firmware::THEMES)
        .map(|r| r.0)
        .chain([
            "repair",
            "repair-check",
            "queue",
            "driver-install",
            "snapshot",
            "snapshots",
            "boot",
            "boot-check",
        ])
        .find(|id| {
            action(id, b).is_some_and(|v| v.first() == Some(&"/usr/bin/sudo") && &v[1..] == args)
        })
    {
        return Some(Operation::System(id));
    }
    let (apps, desktops) = catalog::items();
    (0..apps.len() + desktops.len())
        .find(|&i| {
            plan(b, i).is_some_and(|steps| {
                steps.iter().any(|v| {
                    v.strip_prefix(&["/usr/bin/pkexec", "--disable-internal-agent"])
                        .is_some_and(|cmd| cmd == args)
                })
            })
        })
        .map(Operation::Package)
}

#[cfg(test)]
fn allowed(args: &[&str], size: usize, b: Base) -> bool {
    operation(args, size, b).is_some()
}

fn root_config(text: &str) -> bool {
    let value = |key| {
        text.lines()
            .rev()
            .filter_map(|line| {
                let (k, v) = line.split('#').next()?.split_once('=')?;
                (k.trim() == key).then(|| v.trim().trim_matches(['"', '\'']))
            })
            .next()
    };
    value("SUBVOLUME") == Some("/") && value("FSTYPE") == Some("btrfs")
}

fn btrfs_subvolume(path: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.ino() == 256)
        && output(
            "/usr/bin/findmnt",
            &["-n", "-o", "FSTYPE", "--target", path],
        )
        .trim()
            == "btrfs"
}

fn snapshots_ready() -> bool {
    root_config(&read("/etc/snapper/configs/root"))
        && btrfs_subvolume("/")
        && btrfs_subvolume("/.snapshots")
}

// Re-evaluate the selected operation after the user has answered polkit.
// Menu entries, installed desktops and the root filesystem may have changed.
fn preflight(task: Operation, program: &str, b: Base) -> io::Result<()> {
    if live() {
        return Err(io::Error::other(tr(
            "Изменения недоступны в Live и во временном снимке.",
        )));
    }
    if b == Base::Unknown || !executable(program) {
        return Err(io::Error::other(tr("Инструмент недоступен в этой системе")));
    }
    match task {
        Operation::System("snapshot" | "snapshots") if !snapshots_ready() => Err(io::Error::other(
            tr("Для снимков нужен корневой раздел Btrfs с конфигурацией Snapper root."),
        )),
        Operation::System(id) => firmware::check(id),
        Operation::Package(i) => {
            let (apps, desktops) = catalog::items();
            if let Some(de) = i.checked_sub(apps.len()).and_then(|n| desktops.get(n)) {
                check_desktop(b, &de.id)?;
            }
            Ok(())
        }
        Operation::Sprite => firmware::check("sprite"),
        Operation::Update => Ok(()),
    }
}

fn respond(out: &mut impl Write, kind: &str, text: &str) -> io::Result<()> {
    serde_json::to_writer(&mut *out, &(kind, text))?;
    out.write_all(b"\n")?;
    out.flush()
}
fn serve(mut input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    loop {
        let mut line = String::new();
        if input.by_ref().take(16385).read_line(&mut line)? == 0 {
            return Ok(());
        }
        if !line.ends_with('\n') || line.len() > 16384 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (words, n): (Vec<String>, usize) = serde_json::from_str(&line)?;
        let args: Vec<_> = words.iter().map(String::as_str).collect();
        let b = base();
        let task = operation(&args, n, b).ok_or(io::ErrorKind::PermissionDenied)?;
        let mut data = vec![0; n];
        input.read_exact(&mut data)?;
        let result = std::thread::scope(|s| -> io::Result<()> {
            preflight(task, args[0], b)?;
            let (tx, rx) = mpsc::sync_channel(256);
            let job = s.spawn(move || run_command(&args, &tx, &data));
            for event in rx {
                if let Event::Log(msg) = event {
                    respond(&mut out, "log", &msg)?;
                }
            }
            job.join().map_err(|_| io::Error::other("worker"))?
        });
        match result {
            Ok(()) => respond(&mut out, "ok", "")?,
            Err(e) => respond(&mut out, "error", &e.to_string())?,
        }
    }
}
pub(crate) fn entry() {
    if env::args().nth(1).as_deref() != Some(MODE) {
        return;
    }
    if live() || env::var_os("PKEXEC_UID").is_none() {
        std::process::exit(1)
    }
    if serve(io::stdin().lock(), io::stdout().lock()).is_err() {
        std::process::exit(1)
    }
    std::process::exit(0)
}

fn connect() -> io::Result<Session> {
    let program = if env::current_exe()? == Path::new(SYSTEM) {
        SYSTEM
    } else {
        PREVIEW
    };
    let mut child = Command::new("/usr/bin/pkexec")
        .args(["--disable-internal-agent", program, MODE])
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let output = BufReader::new(child.stdout.take().unwrap());
    Ok(Session { child, output })
}
fn transport_error(kind: io::ErrorKind) -> io::Error {
    io::Error::new(
        kind,
        tr("Связь с помощником прервана. Проверь журнал перед повтором."),
    )
}

fn worker_exit(code: Option<i32>) -> io::Error {
    match code {
        Some(126) => io::Error::other(tr("Запрос авторизации отменён.")),
        Some(127) => io::Error::new(
            io::ErrorKind::PermissionDenied,
            tr("Polkit не предоставил доступ или не смог запустить программу."),
        ),
        Some(0) => transport_error(io::ErrorKind::UnexpectedEof),
        Some(n) => io::Error::other(format!("{} · {n}", tr("Команда завершилась с ошибкой"))),
        None => transport_error(io::ErrorKind::Interrupted),
    }
}

// EOF can precede the worker's exit. Allow it to report the polkit status
// without keeping the session lock held indefinitely.
fn after_eof(child: &mut Child, grace: Duration) -> io::Result<Option<i32>> {
    drop(child.stdin.take());
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.code());
        }
        if start.elapsed() >= grace {
            return Err(command_io::timeout());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn exchange(
    s: &mut Session,
    args: &[&str],
    data: &[u8],
    mut log: impl FnMut(String),
) -> io::Result<Option<String>> {
    let input = s.child.stdin.as_mut().unwrap();
    let mut request = serde_json::to_vec(&(args, data.len()))?;
    request.push(b'\n');
    let sent = input
        .write_all(&request)
        .and_then(|_| input.write_all(data))
        .and_then(|_| input.flush());
    if let Err(e) = sent {
        if e.kind() != io::ErrorKind::BrokenPipe {
            return Err(e);
        }
        // While a large frame is being written, pkexec may close stdin
        // before reporting a cancellation. A partial write is never retried.
        return Err(match after_eof(&mut s.child, Duration::from_secs(1))? {
            Some(code @ (126 | 127)) => worker_exit(Some(code)),
            _ => transport_error(io::ErrorKind::BrokenPipe),
        });
    }
    loop {
        let mut line = String::new();
        if s.output.by_ref().take(16385).read_line(&mut line)? == 0 {
            return Err(worker_exit(after_eof(
                &mut s.child,
                Duration::from_secs(1),
            )?));
        }
        if line.len() > 16384 || !line.ends_with('\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let (kind, msg): (String, String) = serde_json::from_str(&line)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        match kind.as_str() {
            "ok" => return Ok(None),
            "error" => return Ok(Some(msg)),
            "log" => log(msg),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
}
fn request_inner(args: &[&str], data: &[u8], log: impl FnMut(String)) -> io::Result<()> {
    let mut worker = SESSION.try_lock().map_err(|_| io::ErrorKind::WouldBlock)?;
    worker.available()?;
    if worker.session.is_none() {
        worker.session = Some(connect()?);
    }
    match exchange(worker.session.as_mut().unwrap(), args, data, log) {
        Ok(None) => Ok(()),
        Ok(Some(msg)) => Err(io::Error::other(msg)),
        Err(e) => {
            worker.disconnect();
            Err(e)
        }
    }
}

// Keep the session locked until the worker really returns, even if the UI
// stops waiting. Never retry a transaction or terminate a package manager.
enum Reply {
    Log(String),
    Done(io::Result<()>),
}

fn receive(rx: Receiver<Reply>, mut log: impl FnMut(String), idle: Duration) -> io::Result<()> {
    let started = std::time::Instant::now();
    loop {
        match command_io::next(&rx, started, idle)? {
            Reply::Log(line) => log(line),
            Reply::Done(result) => return result,
        }
    }
}

pub(crate) fn request(args: &[&str], data: &[u8], log: impl FnMut(String)) -> io::Result<()> {
    let owned: Vec<_> = args.iter().map(|arg| arg.to_string()).collect();
    let data = data.to_owned();
    let (tx, rx) = mpsc::sync_channel(64);
    std::thread::spawn(move || {
        let args: Vec<_> = owned.iter().map(String::as_str).collect();
        let result = request_inner(&args, &data, |line| {
            let _ = tx.send(Reply::Log(line));
        });
        let _ = tx.send(Reply::Done(result));
    });
    receive(rx, log, command_io::IDLE)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn early_eof_does_not_hold_the_worker_lock() {
        use std::{os::fd::OwnedFd, os::unix::net::UnixStream};
        let (reader, writer) = UnixStream::pair().unwrap();
        let mut child = Command::new("/usr/bin/cat")
            .stdin(OwnedFd::from(reader))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        assert_eq!(
            after_eof(&mut child, Duration::ZERO).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        let mut worker = Worker {
            session: Some(Session { child, output }),
            cleanup: None,
        };
        worker.disconnect();
        assert!(worker.session.is_none());
        assert_eq!(
            worker.available().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(writer);
        worker.cleanup.take().unwrap().join().unwrap();
        worker.available().unwrap();
    }
    #[test]
    fn cancelled_frame_write_preserves_the_worker_result() {
        for code in [126, 127] {
            let mut child = Command::new("/usr/bin/sh")
                .args([
                    "-c",
                    "read -r request; exit \"$1\"",
                    "fixture",
                    &code.to_string(),
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let output = BufReader::new(child.stdout.take().unwrap());
            let mut session = Session { child, output };
            let err =
                exchange(&mut session, &["fixture"], &vec![0; FRAME], |_| panic!()).unwrap_err();
            let expected = worker_exit(Some(code));
            assert_eq!(err.kind(), expected.kind());
            assert_eq!(err.to_string(), expected.to_string());
            assert_eq!(session.child.wait().unwrap().code(), Some(code));
        }
    }

    #[test]
    fn silent_worker_times_out_without_retry() {
        let (tx, rx) = mpsc::sync_channel(2);
        tx.send(Reply::Log("working".into())).unwrap();
        let mut lines = Vec::new();
        let error = receive(rx, |msg| lines.push(msg), Duration::from_millis(10)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(lines, ["working"]);
        assert!(tx.send(Reply::Done(Ok(()))).is_err());
    }
    #[test]
    fn distinguish_worker_results() {
        assert_eq!(worker_exit(Some(0)).kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(worker_exit(None).kind(), io::ErrorKind::Interrupted);
        assert_eq!(
            worker_exit(Some(127)).kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_ne!(
            worker_exit(Some(126)).to_string(),
            worker_exit(Some(127)).to_string()
        );
        assert!(worker_exit(Some(42)).to_string().contains("42"));
    }
    #[test]
    fn snapshot_requests_only_target_the_configured_root() {
        let cfg = "# snapper\nSUBVOLUME=\"/\"\nFSTYPE=\"btrfs\"\n";
        assert!(root_config(cfg));
        assert!(root_config("SUBVOLUME = '/' # root\nFSTYPE = btrfs"));
        assert!(!root_config("SUBVOLUME=/home\nFSTYPE=btrfs"));
        assert!(!root_config("SUBVOLUME=/\nFSTYPE=ext4"));
        assert!(!root_config(&format!("{cfg}SUBVOLUME=/home")));
        assert!(!root_config(""));
    }

    #[test]
    fn identify_the_current_action_before_execution() {
        for base in [Base::Arch, Base::Ubuntu] {
            for id in [
                "boot",
                "boot-check",
                "driver-install",
                "default-windows",
                "snapshot",
            ] {
                let cmd = action(id, base).unwrap();
                assert_eq!(operation(&cmd[1..], 0, base), Some(Operation::System(id)));
            }
        }
        let cmd = action("driver-install", Base::Arch).unwrap();
        assert_eq!(operation(&cmd[1..], 0, Base::Ubuntu), None);
        assert!(preflight(Operation::System("boot"), "/dev/null", Base::Arch).is_err());
    }

    #[test]
    fn two_read_only_requests_then_eof() {
        let request = br#"[["/usr/bin/snapper","-c","root","list"],0]
"#;
        let mut output = Vec::new();
        // Missing snapper or denied access is a command error, not a broken session.
        serve(&request.repeat(2)[..], &mut output).unwrap();
        let replies = output
            .lines()
            .map(|line| serde_json::from_str::<(String, String)>(&line.unwrap()).unwrap())
            .filter(|(kind, _)| kind == "ok" || kind == "error")
            .count();
        assert_eq!(replies, 2);
    }
    #[test]
    fn every_fixed_admin_action_matches_its_exact_arguments() {
        for base in [Base::Arch, Base::Ubuntu] {
            for id in firmware::ENTRIES
                .iter()
                .chain(firmware::TIMEOUTS)
                .chain(firmware::THEMES)
                .map(|row| row.0)
                .chain([
                    "repair",
                    "repair-check",
                    "driver-install",
                    "snapshot",
                    "snapshots",
                    "boot",
                    "boot-check",
                    "queue",
                ])
            {
                let Some(cmd) = action(id, base) else {
                    continue;
                };
                let args = cmd.strip_prefix(&["/usr/bin/sudo"]).unwrap();
                assert!(allowed(args, 0, base), "{id}");
                let mut extra = args.to_vec();
                extra.push("--unexpected");
                assert!(!allowed(&extra, 0, base));
                assert!(!allowed(args, 1, base));
            }
        }
        let queue = action("queue", Base::Ubuntu).unwrap();
        assert!(!allowed(&queue[1..], 0, Base::Arch));
    }
    #[test]
    fn restricted() {
        let t = "/usr/bin/furrboot-theme";
        assert!(allowed(&[t, "--sprite", "safe"], FRAME, Base::Arch));
        assert!(allowed(&[t, "comic"], 0, Base::Arch));
        assert!(!allowed(&[t, "--sprite", "../x"], FRAME, Base::Arch));
        assert!(!allowed(&[t, "--sprite", "main"], FRAME + 1, Base::Arch));
        assert!(!allowed(&["/usr/bin/bash", "-c", "true"], 0, Base::Arch));
        assert!(!allowed(
            &["/usr/bin/pacman", "-U", "/tmp/x"],
            0,
            Base::Arch
        ));
        assert!(!allowed(
            &["/usr/bin/bootctl", "set-timeout", "5000"],
            0,
            Base::Arch
        ));
        for b in [Base::Arch, Base::Ubuntu] {
            for i in 0..catalog::items().0.len() + catalog::items().1.len() {
                for step in plan(b, i).unwrap_or_default() {
                    if step[0] == "/usr/bin/pkexec" {
                        assert!(allowed(&step[2..], 0, b))
                    }
                }
            }
        }
    }
}
