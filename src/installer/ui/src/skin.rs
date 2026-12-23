//! Shared FurrOS typography, palette and interactive states.
use eframe::egui::{self, Color32 as Color, FontFamily, FontId, Vec2};

// Most Live displays draw the corner mascot at less than 1/5 of its texture
// size. Linear sampling alone misses fine outlines, especially on X11 at 1x.
pub const ARTWORK: egui::TextureOptions = egui::TextureOptions {
    mipmap_mode: Some(egui::TextureFilter::Linear),
    ..egui::TextureOptions::LINEAR
};

pub fn icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!(
        "../../../../profile/airootfs/usr/share/furros/furros-logo.png"
    ))
    .expect("FurrOS icon")
    .thumbnail(128, 128)
    .to_rgba8();
    egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    }
}

/// Xfwm may ignore the maximize hint before a newly started Live session
/// has mapped its first window. Limit its restored size, then send the
/// request once after mapping. Never fight a later user resize.
#[derive(Default)]
pub struct StartupWindow(u8);

fn fit_window(available: Vec2, requested: Vec2) -> Vec2 {
    let restored = (available - Vec2::new(32., 100.)).max(Vec2::new(320., 240.));
    requested.min(restored)
}

impl StartupWindow {
    pub fn apply(&mut self, ctx: &egui::Context, maximize: bool) {
        if self.0 >= 2 {
            return;
        }
        let (screen, maximized) = ctx.input(|i| {
            (
                i.viewport().monitor_size,
                i.viewport().maximized == Some(true),
            )
        });
        if self.0 == 0 {
            if let Some(screen) = screen.filter(|s| s.x > 0. && s.y > 0.) {
                let size = ctx.screen_rect().size();
                let fit = fit_window(screen, size);
                if fit != size && !maximized {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(fit));
                }
            }
            ctx.request_repaint();
        } else if maximize && !maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        self.0 += 1;
    }
}

#[test]
fn restored_window_fits_below_the_panel_and_window_frame() {
    let preferred = Vec2::new(1180., 780.);
    for (width, height) in [
        (640., 480.),
        (800., 600.),
        (1024., 768.),
        (1280., 800.),
        (1920., 1080.),
    ] {
        let screen = Vec2::new(width, height);
        let fit = fit_window(screen, preferred);
        assert!(fit.x + 32. <= width && fit.y + 100. <= height);
        assert_eq!(fit_window(screen, fit), fit);
    }
    assert_eq!(fit_window(Vec2::new(1920., 1080.), preferred), preferred);
}

pub const BG: Color = Color::from_rgb(30, 18, 24);
pub const SIDE: Color = Color::from_rgb(14, 8, 11);
pub const CARD: Color = Color::from_rgb(58, 36, 48);
pub const INK: Color = Color::from_rgb(255, 236, 236);
pub const DIM: Color = Color::from_rgb(200, 170, 180);
pub const AQUA: Color = Color::from_rgb(127, 240, 240);
pub const PINK: Color = Color::from_rgb(255, 140, 190);
pub const WARN: Color = Color::from_rgb(255, 191, 100);
pub const BAD: Color = Color::from_rgb(255, 113, 124);
pub const SURFACE: Color = Color::from_rgb(42, 26, 34);
pub const MAROON: Color = Color::from_rgb(120, 28, 44);

pub fn fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    // The bundled egui fonts lack U+1FAEA in the wallpaper picker and summary.
    let symbols = include_bytes!(
        "../../../../profile/airootfs/usr/share/fonts/furros/FurrOSSymbols.ttf"
    );
    defs.font_data.insert(
        "FurrOS Symbols".into(),
        egui::FontData::from_static(symbols).into(),
    );
    defs.families
        .entry(FontFamily::Proportional)
        .or_default()
        .push("FurrOS Symbols".into());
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
pub fn style(ctx: &egui::Context) {
    fonts(ctx);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = SIDE;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(INK);
    v.selection.bg_fill = Color::from_rgb(103, 46, 74);
    v.selection.stroke = egui::Stroke::new(1.5_f32, PINK);
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.hovered.bg_fill = Color::from_rgb(102, 55, 80);
    v.widgets.hovered.weak_bg_fill = v.widgets.hovered.bg_fill;
    v.widgets.active.fg_stroke = egui::Stroke::new(2_f32, AQUA);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        if std::env::var("FURROS_REDUCED_MOTION").as_deref() == Ok("1") {
            s.animation_time = 0.;
        }
        s.spacing.item_spacing = Vec2::new(10., 10.);
        s.spacing.button_padding = Vec2::new(14., 8.);
        s.spacing.interact_size.y = 32.;
        s.spacing.icon_width = 26.;
        s.spacing.icon_width_inner = 16.;
        s.spacing.icon_spacing = 10.;
        s.spacing.scroll.floating_width = 12.;
        s.spacing.scroll.bar_width = 12.;
        s.spacing.scroll.dormant_handle_opacity = 1.;
        s.spacing.scroll.active_handle_opacity = 1.;
        s.spacing.scroll.foreground_color = false;
        s.spacing.scroll.dormant_background_opacity = 0.;
        s.spacing.text_edit_width = 280.;
        s.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(3_f32, SIDE);
        s.visuals.widgets.inactive.corner_radius = 10.into();
        s.visuals.selection.bg_fill = MAROON;
        for k in [egui::TextStyle::Body, egui::TextStyle::Button] {
            s.text_styles.insert(k, egui::FontId::proportional(15.));
        }
    });
}
