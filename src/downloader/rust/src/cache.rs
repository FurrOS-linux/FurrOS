//! Disk format shared with the previous downloader. A byte count is a resume
//! hint, never a proof that a file belongs to this release.
use crate::{asset_hash, ensure_dir, regular_size, sha256_file, validate_hash, Build};
use anyhow::{ensure, Context, Result};
use regex::Regex;
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) const BLOCK: u64 = 192 * 1024 * 1024;
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Saved {
    pub iso: bool,
    pub verified: u64,
    pub pending: u64,
}
impl Build {
    pub(crate) fn check_parts(&self, want: &str) -> Result<()> {
        ensure!(validate_hash(want)? == want, "Invalid ISO checksum");
        ensure!(
            self.pinned.as_deref().is_none_or(|pin| pin == want),
            "ISO checksum differs from the bundled manifest"
        );
        ensure!(
            Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*\.iso$")?.is_match(&self.iso_name),
            "Invalid ISO name"
        );
        ensure!(
            !self.pieces.is_empty()
                && self.pieces.iter().enumerate().all(|(i, a)| a.size > 0
                    && (a.name == format!("{}.part{}", self.iso_name, i + 1)
                        || (self.pieces.len() == 1 && a.name == self.iso_name))),
            "Invalid ISO parts"
        );
        ensure!(
            self.pieces
                .iter()
                .try_fold(0u64, |acc, a| acc.checked_add(a.size))
                == Some(self.size),
            "Inconsistent ISO size"
        );
        Ok(())
    }
    pub fn split(&self) -> bool {
        self.pieces.len() != 1 || self.pieces[0].name != self.iso_name
    }
}

#[derive(Clone)]
pub(crate) struct Block {
    pub path: PathBuf,
    pub partial: PathBuf,
    pub start: u64,
    pub len: u64,
    pub have: u64,
}

pub(crate) struct Piece {
    pub path: PathBuf,
    pub digest: Option<String>,
    pub verified: bool,
    pub have: u64,
    pub blocks: Vec<Block>,
}
impl Piece {
    pub fn saved(&self) -> u64 {
        self.blocks.iter().map(|b| b.have).sum()
    }
    pub fn discard_blocks(&self) -> Result<()> {
        for b in &self.blocks {
            for p in [&b.path, &b.partial] {
                if regular_size(p)?.is_some() {
                    fs::remove_file(p)?
                }
            }
        }
        Ok(())
    }
}

pub(crate) struct Cache<'a> {
    pub build: &'a Build,
    pub folder: PathBuf,
    pub root: PathBuf,
    pub chunks: PathBuf,
    pub iso: PathBuf,
    pub want: String,
}

