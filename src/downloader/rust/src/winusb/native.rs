//! Windows storage adapter. Device paths always come from a fresh scan.
use super::{media, records, Disk, Record, Removed};
use crate::validate_hash;
use anyhow::{bail, ensure, Context, Result};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::Path;
use std::{thread, time::Duration};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_FLAG_WRITE_THROUGH, FILE_SHARE_READ, FILE_SHARE_WRITE},
    System::{Ioctl::*, IO::DeviceIoControl},
};

fn query() -> Result<Vec<Record>> {
    let bytes = crate::windows::query(include_str!("usb.ps1"), 15, 4 * 1024 * 1024)
        .context("Windows could not list USB disks")?;
    records(&bytes)
}

pub fn disks() -> Result<Vec<Disk>> {
    Ok(query()?.iter().filter_map(Record::candidate).collect())
}

fn control(file: &File, code: u32, result: &mut [u32]) -> io::Result<u32> {
    let mut n = 0;
    let buf = if result.is_empty() {
        std::ptr::null_mut()
    } else {
        result.as_mut_ptr().cast()
    };
    // Synchronous handle. The mutable output slice remains live for the call.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            code,
            std::ptr::null(),
            0,
            buf,
            std::mem::size_of_val(result) as u32,
            &mut n,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n)
    }
}

fn check_number(file: &File, number: u32) -> Result<()> {
    let mut info = [0u32; 3];
    let len = control(file, IOCTL_STORAGE_GET_DEVICE_NUMBER, &mut info)?;
    ensure!(
        len == 12 && info[0] == 7 && info[1] == number,
        "The selected USB device changed"
    );
    Ok(())
}

struct Locked {
    selected: Disk,
    raw: File,
    locks: Vec<File>,
}

impl Locked {
    fn open(selected: &Disk, retry: bool) -> Result<Self> {
        selected.confirm(query()?, !retry)?;
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
        let raw = options
            .clone()
            .custom_flags(FILE_FLAG_WRITE_THROUGH)
            .open(format!(r"\\.\PhysicalDrive{}", selected.number))?;
        check_number(&raw, selected.number)?;
        let row = selected.confirm(query()?, !retry)?;
        let mut locks = Vec::new();
        for path in row.volumes()? {
            let volume = options.open(path)?;
            check_number(&volume, selected.number)?;
            for attempt in 0..4 {
                match control(&volume,FSCTL_LOCK_VOLUME,&mut[]){
                    Ok(_)=>break,
                    Err(e) if attempt<3&&matches!(e.raw_os_error(),Some(5|32|33))=>thread::sleep(Duration::from_millis(500)),
                    Err(e)=>bail!("Windows could not lock the USB volume. Close File Explorer and any apps using the drive. {e}"),
                }
            }
            locks.push(volume);
        }
        check_number(&raw, selected.number)?;
        for v in &locks {
            control(v, FSCTL_DISMOUNT_VOLUME, &mut [])?;
        }
        Ok(Self {
            selected: selected.clone(),
            raw,
            locks,
        })
    }
    fn acquire(selected: &Disk, retry: bool) -> Result<Self> {
        let mut retries = if retry { 3 } else { 0 };
        loop {
            match Self::open(selected, retry) {
                Ok(media) => return Ok(media),
                Err(e)
                    if retries > 0
                        && (e.is::<Removed>()
                            || matches!(
                                e.downcast_ref::<io::Error>()
                                    .and_then(io::Error::raw_os_error),
                                Some(2 | 21 | 433 | 1167)
                            )) =>
                {
                    retries -= 1;
                    thread::sleep(Duration::from_millis(500));
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl Read for Locked {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.raw.read(buf)
    }
}
impl Write for Locked {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.raw.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.raw.sync_all()
    }
}
impl Seek for Locked {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.raw.seek(pos)
    }
}
impl media::Target for Locked {
    fn reset(&mut self) -> Result<()> {
        self.selected.confirm(query()?, false)?;
        check_number(&self.raw, self.selected.number)?;
        control(&self.raw, IOCTL_DISK_DELETE_DRIVE_LAYOUT, &mut [])?;
        match self.refresh() {
            Err(e)
                if matches!(
                    e.downcast_ref::<io::Error>()
                        .and_then(io::Error::raw_os_error),
                    Some(433 | 1167)
                ) =>
            {
                Ok(())
            }
            other => other,
        }
    }
    fn refresh(&mut self) -> Result<()> {
        self.locks.clear();
        control(&self.raw, IOCTL_DISK_UPDATE_PROPERTIES, &mut [])?;
        Ok(())
    }
}

pub(super) fn write(
    path: &Path,
    selected: &Disk,
    expected: &str,
    confirm: impl FnOnce(&Disk) -> Result<()>,
    report: &mut media::Report,
) -> Result<()> {
    let digest = validate_hash(expected)?;
    let live = selected
        .confirm(query()?, true)?
        .candidate()
        .context("USB drive unavailable")?;
    ensure!(
        std::fs::symlink_metadata(path)?.is_file(),
        "ISO path is not a regular file"
    );
    let mut source = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let size = source.metadata()?.len();
    live.check(size)?;
    confirm(&live)?;
    media::write(
        &mut source,
        size,
        &digest,
        |retry| Locked::acquire(&live, retry),
        report,
    )
}
