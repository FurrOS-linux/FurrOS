use super::*;
use egui::{vec2, Color32, Stroke};

pub fn title(ui: &mut egui::Ui, text: &str, size: f32) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(egui::FontId::new(
                    size,
                    egui::FontFamily::Name("Black".into()),
                ))
                .color(INK),
        )
        .wrap(),
    );
}
pub fn panel(selected: bool) -> egui::Frame {
    egui::Frame::NONE
        .fill(if selected { CARD } else { SURFACE })
        .stroke(Stroke::new(
            if selected { 2_f32 } else { 1_f32 },
            if selected {
                PINK
            } else {
                Color32::from_rgb(73, 48, 61)
            },
        ))
        .corner_radius(15)
        .inner_margin(16)
}
pub fn button(text: &str, color: Color32) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).font(bold(15.)).color(
        if color == AQUA || color == PINK {
            SIDE
        } else {
            INK
        },
    ))
    .fill(color)
    .stroke(Stroke::NONE)
    .corner_radius(10)
    .min_size(vec2(0., 42.))
    .wrap()
}
pub fn badge(ui: &mut egui::Ui, s: &str, color: Color32) {
    let text = ui.painter().layout(
        s.into(),
        bold(13.),
        color,
        (ui.available_width() - 18.).max(60.),
    );
    let (rect, _) = ui.allocate_exact_size(text.size() + vec2(18., 8.), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 8, color.gamma_multiply(0.13));
    ui.painter().galley(rect.min + vec2(9., 4.), text, color);
}
pub fn tabs(ui: &mut egui::Ui, selected: &mut usize, labels: &[&str]) {
    ui.horizontal_wrapped(|ui| {
        for (i, label) in labels.iter().enumerate() {
            if ui
                .add(button(tr(label), if *selected == i { AQUA } else { CARD }))
                .clicked()
            {
                *selected = i;
            }
        }
    });
}
pub fn style(ctx: &egui::Context) {
    skin::style(ctx);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(16., 16.);
        s.spacing.button_padding = vec2(15., 8.);
        s.spacing.interact_size.y = 32.;
        s.spacing.scroll.bar_width = 9.;
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(2.5_f32, AQUA);
        s.visuals.widgets.active.bg_stroke = Stroke::new(2.5_f32, PINK);
        s.visuals.widgets.hovered.corner_radius = 12.into();
        s.visuals.widgets.active.corner_radius = 12.into();
        s.visuals.widgets.inactive.corner_radius = 12.into();
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, Color32::from_rgb(84, 56, 70));
        s.visuals.hyperlink_color = AQUA;
        s.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
        s.text_styles.insert(egui::TextStyle::Body, normal(16.));
        s.text_styles.insert(egui::TextStyle::Button, bold(15.));
    });
}
pub fn heading(ui: &mut egui::Ui, page: usize) {
    let label = match page {
        4 => "Выбери рабочий стол",
        6 => "Обои и оформление",
        9 => "Чибики",
        _ => PAGES[page],
    };
    title(
        ui,
        tr(label),
        if ui.available_width() > 550. {
            29.
        } else {
            24.
        },
    );
}
impl Center {
    pub(super) fn welcome(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let art = if w > 540. {
            (w * 0.24).clamp(148., 198.)
        } else {
            0.
        };
        let hero = egui::Frame::NONE
            .fill(Color32::from_rgb(51, 29, 42))
            .corner_radius(20)
            .inner_margin(egui::Margin::symmetric(22, 16));
        hero.show(ui,|ui|{
            let inner=ui.available_width();
            ui.horizontal(|ui|{
                ui.vertical(|ui|{
                    ui.set_width(inner-art-16.);
                    ui.spacing_mut().item_spacing.y=9.;
                    let stage = if self.version == "1.0-beta5" {
                        format!("   ·   {}", tr("ОТКРЫТЫЙ БЕТА-ТЕСТ"))
                    } else {
                        String::new()
                    };
                    ui.label(RichText::new(format!("FurrOS  {}   ·   {}{}",self.version,self.base.label(),stage)).color(PINK).font(bold(14.)));
                    title(ui,tr("Центр управления"),if w>700.{31.}else{24.});
                    ui.label(RichText::new(tr("Здесь можно настроить рабочий стол, выбрать обои и проверить обновления.")).font(normal(16.)).color(DIM));
                    ui.add_space(5.);
                    ui.horizontal_wrapped(|ui|{
                        for (i,key,color) in [(6,"Выбрать обои",AQUA),(1,"Обновления",CARD)]{
                            if ui.add(button(tr(key),color)).clicked(){self.page=i;}
                        }
                    });
                });
                if art>0.{
                    if let Some(t)=self.personal.texture(ui,"/usr/share/furros/mascot/yuki-small.png"){
                        ui.image((t.id(),t.size_vec2()*(art/t.size_vec2().y)));
                    }
                }
            });
        });
        ui.add_space(2.);
        title(ui, tr("Быстрый доступ"), 20.);
        let columns = if w >= 640. { 3 } else { 1 };
        for row in [4usize, 9, 5].chunks(columns) {
            ui.columns(columns, |cols| {
                for (col, &id) in cols.iter_mut().zip(row) {
                    let label = tr(PAGES[id]);
                    let width = col.available_width();
                    let text = col
                        .painter()
                        .layout(label.into(), bold(16.), INK, width - 80.);
                    let (rect, r) = col.allocate_exact_size(
                        vec2(width, 64_f32.max(text.size().y + 22.)),
                        egui::Sense::click(),
                    );
                    let hover = r.hovered() || r.has_focus();
                    let p = col.painter();
                    let accent = match id {
                        4 => AQUA,
                        9 => PINK,
                        _ => WARN,
                    };
                    p.rect_filled(rect, 13, if hover { CARD } else { SURFACE });
                    let origin = rect.left_center() + vec2(27., 0.);
                    p.circle_filled(origin, 17., accent.gamma_multiply(0.12));
                    navigation::icon(p, origin, id, accent);
                    p.galley(
                        rect.left_center() + vec2(54., -text.size().y / 2.),
                        text,
                        INK,
                    );
                    let pos = rect.right_center() - vec2(19., 0.);
                    p.add(egui::Shape::line(
                        vec![pos - vec2(3., 5.), pos + vec2(2., 0.), pos + vec2(-3., 5.)],
                        Stroke::new(1.7_f32, if hover { accent } else { DIM }),
                    ));
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.page = id;
                    }
                }
            });
        }
        ui.add_space(2.);
        title(ui, tr("О системе"), 20.);
    }
}
