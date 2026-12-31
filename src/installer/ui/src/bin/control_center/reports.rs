//! Small, read-only reports stay inside the app. Never run privileged or
//! interactive commands here. Limit both the subprocess and the rendered text.
use super::{action, bold, card, tr, Base, BAD, DIM, WARN};
use eframe::egui::{self, RichText};
use std::io::{self, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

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
    let mut plain = String::new();
    let input = String::from_utf8_lossy(&bytes);
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        let control = match c {
            '\x1b' => chars.next(),
            '\u{9b}' => Some('['),
            '\u{9d}' => Some(']'),
            '\n' | '\t' => {
                plain.push(c);
                continue;
            }
            _ if c.is_control() => continue,
            _ => {
                plain.push(c);
                continue;
            }
        };
        match control {
            Some('[') => {
                for ch in chars.by_ref() {
                    if ('@'..='~').contains(&ch) {
                        break;
                    }
                }
            }
            Some(']' | 'P' | '^' | '_') => {
                while let Some(ch) = chars.next() {
                    if matches!(ch, '\x07' | '\u{9c}')
                        || (ch == '\x1b' && chars.next_if_eq(&'\\').is_some())
                    {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    let value = plain.trim().to_owned();
    Ok((value, clipped))
}

pub(super) fn available(id: &str) -> bool {
    matches!(
        id,
        "hardware"
            | "drivers"
            | "driver-verify"
            | "update-plan"
            | "update-history"
            | "update-keys"
            | "history"
            | "firmware"
            | "disk-info"
            | "diagnose"
            | "session-memory"
            | "session-previous"
            | "session-catalog"
            | "session-apps"
            | "game-status"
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
    let seconds = if id == "update-plan" { "200" } else { "30" };
    let mut command = Command::new("/usr/bin/timeout");
    if matches!(id, "drivers" | "session-apps") && base == Base::Arch {
        command.env("LANGUAGE", super::i18n::locale());
    }
    let mut child = command
        .args(["-k", "2", seconds])
        .args(cmd)
        .env("SYSTEMD_COLORS", "0")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // A descendant can outlive the report and retain either descriptor.
    // Wait for the direct child in parallel with both bounded readers.
    let stderr = child.stderr.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let exited = &OnceLock::new();
    let (status, out, errors) = std::thread::scope(|s| {
        let out = s.spawn(move || text(super::transaction::pipe(stdout, exited)));
        let errors = s.spawn(move || text(super::transaction::pipe(stderr, exited)));
        let status = child.wait();
        let _ = exited.set(Instant::now());
        (status, out.join(), errors.join())
    });
    let status = status?;
    let (stdout, cut) = out.map_err(|_| io::ErrorKind::Interrupted)??;
    let (err, truncated) = errors.map_err(|_| io::ErrorKind::Interrupted)??;
    let mut body = [stdout, err]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if matches!(status.code(), Some(124 | 137)) {
        body = tr("Проверка заняла больше {} секунд. Повтори попытку.").replace("{}", seconds);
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

    pub(super) fn hide(&mut self) {
        self.title.clear();
        self.report = None;
        self.reveal = false;
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pending {
            let report = match rx.try_recv() {
                Ok(data) => Some(data),
                Err(TryRecvError::Disconnected) => Some(Err(io::ErrorKind::Interrupted.into())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(report) = report {
                self.pending = None;
                if self.title.is_empty() {
                    return;
                }
                // The card grows when a background check completes.
                self.reveal = true;
                self.report = Some(report.unwrap_or_else(|e| Report {
                    body: e.to_string(),
                    failed: true,
                    clipped: false,
                }));
            } else {
                ctx.request_repaint_after(Duration::from_millis(300));
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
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
            let reveal = std::mem::take(&mut self.reveal);
            if reveal {
                heading.response.scroll_to_me(Some(egui::Align::Min));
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
                // The floating scrollbar would obscure the last characters of
                // package names when the content is narrower than the card.
                ui.spacing_mut().scroll.floating = false;
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt(("report", &self.title))
                    .auto_shrink([false, true])
                    .min_scrolled_height(138.)
                    .max_height(280.);
                if reveal {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&report.body).monospace())
                            .selectable(true)
                            .wrap(),
                    );
                });
            }
        });
        if close {
            self.hide();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firmware_output_strips_terminal_sequences() {
        let input =
            b"\x1b[32mOK\x1b[0m \x1b]8;;https://example.org\x1b\\device\x1b]8;;\x07\n\x1b[31";
        assert_eq!(text(&input[..]).unwrap(), ("OK device".into(), false));
    }
    #[test]
    fn hidden_report_is_drained_without_redisplay() {
        let (tx, rx) = channel();
        let mut panel = Panel {
            pending: Some(rx),
            title: "fwupd".into(),
            ..Default::default()
        };
        panel.hide();
        assert!(panel.busy());
        tx.send(Err(io::ErrorKind::Interrupted.into())).unwrap();
        panel.poll(&egui::Context::default());
        assert!(!panel.busy());
        assert!(panel.report.is_none());
    }
    #[test]
    fn package_trust_report_does_not_request_elevated_access() {
        assert!(available("update-keys"));
        assert_eq!(
            action("update-keys", Base::Arch),
            Some(vec!["/usr/local/bin/furros-update", "--verify-keys"])
        );
        assert!(action("update-keys", Base::Ubuntu).is_none());
        assert!(action("update-keys", Base::Unknown).is_none());
        assert!(!available("update-keys --populate"));
        assert!(!available("verify-boot"));
    }
    #[test]
    fn apps_report_is_read_only_and_arch_only() {
        assert!(available("session-apps"));
        assert_eq!(
            action("session-apps", Base::Arch),
            Some(vec!["/usr/local/bin/furros-session-report", "apps"])
        );
        assert!(action("session-apps", Base::Ubuntu).is_none());
        assert!(action("session-apps", Base::Unknown).is_none());
        assert!(!available("session-apps --share"));
    }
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
