use super::*;
use crate::{
    boot::firmware,
    windows::{confirm, native_x64, query, system_dir, worker_code},
};
use std::{
    fs::File,
    io::{self, Read},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{System::Threading::CREATE_NO_WINDOW, UI::Shell::IsUserAnAdmin};
const UI: &str = include_str!("../../../assets/furrboot.json");

struct Windows<'a> {
    lang: &'a str,
}
impl Platform for Windows<'_> {
    fn snapshot(&self) -> Result<Snapshot, Status> {
        if !native_x64() || firmware() != ("uefi", Some(false)) {
            return Err(Firmware);
        }
        let reply = query(include_str!("query.ps1"), 30, 1 << 20).map_err(|_| Query)?;
        serde_json::from_slice(&reply).map_err(|_| Query)
    }
    fn read(&self, volume: &str) -> Result<Vec<u8>, Status> {
        if !device(volume) {
            return Err(Device);
        }
        let path = format!(r"\\?\GLOBALROOT{volume}\EFI\FurrOS\furrboot.efi");
        let file = File::open(path).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                FileMissing
            } else {
                FileUnreadable
            }
        })?;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| FileUnreadable)?;
        Ok(bytes)
    }
    fn confirm(&self) -> bool {
        let Ok(ui) = serde_json::from_str::<serde_json::Value>(UI) else {
            return false;
        };
        ui["confirm"][self.lang]
            .as_str()
            .is_some_and(|text| confirm("FurrBoot", text))
    }
    fn first(&self, id: &str) -> Result<(), Status> {
        if !identifier(id) || id == WINDOWS {
            return Err(Device);
        }
        let mut cmd = Command::new(system_dir().map_err(|_| Verify)?.join("bcdedit.exe"));
        let mut child = cmd
            .args(["/set", "{fwbootmgr}", "displayorder", id, "/addfirst"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Verify)?;
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return if status.success() {
                        Ok(())
                    } else {
                        Err(Verify)
                    }
                }
                Ok(None) if started.elapsed() < Duration::from_secs(20) => {
                    thread::sleep(Duration::from_millis(40))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Verify);
                }
            }
        }
    }
}

fn language(lang: &str) -> bool {
    matches!(lang, "ru" | "en" | "pl" | "es" | "de")
}
pub fn run_worker(lang: &str) -> i32 {
    if !language(lang) || unsafe { IsUserAnAdmin() } == 0 {
        return Error as i32;
    }
    repair(&Windows { lang }, known).unwrap_or_else(|status| status) as i32
}
pub fn launch(lang: &str) -> u32 {
    if !language(lang) {
        return Error as u32;
    }
    worker_code(&format!("--repair-furrboot {lang}")).unwrap_or(Error as u32)
}
