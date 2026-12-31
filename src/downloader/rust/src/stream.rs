//! Bounded parallel writes, one destination per worker. Only the caller
//! receives progress events or publishes a verified image.
use crate::{
    regular_size, sha256_file,
    sources::{checked, Fetch, Source},
    status,
};
use anyhow::{bail, ensure, Context, Result};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Mutex,
    },
    time::{Duration, Instant},
};

pub(crate) const WORKERS: usize = 4;
const CHUNK: usize = 1024 * 1024;
pub(crate) struct Request {
    pub path: PathBuf,
    pub len: u64,
    pub offset: u64,
    pub sources: Vec<Source>,
    pub digest: Option<String>,
    pub have: u64,
}
#[derive(Default)]
struct OriginState {
    excluded: HashSet<&'static str>,
    speeds: HashMap<&'static str, f64>,
    failures: HashMap<&'static str, usize>,
}

struct Group<'a> {
    abort: AtomicBool,
    stop: &'a AtomicBool,
    fetch: &'a dyn Fetch,
    state: Mutex<OriginState>,
}
impl Group<'_> {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.stop.load(Ordering::Relaxed) && !self.abort.load(Ordering::Relaxed),
            "Stopped"
        );
        Ok(())
    }
    fn pause(&self, attempt: u32) -> Result<()> {
        let start = Instant::now();
        let wait = self.fetch.pause(attempt);
        loop {
            self.check()?;
            let left = wait.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100).min(left));
        }
    }

    fn fetch_once(
        &self,
        req: &Request,
        src: &Source,
        have: u64,
        report: &mut impl FnMut(&'static str, u64),
    ) -> Result<()> {
        self.check()?;
        let start = src
            .start
            .checked_add(req.offset)
            .context("Invalid source offset")?;
        let end = start.checked_add(req.len).context("Invalid piece length")?;
        ensure!(
            start < end && end <= src.size && have < req.len,
            "Invalid byte range"
        );
        let first = start + have;
        let standalone = start == 0 && req.len == src.size;
        let timeout = if src.host == "github" { 60 } else { 12 };
        let mut reply = self
            .fetch
            .open(&src.url, first, end - 1, Duration::from_secs(timeout))?;
        let actual = checked(&reply, first, end - 1, src.size, standalone)?;
        let mut pos = actual - start;
        self.check()?;
        let current = regular_size(&req.path)?.unwrap_or(0);
        ensure!(current == have, "Partial file changed during transfer");
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&req.path)?;
        if pos == 0 {
            file.set_len(0)?
        } else {
            file.seek(SeekFrom::Start(pos))?;
        }
        let initial = pos;
        let mut buf = vec![0; CHUNK];
        let began = Instant::now();
        let mut last = None;
        while pos < req.len {
            self.check()?;
            let limit = (req.len - pos).min(CHUNK as u64) as usize;
            let n = reply
                .body
                .read(&mut buf[..limit])
                .map_err(|e| anyhow::anyhow!("Read error from {} ({})", src.host, e.kind()))?;
            ensure!(n != 0, "Source closed before the end of the range");
            file.write_all(&buf[..n])?;
            pos += n as u64;
            let elapsed = began.elapsed();
            if last.is_none_or(|t| elapsed.saturating_sub(t) >= Duration::from_millis(200))
                || pos == req.len
            {
                report(src.host, pos);
                last = Some(elapsed);
                if req.sources.len() > 1 && pos < req.len && elapsed.as_secs() >= 8 {
                    let speed = (pos - initial) as f64 / elapsed.as_secs_f64();
                    let mut state = self.state.lock().unwrap();
                    state.speeds.insert(src.host, speed);
                    if !state.failures.contains_key(src.host)
                        && (speed < 65536.
                            || state.speeds.iter().any(|(&host, &other)| {
                                host != src.host
                                    && !state.failures.contains_key(host)
                                    && other > speed * 4.
                            }))
                    {
                        bail!("Source became slow");
                    }
                }
            }
        }
        // A declared content length is checked before the first write.
        // Chunked responses must also end at the requested boundary.
        if reply.length.is_none() && !matches!(reply.body.read(&mut buf[..1]), Ok(0)) {
            file.set_len(initial)?;
            bail!("Unconfirmed end of ISO range");
        }
        file.sync_all()?;
        Ok(())
    }
    fn write(
        &self,
        job: &Request,
        number: usize,
        mut report: impl FnMut(&'static str, u64),
    ) -> Result<()> {
        ensure!(!job.sources.is_empty(), "No download sources");
        let mut options: Vec<_> = job.sources.iter().collect();
        let distinct = options.iter().map(|s| s.host).collect::<HashSet<_>>().len();
        let order = number % distinct;
        options[..distinct].rotate_left(order);
        let mut contributors = HashSet::new();
        let mut last_error = None;
        let mut failures = 0;
        let mut bad_digest = false;
        for attempt in 1..=20 {
            if attempt > 1 {
                self.pause(attempt - 1)?;
            }
            self.check()?;
            if !bad_digest {
                let state = self.state.lock().unwrap();
                options
                    .sort_by_key(|src| state.failures.get(src.host).copied().unwrap_or_default());
            }
            for src in &options {
                self.check()?;
                if src.host != "github"
                    && (bad_digest || self.state.lock().unwrap().excluded.contains(src.host))
                {
                    continue;
                }
                let mut have = regular_size(&job.path)?.unwrap_or(0);
                if have > job.len || (have == job.len && job.digest.is_none()) {
                    fs::remove_file(&job.path)?;
                    have = 0;
                }
                if have != job.len {
                    if let Err(e) = self.fetch_once(job, src, have, &mut report) {
                        self.check()?;
                        if e.is::<std::io::Error>() {
                            return Err(e);
                        }
                        let code = status(&e);
                        if matches!(code, Some(401 | 403 | 404 | 410)) && options.len() == 1 {
                            return Err(e);
                        }
                        if code == Some(416) && have > 0 {
                            fs::remove_file(&job.path)?
                        }
                        if regular_size(&job.path)?.is_some_and(|n| n > have) {
                            contributors.insert(src.host);
                        }
                        *self
                            .state
                            .lock()
                            .unwrap()
                            .failures
                            .entry(src.host)
                            .or_default() += 1;
                        last_error = Some(e);
                        continue;
                    }
                    contributors.insert(src.host);
                }
                self.check()?;
                if let Some(expected) = &job.digest {
                    if sha256_file(&job.path, self.stop)? != *expected {
                        self.state
                            .lock()
                            .unwrap()
                            .excluded
                            .extend(contributors.drain());
                        fs::remove_file(&job.path)?;
                        ensure!(!bad_digest, "ISO part failed SHA-256 verification twice");
                        bad_digest = true;
                        report(src.host, 0);
                        // No mixing after a bad digest. Retry the original asset from byte zero.
                        break;
                    }
                }
                report(src.host, job.len);
                return Ok(());
            }
            failures += 1;
            if bad_digest && failures == 1 {
                options.sort_by_key(|s| s.host != "github");
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("No valid ISO part received")))
    }
}

