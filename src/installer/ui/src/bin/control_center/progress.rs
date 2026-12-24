//! Same artwork and hop as PawBar in the Windows downloader.
use super::*;
use egui::{pos2, vec2, Color32, Rect};
use std::time::Duration;

pub(super) fn bar(ui: &mut egui::Ui, value: Option<f32>, busy: bool) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), egui::Sense::hover());
    if !ui.is_rect_visible(area) {
        return;
    }
    let ctx = ui.ctx();
    let key = egui::Id::new("furros-progress-paw");
    let paw = ctx
        .data_mut(|d| d.get_temp::<egui::TextureHandle>(key))
        .unwrap_or_else(|| {
            let img =
                image::load_from_memory(include_bytes!("../../../../../downloader/assets/paw.png"))
                    .unwrap()
                    .into_rgba8();
            let texture = ctx.load_texture(
                "furros-paw",
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    &img,
                ),
                ARTWORK,
            );
            ctx.data_mut(|d| d.insert_temp(key, texture.clone()));
            texture
        });
    let t = (ctx.input(|i| i.time) % 3600.) as f32;
    if busy {
        ctx.request_repaint_after(Duration::from_millis(16));
    }
    let p = ui.painter();
    let right = area.right() - if value.is_some() { 72. } else { 18. };
    let left = area.left() + 17.;
    if right <= left + 20. {
        return;
    }
    let y = area.bottom() - 12.;
    let width = right - left;
    let rect = |a, b| Rect::from_min_max(pos2(a, y - 8.), pos2(b, y + 8.));
    p.rect_filled(rect(left, right), 8, Color32::from_rgb(25, 12, 19));
    let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    let head = if let Some(f) = value {
        let f = f.clamp(0., 1.);
        let shown = if busy {
            ctx.animate_value_with_time(ui.id().with("fill"), f, 0.18)
        } else {
            f
        };
        let end = left + shown * width;
        let tint = |k: f32| {
            Color32::from_rgb(
                (255. - 128. * k) as u8,
                (140. + 100. * k) as u8,
                (190. + 50. * k) as u8,
            )
        };
        if end > left + 1. {
            let r = 8_f32.min((end - left) / 2.);
            p.rect_filled(rect(left, end), r, PINK);
            if end - left > 16. {
                let mut mesh = egui::Mesh::default();
                for (i, x) in [left + 8., end - 8.].into_iter().enumerate() {
                    let color = tint(if i == 0 { 0. } else { shown });
                    mesh.colored_vertex(pos2(x, y - 8.), color);
                    mesh.colored_vertex(pos2(x, y + 8.), color);
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(1, 2, 3);
                p.add(mesh);
                p.circle_filled(pos2(end - 8., y), 8., tint(shown));
            }
            for i in 0..((end - left - 24.) / 42.).ceil().max(0.) as usize {
                let x = left + 14. + 42. * i as f32;
                if x + 17. < end {
                    p.image(
                        paw.id(),
                        Rect::from_center_size(
                            pos2(x, y + if i % 2 == 0 { 1.5 } else { -1.5 }),
                            vec2(12., 12.),
                        ),
                        uv,
                        Color32::from_white_alpha(150),
                    );
                }
            }
        }
        p.text(
            pos2(area.right(), y),
            egui::Align2::RIGHT_CENTER,
            format!("{}%", (f * 100.).floor() as u32),
            bold(16.),
            INK,
        );
        end
    } else {
        let x = left + width * (0.5 - 0.5 * (t * 2.7).cos());
        let clip = p.with_clip_rect(rect(left + 2., right - 2.));
        for i in 0..24 {
            let r = (width * 0.14).max(16.) * (1. - i as f32 / 25.);
            clip.rect_filled(
                rect(x - r, x + r),
                8,
                Color32::from_rgba_unmultiplied(127, 240, 240, 18),
            );
        }
        x
    };
    let hop = if busy { (t * 9.).sin().abs() * 10. } else { 0. };
    p.image(
        paw.id(),
        Rect::from_center_size(pos2(head, y - 12. - hop), vec2(34., 34.)),
        uv,
        Color32::WHITE,
    );
}

// APT machine-readable events, package counters, or a percentage emitted by
// the tool itself. A per-package percentage is not a transaction percentage.
pub(super) fn fraction(line: &str) -> Option<f32> {
    let line = line.trim();
    let valid = |n: f32| (0.0..=100.0).contains(&n).then_some(n / 100.);
    if line.starts_with("pmstatus:") || line.starts_with("dlstatus:") {
        return valid(line.split(':').nth(2)?.parse().ok()?);
    }
    let pct = line.split_once('%').and_then(|(a, _)| {
        let s = a
            .trim_end()
            .rsplit(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
            .next()?;
        valid(s.replace(',', ".").parse().ok()?)
    });
    if let Some((count, _)) = line.strip_prefix('(').and_then(|s| s.split_once(')')) {
        let (a, b) = count.split_once('/')?;
        let (a, b) = (a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?);
        if a == 0 || a > b {
            return None;
        }
        return Some((a as f32 - 1. + pct.unwrap_or(0.)) / b as f32);
    }
    pct
}
#[test]
fn progress_sources() {
    assert_eq!(fraction("(2/4) installing 50%"), Some(0.375));
    assert_eq!(fraction(" ( 2/ 4) installing"), Some(0.25));
    assert_eq!(fraction("pmstatus:apt:42.5:Installing"), Some(0.425));
    assert_eq!(fraction("Пакет  72%"), Some(0.72));
    for text in ["(2/0) bad", "two", "1000%", "-", "(0/0)", "0/2"] {
        assert_eq!(fraction(text), None);
    }
}
