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
impl Drop for Session {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn allowed(args: &[&str], size: usize, b: Base) -> bool {
    if let ["/usr/bin/furrboot-theme", op, slot] = args {
        return matches!(
            *slot,
            "main" | "snapshots" | "windows" | "safe" | "kernels" | "linux"
        ) && matches!(
            (*op, size),
            ("--sprite", FRAME) | ("--hide-sprite" | "--reset-sprite", 0)
        );
    }
    if size != 0 || args.is_empty() {
        return false;
    }
    if let [p, "--center-system"] = args {
        return updates::system_updater() == Some(*p);
    }
    if firmware::ENTRIES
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
        .any(|id| {
            action(id, b).is_some_and(|v| v.first() == Some(&"/usr/bin/sudo") && &v[1..] == args)
        })
    {
        return true;
    }
    let (apps, desktops) = catalog::items();
    (0..apps.len() + desktops.len()).any(|i| {
        plan(b, i).is_some_and(|steps| {
            steps.iter().any(|v| {
                v.strip_prefix(&["/usr/bin/pkexec", "--disable-internal-agent"])
                    .is_some_and(|cmd| cmd == args)
            })
        })
    })
}

fn respond(out: &mut impl Write, kind: &str, text: &str) -> io::Result<()> {
    serde_json::to_writer(&mut *out, &(kind, text))?;
    out.write_all(b"\n")?;
    out.flush()
}
fn serve(mut input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    let b = base();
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
        if !allowed(&args, n, b) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut data = vec![0; n];
        input.read_exact(&mut data)?;
        let result = std::thread::scope(|s| -> io::Result<()> {
            let (tx, rx) = mpsc::channel();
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
fn exchange(
    s: &mut Session,
    args: &[&str],
    data: &[u8],
    mut log: impl FnMut(String),
) -> io::Result<Option<String>> {
    let input = s.child.stdin.as_mut().unwrap();
    let mut request = serde_json::to_vec(&(args, data.len()))?;
    request.push(b'\n');
    input.write_all(&request)?;
    input.write_all(data)?;
    input.flush()?;
    loop {
        let mut line = String::new();
        if s.output.read_line(&mut line)? == 0 {
            return Err(io::Error::other(tr(
                "Нет прав администратора. Действие отменено.",
            )));
        }
        let (kind, msg): (String, String) = serde_json::from_str(&line)?;
        match kind.as_str() {
            "ok" => return Ok(None),
            "error" => return Ok(Some(msg)),
            "log" => log(msg),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
}
pub(crate) fn request(args: &[&str], data: &[u8], log: impl FnMut(String)) -> io::Result<()> {
    let mut session = SESSION.lock().map_err(|_| io::Error::other("worker"))?;
    if let Some(s) = session.as_mut() {
        if s.child.try_wait()?.is_some() {
            *session = None;
        }
    }
    if session.is_none() {
        *session = Some(connect()?);
    }
    match exchange(session.as_mut().unwrap(), args, data, log) {
        Ok(None) => Ok(()),
        Ok(Some(msg)) => Err(io::Error::other(msg)),
        Err(e) => {
            *session = None;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
