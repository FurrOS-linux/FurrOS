//! Collect once, show the snapshot for review, then act on the displayed bytes.
use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CString, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

const ISSUE: &str =
    "https://github.com/FurrOS-linux/FurrOS/issues/new?title=FurrOS%20installation%20error";
type Words = BTreeMap<String, String>;
fn messages(locale: &str) -> Words {
    let labels: BTreeMap<String, [String; 5]> =
        serde_json::from_str(include_str!("../../resources/report.json"))
            .expect("report translations");
    let col = ["ru", "en", "pl", "es", "de"]
        .iter()
        .position(|code| *code == locale)
        .unwrap_or(1);
    labels
        .into_iter()
        .map(|(key, row)| (key, row[col].clone()))
        .collect()
}

fn directory_candidates(output: &str, writable: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut result = Vec::new();
    for line in output.lines() {
        let mut row = line.split(' ');
        let raw = row.next().unwrap_or("");
        let removable = row.next();
        let hotplug = row.next();
        if removable != Some("1") && hotplug != Some("1") {
            continue;
        }
        let dir = PathBuf::from(raw.replace("\\x20", " "));
        if !dir.is_absolute()
            || dir == Path::new("/")
            || dir.starts_with("/run/archiso")
            || dir.starts_with("/boot")
            || !writable(&dir)
            || result.contains(&dir)
        {
            continue;
        }
        result.push(dir);
    }
    result
}

fn usb_dirs() -> Vec<PathBuf> {
    let Some((true, out)) = furros_session_tools::command(
        "lsblk",
        &["-rno", "MOUNTPOINT,RM,HOTPLUG,LABEL"],
        12,
        1024 * 1024,
    ) else {
        return Vec::new();
    };
    directory_candidates(&out, |dir| {
        let Ok(path) = CString::new(dir.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: path is a NUL-terminated string for the duration of access.
        dir.is_dir() && unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0
    })
}

fn save_copy(dst: &Path, data: &[u8]) -> io::Result<()> {
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dst)?;
    let result = out
        .write_all(data)
        .and_then(|_| out.flush())
        .and_then(|_| out.sync_all());
    if result.is_err() {
        drop(out);
        let _ = fs::remove_file(dst);
    }
    result
}

struct Snapshot {
    path: PathBuf,
    text: Arc<str>,
}

enum Event {
    Collected(Snapshot),
    Shared(String),
    Drives(Vec<PathBuf>),
    Saved(PathBuf),
}

fn collect(log: Option<OsString>) -> io::Result<Event> {
    let mut cmd = Command::new("furros-report");
    if let Some(path) = log {
        cmd.arg("--install-log").arg(path);
    }
    let output = cmd.stdin(Stdio::null()).output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "furros-report: {}",
            output.status
        )));
    }
    let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let bytes = fs::read(&path)?;
    let text = String::from_utf8_lossy(&bytes)
        .replace('\0', "\u{fffd}")
        .replace("\r\n", "\n");
    Ok(Event::Collected(Snapshot {
        path,
        text: Arc::from(text),
    }))
}

fn upload(text: &str) -> io::Result<Event> {
    let mut cmd = Command::new("curl");
    let mut child = cmd
        .args([
            "-fsS",
            "--max-time",
            "60",
            "--data-binary",
            "@-",
            "https://paste.rs/",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("curl stdin"))?
        .write_all(text.as_bytes());
    let output = child.wait_with_output()?;
    result?;
    if !output.status.success() {
        return Err(io::Error::other(format!("curl: {}", output.status)));
    }
    Ok(Event::Shared(
        String::from_utf8_lossy(&output.stdout).trim().to_owned(),
    ))
}

extern "C" {
    fn report_window(labels: *const c_char, issue: bool, run: extern "C" fn(*mut c_void)) -> i32;
    fn report_next(view: *mut c_void) -> i32;
    fn report_preview(view: *mut c_void, text: *const c_char);
    fn report_status(view: *mut c_void, text: *const c_char, busy: bool, loaded: bool);
    fn report_confirm(view: *mut c_void) -> bool;
    fn report_clipboard(text: *const c_char);
    fn report_choose(view: *mut c_void, items: *const c_char) -> i32;
    fn report_issue(url: *const c_char) -> bool;
}

fn string(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| CString::new(s.replace('\0', "\u{fffd}")).unwrap())
}

type Task = JoinHandle<io::Result<Event>>;
struct Controller {
    view: *mut c_void,
    words: Words,
    snapshot: Option<Snapshot>,
    task: Option<Task>,
}

impl Controller {
    fn status(&self, message: &str) {
        // SAFETY: all calls into Qt are synchronous on the original GUI thread.
        unsafe {
            report_status(
                self.view,
                string(message).as_ptr(),
                self.task.is_some(),
                self.snapshot.is_some(),
            )
        };
    }
    fn show(&self, key: &str, value: &str) {
        self.status(&self.words[key].replace("{0}", value));
    }
    fn start(&mut self, job: impl FnOnce() -> io::Result<Event> + Send + 'static) {
        self.task = Some(thread::spawn(job));
        self.status("…");
    }