enum Event {
    Bytes(usize, &'static str, u64),
    Failure(anyhow::Error),
}
pub(crate) fn run(
    fetch: &dyn Fetch,
    stop: &AtomicBool,
    jobs: &[Request],
    mut report: impl FnMut(usize, &'static str, u64),
) -> Result<()> {
    if jobs.is_empty() {
        return Ok(());
    }
    let group = Group {
        abort: AtomicBool::new(false),
        fetch,
        stop,
        state: Mutex::default(),
    };
    let next = AtomicUsize::new(0);
    std::thread::scope(|ctx| {
        let (tx, rx) = mpsc::sync_channel(64);
        for _ in 0..WORKERS.min(jobs.len()) {
            let tx = tx.clone();
            let next = &next;
            let group = &group;
            ctx.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(job) = jobs.get(i) else { break };
                let result = group.write(job, i, |host, n| {
                    let _ = tx.send(Event::Bytes(i, host, n));
                });
                if let Err(e) = result {
                    if !group.abort.swap(true, Ordering::Relaxed) {
                        let _ = tx.send(Event::Failure(e));
                    }
                    break;
                }
            });
        }
        drop(tx);
        let mut error = None;
        for e in rx {
            match e {
                Event::Bytes(i, host, n) if error.is_none() => report(i, host, n),
                Event::Failure(e) => error = Some(e),
                _ => {}
            }
        }
        if let Some(reason) = error {
            return Err(reason);
        }
        group.check()
    })
}
