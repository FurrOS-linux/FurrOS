include!("../../native_version.rs");
pub mod wallpaper_manifest;

use std::{
    io::Read,
    process::{Command, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

pub fn capture(command: &mut Command, seconds: u64) -> Option<String> {
    command.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).ok()?;
        String::from_utf8(bytes).ok()
    });
    let result = child.wait_timeout(Duration::from_secs(seconds));
    match result {
        Ok(Some(status)) if status.success() => reader.join().ok().flatten(),
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            None
        }
    }
}

pub fn status(command: &mut Command, seconds: f64) -> bool {
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    match child.wait_timeout(Duration::from_secs_f64(seconds)) {
        Ok(Some(result)) => result.success(),
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            false
        }
    }
}
