use eframe::egui;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

pub(super) const UPDATER: &str = "/usr/local/bin/furros-update";

pub(super) const COMPAT: &str = "/usr/lib/furros/update-center/furros-update-v1";
fn select<'a>(
    paths: impl IntoIterator<Item = &'a str>,
    supported: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    paths.into_iter().find(|p| supported(p))
}
pub(super) fn system_updater() -> Option<&'static str> {
    use std::os::unix::fs::MetadataExt;
    select([UPDATER, COMPAT], |p| {
        std::fs::symlink_metadata(p).is_ok_and(|m| {
            m.is_file()
                && m.uid() == 0
                && m.mode() & 0o022 == 0
                && m.mode() & 0o111 != 0
                && m.len() < 1048576
        }) && super::read(p)
            .lines()
            .any(|l| l.trim_start().starts_with("--center-system)"))
    })
}
#[test]
fn legacy_script_falls_back_to_packaged_updater() {
    assert_eq!(select([UPDATER, COMPAT], |_| true), Some(UPDATER));
    assert_eq!(select([UPDATER, COMPAT], |p| p == COMPAT), Some(COMPAT));
    assert_eq!(select([UPDATER, COMPAT], |_| false), None);
}
#[derive(Default)]
pub(super) enum Check {
    #[default]
    Idle,
    Pending(Receiver<Result<u32, String>>),
    Ready(u32),
    Failed(String),
}

fn result(success: bool, stdout: &[u8], stderr: &[u8]) -> Result<u32, String> {
    if success {
        let value = std::str::from_utf8(stdout).unwrap_or_default().trim();
        if value.bytes().all(|c| c.is_ascii_digit()) {
            if let Ok(count) = value.parse() {
                return Ok(count);
            }
        }
    }
    let message: String = String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(super::tr("Проверь подключение и доступность репозиториев."))
        .chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect();
    Err(message)
}

impl Check {
    pub fn start(&mut self, ctx: egui::Context) {
        if matches!(self, Self::Pending(_)) {
            return;
        }
        let (tx, rx) = channel();
        *self = Self::Pending(rx);
        std::thread::spawn(move || {
            let checked = Command::new("/usr/bin/timeout")
                .args([
                    "-k",
                    "5",
                    "90",
                    system_updater().unwrap_or(UPDATER),
                    "--check",
                ])
                .stdin(Stdio::null())
                .output()
                .map_err(|e| e.to_string())
                .and_then(|o| {
                    if matches!(o.status.code(), Some(124 | 137)) {
                        Err(super::tr("Сервер не ответил за 90 секунд. Попробуй ещё раз.").into())
                    } else {
                        result(o.status.success(), &o.stdout, &o.stderr)
                    }
                });
            let _ = tx.send(checked);
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Self::Pending(rx) = self {
            match rx.try_recv() {
                Ok(Ok(n)) => *self = Self::Ready(n),
                Ok(Err(message)) => *self = Self::Failed(message),
                Err(TryRecvError::Disconnected) => {
                    *self = Self::Failed(super::tr("Проверка прервалась.").into())
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(500)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_failed_refresh_is_never_an_empty_update_list() {
        assert_eq!(result(true, b"0\n", b""), Ok(0));
        assert_eq!(result(true, b" 23\n", b""), Ok(23));
        for data in [
            b"".as_slice(),
            b"0\n1",
            b"-1",
            b"error",
            b"+4",
            b"999999999999999",
        ] {
            assert!(result(true, data, b"").is_err());
        }
        assert_eq!(
            result(false, b"0\n", b"apt\nfailed\n"),
            Err("failed".into())
        );
        let mut check = Check::Pending(channel().1);
        check.poll(&egui::Context::default());
        assert!(matches!(check, Check::Failed(_)));
    }
}
