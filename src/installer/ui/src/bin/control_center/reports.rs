//! Small, read-only reports stay inside the app. Never run privileged or
//! interactive commands here. Limit both the subprocess and the rendered text.
use super::{action, bold, card, normal, tr, Base, BAD, DIM, WARN};
use eframe::egui::{self, RichText};
use std::io::{self, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

const LIMIT: usize = 32768;

fn text(mut input: impl Read) -> io::Result<(String, bool)> {
    let mut bytes = Vec::new();
    input
        .by_ref()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)?;
    let clipped = bytes.len() > LIMIT;
    if clipped {
        bytes.truncate(LIMIT);
        io::copy(&mut input, &mut io::sink())?;
    }
    let value = String::from_utf8_lossy(&bytes)
        .chars()
        .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned();
    Ok((value, clipped))
}

pub(super) fn available(id: &str) -> bool {
    matches!(
        id,
        "hardware" | "drivers" | "history" | "firmware" | "disk-info" | "diagnose" | "game-status"
    )
}

struct Report {
    body: String,
    failed: bool,
    clipped: bool,
}
fn capture(id: &str, base: Base) -> io::Result<Report> {
    let cmd = action(id, base)
        .filter(|args| available(id) && args[0] != "/usr/bin/sudo")
        .ok_or(io::ErrorKind::InvalidInput)?;
    let mut child = Command::new("/usr/bin/timeout")
        .args(["-k", "2", "30"])
        .args(cmd)
        .env("SYSTEMD_COLORS", "0")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stderr = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || text(stderr));
    let out = text(child.stdout.take().unwrap());
    let status = child.wait()?;
    let (stdout, cut) = out?;
    let (err, truncated) = errors.join().map_err(|_| io::ErrorKind::Interrupted)??;
    let mut body = [stdout, err]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if matches!(status.code(), Some(124 | 137)) {
        body = tr("Проверка заняла больше 30 секунд. Повтори попытку.").into();
    } else if body.is_empty() {
        body = if status.success() {
            tr("Нет записей.").into()
        } else {
            status.to_string()
        };
    }
    Ok(Report {
        body,
        failed: !status.success(),
        clipped: cut || truncated,
    })
}

#[derive(Default)]
pub(super) struct Panel {
    title: String,
    pending: Option<Receiver<io::Result<Report>>>,
    report: Option<Report>,
    reveal: bool,
}
impl Panel {
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn start(&mut self, ctx: egui::Context, base: Base, id: &str, title: &str) {
        if self.busy() || !available(id) {
            return;
        }
        let (tx, rx) = channel();
        let id = id.to_owned();
        self.title = title.into();
        self.pending = Some(rx);
        self.report = None;
        self.reveal = true;
        std::thread::spawn(move || {
            let _ = tx.send(capture(&id, base));
            ctx.request_repaint();
        });
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.pending {
            let report = match rx.try_recv() {
                Ok(data) => Some(data),
                Err(TryRecvError::Disconnected) => Some(Err(io::ErrorKind::Interrupted.into())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(report) = report {
                self.pending = None;
                self.report = Some(report.unwrap_or_else(|e| Report {
                    body: e.to_string(),
                    failed: true,
                    clipped: false,
                }));
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
        }
        if self.title.is_empty() {
            return;
        }
        let mut close = false;
        card(ui, |ui| {
            let heading = ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&self.title).font(bold(17.)));
                if self.busy() {
                    ui.spinner();
                }
                if let Some(report) = &self.report {
                    if ui.button(tr("Скопировать")).clicked() {
                        ui.ctx().copy_text(report.body.clone());
                    }
                    close = ui.button(tr("Закрыть")).clicked();
                }
            });
            if self.reveal {
                heading.response.scroll_to_me(Some(egui::Align::Min));
                self.reveal = false;
            }
            if let Some(report) = &self.report {
                if report.failed {
                    ui.colored_label(BAD, tr("Проверка не удалась"));
                }
                if report.clipped {
                    ui.colored_label(WARN, tr("Показано начало отчёта."));
                }
                ui.colored_label(
                    DIM,
                    tr("Перед отправкой отчёта проверь, нет ли в нём личных данных."),
                );
                egui::ScrollArea::vertical()
                    .id_salt(("report", &self.title))
                    .max_height(280.)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&report.body).font(normal(14.)))
                                .selectable(true)
                                .wrap(),
                        );
                    });
            }
        });
        if close {
            *self = Self::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_and_read_only() {
        assert_eq!(
            text(&b"a\r\nb\t\x00c"[..]).unwrap(),
            ("a\nb\tc".into(), false)
        );
        let (s, cut) = text(vec![b'x'; LIMIT * 5].as_slice()).unwrap();
        assert_eq!(s.len(), LIMIT);
        assert!(cut);
        for id in [
            "repair",
            "update",
            "boot",
            "snapshot",
            "logout",
            "pkg-0",
            "driver-install",
            "drivers --install",
        ] {
            assert_eq!(
                capture(id, Base::Ubuntu).err().unwrap().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        assert_eq!(
            super::super::action("drivers", Base::Arch),
            Some(vec!["/usr/local/bin/furros-drivers"])
        );
        assert!(capture("driver-install", Base::Arch).is_err());
    }
}
