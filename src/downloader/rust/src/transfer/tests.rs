use super::*;
use crate::{channel::github_root, inspect_saved, sources::Reply, Asset, Release};
use std::{
    io::Cursor,
    sync::{atomic::AtomicUsize, Condvar, Mutex},
    time::Duration,
};
use tempfile::tempdir;
fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn answer(data: &[u8], start: u64, end: u64) -> Result<Reply> {
    let bytes = data
        .get(start as usize..=end as usize)
        .context("Bad range")?;
    Ok(Reply {
        code: 206,
        range: Some(format!("bytes {start}-{end}/{}", data.len())),
        length: Some(bytes.len() as u64),
        body: Box::new(Cursor::new(bytes.to_vec())),
    })
}
fn release(parts: &[&[u8]], split: bool) -> Build {
    let name = "furros-test.iso";
    let tag = crate::PROMOTED_TAG.to_string();
    let assets = parts
        .iter()
        .enumerate()
        .map(|(i, data)| {
            let name = if split {
                format!("{name}.part{}", i + 1)
            } else {
                name.to_string()
            };
            Asset {
                browser_download_url: format!("{}{name}", github_root(&tag)),
                name,
                size: data.len() as u64,
                url: None,
                digest: Some(format!("sha256:{}", sha(data))),
                state: Some("uploaded".into()),
            }
        })
        .collect();
    Build::from_release(
        &Release {
            tag_name: tag,
            name: None,
            published_at: None,
            draft: false,
            prerelease: false,
            assets,
        },
        false,
    )
    .unwrap()
}
struct Test<F>(F);
impl<F: Fn(&str, u64, u64) -> Result<Reply> + Sync> Fetch for Test<F> {
    fn open(&self, url: &str, start: u64, end: u64, _: Duration) -> Result<Reply> {
        self.0(url, start, end)
    }
    fn sum(&self, _: &str) -> Result<String> {
        bail!("Offline")
    }
    fn pause(&self, _: u32) -> Duration {
        Duration::ZERO
    }
}
fn fake(f: impl Fn(&str, u64, u64) -> Result<Reply> + Sync) -> impl Fetch {
    Test(f)
}
fn offline() -> impl Fetch {
    fake(|_, _, _| panic!("unexpected download"))
}
fn run(fetch: &dyn Fetch, b: &Build, path: &Path, data: &[u8]) -> Result<PathBuf> {
    Engine {
        fetch,
        stop: &AtomicBool::new(false),
        progress: &mut |_| {},
    }
    .run(b, path, &sha(data), false)
}
fn prepare<'a>(b: &'a Build, dir: &Path, data: &[u8]) -> Cache<'a> {
    let c = Cache::new(b, dir, &sha(data)).unwrap();
    fs::create_dir_all(&c.root).unwrap();
    c
}

#[test]
fn single_image_needs_only_missing_bytes() {
    let data = b"0123456789";
    let b = release(&[data], false);
    let d = tempdir().unwrap();
    let c = prepare(&b, d.path(), data);
    fs::write(c.root.join(&b.iso_name), &data[..3]).unwrap();
    let stop = AtomicBool::new(false);
    assert_eq!(storage(&b, &c.pieces(&stop).unwrap()).unwrap(), 7);
    assert_eq!(
        inspect_saved(&b, d.path(), &c.want, &stop).unwrap().pending,
        3
    );
    let f = fake(|_, s, e| {
        assert_eq!(s, 3);
        answer(data, s, e)
    });
    let got = run(&f, &b, d.path(), data).unwrap();
    assert_eq!(fs::read(got).unwrap(), data);
    assert!(inspect_saved(&b, d.path(), &c.want, &stop).unwrap().iso);
}

#[test]
fn ignored_range_restarts_without_appending() {
    let data = b"0123456789";
    let b = release(&[data], false);
    let d = tempdir().unwrap();
    let c = prepare(&b, d.path(), data);
    fs::write(c.root.join(&b.iso_name), b"bad").unwrap();
    let f = fake(|_, s, _| {
        assert_eq!(s, 3);
        Ok(Reply {
            code: 200,
            range: None,
            length: Some(10),
            body: Box::new(Cursor::new(data)),
        })
    });
    let got = run(&f, &b, d.path(), data).unwrap();
    assert_eq!(fs::read(got).unwrap(), data);
}

