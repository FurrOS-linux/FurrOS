use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Firmware,
    Startup,
    Shutdown,
}
impl Action {
    pub fn allowed(self, mode: &str) -> bool {
        self == Self::Shutdown || mode == "uefi"
    }
    // A positive Windows timeout implies /f. Never force-close applications.
    pub fn options(self) -> &'static [&'static str] {
        match self {
            Self::Firmware => &["/r", "/fw", "/t", "0"],
            Self::Startup => &["/r", "/o", "/t", "0"],
            Self::Shutdown => &["/s", "/t", "0"],
        }
    }
}

#[cfg(any(test, windows))]
fn outcome(code: Option<i32>, elevated: bool) -> &'static str {
    match code {
        Some(0) => "accepted",
        Some(5 | 1314) if !elevated => "permission",
        Some(1223) => "cancelled",
        _ => "unavailable",
    }
}

#[cfg(windows)]
pub fn request(action: Action, elevated: bool) -> &'static str {
    use crate::windows::{run_as, system_dir};
    use std::{
        io,
        os::windows::{io::AsRawHandle, process::CommandExt},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{GetExitCodeProcess, WaitForSingleObject, CREATE_NO_WINDOW},
    };
    let attempt = || -> io::Result<&'static str> {
        let path = system_dir()?.join("shutdown.exe");
        if elevated {
            let child = run_as(&path, &action.options().join(" "))?;
            let mut code = 0;
            let h = child.as_raw_handle();
            if unsafe { WaitForSingleObject(h, 10000) } != WAIT_OBJECT_0
                || unsafe { GetExitCodeProcess(h, &mut code) } == 0
            {
                return Ok("uncertain");
            }
            return Ok(outcome(Some(code as i32), true));
        }
        let mut child = Command::new(path)
            .args(action.options())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Ok(outcome(status.code(), false)),
                Ok(None) if start.elapsed() < Duration::from_secs(10) => {
                    thread::sleep(Duration::from_millis(40))
                }
                _ => return Ok("uncertain"),
            }
        }
    };
    attempt().unwrap_or_else(|e| outcome(e.raw_os_error(), elevated))
}
#[cfg(not(windows))]
pub fn request(_action: Action, _elevated: bool) -> &'static str {
    "unavailable"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn power_actions_have_no_forced_or_implicit_fallback() {
        assert_eq!(Action::Firmware.options(), ["/r", "/fw", "/t", "0"]);
        assert_eq!(Action::Startup.options(), ["/r", "/o", "/t", "0"]);
        assert_eq!(Action::Shutdown.options(), ["/s", "/t", "0"]);
        for op in [Action::Firmware, Action::Startup, Action::Shutdown] {
            for mode in ["unknown", "legacy", "uefi"] {
                assert_eq!(op.allowed(mode), mode == "uefi" || op == Action::Shutdown);
            }
        }
        for (code, normal, admin) in [
            (0, "accepted", "accepted"),
            (5, "permission", "unavailable"),
            (1314, "permission", "unavailable"),
            (1223, "cancelled", "cancelled"),
            (2, "unavailable", "unavailable"),
        ] {
            assert_eq!(outcome(Some(code), false), normal);
            assert_eq!(outcome(Some(code), true), admin);
        }
    }
}
