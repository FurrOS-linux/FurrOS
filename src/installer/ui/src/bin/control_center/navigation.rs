//! Same palette and rounded controls as the installer. Icons don't rely on emoji fonts.
use super::*;
use egui::{pos2, vec2, Rect, Stroke, StrokeKind};
pub(super) fn sections(ui: &mut egui::Ui, page: &mut usize) {
    ui.spacing_mut().item_spacing.y = 6.;
    for i in [0, 4, 6, 9, 3, 1, 2, 7, 5, 8] {
        if matches!(i, 0 | 3 | 5) {
            ui.separator();
        }
        if row(ui, i, *page == i) {
            *page = i;
        }
    }
}

pub(super) fn header(ui: &mut egui::Ui, page: &mut usize, logo: Option<&egui::TextureHandle>) {
    let id = ui.make_persistent_id("sections-menu");
    let available = ui.available_width();
    let logo_width = (available * 0.30).min(128.);
    ui.horizontal(|ui| {
        if let Some(t) = logo {
            ui.image((t.id(), t.size_vec2() * (logo_width / t.size_vec2().x)));
        } else {
            ui.label(RichText::new("FurrOS").font(bold(20.)).color(PINK));
        }
        let width = ui.available_width().min(250.);
        ui.add_space(ui.available_width() - width);
        let title = tr(PAGES[*page]);
        let text = ui
            .painter()
            .layout(title.into(), bold(15.), INK, width - 48.);
        let (rect, button) = ui.allocate_exact_size(
            vec2(width, (text.size().y + 14.).max(40.)),
            egui::Sense::click(),
        );
        button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
        let button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        let active = button.hovered() || button.has_focus() || ui.memory(|m| m.is_popup_open(id));
        let p = ui.painter();
        p.rect_filled(rect, 11, if active { MAROON } else { CARD });
        for dy in [-5., 0., 5.] {
            p.hline(
                rect.left() + 12. ..=rect.left() + 28.,
                rect.center().y + dy,
                Stroke::new(2_f32, PINK),
            );
        }
        p.galley(
            rect.left_center() + vec2(38., -text.size().y / 2.),
            text,
            INK,
        );
        let height = (ui.ctx().screen_rect().bottom() - rect.bottom() - 28.).max(60.);
        egui::popup_below_widget(
            ui,
            id,
            &button,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_width(232.);
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .id_salt("menu-scroll")
                    .show(ui, |ui| {
                        sections(ui, page);
                    });
            },
        );
    });
}

fn row(ui: &mut egui::Ui, i: usize, selected: bool) -> bool {
    let title = tr(PAGES[i]);
    let width = ui.available_width() - 5.;
    let text = ui.painter().layout(
        title.into(),
        bold(15.),
        if selected { INK } else { DIM },
        width - 46.,
    );
    let (rect, r) = ui.allocate_exact_size(
        vec2(width, (text.size().y + 14.).max(39.)),
        egui::Sense::click(),
    );
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, title)
    });
    let p = ui.painter();
    let hover = r.hovered() || r.has_focus();
    p.rect_filled(
        rect,
        11,
        if selected {
            MAROON
        } else if hover {
            CARD
        } else {
            SIDE
        },
    );
    let c = if selected {
        PINK
    } else if hover {
        AQUA
    } else {
        DIM
    };
    let origin = rect.left_center() + vec2(21., 0.);
    icon(p, origin, i, c);
    p.galley(
        rect.left_center() + vec2(41., -text.size().y / 2.),
        text,
        INK,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub(super) fn icon(p: &egui::Painter, origin: egui::Pos2, i: usize, c: egui::Color32) {
    let point = |x: f32, y: f32| pos2(origin.x + x, origin.y + y);
    let s = Stroke::new(1.7_f32, c);
    let line = |x, y, u, v| {
        p.line_segment([point(x, y), point(u, v)], s);
    };
    let circle = |x, y, d| {
        p.circle_stroke(point(x, y), d, s);
    };
    let square = |x, y, w, h| {
        p.rect_stroke(
            Rect::from_center_size(point(x, y), vec2(w, h)),
            2,
            s,
            StrokeKind::Middle,
        );
    };
    match i {
        0 => {
            square(0., -2., 17., 12.);
            line(0., 4., 0., 8.);
            line(-5., 8., 5., 8.);
        }
        1 => {
            line(0., -8., 0., 4.);
            line(-5., -1., 0., 4.);
            line(5., -1., 0., 4.);
            line(-8., 7., 8., 7.);
        }
        2 => {
            square(0., 0., 12., 12.);
            square(0., 0., 5., 5.);
            for k in [-3., 3.] {
                for side in [-1., 1.] {
                    line(k, 6. * side, k, 9. * side);
                    line(6. * side, k, 9. * side, k);
                }
            }
        }
        3 => {
            for x in [-5., 5.] {
                for y in [-5., 5.] {
                    square(x, y, 7., 7.);
                }
            }
        }
        4 => {
            square(0., 0., 18., 15.);
            line(-9., -3., 9., -3.);
            line(-3., -3., -3., 7.);
        }
        5 => {
            circle(0., 1., 7.);
            p.rect_filled(
                Rect::from_center_size(point(0., -6.), vec2(6., 5.)),
                1,
                SIDE,
            );
            line(0., -9., 0., 0.);
        }
        6 => {
            square(0., 0., 18., 15.);
            circle(-4., -3., 1.4);
            line(-8., 6., -1., 0.);
            line(-1., 0., 2., 3.);
            line(2., 3., 5., 0.);
            line(5., 0., 9., 4.);
        }
        7 => {
            line(-9., 2., -5., 2.);
            line(-5., 2., -2., -7.);
            line(-2., -7., 2., 7.);
            line(2., 7., 5., -2.);
            line(5., -2., 9., -2.);
        }
        8 => {
            circle(0., 0., 8.);
            line(0., -5., 0., 0.);
            line(0., 0., 4., 3.);
        }
        _ => {
            for (x, y) in [(-7., -2.), (-3., -6.), (3., -6.), (7., -2.)] {
                p.circle_filled(point(x, y), 2.1, c);
            }
            p.circle_filled(point(0., 4.), 5., c);
        }
    }
}

#[test]
fn compact_navigation_fits_all_sections() {
    let ctx = egui::Context::default();
    design::style(&ctx);
    let logo = ctx.load_texture(
        "test-lockup",
        egui::ColorImage::new([90, 30], egui::Color32::WHITE),
        Default::default(),
    );
    for width in [320., 480., 829.] {
        for mut page in 0..PAGES.len() {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 240.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.inner_margin(12))
                        .show(ctx, |ui| {
                            let available = ui.available_width();
                            header(ui, &mut page, Some(&logo));
                            assert!(ui.min_rect().width() <= available + 1.);
                            assert!(ui.available_height() >= 140.);
                        });
                },
            );
        }
    }
}
