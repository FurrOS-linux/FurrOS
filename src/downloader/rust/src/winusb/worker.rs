//! Use Windows' UAC prompt for a single verified image and physical device.
//! Only progress messages travel back over a local, single-instance pipe.
use super::{media, native, Disk};
use crate::validate_hash;
use crate::windows::{decode, encode, run_as, wide};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{
        ERROR_CANCELLED, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
    System::{
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PeekNamedPipe, PIPE_NOWAIT,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
        },
        Threading::{GetExitCodeProcess, WaitForSingleObject},
    },
    UI::{
        Shell::IsUserAnAdmin,
        WindowsAndMessaging::{
            MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
        },
    },
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Job {
    path: PathBuf,
    disk: Disk,
    expected: String,
    channel: String,
    lang: String,
}
#[derive(Deserialize, Serialize, Debug)]
enum Message {
    Progress(String, u64, u64),
    Done,
    Failed(String),
}

fn pipe_name(key: &str) -> Result<String> {
    ensure!(
        key.len() == 32 && key.bytes().all(|b| b.is_ascii_alphanumeric()),
        "Invalid USB channel"
    );
    Ok(format!(r"\\.\pipe\furros-usb-{key}"))
}

struct Channel {
    handle: File,
    attached: bool,
    pending: Vec<u8>,
}
impl Channel {
    fn new(name: &str) -> Result<Self> {
        let path = wide(pipe_name(name)?);
        let handle = unsafe {
            CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS | PIPE_NOWAIT,
                1,
                0,
                65536,
                0,
                null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error().into());
        }
        let mut channel = Self {
            handle: unsafe { File::from_raw_handle(handle) },
            attached: false,
            pending: Vec::new(),
        };
        channel.connect()?;
        Ok(channel)
    }
    fn connect(&mut self) -> Result<()> {
        if self.attached {
            return Ok(());
        }
        if unsafe { ConnectNamedPipe(self.handle.as_raw_handle(), null_mut()) } == 0 {
            let error = io::Error::last_os_error();
            match error.raw_os_error().map(|n| n as u32) {
                Some(ERROR_PIPE_LISTENING) => return Ok(()),
                Some(ERROR_PIPE_CONNECTED) => {}
                _ => return Err(error.into()),
            }
        }
        self.attached = true;
        Ok(())
    }
    fn events(&mut self) -> Result<Vec<Message>> {
        self.connect()?;
        if !self.attached {
            return Ok(Vec::new());
        }
        let mut messages = vec![];
        loop {
            let mut available = 0;
            if unsafe {
                PeekNamedPipe(
                    self.handle.as_raw_handle(),
                    null_mut(),
                    0,
                    null_mut(),
                    &mut available,
                    null_mut(),
                )
            } == 0
            {
                let err = io::Error::last_os_error();
                if matches!(err.raw_os_error(), Some(109 | 232 | 233)) {
                    break;
                }
                return Err(err.into());
            }
            if available == 0 {
                break;
            }
            let mut chunk = [0; 8192];
            let n = self.handle.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            self.pending.extend_from_slice(&chunk[..n]);
            ensure!(self.pending.len() <= 65536, "Invalid USB status");
            while let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
                messages.push(serde_json::from_slice(&self.pending[..end])?);
                self.pending.drain(..=end);
            }
        }
        Ok(messages)
    }
}

fn start(job: &Job) -> Result<OwnedHandle> {
    let params = format!("--usb-worker {}", encode(job)?);
    match run_as(&std::env::current_exe()?, &params) {
        Err(e) if e.raw_os_error() == Some(ERROR_CANCELLED as i32) => {
            bail!("Administrator approval was cancelled")
        }
        other => Ok(other?),
    }
}

fn confirm(disk: &Disk, lang: &str) -> Result<()> {
    let ui: serde_json::Value = serde_json::from_str(include_str!("../../qt/strings.json"))?;
    let message = ui["strings"]["confirm"][lang]
        .as_str()
        .unwrap_or("All data on this USB drive will be erased.");
    let model = disk.model.replace(char::is_control, " ");
    let label = wide(format!(
        "{}\n{}  ({:.1} GiB)\n\n{message}",
        disk.path,
        model,
        disk.size as f64 / 1073741824.0
    ));
    let title = wide("FurrOS Downloader · USB");
    let response = unsafe {
        MessageBoxW(
            null_mut(),
            label.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND,
        )
    };
    ensure!(response == IDYES, "USB write cancelled");
    Ok(())
}

fn send(pipe: &mut File, msg: Message) -> Result<()> {
    let mut bytes = serde_json::to_vec(&msg)?;
    bytes.push(b'\n');
    pipe.write_all(&bytes)?;
    Ok(())
}

