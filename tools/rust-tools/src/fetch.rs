//! Fetch pinned build inputs. Workers own separate partial files in a private
//! directory. Nothing becomes visible at the destination until validation.
use crate::{digest, regular, repository};
use anyhow::{bail, ensure, Context, Result};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

const BLOCK: u64 = 16 * 1024 * 1024;
const PARALLEL: usize = 4;
pub const LIMIT: u64 = 1024 * 1024 * 1024;
pub const HOSTS: [&str; 3] = ["furros.xyz", "furros.ru", "furros.online"];
pub const RELEASES: &str = "https://github.com/FurrOS-linux/FurrOS/releases/download";

pub fn release_urls(tag: &str, name: &str) -> Vec<String> {
    HOSTS
        .into_iter()
        .map(|host| format!("https://{host}/downloads/releases/{tag}/{name}"))
        .chain([format!("{RELEASES}/{tag}/{name}")])
        .collect()
}

pub(crate) fn curl(path: &Path, max: u64, seconds: u64) -> Command {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-q",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "12",
        "--speed-limit",
        "32768",
        "--speed-time",
        "50",
        "-fsSL",
        "--max-time",
        &seconds.to_string(),
        "--max-filesize",
        &max.to_string(),
        "-o",
    ])
    .arg(path);
    cmd
}

pub fn valid_file(path: &Path, size: Option<u64>, hash: &str) -> Result<()> {
    regular(path)?;
    let len = path.metadata()?.len();
    ensure!(
        size.map_or((1..=LIMIT).contains(&len), |s| s == len),
        "Unexpected size for {path:?}"
    );
    ensure!(digest(path)? == hash, "Unexpected digest for {path:?}");
    Ok(())
}

fn range_ok(reply: &[u8], start: u64, end: u64, size: u64) -> bool {
    std::str::from_utf8(reply).is_ok_and(|s| s.trim() == format!("206 bytes {start}-{end}/{size}"))
}

fn get_range(url: &str, path: &Path, start: u64, end: u64, size: u64, seconds: u64) -> bool {
    let len = end - start + 1;
    let ok = curl(path, len, seconds)
        .args([
            "--range",
            &format!("{start}-{end}"),
            "--write-out",
            "%{response_code} %header{content-range}",
            "--",
            url,
        ])
        .output()
        .is_ok_and(|o| o.status.success() && range_ok(&o.stdout, start, end, size))
        && fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == len);
    if !ok {
        let _ = fs::remove_file(path);
    }
    ok
}

fn sources<'a>(dir: &Path, urls: &'a [String], size: u64) -> Result<(Vec<&'a str>, usize)> {
    let mut measured: Vec<_> = Vec::new();
    for (batch, set) in urls.chunks(PARALLEL).enumerate() {
        thread::scope(|scope| -> Result<()> {
            let jobs: Vec<_> = set
                .iter()
                .enumerate()
                .map(|(i, url)| {
                    scope.spawn(move || {
                        let p = dir.join(format!("probe-{batch}-{i}"));
                        let t = Instant::now();
                        let ok = get_range(url, &p, 0, size.min(1024 * 1024) - 1, size, 15);
                        let elapsed = t.elapsed();
                        let _ = fs::remove_file(p);
                        ok.then_some((elapsed, url.as_str()))
                    })
                })
                .collect();
            for job in jobs {
                if let Some(record) = job
                    .join()
                    .map_err(|_| anyhow::anyhow!("Mirror probe stopped"))?
                {
                    measured.push(record);
                }
            }
            Ok(())
        })?;
    }
    measured.sort_unstable();
    let fastest = measured
        .first()
        .context("No mirror returned a complete test range")?
        .0;
    let cutoff = Duration::from_millis(350).max(fastest.mul_f64(2.5));
    let active = measured.partition_point(|(elapsed, _)| *elapsed <= cutoff);
    Ok((measured.into_iter().map(|(_, url)| url).collect(), active))
}

fn block(dir: &Path, sources: &[&str], active: usize, size: u64, n: u64) -> Result<PathBuf> {
    let out = dir.join(n.to_string());
    let start = n * BLOCK;
    let end = (start + BLOCK).min(size) - 1;
    let offset = n as usize % active;
    let (main, reserve) = sources.split_at(active);
    for url in main[offset..].iter().chain(&main[..offset]).chain(reserve) {
        if get_range(url, &out, start, end, size, 300) {
            return Ok(out);
        }
    }
    bail!("No valid byte range {start}-{end}")
}

fn ranges(dir: &Path, urls: &[String], size: u64, hash: &str) -> Result<PathBuf> {
    let (sources, active) = sources(dir, urls, size)?;
    let sources = sources.as_slice();
    let result = dir.join("archive");
    let mut out = File::create_new(&result)?;
    let count = size.div_ceil(BLOCK);
    // Keep at most four past or future blocks in addition to the output.
    for begin in (0..count).step_by(PARALLEL) {
        thread::scope(|scope| -> Result<()> {
            let jobs: Vec<_> = (begin..(begin + PARALLEL as u64).min(count))
                .map(|n| scope.spawn(move || block(dir, sources, active, size, n)))
                .collect();
            for job in jobs {
                let part = job
                    .join()
                    .map_err(|_| anyhow::anyhow!("Download worker stopped"))??;
                io::copy(&mut File::open(&part)?, &mut out)?;
                fs::remove_file(part)?;
            }
            Ok(())
        })?;
    }
    out.flush()?;
    drop(out);
    valid_file(&result, Some(size), hash)?;
    Ok(result)
}

pub fn fetch(dest: &Path, urls: &[String], size: Option<u64>, hash: &str) -> Result<()> {
    let dest = repository::new_destination(dest)?;
    let dir = dest.parent().context("Missing output parent")?;
    ensure!(
        !urls.is_empty() && size != Some(0),
        "Missing source or empty input"
    );
    if let Some(n) = size.filter(|n| *n > 2 * BLOCK) {
        let temp = tempfile::tempdir_in(dir)?;
        match ranges(temp.path(), urls, n, hash) {
            Ok(p) => return repository::publish(&p, &dest),
            Err(e) => eprintln!("{e}. Trying full copies of {}.", dest.display()),
        }
    }
    for url in urls {
        let temp = tempfile::tempdir_in(dir)?;
        let path = temp.path().join("download");
        if curl(&path, size.unwrap_or(LIMIT), 3600)
            .args(["--", url])
            .status()?
            .success()
            && valid_file(&path, size, hash).is_ok()
        {
            return repository::publish(&path, &dest);
        }
    }
    bail!("No verified copy of {} available", dest.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_range_response() {
        assert!(range_ok(b"206 bytes 8192-8999/9000\n", 8192, 8999, 9000));
        for reply in [
            "200 bytes 8192-8999/9000",
            "206 bytes 0-807/9000",
            "206 bytes 8192-8999/*",
            "206 bytes 8192-8999/9001",
            "206 bytes 8192-8998/9000",
        ] {
            assert!(!range_ok(reply.as_bytes(), 8192, 8999, 9000));
        }
    }
}
