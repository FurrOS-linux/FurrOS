use super::*;
pub use crate::skin::{bold, normal, MAROON, SURFACE};
use egui::{pos2, vec2, Align2, FontFamily, FontId, Rect, Stroke, StrokeKind};
const LOCKED: Color = Color::from_rgb(170, 142, 154);
const INTRO:&str="Добро пожаловать в <b style='color:#7FF0F0'>FurrOS</b>, пушистый дистрибутив на основе Arch Linux. За пару минут мы вместе настроим систему под тебя: выберем рабочий стол, программы, обои и создадим твой аккаунт.";

pub fn panel(ui: &egui::Ui, rect: Rect, bg: Color, edge: Color, rad: u8, shadow: bool) {
    let p = ui.painter();
    if shadow {
        p.rect_filled(rect.translate(vec2(4., 4.)), rad, SIDE);
    }
    p.rect(rect, rad, bg, Stroke::new(3_f32, edge), StrokeKind::Inside);
}
pub fn button(ui: &mut egui::Ui, label: &str, w: f32, color: Color, enabled: bool) -> bool {
    let h = if ui.ctx().screen_rect().height() < 690. {
        42.
    } else {
        50.
    };
    let (r, response) = ui.allocate_exact_size(
        vec2(w, h),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let mut fill = if enabled {
        color
    } else if color == AQUA {
        Color::from_rgb(62, 90, 92)
    } else {
        SURFACE
    };
    if enabled && response.hovered() {
        fill = fill.gamma_multiply(1.13);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fg = if !enabled {
        Color::from_rgb(201, 188, 192)
    } else if color == AQUA || color == BAD {
        SIDE
    } else {
        INK
    };
    let rect = if enabled && response.is_pointer_button_down_on() {
        r.translate(vec2(2., 2.))
    } else {
        r
    };
    panel(
        ui,
        rect,
        fill,
        if response.has_focus() { PINK } else { SIDE },
        14,
        true,
    );
    if enabled {
        motion::paint(ui, &response, rect.shrink(3.), 11., fg);
    }
    let label = ui.painter().layout(label.into(), bold(15.), fg, w - 12.);
    ui.painter()
        .galley(rect.center() - label.size() * 0.5, label, fg);
    enabled && response.clicked()
}
impl Wizard {
    // Keep completion status outside the journal's scroll area. Its artwork is
    // bounded by height as well as width, even on a short laptop display.
    fn finish_banner(&mut self, ui: &mut egui::Ui, lang: &str, compact: bool) {
        let portrait = if compact {
            102.
        } else {
            (ui.ctx().screen_rect().height() * 0.23).clamp(150., 230.)
        };
        egui::Frame::NONE
            .fill(SURFACE)
            .corner_radius(16)
            .inner_margin(egui::Margin::symmetric(if compact { 14 } else { 22 }, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - portrait - ui.spacing().item_spacing.x;
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = if compact { 4. } else { 8. };
                        ui.label(
                            Text::new(tr(lang, s(&cat()["titles"][11])))
                                .font(FontId::new(
                                    if compact { 25. } else { 32. },
                                    FontFamily::Name("Black".into()),
                                ))
                                .color(AQUA),
                        );
                        if self.dry {
                            ui.colored_label(WARN, tr(lang, "Проверочный режим"));
                        } else {
                            ui.label(
                                Text::new(tr(lang, "Перезагрузи компьютер, чтобы войти в FurrOS."))
                                    .font(bold(if compact { 15. } else { 18. })),
                            );
                            ui.colored_label(
                                DIM,
                                tr(lang, "Если загружался с флешки, вынь её при перезагрузке."),
                            );
                            if !compact && self.f.academy && self.f.desktop != "console" {
                                ui.colored_label(
                                    DIM,
                                    tr(lang, "При первом входе откроется «Школа Лапы»."),
                                );
                            }
                        }
                    });
                    let rect = ui
                        .allocate_exact_size(vec2(portrait, portrait), egui::Sense::hover())
                        .0;
                    self.fit_image(ui, "mascot/yuki-small.png", rect);
                });
            });
        let windows_remains =
            self.inventory.disks.iter().any(|d| {
                d["windows"] == true && (self.f.mode != "whole" || d["path"] != self.f.disk)
            });
        if !self.dry && self.uefi && windows_remains {
            ui.colored_label(DIM, tr(lang, "Если после перезагрузки откроется Windows, войди в UEFI и поставь запись FurrOS или FurrBoot первой в порядке загрузки."));
        }
    }

    fn finish_actions(&self, ctx: &egui::Context, lang: &str, compact: bool) {
        let ready = !self.report.busy() && self.job.is_none();
        let can_reboot = !self.dry && self.error.is_empty();
        egui::TopBottomPanel::bottom("finish-actions")
            .show_separator_line(false)
            .exact_height(if compact { 67. } else { 86. })
            .frame(
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(if compact { 20 } else { 34 }, 8)),
            )
            .show(ctx, |ui| {
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.min_rect().top(),
                    Stroke::new(1_f32, CARD),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if can_reboot && button(ui, tr(lang, "Перезагрузить"), 190., AQUA, ready)
                    {
                        let _ = std::process::Command::new("systemctl")
                            .arg("reboot")
                            .spawn();
                    }
                    if button(
                        ui,
                        tr(lang, "Выйти"),
                        125.,
                        if can_reboot { CARD } else { AQUA },
                        ready,
                    ) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
    }

    pub(super) fn navigation_tip(&self) -> &'static str {
        match self.page {
            2 if !self.dry => {
                "Красный пункт останавливает установку, жёлтый предупреждает. Сеть можно выбрать здесь кнопкой «Подключить Wi-Fi»."
            }
            4 if self.inventory.no_efi_vars => {
                "Чтобы сохранить другие системы, выйди из установки. Попробуй загрузить Live без параметра efi=noruntime."
            }
            4 if self.f.disk_row(&self.inventory.disks).is_some_and(|d| !large_enough(d)) => {
                DISK_TOO_SMALL
            }
            4 if !self.uefi => {
                "Чтобы сохранить данные на этом диске, выбери другой диск или выйди из установки."
            }
            4 if self.f.mode == "manual" => {
                "EFI сохраняет свои файлы. Под FurrOS выбирай только раздел, данные на котором можно удалить."
            }
            4 if self.f.mode == "alongside" => {
                "Проверь размер FurrOS и место, которое останется для Windows. Изменения начнутся после подтверждения."
            }
            5 if self.f.offline && !ubuntu() => {
                "Без сети доступен Xfce. Для других рабочих столов подключись к интернету и отключи автономную установку."
            }
            5 if self.f.prefer_xfce(self.inventory.ram) => {
                "Для слабого ПК подойдёт Xfce. Если хочешь другой рабочий стол, выбери его здесь."
            }
            _ => s(&cat()["tip"][self.page]),
        }
    }

    pub fn shell(&mut self, ctx: &egui::Context) {
        let page = self.page;
        let mut go_back = None;
        let mut go_next = false;
        let lang = self.f.lang.clone();
        let l = lang.as_str();
        let size = ctx.screen_rect().size();
        let compact = size.x < 1020. || size.y < 690.;
        let side = if compact { 182. } else { 250. };
        let left = if compact { 16 } else { 36 };
        egui::SidePanel::left("steps")
            .resizable(false)
            .exact_width(side)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(SIDE).inner_margin(16))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let x = side - 3.;
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(x, 0.), vec2(3., size.y)),
                    0,
                    MAROON,
                );
                ui.add_space(if compact { 1. } else { 8. });
                self.picture(ui, "furros-lockup.png", if compact { 142. } else { 200. });
                let top = if compact { 75. } else { 111. };
                let dy = ((size.y - top - 64.) / 10.).min(if compact { 43. } else { 46. });
                for (i, key) in rows(&cat()["pages"]).iter().take(10).enumerate() {
                    let r = Rect::from_min_size(
                        pos2(16., top + i as f32 * dy),
                        vec2(side - 32., dy - 6.),
                    );
                    let done = i < page && page < 10;
                    let active = i == page;
                    let response = ui.interact(
                        r,
                        ui.id().with(i),
                        if done {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    if done && response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if active || done && response.hovered() {
                        ui.painter()
                            .rect_filled(r, 10, if active { MAROON } else { SURFACE });
                    }
                    let label = format!("{:>2}.  {}", i + 1, tr(l, s(key)));
                    ui.painter().text(
                        pos2(r.left() + 12., r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        bold(14.),
                        if active {
                            INK
                        } else if done {
                            AQUA
                        } else {
                            LOCKED
                        },
                    );
                    if done && response.clicked() {
                        go_back = Some(i);
                    }
                }
                ui.painter().text(
                    rect.left_bottom(),
                    Align2::LEFT_BOTTOM,
                    format!(
                        "FurrOS {}\n{}",
                        self.version,
                        if crate::ubuntu() {
                            "Ubuntu LTS"
                        } else {
                            tr(l, "на основе Arch Linux")
                        }
                    ),
                    normal(13.),
                    DIM,
                );
            });
        if page < 10 {
            let margin = egui::Margin {
                left,
                right: 30,
                top: 8,
                bottom: 20,
            };
            let painter = ctx.layer_painter(egui::LayerId::background());
            let gap = if compact { 8. } else { 14. };
            let mood = s(&cat()["mood"][page]);
            let next = if page == 0 {
                "Поехали!"
            } else if page == 9 {
                "Установить FurrOS"
            } else {
                "Далее"
            };
            let next = tr(l, next);
            let width = |text: &str| {
                painter.layout_no_wrap(text.into(), bold(15.), INK).size().x
                    + if compact { 26. } else { 50. }
            };
            let nw = width(next);
            let bw = width(tr(l, "Назад"));
            let image_width = if compact { 46. } else { 84. };
            let tip = tr(l, self.navigation_tip());
            let pad = if compact { 10. } else { 20. };
            let tip_w =
                (ctx.available_rect().width() - margin.sum().x - image_width - nw - bw - gap * 3.)
                    .max(40.);
            let galley = painter.layout(
                tip.into(),
                normal(if compact { 12. } else { 14. }),
                INK,
                tip_w - pad * 2.,
            );
            // At small scales longer translations may wrap to four or five lines.
            // Measure them before allocating the footer so the content scrolls above it.
            let h = (galley.size().y.ceil() + 18.).max(if compact { 68. } else { 84. });
            egui::TopBottomPanel::bottom("nav")
                .show_separator_line(false)
                .exact_height(h + margin.sum().y)
                .frame(egui::Frame::NONE.fill(BG).inner_margin(margin))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let image_rect = ui
                                .allocate_exact_size(vec2(image_width, h), egui::Sense::hover())
                                .0;
                            self.fit_image(ui, &format!("lapa/lapa-{mood}-small.png"), image_rect);
                            let r = ui
                                .allocate_exact_size(vec2(tip_w, h), egui::Sense::hover())
                                .0;
                            panel(ui, r, SURFACE, SIDE, 16, false);
                            let y = r.center().y - galley.size().y * 0.5;
                            ui.painter().with_clip_rect(r.shrink(5.)).galley(
                                pos2(r.left() + pad, y),
                                galley,
                                INK,
                            );
                            ui.interact(r, ui.id().with("hint"), egui::Sense::hover())
                                .on_hover_text(tip);
                            if button(ui, tr(l, "Назад"), bw, CARD, page > 0) {
                                go_back = page.checked_sub(1);
                            }
                            if button(
                                ui,
                                next,
                                nw,
                                if page == 9 { BAD } else { AQUA },
                                self.valid(),
                            ) {
                                go_next = true;
                            }
                        },
                    );
                });
        } else if page == 11 {
            self.finish_actions(ctx, l, compact);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG).inner_margin(egui::Margin {
                left,
                right: 30,
                top: if compact { 12 } else { 26 },
                bottom: 3,
            }))
            .show(ctx, |ui| {
                self.page_fade.apply(ui, page, self.capture.is_some());
                if page == 11 && self.error.is_empty() {
                    self.finish_banner(ui, l, compact);
                } else {
                    let key = if page == 11 {
                        "Установка остановлена"
                    } else {
                        s(&cat()["titles"][page])
                    };
                    ui.label(Text::new(tr(l, key)).font(FontId::new(
                        if compact { 24. } else { 30. },
                        FontFamily::Name("Black".into()),
                    )));
                }
                let sub = if page == 10 && self.question.is_some() {
                    tr(l, "Чтобы продолжить, выбери действие.")
                } else {
                    tr(l, s(&cat()["subtitle"][page]))
                };
                if !sub.is_empty() {
                    ui.colored_label(DIM, sub);
                }
                if self.dry && self.capture.is_none() && !(page == 11 && self.error.is_empty()) {
                    ui.colored_label(WARN, tr(l, "Проверочный режим"));
                }
                ui.visuals_mut().widgets.inactive.bg_fill = MAROON;
                if page == 1 {
                    // Keep the opt-in below the scrollable agreement. Measure the actual
                    // translation before the first frame and on every change of scale.
                    let label = tr(l, "Я прочитал(а) и принимаю условия использования");
                    let margin = egui::Margin {
                        left: 4,
                        right: 16,
                        top: 8,
                        bottom: 3,
                    };
                    let spacing = ui.spacing();
                    let width = ui.available_width()
                        - margin.sum().x
                        - spacing.icon_width
                        - spacing.icon_spacing;
                    let text = egui::WidgetText::from(label).into_galley(
                        ui,
                        Some(egui::TextWrapMode::Wrap),
                        width.max(1.),
                        egui::TextStyle::Button,
                    );
                    let height = text
                        .size()
                        .y
                        .ceil()
                        .max(spacing.interact_size.y)
                        .max(spacing.icon_width);
                    egui::TopBottomPanel::bottom("terms-acceptance")
                        .resizable(false)
                        .show_separator_line(false)
                        .exact_height(height + margin.sum().y)
                        .frame(egui::Frame::NONE.fill(BG).inner_margin(margin))
                        .show_inside(ui, |ui| {
                            ui.visuals_mut().widgets.inactive.bg_fill = CARD;
                            ui.checkbox(&mut self.f.accepted, text);
                        });
                }
                let finished = page == 11 && self.error.is_empty();
                egui::ScrollArea::vertical()
                    .id_salt(page)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if finished {
                            ui.spacing_mut().item_spacing.y = if compact { 6. } else { 10. };
                        }
                        egui::Frame::NONE
                            .inner_margin(egui::Margin {
                                left: 4,
                                top: 4,
                                right: 16,
                                bottom: if page == 1 { 5 } else { 16 },
                            })
                            .show(ui, |ui| {
                                if page != 0 {
                                    ui.set_min_width(ui.available_width());
                                }
                                ui.visuals_mut().widgets.inactive.bg_fill = CARD;
                                self.body(ui);
                            });
                    });
            });
        // Draw the header, navigation and body for the same page, even on slow displays.
        if self.page == page {
            if let Some(target) = go_back {
                self.back_to(target);
            } else if go_next {
                self.advance(ctx);
            }
        }
        if self.page != page {
            ctx.request_repaint();
        }
    }
    pub fn welcome(&mut self, ui: &mut egui::Ui) {
        let lang = self.f.lang.clone();
        let l = lang.as_str();
        let available = ui.available_width();
        let left = if available < 670. {
            available
        } else {
            (available * 0.546).max(455.)
        };
        let rect = ui.available_rect_before_wrap();
        if available - left > 130. {
            let area = Rect::from_min_size(
                rect.min + vec2(left + 16., 0.),
                vec2(available - left - 16., rect.height().min(570.)),
            );
            self.fit_image(
                ui,
                "mascot/yuki-small.png",
                area.shrink2(vec2(0., ((area.height() - 430.) / 2.).max(0.))),
            );
        }
        ui.set_max_width(left);
        ui.spacing_mut().item_spacing.y = if ui.ctx().screen_rect().height() < 750. {
            8.
        } else {
            15.5
        };
        let intro = tr(l, INTRO);
        let intro = if crate::ubuntu() {
            intro.replace("Arch Linux", "Ubuntu LTS")
        } else {
            intro.to_string()
        };
        let mut text = egui::text::LayoutJob::default();
        for piece in intro
            .split(['<', '>'])
            .filter(|p| !p.starts_with("b style") && *p != "/b")
        {
            let name = piece == "FurrOS";
            text.append(
                piece,
                0.,
                egui::TextFormat::simple(
                    if name { bold(15.) } else { normal(15.) },
                    if name { AQUA } else { DIM },
                ),
            );
        }
        if self.version == "1.0-beta5" {
            ui.label(egui::RichText::new(tr(l, "ОТКРЫТЫЙ БЕТА-ТЕСТ")).font(bold(15.)).color(PINK));
        }
        ui.label(text);
        if self.recover.is_some() {
            ui.colored_label(WARN,tr(l,"Установка прервалась. Проверь существующие разделы перед повтором. Пароли и выбор диска не сохранялись."));
            if ui
                .button(tr(l, "Восстановить выбор программ и рабочего стола"))
                .ripple(ui)
                .clicked()
            {
                self.f = self.recover.take().unwrap();
                recovery::remember_language(&self.f.lang, self.dry);
                self.back_to(1);
                return;
            }
        }
        ui.label(Text::new(tr(l, "Язык установщика")).font(bold(19.)));
        ui.horizontal_wrapped(|ui| {
            let ids = ["ru", "en", "pl", "es", "de"];
            ui.spacing_mut().item_spacing.x = 8.;
            let cols = ((ui.available_width() + 8.) / 92.)
                .floor()
                .clamp(1., ids.len() as f32);
            let width = ((ui.available_width() + 8.) / cols).floor().min(120.) - 8.;
            for id in ids {
                if button(
                    ui,
                    s(&cat()["languages"][id][1]),
                    width,
                    if l == id { AQUA } else { CARD },
                    true,
                ) {
                    self.f.language(id);
                    recovery::remember_language(id, self.dry);
                }
            }
        });
        ui.label(Text::new(tr(l, "Язык системы")).font(bold(19.)));
        ui.scope(|ui| {
            ui.spacing_mut().button_padding = vec2(15., 11.);
            ui.spacing_mut().icon_width = 22.;
            let visuals = ui.visuals_mut();
            visuals.window_fill = SURFACE;
            visuals.window_stroke = Stroke::new(3_f32, SIDE);
            for style in [
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.open,
                &mut visuals.widgets.active,
            ] {
                style.weak_bg_fill = SURFACE;
                style.bg_stroke = Stroke::new(3_f32, AQUA);
                style.corner_radius = 12.into();
                style.expansion = 0.;
            }
            ui.style_mut().visuals.widgets.inactive.bg_stroke = Stroke::new(3_f32, SIDE);
            ui.style_mut().visuals.widgets.inactive.weak_bg_fill = SURFACE;
            ui.style_mut().visuals.widgets.inactive.corner_radius = 12.into();
            super::pages::choice(ui, l, &cat()["locales"], &mut self.f.locale);
        });
        let network = if self.offline_available && super::ubuntu() {
            "Без интернета можно установить Xfce или KDE Plasma. Для других рабочих столов понадобится интернет."
        } else if self.offline_available && !self.dry {
            "Без интернета можно установить Xfce. Для других рабочих столов понадобится интернет."
        } else {
            "Понадобится интернет для загрузки пакетов."
        };
        super::pages::card(ui, false, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.spacing_mut().interact_size.y = 20.;
            ui.label(
                Text::new(
                    tr(l, "<b>Что понадобится</b>")
                        .replace("<b>", "")
                        .replace("</b>", ""),
                )
                .font(bold(19.)),
            );
            for msg in [
                network,
                "От 20 ГиБ на диске, лучше 40 ГБ и больше",
                "Важные файлы с выбранного диска лучше сохранить заранее",
            ] {
                ui.horizontal_top(|ui| {
                    ui.colored_label(PINK, "•");
                    ui.add(egui::Label::new(tr(l, msg)).wrap());
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            if button(ui, tr(l, "Сначала пройти обучение"), 249., CARD, true) {
                let _ = std::process::Command::new("furros-academy").spawn();
            }
            if button(ui, tr(l, "Художники"), 138., CARD, true) {
                if cfg!(windows) {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(assets().join("artists.html"))
                        .spawn();
                } else if std::process::Command::new("/usr/lib/furros/furros-artists")
                    .arg(l)
                    .spawn()
                    .is_err()
                {
                    let _ = std::process::Command::new("xdg-open")
                        .arg(assets().join("artists.html"))
                        .spawn();
                }
            }
        });
    }
}
