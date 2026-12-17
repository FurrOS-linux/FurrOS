use super::*;
use egui::{pos2, vec2, Align2, FontFamily, FontId, Rect, Stroke, StrokeKind};
pub const SURFACE: Color = Color::from_rgb(42, 26, 34);
pub const MAROON: Color = Color::from_rgb(120, 28, 44);
const LOCKED: Color = Color::from_rgb(100, 73, 84);
const INTRO:&str="Добро пожаловать в <b style='color:#7FF0F0'>FurrOS</b>, пушистый дистрибутив на основе Arch Linux. За пару минут мы вместе настроим систему под тебя: выберем рабочий стол, программы, обои и создадим твой аккаунт.";

pub fn fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    for (name, data) in [
        ("Nunito", &include_bytes!("../resources/Nunito-400.ttf")[..]),
        (
            "ExtraBold",
            &include_bytes!("../resources/Nunito-800.ttf")[..],
        ),
        ("Black", &include_bytes!("../resources/Nunito-900.ttf")[..]),
    ] {
        defs.font_data
            .insert(name.into(), egui::FontData::from_static(data).into());
        let family = if name == "Nunito" {
            FontFamily::Proportional
        } else {
            FontFamily::Name(name.into())
        };
        let mut fallback = defs.families[&FontFamily::Proportional].clone();
        fallback.insert(0, name.into());
        defs.families.insert(family, fallback);
    }
    ctx.set_fonts(defs);
}
pub fn bold(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("ExtraBold".into()))
}
pub fn normal(px: f32) -> FontId {
    FontId::proportional(px)
}
pub fn panel(ui: &egui::Ui, rect: Rect, bg: Color, edge: Color, rad: u8, shadow: bool) {
    let p = ui.painter();
    if shadow {
        p.rect_filled(rect.translate(vec2(4., 4.)), rad, SIDE);
    }
    p.rect(rect, rad, bg, Stroke::new(3_f32, edge), StrokeKind::Inside);
}
pub fn button(ui: &mut egui::Ui, label: &str, w: f32, color: Color, enabled: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(w, 50.), egui::Sense::click());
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
    let fg = if color == AQUA {
        SIDE
    } else if enabled {
        INK
    } else {
        Color::from_rgb(122, 96, 104)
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
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, bold(15.), fg);
    enabled && response.clicked()
}
impl Wizard {
    pub fn shell(&mut self, ctx: &egui::Context) {
        let page = self.page;
        let mut go_back = false;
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
                let dy = if compact {
                    ((size.y - 135.) / 10.).min(43.)
                } else {
                    46.
                };
                for (i, key) in rows(&cat()["pages"]).iter().take(10).enumerate() {
                    let r = Rect::from_min_size(
                        pos2(16., top + i as f32 * dy),
                        vec2(side - 32., dy - 6.),
                    );
                    let response = ui.interact(r, ui.id().with(i), egui::Sense::click());
                    let done = i < page && page < 10;
                    let active = i == page;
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
                    if done && page < 10 && response.clicked() {
                        self.back_to(i);
                    }
                }
                ui.painter().text(
                    rect.left_bottom(),
                    Align2::LEFT_BOTTOM,
                    format!("FurrOS {}\n{}", self.version, if crate::ubuntu() { "Ubuntu LTS" } else { tr(l, "на основе Arch Linux") }),
                    normal(13.),
                    DIM,
                );
            });
        if page < 10 {
            egui::TopBottomPanel::bottom("nav")
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(BG).inner_margin(egui::Margin {
                    left,
                    right: 30,
                    top: 8,
                    bottom: 20,
                }))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = 14.;
                    let h = if compact { 62. } else { 84. };
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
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
                                ui.painter()
                                    .layout_no_wrap(text.into(), bold(15.), INK)
                                    .size()
                                    .x
                                    + 50.
                            };
                            let nw = width(next);
                            let bw = width(tr(l, "Назад"));
                            let image_width = if compact { 48. } else { 84. };
                            let image_rect = ui
                                .allocate_exact_size(vec2(image_width, h), egui::Sense::hover())
                                .0;
                            self.fit_image(ui, &format!("lapa/lapa-{mood}-small.png"), image_rect);
                            let tip_w = (ui.available_width() - nw - bw - 28.).max(40.);
                            let r = ui
                                .allocate_exact_size(vec2(tip_w, h), egui::Sense::hover())
                                .0;
                            panel(ui, r, SURFACE, SIDE, 16, false);
                            let tip = tr(l, s(&cat()["tip"][page]));
                            let galley = ui.painter().layout(
                                tip.into(),
                                normal(if compact { 12. } else { 14. }),
                                INK,
                                tip_w - 40.,
                            );
                            let y = (r.center().y - galley.size().y * 0.5).max(r.top() + 5.);
                            ui.painter().with_clip_rect(r.shrink(5.)).galley(
                                pos2(r.left() + 20., y),
                                galley,
                                INK,
                            );
                            ui.interact(r, ui.id().with("hint"), egui::Sense::hover())
                                .on_hover_text(tip);
                            if button(ui, tr(l, "Назад"), bw, CARD, page > 0) {
                                go_back = true;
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
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG).inner_margin(egui::Margin {
                left,
                right: 30,
                top: if compact { 12 } else { 26 },
                bottom: 3,
            }))
            .show(ctx, |ui| {
                let key = if page == 11 && !self.error.is_empty() {
                    "Установка остановлена"
                } else {
                    s(&cat()["titles"][page])
                };
                ui.label(Text::new(tr(l, key)).font(FontId::new(
                    if compact { 24. } else { 30. },
                    FontFamily::Name("Black".into()),
                )));
                let sub = tr(l, s(&cat()["subtitle"][page]));
                if !sub.is_empty() {
                    ui.colored_label(DIM, sub);
                }
                if self.dry && self.capture.is_none() {
                    ui.colored_label(WARN, tr(l, "Проверочный режим"));
                }
                ui.visuals_mut().widgets.inactive.bg_fill = MAROON;
                egui::ScrollArea::vertical()
                    .id_salt(page)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::NONE
                            .inner_margin(egui::Margin {
                                left: 4,
                                top: 4,
                                right: 16,
                                bottom: 16,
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
            if go_back {
                self.back_to(page - 1);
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
                "lapa/lapa-wave.png",
                area.shrink2(vec2(0., ((area.height() - 430.) / 2.).max(0.))),
            );
        }
        ui.set_max_width(left);
        ui.spacing_mut().item_spacing.y = 15.5;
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
        ui.label(text);
        if self.recover.is_some() {
            ui.colored_label(WARN,tr(l,"Установка прервалась. Проверь существующие разделы перед повтором. Пароли и выбор диска не сохранялись."));
            if ui.button(tr(l,"Восстановить выбор программ и рабочего стола")).clicked() {
                self.f=self.recover.take().unwrap();
                self.back_to(1);
                return;
            }
        }
        ui.label(Text::new("Язык · Language · Język · Idioma").font(bold(19.)));
        ui.horizontal_wrapped(|ui| {
            for (id, width) in [("ru", 111.), ("en", 104.), ("pl", 96.), ("es", 111.)] {
                if button(
                    ui,
                    s(&cat()["languages"][id][1]),
                    width,
                    if l == id { AQUA } else { CARD },
                    true,
                ) {
                    self.f.language(id);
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
        let network = if self.offline_available && !self.dry {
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
                } else {
                    let _ = std::process::Command::new("xdg-open")
                        .arg(assets().join("artists.html"))
                        .spawn();
                }
            }
        });
    }
}
