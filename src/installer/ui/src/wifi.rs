//! Wi-Fi stays inside the wizard. NetworkManager I/O runs off the GUI thread.
use super::*;
use network::Network;
use std::sync::mpsc::{channel, TryRecvError};
mod network;

enum ResultEvent {
    Scanned(Result<Vec<Network>, &'static str>),
    Connected(Result<(), &'static str>),
}

#[derive(Default)]
pub(super) struct Panel {
    networks: Vec<Network>,
    selected: Option<Network>,
    key: String,
    reveal: bool,
    focus: bool,
    pending: Option<Receiver<ResultEvent>>,
    problem: Option<&'static str>,
    connected: Option<String>,
}

impl Panel {
    pub fn open(ctx: &egui::Context) -> Self {
        let mut panel = Self::default();
        panel.scan(ctx, false);
        panel
    }

    fn start(&mut self, ctx: &egui::Context, job: impl FnOnce() -> ResultEvent + Send + 'static) {
        let (tx, rx) = channel();
        let wake = ctx.clone();
        self.pending = Some(rx);
        self.problem = None;
        self.connected = None;
        std::thread::spawn(move || {
            let _ = tx.send(job());
            wake.request_repaint();
        });
    }

    fn scan(&mut self, ctx: &egui::Context, enable: bool) {
        self.reset();
        self.networks.clear();
        self.start(ctx, move || ResultEvent::Scanned(network::scan(enable)));
    }

    fn reset(&mut self) {
        self.selected = None;
        self.focus = false;
        self.key = String::new();
        self.reveal = false;
        self.problem = None;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
                return;
            }
            Err(_) => self.problem = Some("Не удалось запустить утилиту. Повтори проверку."),
            Ok(ResultEvent::Scanned(Err(e)) | ResultEvent::Connected(Err(e))) => {
                self.problem = Some(e);
                self.focus = true;
            }
            Ok(ResultEvent::Scanned(Ok(aps))) => self.networks = aps,
            Ok(ResultEvent::Connected(Ok(()))) => {
                if let Some(selected) = self.selected.take() {
                    self.connected = Some(selected.ssid.clone());
                    for ap in &mut self.networks {
                        ap.active = ap.ssid == selected.ssid && ap.security == selected.security;
                    }
                    self.networks.sort_by_key(|ap| !ap.active);
                }
            }
        }
        self.pending = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, l: &str) -> bool {
        self.poll(ctx);
        let busy = self.pending.is_some();
        let connecting = busy && self.selected.is_some();
        let mut close = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG).inner_margin(24))
            .show(ctx, |ui| {
                let width = ui.available_width().min(680.);
                let top = (ui.available_height() * 0.06).min(42.);
                ui.add_space(top);
                ui.vertical_centered(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 12.;
                            ui.horizontal_wrapped(|ui| {
                                ui.label(Text::new("Wi-Fi").font(bold(31.)).color(INK));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        close = ui
                                            .add_enabled(
                                                !connecting,
                                                egui::Button::new(tr(l, "К установке"))
                                                    .min_size(egui::vec2(126., 36.)),
                                            )
                                            .clicked();
                                    },
                                );
                            });
                            if let Some(name) = &self.connected {
                                ui.label(
                                    Text::new(format!("{} · {name}", tr(l, "Подключено")))
                                        .color(AQUA)
                                        .font(bold(18.)),
                                );
                            }
                            if let Some(problem) = self.problem {
                                ui.colored_label(WARN, tr(l, problem));
                            }
                            if busy {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spinner();
                                    ui.label(tr(
                                        l,
                                        if connecting {
                                            "Подключаюсь…"
                                        } else {
                                            "Ищу сети…"
                                        },
                                    ));
                                    if let Some(ap) = &self.selected {
                                        ui.strong(&ap.ssid);
                                    }
                                });
                            } else if let Some(ap) = self.selected.clone() {
                                self.credentials(ui, l, ap);
                            } else {
                                self.list(ui, l);
                            }
                        },
                    );
                });
            });
        if !connecting
            && (ctx.input(|i| i.viewport().close_requested())
                || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            if self.selected.is_some() {
                self.reset();
            } else {
                close = true;
            }
        }
        close
    }

    fn credentials(&mut self, ui: &mut egui::Ui, l: &str, ap: Network) {
        let mut submit = false;
        egui::Frame::NONE
            .fill(SURFACE)
            .corner_radius(14)
            .inner_margin(18)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    bars(ui, ap.signal, AQUA);
                    ui.label(Text::new(&ap.ssid).font(bold(21.)));
                    ui.colored_label(DIM, security(l, &ap));
                });
                if ap.needs_key() {
                    ui.label(Text::new(tr(l, "Пароль сети")).font(bold(15.)).color(DIM));
                    let password = ui.add(
                        egui::TextEdit::singleline(&mut self.key)
                            .id_salt(("network-key", &ap.ssid, &ap.security))
                            .password(!self.reveal)
                            .margin(egui::Margin::symmetric(10, 9))
                            .desired_width(f32::INFINITY)
                            .hint_text(tr(l, "Пароль сети")),
                    );
                    if std::mem::take(&mut self.focus) {
                        password.request_focus();
                    }
                    submit = password.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.checkbox(&mut self.reveal, tr(l, "Показать пароль"));
                    if !self.key.is_empty() && !ap.accepts(&self.key) {
                        ui.colored_label(WARN, tr(l, "Проверь длину пароля Wi-Fi."));
                    }
                } else if ap.method().is_none() {
                    ui.colored_label(
                        WARN,
                        tr(
                            l,
                            "Для этой сети используй значок сети на системной панели.",
                        ),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr(l, "Другие сети")).clicked() {
                        self.reset();
                        return;
                    }
                    let connect = egui::Button::new(
                        Text::new(tr(l, "Подключиться")).font(bold(16.)).color(SIDE),
                    )
                    .min_size(egui::vec2(140., 38.))
                    .fill(AQUA);
                    if (ui.add_enabled(ap.accepts(&self.key), connect).clicked() || submit)
                        && ap.accepts(&self.key)
                    {
                        let key = std::mem::take(&mut self.key);
                        self.reveal = false;
                        self.start(ui.ctx(), move || {
                            ResultEvent::Connected(network::connect(&ap, &key))
                        });
                    }
                });
            });
    }

    fn list(&mut self, ui: &mut egui::Ui, l: &str) {
        let enable = self.problem == Some(network::OFF);
        ui.horizontal_wrapped(|ui| {
            if !self.networks.is_empty() {
                ui.label(Text::new(tr(l, "Доступные сети")).font(bold(18.)));
            } else if self.problem.is_none() {
                ui.label(tr(l, "Пока нет доступных сетей."));
            }
            if ui
                .button(tr(
                    l,
                    if enable {
                        "Включить Wi-Fi"
                    } else {
                        "Обновить список"
                    },
                ))
                .clicked()
            {
                self.scan(ui.ctx(), enable);
            }
        });
        ui.colored_label(
            DIM,
            tr(
                l,
                "Для скрытых и корпоративных сетей открой значок сети на системной панели.",
            ),
        );
        egui::ScrollArea::vertical()
            .id_salt("networks")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                for (i, ap) in self.networks.iter().enumerate() {
                    let color = if ap.active { AQUA } else { INK };
                    let response = ui
                        .push_id(i, |ui| {
                            egui::Frame::NONE
                                .fill(if ap.active { CARD } else { SURFACE })
                                .inner_margin(14)
                                .corner_radius(12)
                                .stroke(egui::Stroke::new(
                                    1.5_f32,
                                    if ap.active { AQUA } else { CARD },
                                ))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.style_mut().interaction.selectable_labels = false;
                                    ui.horizontal_wrapped(|ui| {
                                        bars(ui, ap.signal, color);
                                        ui.label(Text::new(&ap.ssid).font(bold(17.)).color(color));
                                        ui.colored_label(
                                            DIM,
                                            format!("{} · {}%", security(l, ap), ap.signal),
                                        );
                                        if ap.active {
                                            ui.colored_label(AQUA, tr(l, "Подключено"));
                                        } else {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let (icon, _) = ui.allocate_exact_size(
                                                        egui::vec2(20., 20.),
                                                        egui::Sense::hover(),
                                                    );
                                                    let c = icon.center();
                                                    ui.painter().add(egui::Shape::line(
                                                        vec![
                                                            c + egui::vec2(-3., -6.),
                                                            c + egui::vec2(3., 0.),
                                                            c + egui::vec2(-3., 6.),
                                                        ],
                                                        egui::Stroke::new(2.1_f32, PINK),
                                                    ));
                                                },
                                            );
                                        }
                                    });
                                })
                                .response
                                .interact(if ap.active {
                                    egui::Sense::hover()
                                } else {
                                    egui::Sense::click()
                                })
                        })
                        .inner;
                    if !ap.active
                        && response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        self.selected = Some(ap.clone());
                        self.focus = true;
                        self.problem = None;
                        self.connected = None;
                    }
                }
            });
    }
}

fn security<'a>(l: &str, ap: &'a Network) -> &'a str {
    if ap.method() == Some("none") {
        tr(l, "Открытая сеть")
    } else {
        &ap.security
    }
}

fn bars(ui: &mut egui::Ui, signal: u8, color: Color) {
    let (area, _) = ui.allocate_exact_size(egui::vec2(25., 20.), egui::Sense::hover());
    for i in 0..4 {
        let h = (i + 1) as f32 * 4.5;
        let start = egui::pos2(area.left() + 6. * i as f32, area.bottom() - h);
        ui.painter().rect_filled(
            egui::Rect::from_min_size(start, egui::vec2(4., h)),
            1.,
            if signal > i * 25 { color } else { FREE_BAR },
        );
    }
}
const FREE_BAR: Color = Color::from_rgb(90, 66, 79);
