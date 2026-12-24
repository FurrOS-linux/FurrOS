//! Same palette and rounded controls as the installer. Icons don't rely on emoji fonts.
use super::*;
use egui::{pos2, vec2, Rect, Stroke, StrokeKind};
pub(super) fn row(ui: &mut egui::Ui, i: usize, selected: bool) -> bool {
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
