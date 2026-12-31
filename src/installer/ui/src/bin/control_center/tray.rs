use super::*;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const HELPER: &str = "/usr/lib/furros/academy/furros-tray-refresh";

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Absent,
    Ready,
    Waiting,
    Unknown,
}

fn query(path: &Path) -> io::Result<Status> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let name = format!(
        "furros-tray-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let sock = UnixDatagram::bind_addr(&SocketAddr::from_abstract_name(name)?)?;
    sock.set_read_timeout(Some(Duration::from_millis(350)))?;
    sock.set_write_timeout(Some(Duration::from_millis(350)))?;
    sock.connect(path)?;
    sock.send(b"ping")?;
    let mut reply = [0; 16];
    let n = sock.recv(&mut reply)?;
    Ok(match &reply[..n] {
        b"ready" => Status::Ready,
        b"waiting" => Status::Waiting,
        _ => Status::Unknown,
    })
}

fn tray_socket(runtime: &Path, session: &str) -> std::path::PathBuf {
    let dir = if (1..=24).contains(&session.len())
        && session
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        runtime.join(format!("furros-session-{session}"))
    } else {
        runtime.to_owned()
    };
    dir.join("furros-lapa-ready")
}

fn socket() -> io::Result<std::path::PathBuf> {
    let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
    Ok(tray_socket(
        Path::new(&runtime),
        &env::var("XDG_SESSION_ID").unwrap_or_default(),
    ))
}

#[test]
fn tray_paths_are_per_session() {
    let base = Path::new("/run/user/1000");
    assert_ne!(tray_socket(base, "1"), tray_socket(base, "c4"));
    assert_eq!(tray_socket(base, "../"), base.join("furros-lapa-ready"));
}

fn status() -> Status {
    let Ok(path) = socket() else {
        return Status::Unknown;
    };
    match query(&path) {
        Ok(s) => s,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            Status::Absent
        }
        Err(_) => Status::Unknown,
    }
}

#[derive(Default)]
pub(super) struct Tray {
    check: Option<Probe<Status>>,
    state: Option<Status>,
    next: Option<Instant>,
    target: Option<(bool, Instant)>,
    failed: bool,
}

impl Tray {
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if live() || !Path::new(HELPER).is_file() {
            return;
        }
        let now = Instant::now();
        let job = self.check.get_or_insert_with(Probe::new);
        if let Some(state) = job.poll(ui.ctx()) {
            self.state = Some(state);
            if let Some((show, deadline)) = self.target {
                if (show && matches!(state, Status::Ready | Status::Waiting))
                    || (!show && state == Status::Absent)
                {
                    self.target = None;
                } else if now >= deadline {
                    self.target = None;
                    self.failed = true;
                }
            }
        }
        let delay = if self.target.is_some() {
            Duration::from_millis(300)
        } else {
            Duration::from_secs(4)
        };
        if job.pending.is_none() && self.next.is_none_or(|t| t <= now) {
            job.start(status);
            self.next = Some(now + delay);
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        ui.ctx().request_repaint_after(delay);
        match self.state {
            Some(Status::Waiting) => {
                ui.colored_label(DIM, tr("Лапа ждёт доступного трея."));
            }
            Some(Status::Unknown) => {
                ui.colored_label(WARN, tr("Лапа не отвечает."));
            }
            None => return,
            _ => {}
        }
        if self.failed {
            ui.colored_label(WARN, tr("Не удалось изменить состояние Лапы."));
        }
        let show = self.state == Some(Status::Absent);
        let label = if show {
            tr("Показать Лапу в трее")
        } else {
            tr("Спрятать Лапу до следующего входа")
        };
        if ui
            .add_enabled(
                self.target.is_none() && self.state != Some(Status::Unknown),
                egui::Button::new(label),
            )
            .clicked()
        {
            let result = if show {
                launch(HELPER, &["--show"])
            } else {
                UnixDatagram::unbound().and_then(|s| {
                    s.set_nonblocking(true)?;
                    s.send_to(b"hide", socket()?).map(|_| ())
                })
            };
            self.failed = result.is_err();
            self.target = result.ok().map(|_| (show, now + Duration::from_secs(8)));
            self.next = None;
            ui.ctx().request_repaint();
        }
    }
}

#[test]
fn distinguishes_ready_waiting_and_stale_tray() {
    let path = env::temp_dir().join(format!("tray-test-{}", std::process::id()));
    let server = UnixDatagram::bind(&path).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let worker = std::thread::spawn(move || {
        for response in [b"ready".as_slice(), b"waiting", b"unexpected"] {
            let mut buf = [0; 4];
            let (_, addr) = server.recv_from(&mut buf).unwrap();
            assert_eq!(&buf, b"ping");
            server.send_to_addr(response, &addr).unwrap();
        }
    });
    for expected in [Status::Ready, Status::Waiting, Status::Unknown] {
        assert!(query(&path).unwrap() == expected);
    }
    worker.join().unwrap();
    assert_eq!(
        query(&path).err().unwrap().kind(),
        io::ErrorKind::ConnectionRefused
    );
    fs::remove_file(path).unwrap();
}
