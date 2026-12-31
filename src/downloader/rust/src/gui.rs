//! Experimental native Rust UI for the implemented download workflow.
//! The existing PySide GUI remains the production entrypoint until every
//! page's appearance, features, keyboard navigation, and Windows behaviour
//! have been compared and ported.
use eframe::egui::{
    self, Color32 as C, Pos2, Rect, RichText, Stroke, TextureHandle, TextureOptions, Vec2,
};
use furros_downloader::{sha256_file, Build, Http, Transfer, REPO};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};
const BG: C = C::from_rgb(30, 18, 24);
const SURFACE: C = C::from_rgb(42, 26, 34);
const SURFACE2: C = C::from_rgb(58, 36, 48);
const TEXT: C = C::from_rgb(255, 236, 236);
const DIM: C = C::from_rgb(200, 170, 180);
const PINK: C = C::from_rgb(255, 140, 190);
const CYAN: C = C::from_rgb(127, 240, 240);
const INK: C = C::from_rgb(14, 8, 11);
const BEATS: [(&str, &str, &str, &str); 4] = [
    (
        "Лапа",
        "Lapa",
        "Привет! Я Лапа 🐾 Сейчас мы вместе скачаем FurrOS — это быстрее, чем кажется!",
        "Hi! I'm Lapa 🐾 We're going to download FurrOS together — it's quicker than it looks!",
    ),
    (
        "Пикси",
        "Pixie",
        "А я Пикси. Пока всё качается, буду рассказывать интересное. Ну, или просто посижу рядом.",
        "And I'm Pixie. While it downloads I'll tell you cool stuff. Or just hang out here.",
    ),
    (
        "Данёк",
        "Danyok",
        "А я склею кусочки образа в один. С лимоном получается быстрее, проверено 🍋",
        "And I'll glue the image pieces into one. It's faster with a lemon, tested 🍋",
    ),
    (
        "Лапа",
        "Lapa",
        "Ну что, поехали? Жми, когда будешь готов!",
        "So, shall we? Click when you're ready!",
    ),
];
enum Page {
    Language,
    Intro(usize),
    Setup,
    Progress,
    Done,
    Error,
}
enum Event {
    Build(Result<Build, String>),
    Progress(String, u64, u64),
    Done(Result<PathBuf, String>),
}
struct App {
    page: Page,
    ru: bool,
    offline: bool,
    build: Option<Build>,
    folder: String,
    local: String,
    status: String,
    progress: f32,
    completed: Option<PathBuf>,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    stop: Arc<AtomicBool>,
    lapa: TextureHandle,
    pixie: TextureHandle,
    danyok: TextureHandle,
    paw: TextureHandle,
}
fn decode(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let im = image::load_from_memory(bytes)
        .expect("bundled PNG")
        .into_rgba8();
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [im.width() as usize, im.height() as usize],
            im.as_raw(),
        ),
        TextureOptions::LINEAR,
    )
}
impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let mut f = egui::FontDefinitions::default();
        f.font_data.insert(
            "Nunito".into(),
            Arc::new(egui::FontData::from_static(include_bytes!(
                "../../assets/Nunito.ttf"
            ))),
        );
        f.families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "Nunito".into());
        ctx.set_fonts(f);
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.override_text_color = Some(TEXT);
        style.visuals.widgets.inactive.bg_fill = SURFACE2;
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(3.0_f32, INK);
        style.visuals.widgets.hovered.bg_fill = C::from_rgb(74, 46, 60);
        style.visuals.widgets.active.bg_fill = C::from_rgb(120, 28, 44);
        style.spacing.button_padding = Vec2::new(22., 9.);
        style.spacing.item_spacing = Vec2::new(10., 10.);
        ctx.set_style(style);
        let (tx, rx) = mpsc::channel();
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_owned());
        let folder = PathBuf::from(home)
            .join("Downloads")
            .to_string_lossy()
            .to_string();
        Self {
            page: Page::Language,
            ru: true,
            offline: false,
            build: None,
            folder,
            local: String::new(),
            status: String::new(),
            progress: 0.,
            completed: None,
            tx,
            rx,
            stop: Arc::new(AtomicBool::new(false)),
            lapa: decode(ctx, "lapa", include_bytes!("../../assets/lapa-wave-ny.png")),
            pixie: decode(ctx, "pixie", include_bytes!("../../assets/pixie.png")),
            danyok: decode(ctx, "danyok", include_bytes!("../../assets/danyok.png")),
            paw: decode(ctx, "paw", include_bytes!("../../assets/paw.png")),
        }
    }
    fn t<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.ru {
            ru
        } else {
            en
        }
    }
    fn find(&mut self) {
        self.build = None;
        self.status = self
            .t("Ищу свежую сборку…", "Looking for the latest build…")
            .to_owned();
        let tx = self.tx.clone();
        let offline = self.offline;
        std::thread::spawn(move || {
            let result = (|| {
                let h = Http::new(std::env::var("GITHUB_TOKEN").ok())?;
                h.find(REPO, None, offline)
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::Build(result));
        });
    }
    fn go(&mut self, use_existing: bool) {
        let Some(build) = self.build.clone() else {
            return;
        };
        self.stop = Arc::new(AtomicBool::new(false));
        self.progress = 0.;
        self.page = Page::Progress;
        let tx = self.tx.clone();
        let stop = self.stop.clone();
        let folder = PathBuf::from(&self.folder);
        let local = PathBuf::from(&self.local);
        std::thread::spawn(move || {
            let result = (|| {
                let h = Http::new(std::env::var("GITHUB_TOKEN").ok())?;
                let want = h.expected_hash(&build, None)?;
                if use_existing {
                    anyhow::ensure!(
                        std::fs::metadata(&local)?.len() == build.size
                            && sha256_file(&local, &stop)? == want,
                        "The selected ISO does not match the release"
                    );
                    return Ok(local);
                }
                Transfer {
                    http: &h,
                    stop: &stop,
                }
                .run(&build, &folder, &want, false, |phase, done, total| {
                    let _ = tx.send(Event::Progress(phase.to_owned(), done, total));
                })
            })()
            .map_err(|e: anyhow::Error| format!("{e:#}"));
            let _ = tx.send(Event::Done(result));
        });
    }
}
fn paint_image(p: &egui::Painter, t: &TextureHandle, min: Pos2, h: f32, tint: C) {
    let size = t.size_vec2();
    let w = size.x * h / size.y;
    p.image(
        t.id(),
        Rect::from_min_size(min, Vec2::new(w, h)),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        tint,
    );
}
fn actor_width(t: &TextureHandle, h: f32) -> f32 {
    let s = t.size_vec2();
    s.x * h / s.y
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Build(Ok(b)) => {
                    self.build = Some(b);
                    self.status.clear()
                }
                Event::Build(Err(e)) => self.status = e,
                Event::Progress(stage, done, total) => {
                    self.progress = done as f32 / total.max(1) as f32;
                    self.status = match stage.as_str() {
                        "join" => self.t(
                            "Данёк склеивает части в один ISO",
                            "Danyok joins the ISO parts",
                        ),
                        _ => self.t("Скачиваю FurrOS", "Downloading FurrOS"),
                    }
                    .to_owned()
                }
                Event::Done(Ok(path)) => {
                    self.completed = Some(path);
                    self.page = Page::Done
                }
                Event::Done(Err(e)) => {
                    if self.stop.load(Ordering::Relaxed) {
                        self.page = Page::Setup;
                        self.status = self
                            .t("Остановлено. Можно продолжить.", "Paused. You can resume.")
                            .into()
                    } else {
                        self.status = e;
                        self.page = Page::Error
                    }
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(33));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let p = ui.painter().clone();
                let top = C::from_rgb(43, 22, 32);
                let mut bg = egui::Mesh::default();
                for (pos, color) in [
                    (rect.left_top(), top),
                    (rect.right_top(), top),
                    (rect.right_bottom(), BG),
                    (rect.left_bottom(), BG),
                ] {
                    bg.colored_vertex(pos, color)
                }
                bg.add_triangle(0, 1, 2);
                bg.add_triangle(0, 2, 3);
                p.add(egui::Shape::mesh(bg));
                let offset = (ctx.input(|i| i.time) * 12.) as f32 % 120.;
                let mut x = rect.min.x - offset - 200.;
                while x < rect.max.x + rect.height() * 0.6 + 120. {
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(x, rect.min.y),
                            Pos2::new(x + 52., rect.min.y),
                            Pos2::new(x + 52. - rect.height() * 0.6, rect.max.y),
                            Pos2::new(x - rect.height() * 0.6, rect.max.y),
                        ],
                        C::from_rgba_unmultiplied(120, 28, 44, 34),
                        Stroke::NONE,
                    ));
                    x += 120.;
                }
                for i in 0..26 {
                    let fx = ((i * 43 + 11) % 101) as f32 / 101.;
                    let fy = ((i * 61 + 5) % 103) as f32 / 103.;
                    let y = (fy - (ctx.input(|i| i.time) as f32) * 0.0007).rem_euclid(1.0);
                    paint_image(
                        &p,
                        &self.paw,
                        Pos2::new(
                            rect.left() + rect.width() * fx,
                            rect.top() + rect.height() * y,
                        ),
                        14. + (i % 7) as f32 * 3.,
                        C::from_white_alpha(26),
                    );
                }
                let left = rect.left() + 56.;
                let top = rect.top() + 46.;
                let lapa_height = (rect.height() * 0.47).min(300.);
                match self.page {
                    Page::Language => {
                        egui::Area::new("lang".into())
                            .fixed_pos(Pos2::new(rect.center().x - 145., top))
                            .show(ctx, |ui| {
                                ui.heading(RichText::new("FurrOS Downloader").size(30.));
                                ui.label("Choose language · Выберите язык");
                                if ui.button(RichText::new("Русский").size(20.)).clicked() {
                                    self.ru = true;
                                    self.page = Page::Intro(0);
                                    self.find();
                                }
                                if ui.button(RichText::new("English").size(20.)).clicked() {
                                    self.ru = false;
                                    self.page = Page::Intro(0);
                                    self.find();
                                }
                            });
                    }
                    Page::Intro(beat) => {
                        let h = lapa_height.min(330.);
                        paint_image(
                            &p,
                            &self.lapa,
                            Pos2::new(rect.left() + 70., rect.bottom() - h - 34.),
                            h,
                            C::WHITE,
                        );
                        if beat >= 1 {
                            paint_image(
                                &p,
                                &self.pixie,
                                Pos2::new(
                                    rect.right() - actor_width(&self.pixie, 100.) - 50.,
                                    rect.bottom() - 134.,
                                ),
                                100.,
                                C::WHITE,
                            );
                        }
                        if beat >= 2 {
                            paint_image(
                                &p,
                                &self.danyok,
                                Pos2::new(
                                    rect.center().x - actor_width(&self.danyok, 250.) / 2.,
                                    rect.bottom() - 284.,
                                ),
                                250.,
                                C::WHITE,
                            );
                        }
                        egui::Area::new("intro-bubble".into())
                            .fixed_pos(Pos2::new(rect.center().x - 200., top + 20.))
                            .show(ctx, |ui| {
                                egui::Frame::new()
                                    .fill(C::from_rgb(255, 246, 240))
                                    .stroke(Stroke::new(3.0_f32, PINK))
                                    .corner_radius(18)
                                    .inner_margin(16)
                                    .show(ui, |ui| {
                                        ui.set_width(368.);
                                        let b = BEATS[beat];
                                        ui.label(
                                            RichText::new(if self.ru { b.0 } else { b.1 })
                                                .color(PINK)
                                                .strong(),
                                        );
                                        ui.label(
                                            RichText::new(if self.ru { b.2 } else { b.3 })
                                                .color(INK)
                                                .size(17.),
                                        );
                                    });
                                if ui
                                    .button(self.t("нажми, чтобы продолжить", "click to continue"))
                                    .clicked()
                                {
                                    self.page = if beat == 3 {
                                        Page::Setup
                                    } else {
                                        Page::Intro(beat + 1)
                                    }
                                }
                            });
                        egui::Area::new("skip".into())
                            .fixed_pos(Pos2::new(rect.right() - 140., rect.top() + 20.))
                            .show(ctx, |ui| {
                                if ui.button(self.t("Пропустить ›", "Skip ›")).clicked()
                                {
                                    self.page = Page::Setup
                                }
                            });
                        if ctx.input(|i| {
                            i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
                        }) {
                            self.page = if beat == 3 {
                                Page::Setup
                            } else {
                                Page::Intro(beat + 1)
                            }
                        }
                    }
                    Page::Setup => {
                        paint_image(
                            &p,
                            &self.lapa,
                            Pos2::new(
                                rect.right() - actor_width(&self.lapa, lapa_height) - 45.,
                                rect.bottom() - lapa_height - 34.,
                            ),
                            lapa_height,
                            C::WHITE,
                        );
                        egui::Area::new("setup".into())
                            .fixed_pos(Pos2::new(left, top))
                            .show(ctx, |ui| {
                                ui.set_width((rect.width() - 112.).min(560.));
                                ui.heading(RichText::new("FurrOS 1.0").size(36.).strong());
                                ui.label(
                                    RichText::new(self.t(
                                        "Пушистый дистрибутив Linux на основе Arch",
                                        "Fluffy Linux distribution based on Arch",
                                    ))
                                    .color(DIM),
                                );
                                ui.add_space(22.);
                                egui::Frame::new()
                                    .fill(SURFACE)
                                    .stroke(Stroke::new(3.0_f32, INK))
                                    .inner_margin(24)
                                    .corner_radius(18)
                                    .show(ui, |ui| {
                                        if let Some(b) = &self.build {
                                            ui.label(RichText::new(&b.title).size(20.).strong());
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {:.1} GB · {} {}",
                                                    self.t("Размер", "Size"),
                                                    b.size as f64 / 1073741824.,
                                                    b.pieces.len(),
                                                    self.t("частей", "parts")
                                                ))
                                                .color(DIM),
                                            );
                                        } else {
                                            ui.label(&self.status);
                                            if ui
                                                .button(self.t("Попробовать снова", "Try again"))
                                                .clicked()
                                            {
                                                self.find();
                                            }
                                        }
                                        let text = self.t(
                                            "Offline · Установить без интернета",
                                            "Offline · Install without internet",
                                        );
                                        if ui.checkbox(&mut self.offline, text).changed() {
                                            self.find();
                                        }
                                        ui.label(
                                            self.t("Куда сохранить ISO", "Where to save the ISO"),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.folder)
                                                .desired_width(470.),
                                        );
                                    });
                                ui.add_space(26.);
                                if ui
                                    .add_enabled(
                                        self.build.is_some(),
                                        egui::Button::new(
                                            RichText::new(
                                                self.t("Скачать FurrOS", "Download FurrOS"),
                                            )
                                            .size(20.)
                                            .color(INK)
                                            .strong(),
                                        )
                                        .fill(CYAN),
                                    )
                                    .clicked()
                                {
                                    self.go(false);
                                }
                                ui.label(self.t("Путь к скачанному ISO", "Path to existing ISO"));
                                ui.text_edit_singleline(&mut self.local);
                                if ui
                                    .add_enabled(
                                        self.build.is_some() && !self.local.trim().is_empty(),
                                        egui::Button::new(
                                            self.t(
                                                "Выбрать скачанный ISO…",
                                                "Use an existing ISO…",
                                            ),
                                        ),
                                    )
                                    .clicked()
                                {
                                    self.go(true);
                                }
                            });
                    }
                    Page::Progress => {
                        paint_image(
                            &p,
                            &self.pixie,
                            Pos2::new(rect.left() + 30., rect.bottom() - 134.),
                            100.,
                            C::WHITE,
                        );
                        paint_image(
                            &p,
                            &self.lapa,
                            Pos2::new(
                                rect.right() - actor_width(&self.lapa, lapa_height) - 40.,
                                rect.bottom() - lapa_height - 45.,
                            ),
                            lapa_height,
                            C::WHITE,
                        );
                        egui::Area::new("progress".into())
                            .fixed_pos(Pos2::new(left, top))
                            .show(ctx, |ui| {
                                ui.label(RichText::new(&self.status).size(20.).strong());
                                ui.label(
                                    RichText::new(format!("{:.0}%", self.progress * 100.))
                                        .size(50.)
                                        .color(CYAN)
                                        .strong(),
                                );
                                ui.add(
                                    egui::ProgressBar::new(self.progress)
                                        .desired_width((rect.width() - 112.).min(850.))
                                        .fill(PINK),
                                );
                                if ui.button(self.t("Пауза", "Pause")).clicked() {
                                    self.stop.store(true, Ordering::Relaxed);
                                }
                            });
                    }
                    Page::Done => {
                        paint_image(
                            &p,
                            &self.lapa,
                            Pos2::new(rect.left() + 70., rect.bottom() - lapa_height - 34.),
                            lapa_height,
                            C::WHITE,
                        );
                        egui::Area::new("done".into())
                            .fixed_pos(Pos2::new(left, top))
                            .show(ctx, |ui| {
                                ui.heading(
                                    RichText::new(self.t("Готово! 🎉", "Done! 🎉")).size(36.),
                                );
                                if let Some(path) = &self.completed {
                                    ui.label(path.display().to_string());
                                }
                                if ui.button(self.t("Назад", "Back")).clicked() {
                                    self.page = Page::Setup;
                                }
                                if ui.button(self.t("Закрыть", "Close")).clicked() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            });
                    }
                    Page::Error => {
                        egui::Area::new("error".into())
                            .fixed_pos(Pos2::new(left, top))
                            .show(ctx, |ui| {
                                ui.heading(self.t("Ошибка", "Error"));
                                ui.label(&self.status);
                                if ui
                                    .button(self.t("Попробовать снова", "Try again"))
                                    .clicked()
                                {
                                    self.page = Page::Setup;
                                }
                            });
                    }
                }
            });
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "FurrOS Downloader",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1000., 660.])
                .with_min_inner_size([900., 600.]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
