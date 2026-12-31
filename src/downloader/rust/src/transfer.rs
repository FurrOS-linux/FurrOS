use crate::{
    cache::{block_layout, storage, Cache, Piece, BLOCK},
    channel::Distribution,
    ensure_dir, regular_size, sha256_file,
    sources::{self, Fetch, Mirror},
    stream::{self, Request},
    Build, Http,
};
use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub struct Transfer<'a> {
    pub http: &'a Http,
    pub stop: &'a AtomicBool,
}

#[derive(Clone, Copy, Debug)]
pub struct Progress<'a> {
    pub stage: &'static str,
    pub done: u64,
    pub total: u64,
    pub source: Option<&'a str>,
}

impl Transfer<'_> {
    pub fn run(
        &self,
        b: &Build,
        folder: &Path,
        want: &str,
        keep: bool,
        mut progress: impl FnMut(&'static str, u64, u64),
    ) -> Result<PathBuf> {
        self.transfer(b, folder, want, keep, |event| {
            progress(event.stage, event.done, event.total)
        })
    }
    pub fn transfer(
        &self,
        b: &Build,
        folder: &Path,
        want: &str,
        keep: bool,
        mut progress: impl FnMut(Progress<'_>),
    ) -> Result<PathBuf> {
        Engine {
            fetch: self.http,
            stop: self.stop,
            progress: &mut progress,
        }
        .run(b, folder, want, keep)
    }
    pub fn verify(
        &self,
        b: &Build,
        path: &Path,
        want: &str,
        mut progress: impl FnMut(Progress<'_>),
    ) -> Result<PathBuf> {
        b.check_parts(want)?;
        ensure!(
            regular_size(path)? == Some(b.size)
                && hash(path, self.stop, |n| progress(Progress {
                    stage: "check",
                    done: n,
                    total: b.size,
                    source: None
                }))? == want,
            "The selected ISO does not match the current FurrOS release."
        );
        Ok(path.to_path_buf())
    }
}

pub(crate) fn hash(path: &Path, stop: &AtomicBool, report: impl FnMut(u64)) -> Result<String> {
    ensure!(regular_size(path)?.is_some(), "Not a regular file");
    hash_reader(&mut File::open(path)?, stop, report)
}
pub(crate) fn hash_reader(
    source: &mut impl Read,
    stop: &AtomicBool,
    mut report: impl FnMut(u64),
) -> Result<String> {
    let mut state = Sha256::new();
    let mut buf = vec![0; 1024 * 1024];
    let mut done = 0;
    loop {
        ensure!(!stop.load(Ordering::Relaxed), "Stopped");
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        state.update(&buf[..n]);
        done += n as u64;
        report(done);
    }
    Ok(format!("{:x}", state.finalize()))
}

struct Engine<'a> {
    fetch: &'a dyn Fetch,
    stop: &'a AtomicBool,
    progress: &'a mut dyn FnMut(Progress<'_>),
}

