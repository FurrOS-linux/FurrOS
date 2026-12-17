#![forbid(unsafe_code)]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use eframe::egui::{self, Color32 as Color, RichText as Text, Vec2};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{mpsc::Receiver, LazyLock},
};
mod classic;
mod launch;
mod live_tools;
mod model;
mod pages;
mod partition_map;
mod process;
mod recovery;
use model::*;
use process::{Event, Inventory, Job};

const BG: Color = Color::from_rgb(30, 18, 24);
const SIDE: Color = Color::from_rgb(14, 8, 11);
const CARD: Color = Color::from_rgb(58, 36, 48);
const INK: Color = Color::from_rgb(255, 236, 236);
const DIM: Color = Color::from_rgb(200, 170, 180);
const AQUA: Color = Color::from_rgb(127, 240, 240);
const PINK: Color = Color::from_rgb(255, 140, 190);
const WARN: Color = Color::from_rgb(255, 191, 100);
const BAD: Color = Color::from_rgb(255, 113, 124);
fn ubuntu() -> bool {
    Path::new("/usr/share/furros/ubuntu-live").is_file()
}
fn cat() -> &'static Value {
    static DATA: LazyLock<Value> = LazyLock::new(|| {
        let mut catalog: Value =
            serde_json::from_str(include_str!("../resources/catalog.json")).unwrap();
        if ubuntu() {
            catalog["desktops"]
                .as_array_mut()
                .unwrap()
                .retain(|d| d["id"] != "deepin");
            catalog["kernels"].as_array_mut().unwrap().truncate(1);
            catalog["kernels"][0]["blurb"] = Value::from("Ubuntu LTS · linux-generic");
            let package_tip =
                "Дополнительные программы из репозиториев Ubuntu можно установить через apt.";
            catalog["tip"][6] = Value::from(package_tip);
            catalog["strings"][package_tip] = serde_json::json!({
                "en": "You can install more software from the Ubuntu repositories with apt.",
                "pl": "Dodatkowe programy z repozytoriów Ubuntu można zainstalować przez apt.",
                "es": "Puedes instalar más programas de los repositorios de Ubuntu con apt."
            });
            for (id, ru, en, pl, es) in [
                (
                    "dev",
                    "Сборка, Python, Node.js, rustup и VS Code из Flathub.",
                    "Build tools, Python, Node.js, rustup and VS Code from Flathub.",
                    "Narzędzia kompilacji, Python, Node.js, rustup i VS Code z Flathub.",
                    "Herramientas de compilación, Python, Node.js, rustup y VS Code de Flathub.",
                ),
                (
                    "gaming",
                    "Lutris, Wine, GameMode, MangoHud, Gamescope и Steam из Flathub.",
                    "Lutris, Wine, GameMode, MangoHud, Gamescope and Steam from Flathub.",
                    "Lutris, Wine, GameMode, MangoHud, Gamescope i Steam z Flathub.",
                    "Lutris, Wine, GameMode, MangoHud, Gamescope y Steam de Flathub.",
                ),
                (
                    "chat",
                    "Telegram и Discord из Flathub.",
                    "Telegram and Discord from Flathub.",
                    "Telegram i Discord z Flathub.",
                    "Telegram y Discord de Flathub.",
                ),
            ] {
                for app in catalog["apps"].as_array_mut().unwrap() {
                    if app["id"] == id {
                        app["blurb"] = Value::from(ru);
                    }
                }
                catalog["strings"][ru] = serde_json::json!({"en":en,"pl":pl,"es":es});
            }
            catalog["strings"]["Chromium и приложения из Flathub загрузятся после установки при подключении к сети."] = serde_json::json!({
                "en":"Chromium and apps from Flathub will download after installation when online.",
                "pl":"Chromium i aplikacje z Flathub zostaną pobrane po instalacji po połączeniu z siecią.",
                "es":"Chromium y las aplicaciones de Flathub se descargarán después de instalar el sistema cuando haya conexión."
            });
            catalog["apps"].as_array_mut().unwrap().retain(|app| {
                !matches!(
                    app["id"].as_str(),
                    Some("aur" | "bypass-zapret2" | "bypass-tgwsproxy")
                )
            });
        }
        catalog
    });
    &DATA
}
fn tr<'a>(lang: &str, word: &'a str) -> &'a str {
    cat()["strings"][word][lang].as_str().unwrap_or(word)
}
fn assets() -> PathBuf {
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|p| p.join("assets")))
        .filter(|p| cfg!(windows) && p.join("furros-lockup.png").exists())
    {
        return dir;
    }
    if Path::new("/usr/share/furros/furros-lockup.png").exists() {
        PathBuf::from("/usr/share/furros")
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../profile/airootfs/usr/share/furros")
    }
}
fn style(ctx: &egui::Context) {
    classic::fonts(ctx);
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
        s.visuals.selection.bg_fill = classic::MAROON;
        for k in [egui::TextStyle::Body, egui::TextStyle::Button] {
            s.text_styles.insert(k, egui::FontId::proportional(15.));
        }
    });
}
struct Capture {
    path: PathBuf,
    frames: u32,
}

