//! Windows interface for a confirmed, single-use FurrOS boot.
//! Only the separate UAC worker constructs this object, after verifying the
//! staged ISO and fixed loader. Never modify the platform's boot order.
use super::schedule::Firmware;
use crate::windows::{system_dir, wide};
use anyhow::{ensure, Context, Result};
use std::io;
use std::os::windows::{
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::CommandExt,
};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{GetLastError, SetLastError, ERROR_ENVVAR_NOT_FOUND, ERROR_SUCCESS},
    Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
        SE_SYSTEM_ENVIRONMENT_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    },
    System::{
        Threading::{GetCurrentProcess, OpenProcessToken, CREATE_NO_WINDOW},
        WindowsProgramming::{GetFirmwareEnvironmentVariableW, SetFirmwareEnvironmentVariableExW},
    },
};
const GLOBAL: &str = "{8BE4DF61-93CA-11D2-AA0D-00E098032B8C}";
const NV_BS_RT: u32 = 1 | 2 | 4;
pub(super) struct System {
    process: OwnedHandle,
    previous: TOKEN_PRIVILEGES,
}
impl System {
    pub(super) fn acquire() -> Result<Self> {
        let mut token = null_mut();
        if unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        let process = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut rights = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            ..Default::default()
        };
        if unsafe {
            LookupPrivilegeValueW(
                null(),
                SE_SYSTEM_ENVIRONMENT_NAME,
                &mut rights.Privileges[0].Luid,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        rights.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let mut previous = TOKEN_PRIVILEGES::default();
        let mut len = 0;
        unsafe {
            SetLastError(ERROR_SUCCESS);
            if AdjustTokenPrivileges(
                token,
                0,
                &rights,
                std::mem::size_of_val(&previous) as u32,
                &mut previous,
                &mut len,
            ) == 0
                || GetLastError() != ERROR_SUCCESS
            {
                return Err(io::Error::last_os_error().into());
            }
        }
        Ok(Self { process, previous })
    }
}
impl Drop for System {
    fn drop(&mut self) {
        if self.previous.PrivilegeCount > 0 {
            unsafe {
                AdjustTokenPrivileges(
                    self.process.as_raw_handle(),
                    0,
                    &self.previous,
                    0,
                    null_mut(),
                    null_mut(),
                );
            }
        }
    }
}

fn read(name: &str) -> Result<Option<Vec<u8>>> {
    let mut buffer = vec![0u8; 65536];
    let n = unsafe {
        GetFirmwareEnvironmentVariableW(
            wide(name).as_ptr(),
            wide(GLOBAL).as_ptr(),
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
        )
    };
    if n == 0 {
        if unsafe { GetLastError() } == ERROR_ENVVAR_NOT_FOUND {
            return Ok(None);
        }
        return Err(io::Error::last_os_error().into());
    }
    buffer.truncate(n as usize);
    Ok(Some(buffer))
}
fn number(name: &str) -> Result<Option<u16>> {
    read(name)?
        .map(|buf| {
            Ok(u16::from_le_bytes(
                buf.try_into().ok().context("Malformed EFI index")?,
            ))
        })
        .transpose()
}
fn update(slot: Option<u16>, data: Option<&[u8]>) -> Result<()> {
    let name = if let Some(index) = slot {
        ensure!((0xf400..=0xf40f).contains(&index), "Invalid installer slot");
        format!("Boot{index:04X}")
    } else {
        "BootNext".to_owned()
    };
    let (ptr, len, attr) = match data {
        Some(bytes) => (bytes.as_ptr().cast(), u32::try_from(bytes.len())?, NV_BS_RT),
        None => (null(), 0, 0),
    };
    if unsafe {
        SetFirmwareEnvironmentVariableExW(
            wide(name).as_ptr(),
            wide(GLOBAL).as_ptr(),
            ptr,
            len,
            attr,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
impl Firmware for System {
    fn order(&self) -> Result<Vec<u8>> {
        read("BootOrder")?.context("UEFI boot order unavailable")
    }
    fn current(&self) -> Result<Option<u16>> {
        number("BootCurrent")
    }
    fn next(&self) -> Result<Option<u16>> {
        number("BootNext")
    }
    fn secure_boot_off(&self) -> Result<bool> {
        Ok(read("SecureBoot")?.as_deref() == Some(&[0]))
    }
    fn entry(&self, slot: u16) -> Result<Option<Vec<u8>>> {
        read(&format!("Boot{slot:04X}"))
    }
    fn set_entry(&mut self, slot: u16, data: Option<&[u8]>) -> Result<()> {
        update(Some(slot), data)
    }
    fn set_next(&mut self, slot: Option<u16>) -> Result<()> {
        if let Some(id) = slot {
            ensure!(
                (0xf400..=0xf40f).contains(&id),
                "Invalid one-time installer boot"
            );
            update(None, Some(&id.to_le_bytes()))
        } else {
            update(None, None)
        }
    }
}

pub(super) fn reboot() -> Result<()> {
    let result = Command::new(system_dir()?.join("shutdown.exe"))
        .args(["/r", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    ensure!(result.success(), "Windows declined the restart");
    Ok(())
}
