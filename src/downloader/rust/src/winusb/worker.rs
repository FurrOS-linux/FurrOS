//! Use Windows' UAC prompt for a single verified image and physical device.
//! Only progress messages travel back over a local, single-instance pipe.
use super::{media, native, Disk};
use crate::validate_hash;
use crate::windows::progress::{Channel as Pipe, Topic};
use crate::windows::{decode, encode, run_as, wide};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Write};
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{GetExitCodeProcess, WaitForSingleObject},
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

type Channel = Pipe<Message>;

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
    let mut pipe = Topic::Usb.writer(&job.channel)?;
    let result = (|| -> Result<()> {
        ensure!(
            unsafe { IsUserAnAdmin() } != 0,
            "Writing requires administrator rights"
        );
        #[cfg(any(feature = "local-offline", feature = "beta-pair"))]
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
    let mut channel = Channel::new(Topic::Usb, key)?;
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
            assert!(Topic::Usb.name(value).is_err());
        }
        let temp = tempfile::Builder::new()
            .prefix("")
            .rand_bytes(32)
            .tempdir()
            .unwrap();
        let key = temp.path().file_name().unwrap().to_str().unwrap();
        let mut pipe = Channel::new(Topic::Usb, key).unwrap();
        assert!(pipe.events().unwrap().is_empty());
        let mut stream = Topic::Usb.writer(key).unwrap();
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
        let _first = Channel::new(Topic::Usb, key).unwrap();
        assert!(Channel::new(Topic::Usb, key).is_err());
    }
}