#[test]
fn truncated_body_resumes_at_received_bytes() {
    let data = b"0123456789";
    let b = release(&[data], false);
    let d = tempdir().unwrap();
    let called = Mutex::new(vec![]);
    let f = fake(|_, s, e| {
        called.lock().unwrap().push(s);
        let mut r = answer(data, s, e)?;
        if s == 0 {
            r.body = Box::new(Cursor::new(&data[..3]))
        }
        Ok(r)
    });
    run(&f, &b, d.path(), data).unwrap();
    assert_eq!(*called.lock().unwrap(), [0, 3]);
}

#[test]
fn four_parallel_parts_join_in_original_order() {
    let pieces: [&[u8]; 4] = [b"aaaa", b"bbb", b"cc", b"d"];
    let b = release(&pieces, true);
    let d = tempdir().unwrap();
    let count = Mutex::new(0);
    let ready = Condvar::new();
    let f = fake(|url, s, e| {
        let i = url.chars().last().unwrap().to_digit(10).unwrap() as usize - 1;
        let mut n = count.lock().unwrap();
        *n += 1;
        ready.notify_all();
        let (n, _) = ready
            .wait_timeout_while(n, Duration::from_secs(5), |v| *v < 4)
            .unwrap();
        assert_eq!(*n, 4, "expected four simultaneous requests");
        drop(n);
        std::thread::sleep(Duration::from_millis((4 - i) as u64));
        answer(pieces[i], s, e)
    });
    let data = pieces.concat();
    let got = run(&f, &b, d.path(), &data).unwrap();
    assert_eq!(fs::read(got).unwrap(), data);
}

#[test]
fn cancellation_during_join_preserves_all_verified_parts() {
    let parts: [&[u8]; 2] = [b"first", b"second"];
    let b = release(&parts, true);
    let data = parts.concat();
    let d = tempdir().unwrap();
    let c = prepare(&b, d.path(), &data);
    for (a, bytes) in b.pieces.iter().zip(parts) {
        fs::write(c.root.join(&a.name), bytes).unwrap()
    }
    let stop = AtomicBool::new(false);
    let mut cb = |e: Progress| {
        if e.stage == "join" {
            stop.store(true, Ordering::Relaxed)
        }
    };
    let result = Engine {
        fetch: &offline(),
        stop: &stop,
        progress: &mut cb,
    }
    .run(&b, d.path(), &c.want, false);
    assert!(result.is_err() && !c.iso.exists());
    stop.store(false, Ordering::Relaxed);
    assert_eq!(
        inspect_saved(&b, d.path(), &c.want, &stop)
            .unwrap()
            .verified,
        data.len() as u64
    );
    assert_eq!(
        fs::read(run(&offline(), &b, d.path(), &data).unwrap()).unwrap(),
        data
    );
}

#[test]
fn full_range_partial_from_previous_downloader_needs_no_network() {
    let data = b"0123456789";
    let b = release(&[data], false);
    let d = tempdir().unwrap();
    let c = prepare(&b, d.path(), data);
    fs::create_dir(&c.chunks).unwrap();
    fs::write(c.chunks.join(format!("{}.0.partial", b.iso_name)), data).unwrap();
    let stop = AtomicBool::new(false);
    let info = inspect_saved(&b, d.path(), &c.want, &stop).unwrap();
    assert_eq!(info.pending, 10);
    assert_eq!(info.verified, 0);
    run(&offline(), &b, d.path(), data).unwrap();
    assert_eq!(fs::read(&c.iso).unwrap(), data);
    assert!(!c.chunks.exists());
}

#[test]
fn legacy_and_cache_parts_are_not_counted_twice() {
    let parts: [&[u8]; 2] = [b"first", b"second"];
    let b = release(&parts, true);
    let data = parts.concat();
    let d = tempdir().unwrap();
    let c = prepare(&b, d.path(), &data);
    let legacy = d.path().join(&b.pieces[0].name);
    fs::write(&legacy, b"first").unwrap();
    fs::write(c.root.join(&b.pieces[0].name), b"first").unwrap();
    fs::write(c.root.join(&b.pieces[1].name), b"se").unwrap();
    fs::create_dir(&c.chunks).unwrap();
    fs::write(
        c.chunks.join(format!("{}.0.partial", b.pieces[1].name)),
        b"seco",
    )
    .unwrap();
    let numbers = inspect_saved(&b, d.path(), &c.want, &AtomicBool::new(false)).unwrap();
    assert_eq!((numbers.verified, numbers.pending), (5, 4));
    assert_eq!(
        c.remaining(&c.pieces(&AtomicBool::new(false)).unwrap())
            .unwrap(),
        11 + 4
    );
    let f = fake(|url, s, e| {
        assert!(url.ends_with("part2"));
        assert_eq!(s, 4);
        answer(parts[1], s, e)
    });
    assert_eq!(
        fs::read(run(&f, &b, d.path(), &data).unwrap()).unwrap(),
        data
    );
    assert_eq!(fs::read(legacy).unwrap(), parts[0]);
}