struct Wizard {
    capture: Option<Capture>,
    preferred_zoom: f32,
    applied_zoom: f32,
    f: Form,
    recover: Option<Form>,
    dry: bool,
    uefi: bool,
    offline_available: bool,
    show_passwords: bool,
    filters: [String; 3],
    page: usize,
    inventory: Inventory,
    scan: Option<Receiver<Inventory>>,
    tool: Option<Receiver<bool>>,
    tool_failed: bool,
    recheck: Option<Receiver<bool>>,
    job: Option<Job>,
    started: std::time::Instant,
    stages: Vec<String>,
    show_log: bool,
    progress: f32,
    status: String,
    log: VecDeque<String>,
    warnings: Vec<String>,
    error: String,
    question: Option<Value>,
    videos: Value,
    textures: HashMap<String, egui::TextureHandle>,
    version: String,
}
impl Wizard {
    fn new(ctx: &egui::Context, dry: bool, lang: &str) -> Self {
        style(ctx);
        let offline_available = dry
            || ubuntu()
            || ["core", "extra"]
                .iter()
                .all(|n| assets().join(format!("offline-packages/{n}.db")).is_file());
        let mut f = Form::new(lang, offline_available && !dry);
        f.keep_windows = !dry
            && std::fs::read_to_string("/proc/cmdline").is_ok_and(|cmdline| {
                cmdline.split_ascii_whitespace().any(|word| {
                    word == "furros_keep_windows" || word.starts_with("furros_keep_windows=")
                })
            });
        if f.keep_windows {
            f.mode = "alongside".into();
        }
        let mut wizard = Self {
            capture: None,
            preferred_zoom: ctx.zoom_factor(),
            applied_zoom: ctx.zoom_factor(),
            recover: None,
            f,
            dry,
            uefi: dry || Path::new("/sys/firmware/efi").is_dir(),
            offline_available,
            show_passwords: false,
            filters: Default::default(),
            page: 0,
            recheck: None,
            inventory: Inventory::default(),
            scan: Some(process::scan(ctx.clone(), dry)),
            tool: None,
            tool_failed: false,
            job: None,
            started: std::time::Instant::now(),
            stages: Vec::new(),
            show_log: false,
            progress: 0.,
            status: String::new(),
            log: VecDeque::new(),
            warnings: Vec::new(),
            error: String::new(),
            question: None,
            videos: std::fs::read("/usr/share/backgrounds/furros/animated/video-manifest.json")
                .ok()
                .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
                .unwrap_or_default(),
            textures: HashMap::new(),
            version: std::fs::read_to_string(assets().join("build-version"))
                .unwrap_or_else(|_| include_str!("../../../../VERSION").trim().into())
                .trim()
                .to_owned(),
        };
        if !dry {
            wizard.recover =
                recovery::load(&wizard.version, offline_available, wizard.f.keep_windows);
        }
        wizard
    }
    fn load_pic(&mut self, ui: &mut egui::Ui, name: &str) -> bool {
        if !self.textures.contains_key(name) {
            let Ok(img) = image::open(assets().join(name)).or_else(|err| {
                let Some(file) = name.strip_prefix("thumbs/anim-") else {
                    return Err(err);
                };
                let dir = if self.dry {
                    std::env::var_os("FURROS_WALLPAPERS_DIR")
                        .map(PathBuf::from)
                        .or_else(|| {
                            let dir = assets().join("animated");
                            dir.is_dir().then_some(dir)
                        })
                } else {
                    None
                }
                .unwrap_or_else(|| PathBuf::from("/usr/share/backgrounds/furros/animated"));
                image::open(dir.join(format!("anim-{file}")))
            }) else {
                return false;
            };
            let img = if name.starts_with("thumbs/") {
                img.thumbnail(340, 192)
            } else {
                img.thumbnail(720, 460)
            }
            .to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            self.textures.insert(
                name.into(),
                ui.ctx().load_texture(
                    name,
                    egui::ColorImage::from_rgba_unmultiplied(size, &img),
                    egui::TextureOptions::LINEAR,
                ),
            );
        }
        true
    }
    fn fit_image(&mut self, ui: &mut egui::Ui, name: &str, r: egui::Rect) {
        if !self.load_pic(ui, name) {
            return;
        }
        let tex = &self.textures[name];
        let size = tex.size_vec2() * (r.size() / tex.size_vec2()).min_elem();
        let area = egui::Rect::from_center_size(r.center(), size);
        ui.painter().image(
            tex.id(),
            area,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color::WHITE,
        );
    }
    fn picture(&mut self, ui: &mut egui::Ui, name: &str, width: f32) -> bool {
        if !self.load_pic(ui, name) {
            return false;
        }
        let tex = &self.textures[name];
        ui.image((tex.id(), tex.size_vec2() * (width / tex.size_vec2().x)));
        true
    }
    fn valid(&self) -> bool {
        let f = &self.f;
        match self.page {
            1 => f.accepted,
            2 => {
                self.scan.is_none()
                    && self.inventory.recovery.is_empty()
                    && self.inventory.ram >= 1536
                    && self.inventory.suitable().next().is_some()
                    && !self.inventory.secure
                    && (f.offline || self.inventory.network)
            }
            3 => !f.layouts.is_empty() && self.inventory.zones.contains(&f.timezone),
            4 => {
                self.scan.is_none()
                    && self.tool.is_none()
                    && self.inventory.recovery.is_empty()
                    && f.disk_valid(&self.inventory.disks, self.uefi)
            }
            5 => f.offline || self.inventory.network,
            9 => {
                self.inventory.recovery.is_empty()
                    && (f.offline || (self.recheck.is_none() && self.inventory.network))
                    && f.plan(&self.inventory.disks, self.uefi).is_some()
            }
            8 => f.account_valid(),
            _ => true,
        }
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.recheck {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => (),
                result => {
                    self.inventory.network = result.unwrap_or(false);
                    self.recheck = None;
                }
            }
        }
        if let Some(v) = self.scan.as_ref().and_then(|r| r.try_recv().ok()) {
            self.inventory = v;
            if self.f.keep_windows && self.f.disk.is_empty() && self.inventory.disks.len() == 1 {
                let disk = &self.inventory.disks[0];
                self.f.disk = s(&disk["path"]).into();
                let mut esp = rows(&disk["parts"])
                    .iter()
                    .filter(|p| self.f.eligible(p, "esp"));
                if let Some(part) = esp.next() {
                    if esp.next().is_none() {
                        self.f.esp = s(&part["path"]).into();
                    }
                }
            }
            self.scan = None;
        }
        while let Some(event) = self.job.as_ref().and_then(|j| j.events.try_recv().ok()) {
            match event {
                Event::Done(result) => {
                    if let Err(e) = result {
                        if self.error.is_empty() {
                            self.error = e;
                        }
                    }
                    if !self.dry && self.error.is_empty() {
                        recovery::clear();
                    }
                    self.job = None;
                    self.page = 11;
                    self.show_log = !self.error.is_empty();
                    self.question = None;
                }
                Event::Line(line) => {
                    if let Some(stage) = line.strip_prefix("@@S ") {
                        if self.stages.last().is_none_or(|s| s != stage) {
                            self.stages.push(stage.into());
                        }
                    } else if let Some(p) = line.strip_prefix("@@P ") {
                        if let Some((n, msg)) = p.split_once(' ') {
                            self.progress = n.parse::<f32>().unwrap_or_default() / 100.;
                            self.status = msg.into();
                        }
                    } else if let Some(e) = line.strip_prefix("@@E ") {
                        self.error = e.into();
                    } else if let Some(w) = line.strip_prefix("@@W ") {
                        self.warnings.push(w.into());
                    } else if let Some(q) = line.strip_prefix("@@C ") {
                        self.question = serde_json::from_str(q)
                            .ok()
                            .filter(|v: &Value| v["title"].is_string() && v["detail"].is_string());
                        if self.question.is_none() {
                            let _ = self.job.as_ref().unwrap().reply.send(false);
                        }
                    }
                    if self.log.len() >= 600 {
                        self.log.pop_front();
                    }
                    self.log.push_back(line);
                }
            }
        }
    }
    fn back_to(&mut self, page: usize) {
        self.show_passwords = false;
        self.recheck = None;
        self.page = page;
        self.f.confirmed = false;
        self.f.typed.clear();
    }
    fn advance(&mut self, ctx: &egui::Context) {
        if !self.valid() {
            return;
        }
        if self.page < 9 {
            self.page += 1;
            if self.page == 9 && !self.dry && !self.f.offline {
                self.recheck = Some(process::recheck(ctx.clone()));
            }
            return;
        }
        if self.page == 9 {
            if let Some(plan) = self.f.plan(&self.inventory.disks, self.uefi) {
                if !self.dry && recovery::save(&self.f, &self.version).is_err() {
                    recovery::clear();
                    self.warnings.push(
                        tr(
                            &self.f.lang,
                            "Не удалось сохранить выбор программ для повтора.",
                        )
                        .into(),
                    );
                }
                self.recover = None;
                self.job = Some(process::install(ctx.clone(), plan, self.dry));
                self.f.password.clear();
                self.f.again.clear();
                self.f.pass.clear();
                self.f.repeat.clear();
                self.started = std::time::Instant::now();
                self.page = 10;
            }
        }
    }
}
const MIN_LAYOUT_SIZE: egui::Vec2 = egui::vec2(760., 530.);

