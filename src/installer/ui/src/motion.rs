//! Visual feedback only. The original egui responses still drive every action.
use super::{egui, Color, INK};
use egui::{emath::easing::quadratic_out, pos2, Pos2, Rect, Response, Ui};

const FADE: f64 = 0.180;
const RIPPLE: f64 = 0.200;

#[derive(Default)]
pub struct PageFade {
    page: Option<usize>,
    started: Option<f64>,
}

impl PageFade {
    fn opacity(&mut self, page: usize, now: f64, enabled: bool) -> f32 {
        if self.page.replace(page).is_some_and(|last| last != page) {
            self.started = Some(now);
        }
        if let Some(start) = self.started {
            let t = (now - start) / FADE;
            if enabled && (0.0..1.0).contains(&t) {
                return quadratic_out(t as f32);
            }
            self.started = None;
        }
        1.
    }

    pub fn apply(&mut self, ui: &mut Ui, page: usize, capture: bool) {
        let opacity = self.opacity(
            page,
            ui.input(|i| i.time),
            !capture && ui.style().animation_time > 0.,
        );
        if opacity < 1. {
            ui.multiply_opacity(opacity);
            ui.ctx().request_repaint();
        }
    }
}

pub trait Ripple {
    fn ripple(self, ui: &Ui) -> Self;
    fn card_ripple(self, ui: &Ui) -> Self;
}

impl Ripple for Response {
    fn card_ripple(self, ui: &Ui) -> Self {
        paint(ui, &self, self.rect.shrink(3.), 13., INK);
        self
    }

    fn ripple(self, ui: &Ui) -> Self {
        let radius = ui.style().interact(&self).corner_radius.nw as f32;
        paint(ui, &self, self.rect.shrink(1.), radius, INK);
        self
    }
}

// A rectangular scissor alone leaks into the rounded corners. Sample the
// intersection of the disk and the rounded button along vertical chords.
fn wave_outline(bounds: Rect, corner: f32, origin: Pos2, radius: f32) -> Vec<Pos2> {
    let left = bounds.left().max(origin.x - radius);
    let right = bounds.right().min(origin.x + radius);
    let r = corner.min(bounds.width() * 0.5).min(bounds.height() * 0.5);
    let mut points = Vec::with_capacity(66);
    for i in 0..=32 {
        let u = (1. - (std::f32::consts::PI * i as f32 / 32.).cos()) * 0.5;
        let x = egui::lerp(left..=right, u);
        let dx = (r - (x - bounds.left()).min(bounds.right() - x)).max(0.);
        let inset = r - (r * r - dx * dx).max(0.).sqrt();
        let dy = (radius * radius - (x - origin.x).powi(2)).max(0.).sqrt();
        let top = (bounds.top() + inset).max(origin.y - dy);
        let bottom = (bounds.bottom() - inset).min(origin.y + dy);
        if top < bottom {
            points.push(pos2(x, top));
            points.push(pos2(x, bottom));
        }
    }
    let top = points.iter().step_by(2);
    let bottom = points.iter().skip(1).step_by(2).rev();
    top.chain(bottom).copied().collect()
}

pub fn paint(ui: &Ui, response: &Response, bounds: Rect, corner: f32, ink: Color) {
    if !response.enabled()
        || ui.style().animation_time <= 0.
        || !bounds.is_positive()
        || !ui.is_rect_visible(bounds)
    {
        return;
    }
    let id = response.id.with("press-wave");
    let (now, pressed) = ui.input(|i| (i.time, i.pointer.primary_pressed()));
    let keyboard = response.clicked() && !response.clicked_by(egui::PointerButton::Primary);
    let wave =
        if keyboard || pressed && (response.is_pointer_button_down_on() || response.clicked()) {
            let origin = if keyboard {
                bounds.center()
            } else {
                bounds.clamp(response.interact_pointer_pos().unwrap_or(bounds.center()))
            };
            let wave = (now, origin - bounds.min);
            ui.data_mut(|d| d.insert_temp(id, wave));
            wave
        } else if let Some(wave) = ui.data(|d| d.get_temp::<(f64, egui::Vec2)>(id)) {
            wave
        } else {
            return;
        };
    let t = ((now - wave.0) / RIPPLE) as f32;
    if !(0.0..1.0).contains(&t) {
        ui.data_mut(|d| d.remove::<(f64, egui::Vec2)>(id));
        return;
    }
    let origin = bounds.clamp(bounds.min + wave.1);
    let far = (bounds.max - origin).max(origin - bounds.min).length();
    let radius = far * quadratic_out(t);
    let points = wave_outline(bounds, corner, origin, radius);
    if points.len() >= 4 {
        ui.painter()
            .with_clip_rect(bounds)
            .add(egui::Shape::convex_polygon(
                points,
                ink.gamma_multiply(0.24 * (1. - t)),
                egui::Stroke::NONE,
            ));
    }
    ui.ctx().request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_changed_page_fades_and_rapid_back_restarts() {
        let mut fade = PageFade::default();
        assert_eq!(fade.opacity(4, 0., true), 1.);
        assert_eq!(fade.opacity(5, 1., true), 0.);
        assert!((0.5..1.).contains(&fade.opacity(5, 1.09, true)));
        assert_eq!(fade.opacity(4, 1.1, true), 0.);
        assert_eq!(fade.opacity(4, 1.29, true), 1.);
        assert_eq!(fade.opacity(9, 2., false), 1.);
        assert_eq!(fade.opacity(9, 2.01, true), 1.);
    }

    #[test]
    fn primary_press_paints_then_expires_without_changing_clicks() {
        for (enabled, animate) in [(true, true), (false, true), (true, false)] {
            let ctx = egui::Context::default();
            crate::skin::style(&ctx);
            ctx.style_mut(|s| s.animation_time = if animate { 0.1 } else { 0. });
            let pos = pos2(31., 27.);
            let mut clicks = 0;
            for (time, down) in [
                (0., None),
                (0.02, Some(true)),
                (0.08, None),
                (0.1, Some(false)),
                (0.25, None),
            ] {
                let mut input = egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                };
                input.events.push(egui::Event::PointerMoved(pos));
                if let Some(pressed) = down {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    });
                }
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if crate::classic::button(ui, "Test", 180., crate::AQUA, enabled) {
                            clicks += 1;
                        }
                    });
                });
                let has_wave = output.shapes.iter().any(
                    |s| matches!(&s.shape, egui::Shape::Path(p) if p.closed && p.points.len() > 8),
                );
                assert_eq!(
                    has_wave,
                    enabled && animate && (0.03..0.22).contains(&time),
                    "time {time}"
                );
            }
            assert_eq!(clicks, usize::from(enabled));
        }
    }

    #[test]
    fn waves_stay_inside_rounded_corners() {
        let rect = Rect::from_min_size(pos2(10., 20.), egui::vec2(150., 46.));
        for origin in [rect.min, rect.center(), rect.right_bottom()] {
            for radius in [10., 50., 180.] {
                let pts = wave_outline(rect, 12., origin, radius);
                assert!(pts.len() >= 4);
                for p in pts {
                    assert!(rect.contains(p));
                    assert!(p.distance(origin) <= radius + 0.01);
                    assert!(p.distance(rect.shrink(12.).clamp(p)) <= 12.01);
                }
            }
        }
    }
}