#[test]
fn incorrect_assembled_hash_keeps_other_files() {
    let parts: [&[u8]; 2] = [b"first", b"second"];
    let b = release(&parts, true);
    let d = tempdir().unwrap();
    let c = prepare(&b, d.path(), b"wrong");
    fs::write(&c.iso, b"previous").unwrap();
    fs::write(c.root.join("keep-me"), b"unrelated").unwrap();
    for (a, bytes) in b.pieces.iter().zip(parts) {
        fs::write(c.root.join(&a.name), bytes).unwrap()
    }
    assert!(run(&offline(), &b, d.path(), b"wrong").is_err());
    assert_eq!(fs::read(&c.iso).unwrap(), b"previous");
    assert_eq!(fs::read(c.root.join("keep-me")).unwrap(), b"unrelated");
}

#[test]
fn locked_folder_is_not_modified() {
    let b = release(&[b"abc"], false);
    let d = tempdir().unwrap();
    let c = prepare(&b, d.path(), b"abc");
    let _guard = c.lock().unwrap();
    fs::write(c.root.join(&b.iso_name), b"abc").unwrap();
    assert!(run(&offline(), &b, d.path(), b"abc")
        .unwrap_err()
        .to_string()
        .contains("in use"));
    assert_eq!(fs::read(c.root.join(&b.iso_name)).unwrap(), b"abc");
}

struct MirrorFixture {
    parts: Vec<Vec<u8>>,
    log: Mutex<Vec<(String, u64, u64)>>,
    origin: AtomicUsize,
}
impl Fetch for MirrorFixture {
    fn pause(&self, _: u32) -> Duration {
        Duration::ZERO
    }
    fn sum(&self, url: &str) -> Result<String> {
        ensure!(url.starts_with("https://furros.xyz/"), "Unavailable");
        Ok(sha(&self.parts.concat()))
    }
    fn open(&self, url: &str, start: u64, end: u64, _: Duration) -> Result<Reply> {
        self.log.lock().unwrap().push((url.to_owned(), start, end));
        if url.starts_with("https://github.com/") {
            let n = self.origin.fetch_add(1, Ordering::Relaxed);
            if n == 0 {
                let mut r = answer(&self.parts[1], start, end)?;
                r.body = Box::new(Cursor::new(self.parts[1][..5].to_vec()));
                return Ok(r);
            }
            bail!("Unreachable after interruption");
        }
        if url.ends_with(".part1") && start == 1 && end == 32 {
            return answer(&self.parts[0], start, end);
        }
        if url.ends_with(".iso") {
            return answer(&self.parts.concat(), start, end);
        }
        bail!("The second mirror part is missing")
    }
}

#[test]
fn mirror_switch_accounts_for_the_first_part_and_partial_tail() {
    let parts = vec![vec![42u8; 45], vec![43; 50]];
    let mut b = release(&[&parts[0], &parts[1]], true);
    b.distribution = Distribution::Channel;
    let data = parts.concat();
    let d = tempdir().unwrap();
    let c = prepare(&b, d.path(), &data);
    fs::write(c.root.join(&b.pieces[0].name), &parts[0]).unwrap();
    let f = MirrorFixture {
        parts,
        log: Mutex::new(vec![]),
        origin: AtomicUsize::new(0),
    };
    assert_eq!(
        fs::read(run(&f, &b, d.path(), &data).unwrap()).unwrap(),
        data
    );
    let log = f.log.lock().unwrap();
    assert!(log
        .iter()
        .any(|(url, s, e)| url.ends_with(".iso.part2") && *s == 5 && *e == 49));
    assert!(log
        .iter()
        .any(|(url, s, e)| url.ends_with(".iso") && *s == 50 && *e == 94));
}

#[test]
fn damaged_piece_retries_once_from_the_original_source() {
    let data = b"abcdef";
    let b = release(&[data], false);
    let d = tempdir().unwrap();
    let calls = AtomicUsize::new(0);
    let f = fake(|_, s, e| {
        let first = calls.fetch_add(1, Ordering::Relaxed) == 0;
        answer(if first { b"badbad" } else { data }, s, e)
    });
    let got = run(&f, &b, d.path(), data).unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(fs::read(got).unwrap(), data);
}
