use super::*;
use std::process::Command;
use std::sync::mpsc::{channel, TryRecvError};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tool {
    Network,
    Partitions,
}
fn available(page: usize, dry: bool, protected: bool, manual: bool) -> Option<Tool> {
    match (page, dry, protected, manual) {
        (2 | 5 | 6 | 9 | 10, false, _, _) => Some(Tool::Network),
        (4, false, false, true) => Some(Tool::Partitions),
        _ => None,
    }
}
fn network_command(language: &str) -> Command {
    let locale = cat()["languages"][language][0]
        .as_str()
        .unwrap_or("en_US.UTF-8");
    let mut command = Command::new("/usr/bin/xfce4-terminal");
    command
        .env("LANG", locale)
        .env("LC_ALL", locale)
        .env_remove("LANGUAGE")
        .args(["--disable-server", "-x", "/usr/bin/nmtui", "connect"]);
    command
}
impl Wizard {
    pub(super) fn live_controls(&mut self, ui: &mut egui::Ui) {
        let l = &self.f.lang;
        let busy = self.scan.is_some() || self.recheck.is_some() || self.tool.is_some();
        let kind = available(
            self.page,
            self.dry,
            self.f.keep_windows,
            self.f.mode == "manual",
        );
        if self.tool_failed {
            ui.colored_label(
                Color::LIGHT_RED,
                tr(l, "Не удалось запустить утилиту. Повтори проверку."),
            );
        }
        let mut launch = None;
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            if let Some(tool) = kind {
                let text = match tool {
                    Tool::Network => "Подключить Wi-Fi",
                    Tool::Partitions => "Открыть GParted",
                };
                if ui
                    .add_enabled(!busy, egui::Button::new(tr(l, text)))
                    .ripple(ui)
                    .clicked()
                {
                    launch = Some(tool);
                }
            }
            if self.page == 4 {
                refresh = ui
                    .add_enabled(!busy, egui::Button::new(tr(l, "Обновить список дисков")))
                    .ripple(ui)
                    .clicked();
                if busy {
                    ui.spinner();
                }
            }
        });
        if let Some(tool) = launch {
            self.tool_failed = false;
            if tool == Tool::Partitions {
                self.f.clear_disk();
                self.inventory.disks.clear();
            }
            let (tx, rx) = channel();
            self.tool = Some(rx);
            let ctx = ui.ctx().clone();
            let language = self.f.lang.clone();
            std::thread::spawn(move || {
                let status = match tool {
                    Tool::Network => network_command(&language).status(),
                    Tool::Partitions => Command::new("/usr/bin/sudo")
                        .args([
                            "-n",
                            "--preserve-env=DISPLAY,XAUTHORITY",
                            "/usr/bin/gparted",
                        ])
                        .status(),
                };
                let _ = tx.send(status.is_ok_and(|s| s.success()));
                ctx.request_repaint();
            });
        } else if refresh {
            self.tool_failed = false;
            self.f.clear_disk();
            self.inventory.disks.clear();
            self.scan = Some(process::scan(ui.ctx().clone(), self.dry));
        }
    }
    pub(super) fn wait_for_tool(&mut self, ctx: &egui::Context) -> bool {
        let Some(rx) = &self.tool else { return false };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.heading(tr(
                            &self.f.lang,
                            "Закрой утилиту, чтобы повторить проверку.",
                        ));
                    });
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(350));
                true
            }
            result => {
                self.tool = None;
                self.tool_failed = !matches!(result, Ok(true));
                if self.page == 10 {
                    // The backend owns the mounted target and is waiting for retry.
                    // Never start a disk scan in the middle of a transaction.
                    return false;
                }
                if matches!(self.page, 5 | 6 | 9) {
                    self.recheck = Some(process::recheck(ctx.clone()));
                } else {
                    self.scan = Some(process::scan(ctx.clone(), self.dry));
                }
                false
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn network_tool_follows_installer_language() {
        for (language, locale) in [
            ("ru", "ru_RU.UTF-8"),
            ("en", "en_US.UTF-8"),
            ("de", "de_DE.UTF-8"),
            ("pl", "pl_PL.UTF-8"),
            ("es", "es_ES.UTF-8"),
            ("unknown", "en_US.UTF-8"),
        ] {
            let cmd = network_command(language);
            let env: std::collections::BTreeMap<_, _> = cmd.get_envs().collect();
            for key in ["LANG", "LC_ALL"] {
                assert_eq!(
                    env.get(std::ffi::OsStr::new(key)),
                    Some(&Some(std::ffi::OsStr::new(locale)))
                );
            }
            assert_eq!(env.get(std::ffi::OsStr::new("LANGUAGE")), Some(&None));
        }
    }
    #[test]
    fn protected_and_preview_modes_never_launch_a_partition_editor() {
        for page in 0..12 {
            assert_eq!(available(page, true, false, true), None);
            assert_ne!(available(page, false, true, true), Some(Tool::Partitions));
            assert_ne!(available(page, false, false, false), Some(Tool::Partitions));
        }
        assert_eq!(available(4, false, false, true), Some(Tool::Partitions));
        assert_eq!(available(2, false, true, false), Some(Tool::Network));
        for page in [5, 6, 9, 10] {
            assert_eq!(available(page, false, true, true), Some(Tool::Network));
        }
    }
}
