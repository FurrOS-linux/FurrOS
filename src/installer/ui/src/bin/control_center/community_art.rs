use super::*;
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

fn paw(p: &Painter, c: Pos2, color: Color32) {
    for (x, y, r) in [
        (-7., -3., 2.2),
        (-2.6, -7., 2.4),
        (2.6, -7., 2.4),
        (7., -3., 2.2),
        (-3., 4., 3.7),
        (3., 4., 3.7),
        (0., 2., 4.7),
    ] {
        p.circle_filled(c + vec2(x, y), r, color);
    }
}
fn glyph(p: &Painter, c: Pos2, key: &str, color: Color32) {
    let pt = |x, y| c + vec2(x, y);
    let pen = Stroke::new(1.9_f32, color);
    let line = |x, y, u, v| {
        p.line_segment([pt(x, y), pt(u, v)], pen);
    };
    let rect = |x, y, w, h| {
        p.rect_stroke(
            Rect::from_center_size(pt(x, y), vec2(w, h)),
            2,
            pen,
            StrokeKind::Middle,
        );
    };
    match key {
        "hello" => paw(p, c, color),
        "terminal" => {
            rect(0., 0., 22., 17.);
            line(-7., -4., -3., 0.);
            line(-3., 0., -7., 4.);
            line(0., 4., 6., 4.);
        }
        "update" => navigation::icon(p, c, 1, color),
        "install" => {
            rect(0., 0., 18., 18.);
            line(-9., -3., 9., -3.);
            line(0., -9., 0., -3.);
            line(-3., 2., 3., 2.);
        }
        "school1" | "school_half" => {
            rect(-5., 0., 10., 15.);
            rect(5., 0., 10., 15.);
            if key == "school_half" {
                line(3., -3., 7., -3.);
                line(-7., -3., -3., -3.);
                line(-7., 1., -3., 1.);
            }
        }
        "school_all" => {
            rect(0., -4., 13., 12.);
            line(-6., -7., -10., -7.);
            line(-10., -7., -6., 0.);
            line(6., -7., 10., -7.);
            line(10., -7., 6., 0.);
            line(0., 2., 0., 9.);
            line(-6., 9., 6., 9.);
        }
        "about" => {
            p.circle_stroke(pt(-2., -2.), 7., pen);
            line(3., 3., 10., 10.);
        }
        "night" => {
            p.circle_filled(c, 9., color);
            p.circle_filled(pt(4., -4.), 8., CARD);
        }
        "week" => {
            rect(0., 1., 19., 16.);
            line(-9., -2., 9., -2.);
            line(-5., -10., -5., -5.);
            line(5., -10., 5., -5.);
            line(-4., 3., -1., 6.);
            line(-1., 6., 5., 1.);
        }
        _ => paw(p, c, color),
    }
}
fn sparkle(p: &Painter, c: Pos2, r: f32, color: Color32) {
    for v in [vec2(r, 0.), vec2(0., r)] {
        p.line_segment([c - v, c + v], Stroke::new(2_f32, color));
    }
}
pub(super) fn banner(
    ui: &mut egui::Ui,
    personal: &mut personal::Panel,
    progress: Option<(usize, usize)>,
    empty: bool,
) {
    let pack = progress.is_none();
    let w = ui.available_width();
    let art = if w >= 470. {
        if pack {
            177.
        } else {
            125.
        }
    } else {
        0.
    };
    let accent = if pack { PINK } else { AQUA };
    let fill = if pack {
        Color32::from_rgb(63, 29, 46)
    } else {
        Color32::from_rgb(39, 39, 50)
    };
    egui::Frame::NONE.fill(fill).corner_radius(17).inner_margin(20).show(ui,|ui|{
        let start=ui.cursor().min;
        let width=ui.available_width();
        ui.set_min_width(width);
        ui.spacing_mut().item_spacing.y=9.;
        ui.vertical(|ui|{
            ui.set_width((width-art).max(85.));
            design::title(ui,if pack{tr("Стая FurrOS")}else{tr("Достижения")},if w<430.{23.}else{27.});
            if let Some((count,n))=progress{
                ui.horizontal_wrapped(|ui|{
                    ui.spacing_mut().item_spacing.x=6.;
                    ui.label(RichText::new(tr("Получено")).color(DIM).font(normal(15.)));
                    ui.label(RichText::new(format!("{count} / {n}")).color(accent).font(bold(16.)));
                });
                let (r,_)=ui.allocate_exact_size(vec2(ui.available_width().min(360.),8.),egui::Sense::hover());
                let gap=3.;
                let seg=(r.width()+gap)/n.max(1) as f32;
                for i in 0..n{ui.painter().rect_filled(Rect::from_min_size(r.min+vec2(seg*i as f32,0.),vec2((seg-gap).max(1.),8.)),4,if i<count{accent}else{SIDE});}
            }else{
                ui.add(egui::Label::new(RichText::new(if empty{tr("Здесь появятся имена тех, кто поддержит FurrOS на уровне «Стая».")}else{tr("Спасибо за поддержку FurrOS на Boosty!")}).font(normal(16.)).color(INK)).wrap());
                if ui.add(design::button(tr("Стать частью Стаи"),PINK)).clicked(){let _=Command::new("/usr/bin/xdg-open").arg("https://boosty.to/furroslinux").spawn();}
            }
        });
        if art>0.{
            let path=if pack{"/usr/share/furros/lapa/lapa-heart-small.png"}else{"/usr/share/furros/lapa/lapa-wave-small.png"};
            if let Some(img)=personal.texture(ui,path){
                let bottom=ui.min_rect().bottom()+20.;
                let h=bottom-start.y+12.;
                let rect=Rect::from_min_max(pos2(start.x+width-art+10.,bottom-h),pos2(start.x+width+4.,bottom));
                let size=img.size_vec2()*(rect.width()/img.size_vec2().x).min(h*1.35/img.size_vec2().y);
                let p=ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                let origin=pos2(rect.center().x-size.x/2.,(bottom-size.y).max(rect.top()));
                p.image(img.id(),Rect::from_min_size(origin,size),Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),Color32::WHITE);
                sparkle(&p,rect.left_top()+vec2(10.,19.),4.,accent);
                sparkle(&p,rect.right_top()+vec2(-10.,32.),3.,WARN);
            }
        }
    });
}
pub(super) fn supporters(ui: &mut egui::Ui, names: &[String]) {
    if names.is_empty() {
        return;
    }
    let wide = ui.available_width();
    let cols = if wide >= 635. {
        3
    } else if wide >= 414. {
        2
    } else {
        1
    };
    ui.horizontal_wrapped(|ui| {
        design::title(ui, tr("Участники Стаи"), 19.);
        design::badge(ui, &names.len().to_string(), PINK);
    });
    design::panel(false).inner_margin(14).show(ui, |ui| {
        let w = ui.available_width() / cols as f32;
        ui.spacing_mut().item_spacing.y = 0.;
        for (row, chunk) in names.chunks(cols).enumerate() {
            let labels = chunk
                .iter()
                .map(|name| {
                    ui.painter()
                        .layout(name.clone(), bold(15.), INK, (w - 54.).max(40.))
                })
                .collect::<Vec<_>>();
            let h = labels.iter().fold(53f32, |h, g| h.max(g.size().y + 18.));
            let (r, _) = ui.allocate_exact_size(vec2(w * cols as f32, h), egui::Sense::hover());
            let p = ui.painter();
            if row != 0 {
                p.hline(r.x_range(), r.top(), Stroke::new(1_f32, CARD));
            }
            for (i, g) in labels.into_iter().enumerate() {
                let c = r.left_center() + vec2(w * i as f32 + 19., 0.);
                let color = [PINK, AQUA, WARN][(i + row) % 3];
                p.circle_filled(c, 16., color.gamma_multiply(0.10));
                paw(p, c, color);
                p.galley(c + vec2(25., -g.size().y / 2.), g, INK);
            }
        }
    });
}
pub(super) fn collection(ui: &mut egui::Ui, rows: &[(bool, String, String, String)]) {
    let cols = if ui.available_width() >= 594. { 2 } else { 1 };
    let gap = 10.;
    let w = (ui.available_width() + gap) / cols as f32 - gap;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = gap;
        for chunk in rows.chunks(cols) {
            let mut height = 79f32;
            let labels = chunk
                .iter()
                .map(|(on, key, title, how)| {
                    let title = ui.painter().layout(
                        title.clone(),
                        bold(16.),
                        if *on { INK } else { DIM },
                        (w - 83.).max(55.),
                    );
                    let how =
                        ui.painter()
                            .layout(how.clone(), normal(14.), DIM, (w - 74.).max(55.));
                    height = height.max(title.size().y + how.size().y + 31.);
                    (*on, key, title, how)
                })
                .collect::<Vec<_>>();
            let (r, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
            for (i, (on, key, title, how)) in labels.into_iter().enumerate() {
                let rect =
                    Rect::from_min_size(r.min + vec2((w + gap) * i as f32, 0.), vec2(w, height));
                let p = ui.painter();
                let color = if on { AQUA } else { DIM };
                p.rect_filled(
                    rect,
                    13,
                    if on {
                        Color32::from_rgb(41, 40, 47)
                    } else {
                        SURFACE
                    },
                );
                p.rect_stroke(
                    rect,
                    13,
                    Stroke::new(
                        1_f32,
                        if on {
                            Color32::from_rgb(63, 102, 105)
                        } else {
                            CARD
                        },
                    ),
                    StrokeKind::Inside,
                );
                let c = rect.left_center() + vec2(32., 0.);
                p.circle_filled(c, 20., CARD);
                glyph(p, c, key, color);
                let y = rect.center().y - (title.size().y + how.size().y + 5.) / 2.;
                let start = pos2(rect.left() + 62., y);
                p.galley(start + vec2(0., title.size().y + 5.), how, DIM);
                p.galley(start, title, INK);
                let mark = rect.right_top() + vec2(-16., 19.);
                if on {
                    p.circle_filled(mark, 7., AQUA);
                    p.add(Shape::line(
                        vec![
                            mark + vec2(-3., 0.),
                            mark + vec2(-1., 2.),
                            mark + vec2(3., -2.),
                        ],
                        Stroke::new(1.7_f32, SIDE),
                    ));
                } else {
                    p.circle_stroke(mark + vec2(0., -2.), 3., Stroke::new(1.5_f32, DIM));
                    p.rect_filled(
                        Rect::from_center_size(mark + vec2(0., 2.), vec2(10., 7.)),
                        2,
                        DIM,
                    );
                }
            }
        }
    });
}
