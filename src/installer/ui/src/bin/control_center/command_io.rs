//! Observe an operation without killing or retrying it on a display timeout.
use super::{read_lines, run_command, tr, Event, Sender};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::process::{Child, ChildStdin, ExitStatus};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(super) const IDLE: Duration = Duration::from_secs(120);
const MAX_WAIT: Duration = Duration::from_secs(4 * 60 * 60);
const DRAIN: Duration = Duration::from_secs(1);

pub(super) fn timeout() -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        tr("Нет ответа. Операция может продолжаться. Проверь журнал перед повтором."),
    )
}

pub(super) fn next<T>(rx: &mpsc::Receiver<T>, started: Instant, idle: Duration) -> io::Result<T> {
    let remaining = MAX_WAIT
        .checked_sub(started.elapsed())
        .ok_or_else(timeout)?;
    rx.recv_timeout(idle.min(remaining))
        .map_err(|why| match why {
            mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::UnexpectedEof.into(),
            mpsc::RecvTimeoutError::Timeout => timeout(),
        })
}

pub(super) fn local(args: &[&str], tx: &Sender<Event>, idle: Duration) -> io::Result<()> {
    // Keep ownership even when the panel has stopped listening to a slow process.
    static SLOT: Mutex<()> = Mutex::new(());
    let args: Vec<_> = args.iter().map(|arg| arg.to_string()).collect();
    let (writer, rx) = mpsc::sync_channel(256);
    std::thread::spawn(move || {
        let run = || {
            let _slot = SLOT.try_lock().map_err(|_| io::ErrorKind::WouldBlock)?;
            let args: Vec<_> = args.iter().map(String::as_str).collect();
            run_command(&args, &writer, &[]).map(|_| String::new())
        };
        let _ = writer.send(Event::Done(run()));
    });
    let started = Instant::now();
    loop {
        match next(&rx, started, idle)? {
            Event::Done(result) => return result.map(drop),
            event => tx.send(event).map_err(|_| io::ErrorKind::Interrupted)?,
        }
    }
}

// Grandchildren may inherit the descriptors. Once the direct child has
// exited, drain buffered data up to EOF, but never wait for an unrelated
// process to close an open pipe. No time limit is applied to a live writer.
struct Output<'a, R> {
    stream: R,
    exited: &'a OnceLock<Instant>,
    pty: bool,
}

impl<R: AsFd + Read> Read for Output<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut fds = [PollFd::new(&self.stream, PollFlags::IN)];
            let tick = Timespec {
                tv_sec: 0,
                tv_nsec: 100_000_000,
            };
            let ready = poll(&mut fds, Some(&tick))?;
            let hung_up = fds[0].revents().contains(PollFlags::HUP);
            if !hung_up && self.exited.get().is_some_and(|t| t.elapsed() >= DRAIN) {
                return Err(timeout());
            }
            if ready > 0 {
                return match self.stream.read(buf) {
                    // Linux signals the last close of the PTY slave with EIO.
                    Err(e)
                        if self.pty
                            && e.raw_os_error() == Some(rustix::io::Errno::IO.raw_os_error()) =>
                    {
                        Ok(0)
                    }
                    other => other,
                };
            }
        }
    }
}

pub(crate) fn pipe<'a, R: AsFd + Read + 'a>(
    stream: R,
    exited: &'a OnceLock<Instant>,
) -> impl Read + 'a {
    Output {
        stream,
        exited,
        pty: false,
    }
}

fn feed(mut pipe: ChildStdin, mut data: &[u8], exited: &OnceLock<Instant>) -> io::Result<()> {
    use rustix::fs::{fcntl_getfl, fcntl_setfl, OFlags};
    fcntl_setfl(&pipe, fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
    while !data.is_empty() {
        if exited.get().is_some() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        match pipe.write(data) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                let mut fds = [PollFd::new(&pipe, PollFlags::OUT)];
                let tick = Timespec {
                    tv_sec: 0,
                    tv_nsec: 100_000_000,
                };
                if let Err(e) = poll(&mut fds, Some(&tick)) {
                    if e != rustix::io::Errno::INTR {
                        return Err(e.into());
                    }
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn read_pty(
    stream: File,
    exited: &OnceLock<Instant>,
    tx: &Sender<Event>,
) -> io::Result<()> {
    read_lines(
        Output {
            stream,
            exited,
            pty: true,
        },
        tx,
    )
}

pub(super) fn finish(
    mut child: Child,
    master: Option<File>,
    tx: &Sender<Event>,
    data: &[u8],
) -> io::Result<(ExitStatus, io::Result<()>)> {
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take().unwrap();
    let exited = &OnceLock::new();
    std::thread::scope(|s| {
        let writer = s.spawn(move || match stdin {
            Some(input) => feed(input, data, exited),
            None => Ok(()),
        });
        let err = s.spawn(move || read_lines(pipe(stderr, exited), tx));
        let out = s.spawn(move || match master {
            Some(stream) => read_pty(stream, exited, tx),
            None => read_lines(pipe(stdout.unwrap(), exited), tx),
        });
        let status = child.wait();
        let _ = exited.set(Instant::now());
        let join = |h: std::thread::ScopedJoinHandle<'_, io::Result<()>>| {
            h.join().map_err(|_| io::Error::other("command stream"))?
        };
        let result = join(writer).and(join(err)).and(join(out));
        Ok((status?, result))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    #[test]
    fn idle_deadline_and_progress_deadline_are_separate() {
        let (tx, rx) = mpsc::sync_channel(2);
        tx.send(7).unwrap();
        let past = Instant::now() - MAX_WAIT;
        assert_eq!(
            next(&rx, past, IDLE).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(next(&rx, Instant::now(), IDLE).unwrap(), 7);
        assert_eq!(
            next(&rx, Instant::now(), Duration::ZERO)
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        drop(tx);
        assert_eq!(
            next(&rx, Instant::now(), IDLE).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn inherited_writer_cannot_hold_an_exited_command_open() {
        let (stream, mut writer) = UnixStream::pair().unwrap();
        writer.write_all(b"first\n").unwrap();
        let exited = OnceLock::new();
        let mut output = Output {
            stream,
            exited: &exited,
            pty: false,
        };
        let mut bytes = [0; 6];
        output.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, b"first\n"[..]);
        exited.set(Instant::now() - DRAIN).unwrap();
        assert_eq!(
            output.read(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        // HUP still permits us to consume the final bytes after a slow frame.
        writer.write_all(b"tail!\n").unwrap();
        drop(writer);
        output.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, b"tail!\n"[..]);
        assert_eq!(output.read(&mut bytes).unwrap(), 0);
    }

    #[test]
    fn full_sprite_can_be_sent_while_reading_output() {
        let (tx, rx) = mpsc::sync_channel(2);
        let frame = vec![0u8; 512 * 512 * 4];
        run_command(&["/usr/bin/wc", "-c"], &tx, &frame).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Event::Log(s)) if s == "1048576"));
    }

    #[test]
    fn local_progress_and_exit_status_reach_the_panel() {
        let (tx, rx) = mpsc::sync_channel(4);
        local(&["/usr/bin/printf", "a\\nb\\n"], &tx, IDLE).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Event::Log(s)) if s == "a"));
        assert!(matches!(rx.try_recv(), Ok(Event::Log(s)) if s == "b"));
        assert!(local(&["/usr/bin/false"], &tx, IDLE).is_err());
    }
}