    fn finish(&mut self, result: io::Result<Event>) {
        match result {
            Err(e) => self.show("error", &e.to_string()),
            Ok(Event::Collected(snapshot)) => {
                unsafe { report_preview(self.view, string(&snapshot.text).as_ptr()) };
                self.snapshot = Some(snapshot);
                self.saved()
            }
            Ok(Event::Shared(url)) if url.starts_with("https://") => {
                unsafe { report_clipboard(string(&url).as_ptr()) };
                self.show("got", &url);
            }
            Ok(Event::Shared(_)) => self.status(&self.words["fail"]),
            Ok(Event::Saved(path)) => self.show("onusb", &path.to_string_lossy()),
            Ok(Event::Drives(dirs)) => {
                if dirs.is_empty() {
                    return self.status(&self.words["nousb"]);
                }
                let items = serde_json::to_string(&dirs).expect("lsblk paths are UTF-8");
                let ix = unsafe { report_choose(self.view, string(&items).as_ptr()) };
                let Some(dir) = dirs.get(ix as usize) else {
                    return self.saved();
                };
                let Some(s) = self.snapshot.as_ref() else {
                    return;
                };
                let Some(name) = s.path.file_name() else {
                    return self.saved();
                };
                let dst = dir.join(name);
                let text = Arc::clone(&s.text);
                self.start(move || {
                    save_copy(&dst, text.as_bytes())?;
                    Ok(Event::Saved(dst))
                });
            }
        }
    }
    fn saved(&self) {
        if let Some(s) = self.snapshot.as_ref() {
            self.show("saved", &s.path.to_string_lossy());
        }
    }
    fn action(&mut self, which: i32) {
        let Some(s) = self.snapshot.as_ref() else {
            return;
        };
        match which {
            1 => {
                let mut status = self.words["attach"].replace("{0}", &s.path.to_string_lossy());
                if !unsafe { report_issue(string(ISSUE).as_ptr()) } {
                    status.push('\n');
                    status.push_str(ISSUE);
                }
                self.status(&status);
            }
            2 if unsafe { report_confirm(self.view) } => {
                let text = Arc::clone(&s.text);
                self.start(move || upload(&text))
            }
            3 => {
                unsafe { report_clipboard(string(&s.text).as_ptr()) };
                self.status(&self.words["copied"]);
            }
            4 => self.start(|| Ok(Event::Drives(usb_dirs()))),
            5 => {
                if let Some(dir) = s.path.parent() {
                    if let Err(e) = Command::new("xdg-open").arg(dir).spawn() {
                        self.show("error", &e.to_string());
                    }
                }
            }
            _ => (),
        }
    }
    fn run(&mut self) {
        self.start(|| collect(std::env::args_os().nth(1).filter(|s| !s.is_empty())));
        loop {
            let action = unsafe { report_next(self.view) };
            if action < 0 {
                break;
            }
            if self.task.as_ref().is_some_and(|job| job.is_finished()) {
                let task = self.task.take().unwrap();
                self.finish(
                    task.join()
                        .unwrap_or_else(|_| Err(io::Error::other("report worker"))),
                );
            } else if self.task.is_none() {
                self.action(action);
            }
        }
    }
}

// Qt retains the widget until this callback returns and never passes the
// pointer to a worker thread. Background tasks only receive owned data.
extern "C" fn display(view: *mut c_void) {
    Controller {
        view,
        words: messages(furros_locale::desktop()),
        snapshot: None,
        task: None,
    }
    .run();
}

fn main() {
    furros_session_tools::show_version!();
    let labels = serde_json::to_string(&messages(furros_locale::desktop())).unwrap();
    let issue = std::env::args_os()
        .nth(1)
        .is_some_and(|arg| !arg.is_empty());
    let code = unsafe { report_window(string(&labels).as_ptr(), issue, display) };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translations_cover_all_actions() {
        for lang in furros_locale::SUPPORTED {
            let msgs = messages(lang);
            assert_eq!(msgs.len(), 18);
            assert!(msgs.values().all(|v| !v.is_empty()));
            for key in ["saved", "got", "attach", "onusb", "error"] {
                assert_eq!(msgs[key].matches("{0}").count(), 1);
            }
        }
    }
    #[test]
    fn only_writable_mounted_removable_volumes() {
        let text="/boot/efi 1 1 EFI\n/ 0 1 ROOT\n/run/archiso/bootmnt 1 0 LIVE\n 1 1 VOL\n/run/media/My\\x20Drive 1 0 DOCS\n/home 0 0 HOME\n/disk 0 1 USB\n/disk 1 1 USB\n/locked 1 1 RO";
        assert_eq!(
            directory_candidates(text, |d| d != Path::new("/locked")),
            vec![PathBuf::from("/run/media/My Drive"), PathBuf::from("/disk")]
        );
    }
    #[test]
    fn save_is_exclusive_and_keeps_reviewed_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.txt");
        let text = "проверка\n\n\n".as_bytes();
        save_copy(&file, text).unwrap();
        assert_eq!(
            save_copy(&file, b"new").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(file).unwrap(), text);
    }
}
