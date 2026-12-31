//! The companion answers from its animation loop. A queued datagram only
//! establishes that someone owns the session socket.
use std::{
    io,
    os::{
        linux::net::SocketAddrExt,
        unix::{
            fs::MetadataExt,
            net::{SocketAddr, UnixDatagram},
        },
    },
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const CHECK: Duration = Duration::from_millis(750);
const TIMEOUT: Duration = Duration::from_millis(1500);
const STARTUP: Duration = Duration::from_secs(3);
const PREFIX: &str = "furros-companion-probe-";
static SERIAL: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Status {
    Offline,
    #[default]
    Checking,
    Responding,
    Unconfirmed,
}

#[derive(Default)]
pub(super) struct Monitor {
    status: Status,
    pending: Option<Probe>,
    last_check: Option<Instant>,
    launched: Option<Instant>,
}

struct Probe {
    client: UnixDatagram,
    inode: u64,
    sent: Instant,
}

fn serial() -> u64 {
    SERIAL.fetch_add(1, Ordering::Relaxed)
}

fn absent(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
    )
}

pub(super) fn occupied(path: &Path) -> io::Result<bool> {
    let client = UnixDatagram::unbound()?;
    client.set_nonblocking(true)?;
    match client.connect(path) {
        Ok(()) => Ok(true),
        Err(e) if absent(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

impl Probe {
    fn new(path: &Path, now: Instant) -> io::Result<Self> {
        let inode = path.metadata()?.ino();
        // An abstract return address disappears with the fd, even on a crash.
        let name = format!("{PREFIX}{}-{}", std::process::id(), serial());
        let client = UnixDatagram::bind_addr(&SocketAddr::from_abstract_name(name)?)?;
        client.set_nonblocking(true)?;
        client.connect(path)?;
        client.send(b"ping")?;
        Ok(Self {
            client,
            inode,
            sent: now,
        })
    }

    fn replied(&self) -> bool {
        let mut buf = [0; 5];
        matches!(self.client.recv(&mut buf), Ok(4)) && &buf[..4] == b"pong"
    }
}

impl Monitor {
    pub(super) fn started(&mut self, now: Instant) {
        *self = Self {
            launched: Some(now),
            ..Self::default()
        };
    }

    pub(super) fn poll(&mut self, path: &Path, now: Instant) -> Status {
        if let Some(p) = self.pending.as_ref() {
            if now.duration_since(p.sent) >= TIMEOUT {
                self.status = Status::Unconfirmed;
                // Don't fill a stalled receiver's queue. Leave room for Stop.
                // A late reply triggers a fresh check and cannot turn the badge green.
                if !p.replied()
                    && path.metadata().is_ok_and(|m| m.ino() == p.inode)
                    && occupied(path).unwrap_or(true)
                {
                    return self.status;
                }
            } else if p.replied() && path.metadata().is_ok_and(|m| m.ino() == p.inode) {
                self.status = Status::Responding;
                self.pending = None;
                self.last_check = Some(now);
                self.launched = None;
                return self.status;
            } else {
                return self.status;
            }
            self.pending = None;
        } else if self
            .last_check
            .is_some_and(|t| now.duration_since(t) < CHECK)
        {
            return self.status;
        }
        self.last_check = Some(now);
        match Probe::new(path, now) {
            Ok(p) => {
                self.pending = Some(p);
                if self.status == Status::Offline {
                    self.status = Status::Checking;
                }
            }
            Err(e) if absent(&e) => {
                self.status = match self.launched {
                    Some(t) if now.duration_since(t) < STARTUP => Status::Checking,
                    Some(_) => Status::Unconfirmed,
                    None => Status::Offline,
                }
            }
            Err(_) => self.status = Status::Unconfirmed,
        }
        self.status
    }

    pub(super) fn delay(&self, now: Instant) -> Duration {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| now.duration_since(p.sent) < TIMEOUT)
        {
            Duration::from_millis(80)
        } else {
            Duration::from_millis(500)
        }
    }
}

pub(super) fn drain(server: &UnixDatagram) -> bool {
    let mut buf = [0; 16];
    for _ in 0..32 {
        let Ok((len, from)) = server.recv_from(&mut buf) else {
            break;
        };
        match &buf[..len] {
            b"stop" => return true,
            b"ping"
                if from
                    .as_abstract_name()
                    .is_some_and(|n| n.starts_with(PREFIX.as_bytes())) =>
            {
                let _ = server.send_to_addr(b"pong", &from);
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use Status::*;

    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!(
                "furros-presence-{}-{}.sock",
                std::process::id(),
                serial()
            )))
        }
        fn server(&self) -> UnixDatagram {
            let socket = UnixDatagram::bind(&self.0).unwrap();
            socket.set_nonblocking(true).unwrap();
            socket
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn only_a_reply_from_the_session_loop_confirms_activity() {
        let f = Fixture::new();
        let mut m = Monitor::default();
        let now = Instant::now();
        assert_eq!(m.poll(&f.0, now), Offline);
        m.started(now);
        assert_eq!(m.poll(&f.0, now), Checking);
        assert_eq!(m.poll(&f.0, now + STARTUP), Unconfirmed);
        let s = f.server();
        let t = now + STARTUP + CHECK;
        assert_eq!(m.poll(&f.0, t), Unconfirmed);
        assert!(!drain(&s));
        assert_eq!(m.poll(&f.0, t), Responding);
        drop(s);
        assert_eq!(m.poll(&f.0, t + CHECK), Offline);
    }

    #[test]
    fn silent_loop_receives_one_probe_and_late_reply_requires_recheck() {
        let f = Fixture::new();
        let s = f.server();
        let now = Instant::now();
        let mut m = Monitor::default();
        assert_eq!(m.poll(&f.0, now), Checking);
        for i in 1..=64 {
            assert_eq!(m.poll(&f.0, now + i * TIMEOUT), Unconfirmed);
        }
        let mut b = [0; 16];
        let (len, from) = s.recv_from(&mut b).unwrap();
        assert_eq!(&b[..len], b"ping");
        assert_eq!(
            s.recv(&mut b).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        s.send_to_addr(b"pong", &from).unwrap();
        let later = now + 65 * TIMEOUT;
        assert_eq!(m.poll(&f.0, later), Unconfirmed);
        assert!(!drain(&s));
        assert_eq!(m.poll(&f.0, later), Responding);
        UnixDatagram::unbound()
            .unwrap()
            .send_to(b"stop", &f.0)
            .unwrap();
        assert!(drain(&s));
    }

    #[test]
    fn blocked_sender_is_not_an_invitation_to_spawn_again() {
        let f = Fixture::new();
        let s = f.server();
        let sender = UnixDatagram::unbound().unwrap();
        sender.set_nonblocking(true).unwrap();
        let mut full = false;
        for _ in 0..4096 {
            if let Err(e) = sender.send_to(b"ping", &f.0) {
                assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
                full = true;
                break;
            }
        }
        assert!(full);
        assert!(occupied(&f.0).unwrap());
        let mut m = Monitor::default();
        let now = Instant::now();
        // On systems with a large max_dgram_qlen, the sender can hit the
        // per-fd buffer limit before the receiver's queue is full.
        assert!(matches!(m.poll(&f.0, now), Checking | Unconfirmed));
        assert_eq!(m.poll(&f.0, now + TIMEOUT), Unconfirmed);
        drop(s);
        assert!(!occupied(&f.0).unwrap());
    }

    #[test]
    fn stale_socket_and_replacement_are_rechecked() {
        let f = Fixture::new();
        let s = f.server();
        let now = Instant::now();
        let mut m = Monitor::default();
        assert_eq!(m.poll(&f.0, now), Checking);
        std::fs::remove_file(&f.0).unwrap();
        let next = f.server();
        assert_eq!(m.poll(&f.0, now + TIMEOUT), Unconfirmed);
        assert!(!drain(&s));
        assert_eq!(m.poll(&f.0, now + TIMEOUT), Unconfirmed);
        assert!(!drain(&next));
        assert_eq!(m.poll(&f.0, now + TIMEOUT), Responding);
    }
}
