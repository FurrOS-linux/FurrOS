use fs2::FileExt;
use furros_academy::{
    achievements::{self, Store},
    session::session_dir,
    view::{self, Callbacks, Controller},
};
use serde_json::{json, Value};
use std::{
    env, fs,
    fs::{File, OpenOptions},
    io::{self, ErrorKind},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt},
            net::UnixDatagram,
        },
    },
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

extern "C" {
    fn lapa_tray(callbacks: Callbacks) -> i32;
}

struct Channel {
    path: PathBuf,
    socket: UnixDatagram,
    inode: u64,
    _lock: File,
}
impl Channel {
    fn connect(runtime: &Path) -> io::Result<Option<Self>> {
        let dir = session_dir(runtime);
        if !dir.is_dir() {
            fs::DirBuilder::new()
                .mode(0o700)
                .recursive(true)
                .create(&dir)?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(dir.join("furros-lapa.lock"))?;
        match lock.try_lock_exclusive() {
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(None),
            other => other?,
        }
        let path = dir.join("furros-lapa-ready");
        let socket = match UnixDatagram::bind(&path) {
            Ok(channel) => channel,
            Err(e) if e.kind() == ErrorKind::AddrInUse => {
                let info = path.symlink_metadata()?;
                if !info.file_type().is_socket() {
                    return Err(e);
                }
                let client = UnixDatagram::unbound()?;
                client.set_nonblocking(true)?;
                match client.send_to(b"ping", &path) {
                    Ok(_) => return Ok(None),
                    Err(e)
                        if e.kind() == ErrorKind::ConnectionRefused
                            && path.symlink_metadata()?.ino() == info.ino() =>
                    {
                        fs::remove_file(&path)?
                    }
                    Err(e) => return Err(e),
                }
                UnixDatagram::bind(&path)?
            }
            Err(e) => return Err(e),
        };
        let inode = path.symlink_metadata()?.ino();
        socket.set_nonblocking(true)?;
        Ok(Some(Self {
            path,
            socket,
            inode,
            _lock: lock,
        }))
    }
    fn receive(&self, ready: bool) -> io::Result<bool> {
        let mut bytes = [0u8; 32];
        let (size, from) = self.socket.recv_from(&mut bytes)?;
        match &bytes[..size] {
            b"hide" => return Ok(true),
            b"ping" if !from.is_unnamed() => {
                self.socket
                    .send_to_addr(if ready { b"ready" } else { b"waiting" }, &from)?;
            }
            _ => {}
        }
        Ok(false)
    }
    fn hide(&self) -> io::Result<()> {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.path.with_file_name("furros-lapa-hidden"))?;
        Ok(())
    }
}
impl Drop for Channel {
    fn drop(&mut self) {
        if self
            .path
            .symlink_metadata()
            .is_ok_and(|m| m.ino() == self.inode && m.file_type().is_socket())
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Root {
    Installed,
    Temporary,
    Snapshot,
    Unknown,
}

fn root_type(cmd: &str, mounts: &str) -> Root {
    if cmd
        .split_whitespace()
        .any(|arg| arg == "systemd.volatile=overlay")
    {
        return Root::Snapshot;
    }
    for line in mounts.lines() {
        let Some((before, after)) = line.split_once(" - ") else {
            return Root::Unknown;
        };
        if before.split_whitespace().nth(4) == Some("/") {
            return match after.split_whitespace().next() {
                Some("tmpfs" | "overlay" | "ramfs") => Root::Temporary,
                None => Root::Unknown,
                _ => Root::Installed,
            };
        }
    }
    Root::Unknown
}

fn root_mode() -> Root {
    let Ok(cmd) = fs::read_to_string("/proc/cmdline") else {
        return Root::Unknown;
    };
    let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    root_type(&cmd, &mounts)
}
fn disk_usage() -> Option<(u64, u64)> {
    let mut result = std::mem::MaybeUninit::uninit();
    if unsafe { libc::statvfs(c"/".as_ptr(), result.as_mut_ptr()) } != 0 {
        return None;
    }
    let v = unsafe { result.assume_init() };
    Some((
        v.f_bavail.checked_mul(v.f_frsize)?,
        v.f_blocks.checked_mul(v.f_frsize)?,
    ))
}
fn low_space(free: u64, total: u64) -> bool {
    total > 0 && free <= total && (free < 5 * (1 << 30) || (free as u128) * 20 < total as u128)
}

struct Tray {
    channel: Option<Channel>,
    locale: &'static str,
    words: Value,
    mode: Root,
    last_disk: Option<Instant>,
    pending: Option<Receiver<Vec<Value>>>,
}

impl Tray {
    fn start_check(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let lang = self.locale;
        let headline = self.words["new"].clone();
        std::thread::spawn(move || {
            let store = Store::default();
            let apt = store.apt();
            let rows = store
                .check()
                .unwrap_or_default()
                .into_iter()
                .map(|aid| {
                    let (emoji, title, how) = achievements::text(aid, lang, apt);
                    json!([headline, format!("{emoji} {title} — {how}")])
                })
                .collect();
            let _ = tx.send(rows);
        });
    }

    fn finish_check(&mut self) -> Value {
        let mut rows = match self.pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(r)) => r,
            Some(Err(TryRecvError::Empty)) => return json!({"active":true}),
            _ => vec![],
        };
        self.pending = None;
        if let Some(message) = self.space_notice(disk_usage) {
            rows.push(message);
        }
        json!({"messages":rows})
    }

