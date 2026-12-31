//! Exercise the release copy loop without opening a device. Only an anonymous
//! temporary file and an optional RAM prefix are ever written.
//! cargo run --release --example verify_media -- ISO SHA256 [RAM_MiB [bad_byte]]
#[path = "../src/winusb/media.rs"]
mod media;

use anyhow::{bail, ensure, Context, Result};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

const MIB: u64 = 1 << 20;
const BLOCK: u64 = 64 * MIB;
const TABLE: u64 = 34 * 512;

struct Image {
    memory: Vec<u8>,
    file: File,
    size: u64,
    pos: u64,
    opened: u32,
    refreshed: bool,
    fault: Option<u64>,
    written: u64,
    readback: u64,
}

struct Target<'a>(&'a RefCell<Image>);

impl Seek for Target<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let mut d = self.0.borrow_mut();
        let pos = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => d.pos.checked_add_signed(n),
            SeekFrom::End(n) => d.size.checked_add_signed(n),
        };
        let pos = pos
            .filter(|p| *p <= d.size)
            .ok_or(io::ErrorKind::InvalidInput)?;
        d.pos = pos;
        Ok(pos)
    }
}

impl Read for Target<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut d = self.0.borrow_mut();
        let pos = d.pos;
        let split = d.memory.len() as u64;
        let len = (d.size - pos).min(buf.len() as u64) as usize;
        let n = if pos < split {
            (&d.memory[pos as usize..]).read(&mut buf[..len])?
        } else {
            d.file.seek(SeekFrom::Start(pos - split))?;
            d.file.read(&mut buf[..len])?
        };
        d.readback += n as u64;
        d.pos += n as u64;
        Ok(n)
    }
}

impl Write for Target<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut d = self.0.borrow_mut();
        let pos = d.pos;
        let split = d.memory.len() as u64;
        let len = buf.len() as u64;
        assert!(pos % 512 == 0 && len % 512 == 0 && len <= d.size - pos);
        let (start, end) = if d.opened == 1 {
            (0, d.size)
        } else {
            let from = d.fault.unwrap() / BLOCK * BLOCK;
            (from, d.size.min(from + BLOCK))
        };
        let prefix = if start == 0 { TABLE.min(end) } else { 0 };
        let offset = d.written % d.size;
        if offset < end - start - prefix {
            assert_eq!(pos, start + prefix + offset);
            assert!(pos + len <= end);
        } else {
            assert_eq!(pos, offset + prefix - (end - start));
            assert!(pos + len <= prefix);
        }
        let n = if pos < split {
            (&mut d.memory[pos as usize..]).write(buf)?
        } else {
            d.file.seek(SeekFrom::Start(pos - split))?;
            d.file.write(buf)?
        };
        d.pos += n as u64;
        d.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut d = self.0.borrow_mut();
        d.file.flush()?;
        if let (1, Some(at)) = (d.opened, d.fault) {
            assert_eq!(d.written, d.size);
            let split = d.memory.len() as u64;
            if at < split {
                d.memory[at as usize] ^= 1;
            } else {
                let mut byte = [0];
                d.file.seek(SeekFrom::Start(at - split))?;
                d.file.read_exact(&mut byte)?;
                d.file.seek(SeekFrom::Start(at - split))?;
                d.file.write_all(&[byte[0] ^ 1])?;
            }
        }
        d.file.sync_data()
    }
}

impl media::Target for Target<'_> {
    fn reset(&mut self) -> Result<()> {
        bail!("unexpected reset")
    }

    fn refresh(&mut self) -> Result<()> {
        let mut d = self.0.borrow_mut();
        d.refreshed = true;
        Ok(())
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().context("missing ISO")?);
    ensure!(path.is_file(), "expected an ordinary ISO file");
    let digest = args
        .next()
        .context("missing SHA-256")?
        .to_string_lossy()
        .to_lowercase();
    ensure!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
    let mut number = || {
        args.next()
            .map(|n| n.to_string_lossy().parse::<u64>())
            .transpose()
    };
    let memory = number()?.unwrap_or(0);
    let fault = number()?;
    ensure!(args.next().is_none() && memory <= 2048);
    let mut source = File::open(path)?;
    let size = source.metadata()?.len();
    ensure!(size > 0 && size % 512 == 0);
    if let Some(at) = fault {
        ensure!(at < size);
    }
    let split = size.min(memory * MIB);
    let need = size - split;
    ensure!(
        fs2::available_space(std::env::temp_dir())? >= need + 2048 * MIB,
        "not enough scratch space for {need} bytes and 2 GiB reserve"
    );
    let image = RefCell::new(Image {
        memory: vec![0; usize::try_from(split)?],
        file: tempfile::tempfile()?,
        size,
        pos: 0,
        opened: 0,
        refreshed: false,
        fault,
        written: 0,
        readback: 0,
    });
    let open = |retry| {
        let mut d = image.borrow_mut();
        assert_eq!(retry, d.opened == 1);
        assert!(d.opened == 0 || (fault.is_some() && d.opened == 1 && d.readback == size));
        d.opened += 1;
        d.pos = 0;
        Ok(Target(&image))
    };
    println!("image={size} memory={split} file={need} fault={fault:?}");
    media::write(&mut source, size, &digest, open, &mut |stage, n, total| {
        if n == total || n == 0 {
            println!("{stage} {n}/{total}");
        }
    })?;
    let d = image.into_inner();
    let extra = fault.map_or(0, |at| BLOCK.min(size - at / BLOCK * BLOCK));
    ensure!(d.refreshed && d.file.metadata()?.len() == need);
    ensure!(d.written == size + extra && d.readback == size * (1 + u64::from(fault.is_some())));
    println!(
        "verified {} written={} readback={} repaired={extra}",
        digest, d.written, d.readback
    );
    Ok(())
}