pub fn run_worker(encoded: &str) -> Result<()> {
    let job: Job = decode(encoded)?;
    let mut pipe = OpenOptions::new()
        .write(true)
        .open(pipe_name(&job.channel)?)?;
    let result = (|| -> Result<()> {
        ensure!(
            unsafe { IsUserAnAdmin() } != 0,
            "Writing requires administrator rights"
        );
        #[cfg(feature = "local-offline")]
        crate::local_image::check_identity(&job.expected, job.path.metadata()?.len())?;
        send(&mut pipe, Message::Progress("prepare-usb".to_owned(), 0, 0))?;
        let mut last = Instant::now();
        let mut phase = "";
        native::write(
            &job.path,
            &job.disk,
            &job.expected,
            |actual| confirm(actual, &job.lang),
            &mut |stage, done, total| {
                if phase != stage || done >= total || last.elapsed() >= Duration::from_millis(125) {
                    let _ = send(&mut pipe, Message::Progress(stage.into(), done, total));
                    last = Instant::now();
                    phase = stage;
                }
            },
        )
    })();
    send(
        &mut pipe,
        match &result {
            Ok(()) => Message::Done,
            Err(e) => Message::Failed(e.to_string()),
        },
    )?;
    result
}

fn observe(child: OwnedHandle, channel: &mut Channel, report: &mut media::Report) -> Result<()> {
    let mut done = false;
    let mut failure = None;
    let mut last = Instant::now();
    let mut progress = (String::new(), 0u64, 0u64);
    let mut waiting = false;
    loop {
        let complete = match unsafe { WaitForSingleObject(child.as_raw_handle(), 120) } {
            WAIT_TIMEOUT => false,
            WAIT_OBJECT_0 => true,
            _ => return Err(io::Error::last_os_error().into()),
        };
        match channel.events() {
            Ok(events) => {
                for event in events {
                    match event {
                        Message::Done => done = true,
                        Message::Failed(message) => failure = Some(message),
                        Message::Progress(stage, n, total) => {
                            match stage.as_str() {
                                "prepare-usb" => report("prepare-usb", n, total),
                                "check" => report("check", n, total),
                                "reopen-usb" => report("reopen-usb", n, total),
                                "recover-usb" => report("recover-usb", n, total),
                                "repair-usb" => report("repair-usb", n, total),
                                "verify-usb" => report("verify-usb", n, total),
                                "write" => report("write", n, total),
                                _ => continue,
                            }
                            progress = (stage, n, total);
                            waiting = false;
                            last = Instant::now();
                        }
                    }
                }
            }
            Err(e) => {
                // Keep the UI locked until the worker exits, even if it loses the pipe.
                failure = Some(e.to_string());
            }
        }
        if complete {
            break;
        }
        if !waiting
            && last.elapsed().as_secs() >= 15
            && matches!(progress.0.as_str(), "write" | "verify-usb" | "repair-usb")
        {
            report("wait-usb", progress.1, progress.2);
            waiting = true;
        }
    }
    let mut code = 1;
    if unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if let Some(reason) = failure {
        bail!("{reason}");
    }
    ensure!(
        code == 0 && done,
        "The USB write did not finish. Refresh the list and check the drive."
    );
    Ok(())
}

pub fn write_desktop(
    path: &Path,
    disk: &Disk,
    expected: &str,
    lang: &str,
    mut report: impl FnMut(&'static str, u64, u64),
) -> Result<()> {
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(metadata.is_file(), "ISO path is not a regular file");
    disk.check(metadata.len())?;
    let temporary = tempfile::Builder::new()
        .prefix("")
        .rand_bytes(32)
        .tempdir()?;
    let key = temporary
        .path()
        .file_name()
        .and_then(|f| f.to_str())
        .context("USB progress channel unavailable")?;
    let job = Job {
        path: path.canonicalize()?,
        disk: disk.clone(),
        expected: validate_hash(expected)?,
        channel: key.to_string(),
        lang: lang.into(),
    };
    let mut channel = Channel::new(key)?;
    report("prepare-usb", 0, metadata.len());
    let child = start(&job)?;
    observe(child, &mut channel, &mut report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_pipe_handles_partial_records_and_rejects_non_local_paths() {
        for value in ["", r"\\.\PhysicalDrive2", r"..\result.json", "compact"] {
            assert!(pipe_name(value).is_err());
        }
        let temp = tempfile::Builder::new()
            .prefix("")
            .rand_bytes(32)
            .tempdir()
            .unwrap();
        let key = temp.path().file_name().unwrap().to_str().unwrap();
        let mut pipe = Channel::new(key).unwrap();
        assert!(pipe.events().unwrap().is_empty());
        let mut stream = OpenOptions::new()
            .write(true)
            .open(pipe_name(key).unwrap())
            .unwrap();
        stream.write_all(b"{\"Progress\":[\"check\",").unwrap();
        assert!(pipe.events().unwrap().is_empty());
        stream.write_all(b"512,1024]}\n").unwrap();
        send(&mut stream, Message::Done).unwrap();
        drop(stream);
        let messages = pipe.events().unwrap();
        assert!(
            matches!(messages.as_slice(),[Message::Progress(s,512,1024),Message::Done] if s=="check")
        );
    }

    #[test]
    fn usb_pipe_requires_one_writer_and_rejects_invalid_worker_arguments() {
        assert!(decode::<Job>("invalid").is_err());
        assert!(decode::<Job>("f").is_err());
        assert!(decode::<Job>("00").is_err());
        assert!(decode::<Job>(&"ff".repeat(14500)).is_err());
        let temp = tempfile::Builder::new()
            .prefix("")
            .rand_bytes(32)
            .tempdir()
            .unwrap();
        let key = temp.path().file_name().unwrap().to_str().unwrap();
        let _first = Channel::new(key).unwrap();
        assert!(Channel::new(key).is_err());
    }
}