fn directory(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(m) => {
            ensure!(
                m.is_dir() && !m.is_symlink(),
                "Expected a download directory"
            );
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

impl<'a> Cache<'a> {
    pub fn new(build: &'a Build, folder: &Path, want: &str) -> Result<Self> {
        let want = validate_hash(want)?;
        build.check_parts(&want)?;
        let folder = folder.canonicalize()?;
        ensure!(folder.is_dir(), "Not a folder");
        let parent = folder.join(".furros-downloads");
        let root = parent.join(&want);
        let chunks = folder.join(format!(".{}.{want}.ranges", build.iso_name));
        directory(&parent)?;
        directory(&root)?;
        directory(&chunks)?;
        Ok(Self {
            build,
            root,
            chunks,
            iso: folder.join(&build.iso_name),
            folder,
            want,
        })
    }

    pub fn remaining(&self, parts: &[Piece]) -> Result<u64> {
        let final_iso = if self.build.split() {
            self.build.size
        } else {
            0
        };
        self.build
            .pieces
            .iter()
            .zip(parts)
            .try_fold(final_iso, |sum, (a, p)| {
                let need = a
                    .size
                    .checked_sub(p.have)
                    .context("Invalid partial length")?;
                sum.checked_add(need)
                    .context("Storage requirement overflow")
            })
    }

    pub fn lock(&self) -> Result<File> {
        let base = self.root.parent().unwrap();
        ensure_dir(base)?;
        let lock_path = base.join(".lock");
        regular_size(&lock_path)?;
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(lock_path)?;
        fs2::FileExt::try_lock_exclusive(&lock)
            .context("This download folder is already in use")?;
        ensure_dir(&self.root)?;
        Ok(lock)
    }

    pub fn pieces(&self, stop: &AtomicBool) -> Result<Vec<Piece>> {
        let mut files = vec![];
        let has_blocks = directory(&self.chunks)?;
        for a in &self.build.pieces {
            ensure!(!stop.load(Ordering::Relaxed), "Stopped");
            let path = self.root.join(&a.name);
            let legacy = self.folder.join(if a.name == self.build.iso_name {
                format!("{}.download", a.name)
            } else {
                a.name.clone()
            });
            let digest = if a.name == self.build.iso_name {
                Some(self.want.clone())
            } else {
                asset_hash(a)
            };
            let n = regular_size(&path)?.unwrap_or(0);
            let mut verified = None;
            if let Some(expected) = &digest {
                for file in [&path, &legacy] {
                    if regular_size(file)? == Some(a.size) && sha256_file(file, stop)? == *expected
                    {
                        verified = Some(file.clone());
                        break;
                    }
                }
            }
            let have = if verified.is_some() {
                a.size
            } else if n >= a.size {
                0
            } else {
                n
            };
            let mut blocks = vec![];
            if has_blocks && digest.is_some() {
                blocks = block_layout(&self.chunks, &a.name, a.size)?;
            }
            files.push(Piece {
                verified: verified.is_some(),
                path: verified.unwrap_or(path),
                digest,
                have,
                blocks,
            });
        }
        Ok(files)
    }
}

pub(crate) fn block_layout(root: &Path, name: &str, size: u64) -> Result<Vec<Block>> {
    // Do not allocate a block list proportional to arbitrary metadata.
    let count = size.div_ceil(BLOCK);
    ensure!(count <= 65536, "Too many ranges for one ISO part");
    let mut blocks = Vec::with_capacity(count as usize);
    for n in 0..count {
        let start = n * BLOCK;
        let len = BLOCK.min(size - start);
        let path = root.join(format!("{name}.{start}"));
        let partial = root.join(format!("{name}.{start}.partial"));
        let full = regular_size(&path)? == Some(len);
        let n = regular_size(&partial)?.filter(|s| *s <= len).unwrap_or(0);
        blocks.push(Block {
            path,
            partial,
            start,
            len,
            have: if full { len } else { n },
        });
    }
    Ok(blocks)
}

/// Peak additional storage: a multipart ISO needs a final file while all its
/// source pieces are still retained. A complete image can be renamed in place.
pub(crate) fn storage(build: &Build, parts: &[Piece]) -> Result<u64> {
    let mut accumulated = 0u64;
    let mut peak = 0u64;
    for (a, p) in build.pieces.iter().zip(parts) {
        if p.verified {
            continue;
        }
        let need = a
            .size
            .checked_sub(p.have)
            .context("Invalid partial length")?;
        peak = peak.max(
            accumulated
                .checked_add(need)
                .context("Storage requirement overflow")?,
        );
        accumulated = accumulated
            .checked_add(need)
            .context("Storage requirement overflow")?
            .saturating_sub(p.saved());
    }
    if build.split() {
        peak = peak.max(
            accumulated
                .checked_add(build.size)
                .context("Storage requirement overflow")?,
        );
    }
    Ok(peak)
}

pub fn inspect_saved(build: &Build, dir: &Path, want: &str, stop: &AtomicBool) -> Result<Saved> {
    if !dir.is_dir() {
        return Ok(Saved::default());
    }
    let cache = Cache::new(build, dir, want)?;
    if regular_size(&cache.iso)? == Some(build.size) && sha256_file(&cache.iso, stop)? == cache.want
    {
        return Ok(Saved {
            iso: true,
            ..Saved::default()
        });
    }
    let mut info = Saved::default();
    for piece in cache.pieces(stop)? {
        if piece.verified {
            info.verified += piece.have
        } else {
            info.pending += piece.have.max(piece.saved())
        }
    }
    Ok(info)
}