    fn space_notice(&mut self, usage: impl FnOnce() -> Option<(u64, u64)>) -> Option<Value> {
        match self.mode {
            Root::Snapshot if self.last_disk.is_none() => {
                self.last_disk = Some(Instant::now());
                Some(json!([self.words["snapshot_t"], self.words["snapshot"]]))
            }
            Root::Installed
                if self
                    .last_disk
                    .is_none_or(|t| t.elapsed() > Duration::from_secs(86400)) =>
            {
                let (free, _) = usage().filter(|(free, total)| low_space(*free, *total))?;
                let mut size = format!("{:.1}", free as f64 / 1073741824.);
                if free > 0 && size == "0.0" {
                    size = "< 0.1".into();
                }
                if matches!(self.locale, "ru" | "pl" | "es" | "de") {
                    size = size.replace('.', ",");
                }
                let text = self.words["disk"]
                    .as_str()
                    .unwrap_or_default()
                    .replace("{0}", &size);
                self.last_disk = Some(Instant::now());
                Some(json!([self.words["disk_t"], text]))
            }
            _ => None,
        }
    }
}

impl Controller for Tray {
    fn event(&mut self, kind: &str, event: Value) -> Value {
        match kind {
            "boot" => {
                return json!({"labels":self.words,"fd":self.channel.as_ref().map(|c|c.socket.as_raw_fd()).unwrap_or(-1)})
            }
            "check" => self.start_check(),
            "messages" => return self.finish_check(),
            "hide" | "command" => {
                let hide = kind == "hide"
                    || self
                        .channel
                        .as_ref()
                        .is_some_and(|c| c.receive(event["ready"] == true).unwrap_or_default());
                if hide {
                    if let Some(c) = &self.channel {
                        if let Err(e) = c.hide() {
                            eprintln!("furros-lapa: {e}");
                        }
                    }
                    return json!({"close":true});
                }
            }
            _ => {}
        }
        json!({})
    }
}

