//! Local, single-client status messages from elevated Windows workers.
//! A status message never authorizes disk access or a reboot.
use super::wide;
use anyhow::{ensure, Result};
use serde::de::DeserializeOwned;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::marker::PhantomData;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, SECURITY_ANONYMOUS},
    System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PeekNamedPipe, PIPE_NOWAIT, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE,
    },
};

#[derive(Clone, Copy)]
pub(crate) enum Topic {
    Usb,
    #[cfg(feature = "windows-live")]
    Live,
}

impl Topic {
    pub(crate) fn name(self, key: &str) -> Result<String> {
        ensure!(
            key.len() == 32 && key.bytes().all(|b| b.is_ascii_alphanumeric()),
            "Invalid progress channel"
        );
        let topic = match self {
            Self::Usb => "usb",
            #[cfg(feature = "windows-live")]
            Self::Live => "live",
        };
        Ok(format!(r"\\.\pipe\furros-{topic}-{key}"))
    }

    pub(crate) fn writer(self, key: &str) -> Result<File> {
        // The non-elevated UI only needs bytes, never the caller's identity.
        Ok(OpenOptions::new()
            .write(true)
            .security_qos_flags(SECURITY_ANONYMOUS)
            .open(self.name(key)?)?)
    }
}

pub(crate) struct Channel<T> {
    records: PhantomData<T>,
    handle: File,
    attached: bool,
    pending: Vec<u8>,
}
impl<T: DeserializeOwned> Channel<T> {
    pub(crate) fn new(topic: Topic, name: &str) -> Result<Self> {
        let path = wide(topic.name(name)?);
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
            records: PhantomData,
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
    pub(crate) fn events(&mut self) -> Result<Vec<T>> {
        self.connect()?;
        if !self.attached {
            return Ok(Vec::new());
        }
        let mut messages = vec![];
        // Bound each poll so a noisy writer cannot starve process completion.
        for _ in 0..8 {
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
            ensure!(self.pending.len() <= 65536, "Invalid progress record");
            while let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
                messages.push(serde_json::from_slice(&self.pending[..end])?);
                self.pending.drain(..=end);
            }
        }
        Ok(messages)
    }
}