impl Engine<'_> {
    fn check(&self) -> Result<()> {
        ensure!(!self.stop.load(Ordering::Relaxed), "Stopped");
        Ok(())
    }
    fn report(&mut self, stage: &'static str, done: u64, total: u64, source: Option<&str>) {
        (self.progress)(Progress {
            stage,
            done,
            total,
            source,
        });
    }
    fn jobs(&mut self, jobs: &[Request], total: u64, base: u64) -> Result<()> {
        let mut counts: Vec<u64> = jobs.iter().map(|j| j.have).collect();
        let mut done = base + counts.iter().sum::<u64>();
        stream::run(self.fetch, self.stop, jobs, |i, host, n| {
            done = done - counts[i] + n;
            counts[i] = n;
            self.report("download", done, total, Some(host));
        })
    }

    fn assemble_blocks(
        &mut self,
        cache: &Cache<'_>,
        mirrors: &[Mirror],
        idx: usize,
        p: &mut Piece,
        done: u64,
    ) -> Result<bool> {
        let b = cache.build;
        let a = &b.pieces[idx];
        let Some(expected) = p.digest.as_ref() else {
            return Ok(false);
        };
        let saved = p.saved();
        if saved <= p.have
            && (p.have > 0
                || b.distribution != Distribution::Parts
                || a.size <= BLOCK
                || mirrors.is_empty())
        {
            return Ok(false);
        }
        let need = a
            .size
            .checked_mul(2)
            .context("Storage requirement overflow")?
            .saturating_sub(saved);
        if fs2::available_space(&cache.folder)? < need {
            return Ok(false);
        }
        ensure_dir(&cache.chunks)?;
        if p.blocks.is_empty() {
            p.blocks = block_layout(&cache.chunks, &a.name, a.size)?;
        }
        let mut complete = 0;
        let mut jobs = vec![];
        for block in &p.blocks {
            if block.have == block.len {
                if regular_size(&block.path)? != Some(block.len) {
                    fs::rename(&block.partial, &block.path)?;
                }
                complete += block.len;
                continue;
            }
            jobs.push(Request {
                path: block.partial.clone(),
                len: block.len,
                offset: block.start,
                have: block.have,
                digest: None,
                sources: sources::choices(self.fetch, b, idx, &cache.want, mirrors)?,
            });
        }
        if let Err(error) = self.jobs(&jobs, b.size, done + complete) {
            self.check()?;
            if error.is::<std::io::Error>() {
                return Err(error);
            }
            return Ok(false);
        }
        for block in &p.blocks {
            if block.have != block.len {
                fs::rename(&block.partial, &block.path)?
            }
        }
        let temp = self.join(
            &cache.chunks,
            p.blocks.iter().map(|v| v.path.as_path()),
            a.size,
            false,
        )?;
        if sha256_file(temp.path(), self.stop)? != *expected {
            p.discard_blocks()?;
            return Ok(false);
        }
        self.check()?;
        temp.persist(&p.path)?;
        p.discard_blocks()?;
        p.blocks.clear();
        p.have = a.size;
        p.verified = true;
        Ok(true)
    }
    fn join<'a>(
        &mut self,
        dir: &Path,
        paths: impl Iterator<Item = &'a Path>,
        size: u64,
        report: bool,
    ) -> Result<tempfile::NamedTempFile> {
        let mut result = tempfile::Builder::new()
            .prefix("furros-")
            .suffix(".download")
            .tempfile_in(dir)?;
        let mut copied = 0u64;
        let mut buf = vec![0; 1024 * 1024];
        for p in paths {
            ensure!(regular_size(p)?.is_some(), "Missing part");
            let mut input = File::open(p)?;
            loop {
                self.check()?;
                let count = input.read(&mut buf)?;
                if count == 0 {
                    break;
                }
                copied = copied
                    .checked_add(count as u64)
                    .context("Image size overflow")?;
                ensure!(copied <= size, "Unexpected combined ISO size");
                result.write_all(&buf[..count])?;
                if report {
                    self.report("join", copied, size, None);
                }
            }
        }
        ensure!(copied == size, "Incomplete ISO");
        self.check()?;
        result.as_file().sync_all()?;
        Ok(result)
    }

    fn run(&mut self, b: &Build, folder: &Path, want: &str, keep: bool) -> Result<PathBuf> {
        self.check()?;
        fs::create_dir_all(folder)?;
        let cache = Cache::new(b, folder, want)?;
        let verify =
            |path: &Path, s: &mut Self| hash(path, s.stop, |n| s.report("check", n, b.size, None));
        if regular_size(&cache.iso)? == Some(b.size) && verify(&cache.iso, self)? == cache.want {
            self.check()?;
            return Ok(cache.iso);
        }
        let _lock = cache.lock()?;
        let mut pieces = cache.pieces(self.stop)?;
        self.check()?;
        let free = fs2::available_space(&cache.folder)?;
        let needed = storage(b, &pieces)?;
        ensure!(
            free >= needed,
            "The download folder needs {} more bytes",
            needed.saturating_sub(free)
        );
        let mirrors = if pieces.iter().any(|p| !p.verified && p.digest.is_some()) {
            self.report("mirrors", 0, b.size, None);
            sources::mirrors(self.fetch, b, &cache.want)
        } else {
            vec![]
        };
        let mut done = pieces
            .iter()
            .map(|p| if p.verified { p.have } else { 0 })
            .sum::<u64>();
        for (i, p) in pieces.iter_mut().enumerate() {
            self.check()?;
            if !p.verified && self.assemble_blocks(&cache, &mirrors, i, p, done)? {
                done += p.have;
            }
        }
        // Block retries can change both the cache and the available space.
        // Count pending whole-part bytes independently until the blocks are discarded.
        let free = fs2::available_space(&cache.folder)?;
        let need = cache.remaining(&pieces)?;
        ensure!(
            free >= need,
            "The download folder needs {} more bytes",
            need.saturating_sub(free)
        );
        let mut jobs = vec![];
        for (i, p) in pieces.iter().enumerate() {
            if p.verified {
                continue;
            }
            let a = &b.pieces[i];
            if regular_size(&p.path)?.is_some_and(|s| s >= a.size) {
                fs::remove_file(&p.path)?
            }
            let origins = if p.digest.is_some() {
                mirrors.as_slice()
            } else {
                &[]
            };
            jobs.push(Request {
                path: p.path.clone(),
                offset: 0,
                len: a.size,
                have: p.have,
                digest: p.digest.clone(),
                sources: sources::choices(self.fetch, b, i, &cache.want, origins)?,
            });
        }
        self.jobs(&jobs, b.size, done)?;
        self.check()?;
        for p in &pieces {
            p.discard_blocks()?;
        }
        if !pieces.is_empty() {
            let _ = fs::remove_dir(&cache.chunks);
        }
        let joined = if b.split() {
            Some(self.join(
                &cache.folder,
                pieces.iter().map(|p| p.path.as_path()),
                b.size,
                true,
            )?)
        } else {
            None
        };
        let candidate = joined.as_ref().map(|f| f.path()).unwrap_or(&pieces[0].path);
        if verify(candidate, self)? != cache.want {
            for p in &pieces {
                if p.path.parent() == Some(&cache.root) && regular_size(&p.path)?.is_some() {
                    fs::remove_file(&p.path)?
                }
            }
            bail!("Combined ISO failed SHA-256 verification; cached parts removed, unrelated files retained");
        }
        self.check()?;
        if let Some(result) = joined {
            result.persist(&cache.iso)?;
            for (p, a) in pieces.iter().zip(&b.pieces) {
                if p.path.parent() == Some(&cache.root) {
                    if keep {
                        let target = cache.folder.join(&a.name);
                        if !target.try_exists()? {
                            fs::rename(&p.path, target)?
                        }
                    } else {
                        fs::remove_file(&p.path)?
                    }
                }
            }
        } else {
            fs::rename(candidate, &cache.iso)?;
        }
        Ok(cache.iso)
    }
}
#[cfg(test)]
mod tests;
