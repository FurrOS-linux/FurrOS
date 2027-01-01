//! Windows helpers used by the desktop client and USB writer.
pub(crate) mod progress;
use anyhow::{bail, ensure, Context, Result};
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::os::windows::{
    ffi::{OsStrExt, OsStringExt},
    io::{FromRawHandle, OwnedHandle},
    process::CommandExt,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::null;
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    System::{
        Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        SystemInformation::GetSystemDirectoryW,
        Threading::CREATE_NO_WINDOW,
    },
    UI::{
        Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};
pub(crate) fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
pub(crate) fn system_dir() -> io::Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(io::Error::other("Windows system directory is unavailable"));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..len])))
}

/// Callers supply built-in, non-interactive queries. Read concurrently so a
/// long list of devices cannot fill the pipe and block the child's exit.
pub(crate) fn query(script: &'static str, seconds: u64, limit: usize) -> Result<Vec<u8>> {
    query_for_image(script, seconds, limit, None)
}
pub(crate) fn query_for_image(
    script: &'static str,
    seconds: u64,
    limit: usize,
    path: Option<&Path>,
) -> Result<Vec<u8>> {
    let mut command = Command::new(system_dir()?.join(r"WindowsPowerShell\v1.0\powershell.exe"));
    if let Some(path) = path {
        command.env("FURROS_UPDATE_IMAGE", path);
    }
    let mut child = command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let pipe = child.stdout.take().context("Windows query has no output")?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        io::Result::Ok(bytes)
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(result)) => {
                ensure!(result.success(), "System query failed");
                break;
            }
            Ok(None) if started.elapsed() < Duration::from_secs(seconds) => {
                thread::sleep(Duration::from_millis(40))
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                result?;
                bail!("Windows query timed out")
            }
        }
    }
    let bytes = reader
        .join()
        .map_err(|_| anyhow::anyhow!("Windows query was interrupted"))??;
    ensure!(bytes.len() <= limit, "System response was too large");
    Ok(bytes)
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
/// Use the normal interactive Windows prompt. Only call after a separate,
/// operation-specific confirmation, on a dedicated worker thread.
pub(crate) fn run_as(exe: &Path, params: &str) -> io::Result<OwnedHandle> {
    if unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } < 0 {
        return Err(io::Error::other(
            "Windows could not open the administrator prompt",
        ));
    }
    let _apartment = Apartment;
    let verb = wide("runas");
    let exe = wide(exe);
    let params = wide(params);
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: exe.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut launch) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if launch.hProcess.is_null() {
        return Err(io::Error::other("Windows returned no process handle"));
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(launch.hProcess) })
}

pub(crate) fn encode<T: serde::Serialize>(job: &T) -> Result<String> {
    let bytes = serde_json::to_vec(job)?;
    ensure!(bytes.len() < 14500, "The ISO path is too long");
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
pub(crate) fn decode<T: serde::de::DeserializeOwned>(s: &str) -> Result<T> {
    ensure!(
        s.len() < 29000 && s.len() % 2 == 0 && s.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid worker request"
    );
    let bytes = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(crate) fn native_x64() -> bool {
    use windows_sys::Win32::System::SystemInformation::{
        GetNativeSystemInfo, PROCESSOR_ARCHITECTURE_AMD64, SYSTEM_INFO,
    };
    let mut info = SYSTEM_INFO::default();
    unsafe {
        GetNativeSystemInfo(&mut info);
        info.Anonymous.Anonymous.wProcessorArchitecture == PROCESSOR_ARCHITECTURE_AMD64
    }
}
pub(crate) fn confirm(title: &str, message: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
    };
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide(title).as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND,
        ) == IDYES
    }
}
pub(crate) fn worker_code(request: &str) -> io::Result<u32> {
    wait_for_worker(request, u32::MAX, || {})
}

pub(crate) fn wait_for_worker(
    request: &str,
    interval_ms: u32,
    mut poll: impl FnMut(),
) -> io::Result<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Foundation::{ERROR_CANCELLED, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
    };
    let worker = match run_as(&std::env::current_exe()?, request) {
        Err(err) if err.raw_os_error() == Some(ERROR_CANCELLED as i32) => {
            return Ok(ERROR_CANCELLED)
        }
        other => other?,
    };
    let handle = worker.as_raw_handle();
    let mut code = 0;
    loop {
        match unsafe { WaitForSingleObject(handle, interval_ms) } {
            WAIT_OBJECT_0 => break,
            WAIT_TIMEOUT => poll(),
            _ => return Err(io::Error::last_os_error()),
        }
    }
    poll();
    if unsafe { GetExitCodeProcess(handle, &mut code) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(code)
}