fn fit_zoom(size: egui::Vec2, current_zoom: f32, preferred_zoom: f32) -> f32 {
    let native_size = size * current_zoom;
    (native_size.x / MIN_LAYOUT_SIZE.x)
        .min(native_size.y / MIN_LAYOUT_SIZE.y)
        .max(0.5)
        .min(preferred_zoom)
}

impl eframe::App for Wizard {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let zoom = ctx.zoom_factor();
        let size = ctx.screen_rect().size();
        if size.x > 0. && size.y > 0. {
            if zoom != self.applied_zoom {
                self.preferred_zoom = zoom;
            }
            let fitted = fit_zoom(size, zoom, self.preferred_zoom);
            if (zoom - fitted).abs() > 0.002 {
                self.applied_zoom = fitted;
                ctx.set_zoom_factor(fitted);
            } else {
                self.applied_zoom = zoom;
            }
        }
        self.poll();
        if let Some(cap) = &mut self.capture {
            cap.frames += 1;
            if cap.frames == 4 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            let mut captured = false;
            ctx.input(|i| {
                for event in &i.events {
                    if let egui::Event::Screenshot { image, .. } = event {
                        let bytes: Vec<_> =
                            image.pixels.iter().flat_map(|p| p.to_array()).collect();
                        image::save_buffer(
                            &cap.path,
                            &bytes,
                            image.width() as u32,
                            image.height() as u32,
                            image::ColorType::Rgba8,
                        )
                        .expect("save screenshot");
                        captured = true;
                    }
                }
            });
            if captured {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
        if (self.job.is_some() || self.tool.is_some())
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.wait_for_tool(ctx) {
            return;
        }
        self.shell(ctx);
    }
}
fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args().collect();
    let capture = args.windows(3).find(|a| a[0] == "--screenshot").map(|a| {
        (
            a[1].parse::<usize>().unwrap_or_default().min(11),
            PathBuf::from(&a[2]),
        )
    });
    let dry = capture.is_some()
        || args.iter().any(|a| a == "--dry-run")
        || !cfg!(target_os = "linux")
        || (!Path::new("/run/archiso").is_dir() && !ubuntu());
    if !dry && !launch::ready(&args) {
        std::process::exit(1);
    }
    let lang = args
        .windows(2)
        .find(|a| a[0] == "--lang")
        .map(|a| a[1].as_str())
        .filter(|l| cat()["languages"][l].is_array())
        .unwrap_or("ru");
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180., 780.])
            .with_min_inner_size([380., 265.])
            .with_maximized(!dry)
            .with_app_id("furros-installer")
            .with_icon({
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
            }),
        ..Default::default()
    };
    eframe::run_native(
        "FurrOS",
        opts,
        Box::new(move |cc| {
            let mut app = Wizard::new(&cc.egui_ctx, dry, lang);
            if let Some((page, path)) = capture {
                app.offline_available = page != 0;
                app.f.edition(false);
                app.f.disk = "/dev/vda".into();
                app.f.mode = "whole".into();
                if page == 9 {
                    app.f.username = "furqa".into();
                    app.f.fullname = "Furry".into();
                }
                app.page = page;
                app.capture = Some(Capture { path, frames: 0 });
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_fits_compact_and_scaled_viewports_without_accumulating() {
        assert_eq!(fit_zoom(egui::vec2(1180., 780.), 1., 1.), 1.);
        assert_eq!(fit_zoom(egui::vec2(608., 424.), 1., 1.), 0.8);
        assert_eq!(fit_zoom(MIN_LAYOUT_SIZE, 0.8, 1.), 0.8);
        assert_eq!(fit_zoom(egui::vec2(1024., 480.), 1., 1.), 480. / 530.);
        assert_eq!(fit_zoom(egui::vec2(900., 650.), 0.9, 1.), 1.);
        assert_eq!(fit_zoom(egui::vec2(1180., 780.), 1., 1.25), 1.25);
    }
    #[test]
    fn cards_accept_pointer_clicks() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        let click = |wizard: &mut Wizard, page, x, y| {
            wizard.page = page;
            let pos = egui::pos2(x, y);
            for state in [None, None, Some(true), Some(false)] {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1180., 780.),
                    )),
                    ..Default::default()
                };
                input.events.push(egui::Event::PointerMoved(pos));
                if let Some(pressed) = state {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let _ = ctx.run(input, |ctx| wizard.shell(ctx));
            }
        };
        click(&mut wizard, 4, 375., 309.);
        assert_eq!(wizard.f.disk, "/dev/vda");
        click(&mut wizard, 5, 679., 446.);
        assert_eq!(wizard.f.desktop, "gnome");
        click(&mut wizard, 6, 365., 312.);
        assert!(!wizard.f.apps.iter().any(|a| a == "office"));
        click(&mut wizard, 7, 345., 240.);
        assert_eq!(wizard.f.wall, "furros-default.png");
    }
    #[test]
    fn demo_readiness_gates() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 2;
        assert!(wizard.valid());
        assert!(wizard.inventory.gpu.is_array());
        wizard.inventory.battery = true;
        assert!(wizard.valid());
        wizard.inventory.secure = true;
        assert!(!wizard.valid());
        wizard.inventory.secure = false;
        wizard.inventory.network = false;
        assert!(!wizard.valid());
        wizard.f.edition(true);
        assert!(wizard.valid());
        wizard.inventory.disks.truncate(1);
        wizard.inventory.disks[0]["size"] = json!(19 * GIB);
        assert!(!wizard.valid());
    }
    #[test]
    fn summary_requires_a_current_mirror_check() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "en");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 9;
        let f = &mut wizard.f;
        f.edition(false);
        f.disk = "/dev/vda".into();
        f.mode = "whole".into();
        f.username = "tester".into();
        f.password = "test-pass".into();
        f.again = f.password.clone();
        f.accepted = true;
        f.confirmed = true;
        f.typed = f.disk.clone();
        wizard.inventory.network = true;
        assert!(wizard.valid());
        let (tx, rx) = std::sync::mpsc::channel();
        wizard.recheck = Some(rx);
        assert!(!wizard.valid());
        tx.send(false).unwrap();
        wizard.poll();
        assert!(!wizard.valid());
        wizard.f.edition(true);
        assert!(wizard.valid());
        wizard.f.edition(false);
        let (tx, rx) = std::sync::mpsc::channel();
        wizard.recheck = Some(rx);
        wizard.back_to(8);
        assert!(tx.send(false).is_err());
    }
    #[test]
    fn check_all_pages() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.f.disk = "/dev/vda".into();
        wizard.f.mode = "whole".into();
        for lang in ["ru", "en", "pl", "es"] {
            wizard.f.language(lang);
            for page in 0..=11 {
                wizard.page = page;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        if lang == "ru" {
                            egui::vec2(1180., 780.)
                        } else {
                            egui::vec2(800., 600.)
                        },
                    )),
                    ..Default::default()
                };
                let frame = ctx.run(input, |ctx| wizard.shell(ctx));
                assert!(!frame.shapes.is_empty());
            }
        }
    }
    #[test]
    fn verify_wallpaper_assets() {
        if std::env::var_os("FURROS_WALLPAPERS_DIR").is_none() {
            return;
        }
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for item in rows(&cat()["animated"]) {
                    let name = format!("thumbs/{}.png", s(&item[0]));
                    assert!(wizard.load_pic(ui, &name), "{name}");
                }
            });
        });
    }
}