fn run() -> io::Result<i32> {
    if Path::new("/run/archiso").exists() || Path::new("/usr/share/furros/ubuntu-live").is_file() {
        return Ok(0);
    }
    let channel = match env::var_os("XDG_RUNTIME_DIR").filter(|p| !p.is_empty()) {
        Some(dir) => match Channel::connect(Path::new(&dir))? {
            Some(c) => Some(c),
            None => return Ok(0),
        },
        None => None,
    };
    let locale = furros_locale::desktop();
    let data = furros_academy::lapa_labels();
    let words = data.get(locale).unwrap_or(&data["en"]).to_owned();
    Ok(view::run(
        Tray {
            channel,
            locale,
            words,
            mode: root_mode(),
            last_disk: None,
            pending: None,
        },
        lapa_tray,
    ))
}
fn main() {
    furros_academy::show_version!();
    std::process::exit(run().unwrap_or_else(|e| {
        eprintln!("furros-lapa: {e}");
        1
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_persistent_root_gets_disk_alerts() {
        let root = "11 1 0:7 / / rw - overlay overlay rw";
        assert_eq!(root_type("systemd.volatile=overlay", root), Root::Snapshot);
        assert_eq!(root_type("", root), Root::Temporary);
        assert_eq!(
            root_type("", &root.replace("overlay", "ext4")),
            Root::Installed
        );
        assert_eq!(root_type("", ""), Root::Unknown);
        assert!(low_space(3 << 30, 10 << 30));
        assert!(low_space(6 << 30, 256 << 30));
        assert!(!low_space(6 << 30, 120 << 30));
    }
    #[test]
    fn snapshot_and_disk_messages_use_only_the_root_mount() {
        let home = "9 1 8:2 /@home /home rw - btrfs /dev/vda2 rw\n";
        let mounts = |fs: &str| format!("{home}10 1 8:2 / / rw - {fs} /dev/vda2 rw");
        let labels = furros_academy::lapa_labels();
        let gib = 1u64 << 30;
        for locale in ["ru", "en", "pl", "es", "de"] {
            let words = &labels[locale];
            let tray = |mode| Tray {
                mode,
                words: words.clone(),
                channel: None,
                locale,
                last_disk: None,
                pending: None,
            };
            for fs in ["overlay", "tmpfs", "ramfs"] {
                let mut live = tray(root_type("", &mounts(fs)));
                assert!(live
                    .space_notice(|| panic!("temporary root queried"))
                    .is_none());
            }
            for bad in ["", home, "bad line", "10 1 8:2 / / rw - "] {
                let mut unknown = tray(root_type("", bad));
                assert!(unknown
                    .space_notice(|| panic!("unknown root queried"))
                    .is_none());
            }
            let mut session = tray(root_type(
                "quiet systemd.volatile=overlay",
                &mounts("overlay"),
            ));
            let msg = session
                .space_notice(|| panic!("snapshot space queried"))
                .unwrap();
            assert_eq!(msg, json!([words["snapshot_t"], words["snapshot"]]));
            assert!(msg[1]
                .as_str()
                .is_some_and(|s| !s.is_empty() && !s.contains("{0}")));
            assert!(session.space_notice(|| None).is_none());
            for fs in ["ext4", "btrfs"] {
                let mut system = tray(root_type("", &mounts(fs)));
                for sample in [
                    None,
                    Some((0, 0)),
                    Some((gib, 1)),
                    Some((5 * gib, 100 * gib)),
                    Some((15 * gib, 100 * gib)),
                ] {
                    assert!(
                        system.space_notice(|| sample).is_none(),
                        "{fs} {locale} {sample:?}"
                    );
                    assert!(system.last_disk.is_none());
                }
                let notice = system.space_notice(|| Some((3 * gib, 100 * gib))).unwrap();
                assert_eq!(notice[0], words["disk_t"]);
                assert_eq!(
                    notice[1],
                    words["disk"]
                        .as_str()
                        .unwrap()
                        .replace("{0}", if locale == "en" { "3.0" } else { "3,0" })
                );
                assert!(system
                    .space_notice(|| panic!("repeated within a day"))
                    .is_none());
                system.last_disk = Some(Instant::now() - Duration::from_secs(86500));
                assert!(system.space_notice(|| Some((6 * gib, 256 * gib))).is_some());
                for (bytes, en, rest) in [(0, "0.0", "0,0"), (1, "< 0.1", "< 0,1")] {
                    system.last_disk = None;
                    let notice = system.space_notice(|| Some((bytes, gib))).unwrap();
                    let expected = if locale == "en" { en } else { rest };
                    assert_eq!(
                        notice[1],
                        words["disk"].as_str().unwrap().replace("{0}", expected)
                    );
                }
            }
        }
    }
    #[test]
    fn only_one_receiver_and_a_clean_restart() {
        let dir = tempfile::tempdir().unwrap();
        let receiver = Channel::connect(dir.path()).unwrap().unwrap();
        let path = receiver.path.clone();
        assert!(Channel::connect(dir.path()).unwrap().is_none());
        let client = UnixDatagram::bind(dir.path().join("client")).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        for ready in [true, false] {
            client.send_to(b"ping", &path).unwrap();
            assert!(!receiver.receive(ready).unwrap());
            let mut answer = [0u8; 32];
            let n = client.recv(&mut answer).unwrap();
            assert_eq!(
                std::str::from_utf8(&answer[..n]).unwrap(),
                if ready { "ready" } else { "waiting" }
            );
        }
        client.send_to(b"hide", &path).unwrap();
        assert!(receiver.receive(true).unwrap());
        receiver.hide().unwrap();
        drop(receiver);
        assert!(!path.exists());
        assert!(path.with_file_name("furros-lapa-hidden").is_file());
        drop(UnixDatagram::bind(&path).unwrap());
        assert!(Channel::connect(dir.path()).unwrap().is_some());
    }
}
