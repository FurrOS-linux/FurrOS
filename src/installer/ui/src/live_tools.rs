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
                let button = if tool == Tool::Network && self.page == 2 && !self.inventory.network {
                    egui::Button::new(Text::new(tr(l, text)).font(classic::bold(15.)).color(SIDE))
                        .min_size(egui::vec2(156., 36.))
                        .fill(AQUA)
                } else {
                    egui::Button::new(tr(l, text))
                };
                if ui
                    .add_enabled(!busy, button)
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
            if tool == Tool::Network {
                self.wifi = Some(wifi::Panel::open(ui.ctx()));
                return;
            }
            self.f.clear_disk();
            self.inventory.disks.clear();
            let (tx, rx) = channel();
            self.tool = Some(rx);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let status = Command::new("/usr/bin/sudo")
                    .args([
                        "-n",
                        "--preserve-env=DISPLAY,XAUTHORITY",
                        "/usr/bin/gparted",
                    ])
                    .status();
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
        if let Some(panel) = &mut self.wifi {
            if !panel.show(ctx, &self.f.lang) {
                return true;
            }
            self.wifi = None;
            self.after_tool(ctx);
            // Do not let a click or Escape reach the page beneath this panel.
            ctx.request_repaint();
            return true;
        }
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
                self.after_tool(ctx);
                false
            }
        }
    }

    fn after_tool(&mut self, ctx: &egui::Context) {
        // Never start a disk scan in the middle of a transaction.
        match self.page {
            10 => (),
            5 | 6 | 9 => self.recheck = Some(process::recheck(ctx.clone())),
            _ => self.scan = Some(process::scan(ctx.clone(), self.dry)),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_network_during_a_retry_does_not_read_the_active_disk() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.page = 10;
        wizard.scan = None;
        wizard.after_tool(&ctx);
        assert!(wizard.scan.is_none() && wizard.recheck.is_none());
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
