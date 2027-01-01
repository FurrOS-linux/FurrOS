#![forbid(unsafe_code)]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use eframe::egui::{self, Color32 as Color, RichText as Text};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{mpsc::Receiver, LazyLock},
};
#[path = "../../rust/account_name.rs"]
mod account_name;
mod classic;
mod feedback;
#[path = "../../rust/firmware.rs"]
mod firmware;
mod launch;
mod live_tools;
mod wifi;
mod messages;
mod model;
mod motion;
#[path = "../../rust/ram.rs"]
mod ram;
use motion::Ripple;
#[path = "../../rust/installation_step.rs"]
mod installation_step;
mod pages;
mod partition_map;
mod process;
mod recovery;
use model::*;
use process::{Event, Inventory, Job};

mod skin;
use skin::*;
fn ubuntu() -> bool {
    Path::new("/usr/share/furros/ubuntu-live").is_file()
}
fn cat() -> &'static Value {
    static DATA: LazyLock<Value> = LazyLock::new(|| {
        let mut catalog: Value =
            serde_json::from_str(include_str!("../resources/catalog.json")).unwrap();
        let notices: serde_json::Map<String, Value> =
            serde_json::from_str(include_str!("../resources/notices.json")).unwrap();
        catalog["strings"].as_object_mut().unwrap().extend(notices);
        if ubuntu() {
            // Casper configures the target before applying the shared branding.
            let steps = catalog["steps"].as_array_mut().unwrap();
            let system = steps.iter().position(|row| row[0] == "system").unwrap();
            let branding = steps.iter().position(|row| row[0] == "branding").unwrap();
            steps.swap(system, branding);
            steps.retain(|row| row[0] != "extras");
            catalog["desktops"]
                .as_array_mut()
                .unwrap()
                .retain(|d| d["id"] != "deepin");
            catalog["kernels"].as_array_mut().unwrap().truncate(1);
            catalog["kernels"][0]["blurb"] = Value::from("Ubuntu LTS · linux-generic");
            let package_tip =
                "Дополнительные программы из репозиториев Ubuntu можно установить через apt.";
            catalog["tip"][6] = Value::from(package_tip);
            for (id, ru) in [
                (
                    "dev",
                    "Сборка, Python, Node.js, rustup и VS Code из Flathub.",
                ),
                (
                    "gaming",
                    "Lutris, Wine, GameMode, MangoHud, Gamescope и Steam из Flathub.",
                ),
                ("chat", "Telegram и Discord из Flathub."),
            ] {
                for app in catalog["apps"].as_array_mut().unwrap() {
                    if app["id"] == id {
                        app["blurb"] = Value::from(ru);
                    }
                }
            }
            catalog["apps"].as_array_mut().unwrap().retain(|app| {
                !matches!(
                    app["id"].as_str(),
                    Some("aur" | "bypass-zapret2" | "bypass-tgwsproxy")
                )
            });
        } else {
            catalog["pages"][6] = Value::from("Ядро и ПО");
            catalog["titles"][6] = Value::from("Ядро и программы");
            catalog["subtitle"][6] = Value::from("Установятся все четыре ядра. Выбранное запустится автоматически. Остальные можно выбрать в меню загрузки.");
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
struct Capture {
    path: PathBuf,
    frames: u32,
}

struct Wizard {
    startup_window: skin::StartupWindow,
    page_fade: motion::PageFade,
    capture: Option<Capture>,
    preferred_zoom: f32,
    applied_zoom: f32,
    f: Form,
    recover: Option<Form>,
    dry: bool,
    uefi: bool,
    offline_available: bool,
    show_passwords: bool,
    focus_kernel: bool,
    filters: [String; 3],
    page: usize,
    inventory: Inventory,
    report: recovery::Export,
    scan: Option<Receiver<Inventory>>,
    tool: Option<Receiver<bool>>,
    wifi: Option<wifi::Panel>,
    tool_failed: bool,
    recheck: Option<Receiver<bool>>,
    job: Option<Job>,
    started: std::time::Instant,
    stages: Vec<String>,
    show_log: bool,
    progress: f32,
    status: String,
    log: VecDeque<String>,
    journal: recovery::journal::Journal,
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
            startup_window: Default::default(),
            page_fade: Default::default(),
            capture: None,
            preferred_zoom: ctx.zoom_factor(),
            applied_zoom: ctx.zoom_factor(),
            recover: None,
            f,
            dry,
            uefi: dry || Path::new("/sys/firmware/efi").is_dir(),
            offline_available,
            show_passwords: false,
            focus_kernel: false,
            filters: Default::default(),
            page: 0,
            recheck: None,
            inventory: Inventory::default(),
            report: recovery::Export::default(),
            scan: Some(process::scan(ctx.clone(), dry)),
            tool: None,
            wifi: None,
            tool_failed: false,
            job: None,
            started: std::time::Instant::now(),
            stages: Vec::new(),
            show_log: false,
            progress: 0.,
            status: String::new(),
            log: VecDeque::new(),
            journal: recovery::journal::Journal::default(),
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
                    skin::ARTWORK,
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
                    && !self.report.busy()
                    && self.inventory.recovery.is_empty()
                    && self.inventory.ram >= ram::MIN_MIB
                    && self.inventory.suitable().next().is_some()
                    && self.inventory.boot_allowed(f.keep_windows)
                    && (f.offline || self.inventory.network)
            }
            3 => !f.layouts.is_empty() && self.inventory.zones.contains(&f.timezone),
            4 => {
                self.scan.is_none()
                    && self.tool.is_none()
                    && self.inventory.recovery.is_empty()
                    && self.inventory.boot_allowed(f.mode != "whole")
                    && f.disk_valid(&self.inventory.disks, self.uefi)
            }
            5 | 6 => {
                !f.requires_network(ubuntu()) || (self.recheck.is_none() && self.inventory.network)
            }
            9 => {
                self.scan.is_none()
                    && !self.report.busy()
                    && self.tool.is_none()
                    && self.inventory.recovery.is_empty()
                    && self.inventory.boot_allowed(f.mode != "whole")
                    && (!f.requires_network(ubuntu())
                        || (self.recheck.is_none() && self.inventory.network))
                    && f.plan(&self.inventory.disks, self.uefi).is_some()
            }
            8 => f.account_valid(),
            _ => true,
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.recheck {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => (),
                result => {
                    self.inventory.network = result.unwrap_or(false);
                    self.recheck = None;
                }
            }
        }
        if let Some(v) = self.scan.as_ref().and_then(|r| match r.try_recv() {
            Ok(v) => Some(v),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Inventory {
                error: "Disk inventory interrupted".into(),
                ..Inventory::default()
            }),
        }) {
            self.inventory = v;
            // Even an identical-looking list may come from a newly attached disk.
            self.f.clear_confirmation();
            if self.page != 11 && !self.report.busy() {
                self.report = recovery::Export::default();
            }
            self.f.suggest_light_desktop(self.inventory.ram);
            if self.f.keep_windows && self.f.disk.is_empty() && self.inventory.disks.len() == 1 {
                let disk = &self.inventory.disks[0];
                self.f.disk = s(&disk["path"]).into();
                self.f.suggest_esp(disk);
            }
            self.scan = None;
        }
        // Bound each frame even when package hooks emit a burst of log lines.
        for _ in 0..128 {
            let Some(event) = self.job.as_ref().and_then(|j| match j.events.try_recv() {
                Ok(event) => Some(event),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Event::Done(Err(tr(
                    &self.f.lang,
                    "Потеряна связь с установщиком. Проверь журнал перед повтором.",
                )
                .into()))),
            }) else {
                break;
            };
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
                    if !self.dry && self.show_log {
                        self.scan = Some(process::scan(ctx.clone(), false));
                    }
                }
                Event::Line(line) => {
                    if let Some(stage) = line.strip_prefix("@@S ") {
                        let stage = if stage == "configure" {
                            "system"
                        } else {
                            stage
                        };
                        if self.stages.last().is_none_or(|s| s != stage) {
                            self.stages.push(stage.into());
                        }
                    } else if let Some(p) = line.strip_prefix("@@P ") {
                        if let Some((n, msg)) = p.split_once(' ') {
                            if let Some(value) =
                                n.parse::<f32>().ok().filter(|v| (0.0..=100.0).contains(v))
                            {
                                let fraction = value / 100.;
                                if fraction >= self.progress
                                    || (self.stages.last().is_some_and(|s| s == "download")
                                        && feedback::transfer_sample(msg))
                                {
                                    self.progress = self.progress.max(fraction);
                                    self.status = msg.into();
                                }
                            }
                        }
                    } else if let Some(e) = line.strip_prefix("@@E ") {
                        self.error = e.into();
                    } else if let Some(w) = line.strip_prefix("@@W ") {
                        if feedback::retry_attempt(w).is_some() {
                            self.status = w.into();
                        } else {
                            self.warnings.push(w.into());
                        }
                    } else if let Some(q) = line.strip_prefix("@@C ") {
                        self.question = serde_json::from_str(q)
                            .ok()
                            .filter(|v: &Value| v["title"].is_string() && v["detail"].is_string());
                        if self.question.is_none() {
                            let _ = self.job.as_ref().unwrap().reply.send(false);
                        } else if self
                            .question
                            .as_ref()
                            .is_some_and(|q| q["action"] == "retry")
                        {
                            self.status = "Загрузка приостановлена".into();
                        }
                    }
                    self.journal.record(&line);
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
        self.f.clear_confirmation();
    }
    fn advance(&mut self, ctx: &egui::Context) {
        if !self.valid() {
            return;
        }
        if self.page < 9 {
            if self.page == 2 {
                // A preflight export is not the log of this installation.
                self.report = recovery::Export::default();
            }
            self.page += 1;
            if self.page == 9 && !self.dry && self.f.requires_network(ubuntu()) {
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
                self.journal = recovery::journal::Journal::default();
                self.log.clear();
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
        if !self.dry {
            self.startup_window.apply(ctx, true);
        }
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
        self.poll(ctx);
        self.report.poll(ctx);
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
        if self.job.is_some() || self.scan.is_some() || self.recheck.is_some() {
            // A worker that panics cannot send a repaint event on disconnect.
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        if (self.job.is_some() || self.tool.is_some() || self.wifi.is_some() || self.report.busy())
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
fn startup_language<'a>(args: &'a [String], session: &'a str) -> &'a str {
    args.windows(2)
        .find(|a| a[0] == "--lang")
        .map(|a| a[1].as_str())
        .filter(|s| messages::SUPPORTED.contains(s))
        .unwrap_or(session)
}

fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args().collect();
    let capture = args.windows(3).find(|a| a[0] == "--screenshot").map(|a| {
        (
            a[1].parse::<usize>().unwrap_or_default().min(11),
            PathBuf::from(&a[2]),
        )
    });
    // Jump to a design preview without ever selecting a real disk or invoking an installation.
    let preview = args
        .windows(2)
        .find(|a| a[0] == "--preview")
        .map(|a| a[1].parse::<usize>().unwrap_or_default().min(11));
    let manual = args.iter().any(|a| a == "--manual-preview");
    let dry = args.iter().any(|a| a == "--preview")
        || manual
        || capture.is_some()
        || args.iter().any(|a| a == "--dry-run")
        || !cfg!(target_os = "linux")
        || (!Path::new("/run/archiso").is_dir() && !ubuntu());
    let session = if dry { "ru" } else { recovery::live_language() };
    let lang = startup_language(&args, session);
    if !dry && !launch::ready(&args, lang) {
        std::process::exit(1);
    }
    let size = capture
        .as_ref()
        .and_then(|_| {
            let value = args.windows(2).find(|a| a[0] == "--size")?;
            let (w, h) = value[1].split_once('x')?;
            let (w, h) = (w.parse::<u16>().ok()?, h.parse::<u16>().ok()?);
            ((380..=4096).contains(&w) && (265..=2160).contains(&h))
                .then_some([f32::from(w), f32::from(h)])
        })
        .unwrap_or([1180., 780.]);
    let opts = eframe::NativeOptions {
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([380., 265.])
            .with_app_id("furros-installer")
            .with_icon(skin::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "FurrOS",
        opts,
        Box::new(move |cc| {
            let mut app = Wizard::new(&cc.egui_ctx, dry, lang);
            if let Some(page) = capture
                .as_ref()
                .map(|(page, _)| *page)
                .or(preview)
                .or_else(|| manual.then_some(4))
            {
                app.offline_available = page != 0;
                app.f.edition(false);
                app.f.disk = "/dev/vda".into();
                app.f.mode = "whole".into();
                if manual {
                    app.f.mode = "manual".into();
                    app.f.esp = "/dev/vda1".into();
                    app.f.root = "/dev/vda3".into();
                }
                if page == 9 {
                    app.f.username = "furqa".into();
                    app.f.fullname = "Furry".into();
                } else if page == 10 {
                    app.progress = 0.50;
                    app.stages = rows(&cat()["steps"])
                        .iter()
                        .take(4)
                        .map(|row| s(&row[0]).to_owned())
                        .collect();
                    app.status = tr(lang, s(&cat()["steps"][3][1])).into();
                }
                app.page = page;
                app.capture = capture.map(|(_, path)| Capture { path, frames: 0 });
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod progress_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn installer_keeps_explicit_language_and_otherwise_uses_session() {
        let session = super::messages::language(["fr:de_AT.UTF-8", "ru"].into_iter());
        assert_eq!(super::startup_language(&[], session), "de");
        let args = ["installer".into(), "--lang".into(), "ru".into()];
        assert_eq!(super::startup_language(&args, session), "ru");
        assert_eq!(
            super::startup_language(&["--lang".into(), "xx".into()], session),
            "de"
        );
    }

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
        let click = |wizard: &mut Wizard, page, label: &str| {
            wizard.page = page;
            let mut pos = egui::Pos2::ZERO;
            // Let the page settle, then click the visible text rather than a fixed coordinate.
            for (i, state) in [None, None, None, Some(true), Some(false)]
                .into_iter()
                .enumerate()
            {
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
                let frame = ctx.run(input, |ctx| wizard.shell(ctx));
                if i == 1 {
                    pos = frame
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => {
                                Some(t.visual_bounding_rect().center())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing label: {label}"));
                }
            }
        };
        click(&mut wizard, 4, "VBOX HARDDISK");
        assert_eq!(wizard.f.disk, "/dev/vda");
        click(&mut wizard, 5, "GNOME");
        assert_eq!(wizard.f.desktop, "gnome");
        click(&mut wizard, 6, "CachyOS");
        assert_eq!(wizard.f.kernel, "linux-cachyos");
        assert!(wizard.f.apps.iter().any(|a| a == "office"));
        click(&mut wizard, 6, "Офис");
        assert_eq!(wizard.f.kernel, "linux-cachyos");
        assert!(!wizard.f.apps.iter().any(|a| a == "office"));
        assert_eq!(wizard.f.wall, "furros-yuki.png");
        click(&mut wizard, 7, "Юки и Данёк");
        assert_eq!(wizard.f.wall, "furros-yuki-danyok.png");
        click(&mut wizard, 7, "Пикси: лежит");
        assert_eq!(wizard.f.wall, "furros-pixie-lying.png");
        click(&mut wizard, 7, "FurrOS");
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
    fn missing_efi_variables_never_switches_a_shared_install_to_whole_disk() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 2;
        wizard.inventory.no_efi_vars = true;
        assert!(wizard.valid());
        assert!(wizard.f.mode.is_empty());
        wizard.f.keep_windows = true;
        assert!(!wizard.valid());
        let f = &mut wizard.f;
        f.keep_windows = false;
        f.edition(true);
        f.disk = "/dev/vda".into();
        f.esp = "/dev/vda1".into();
        f.ntfs = "/dev/vda2".into();
        f.give = 40;
        f.root = "/dev/vda3".into();
        f.accepted = true;
        f.username = "tester".into();
        f.password = "test-pass".into();
        f.again = f.password.clone();
        for mode in ["alongside", "manual", "whole"] {
            wizard.f.mode = mode.into();
            wizard.f.confirm_disk(&wizard.inventory.disks, wizard.uefi);
            for page in [4, 9] {
                wizard.page = page;
                wizard.inventory.no_efi_vars = false;
                assert!(wizard.valid(), "{mode} page {page}");
                wizard.inventory.no_efi_vars = true;
                assert_eq!(wizard.valid(), mode == "whole");
                if page == 4 {
                    assert!(wizard.navigation_tip().contains("efi=noruntime"));
                }
                assert_eq!(wizard.f.mode, mode);
            }
        }
    }
    #[test]
    fn summary_rechecks_consent_after_a_rescan_or_going_back() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 9;
        wizard.f.edition(true);
        wizard.f.mode = "manual".into();
        wizard.f.disk = "/dev/vda".into();
        wizard.f.root = "/dev/vda3".into();
        wizard.f.esp = "/dev/vda1".into();
        wizard.f.username = "tester".into();
        wizard.f.password = "test-pass".into();
        wizard.f.again = wizard.f.password.clone();
        wizard.f.accepted = true;
        for rescan in [true, false] {
            wizard.f.confirm_disk(&wizard.inventory.disks, wizard.uefi);
            assert!(wizard.valid());
            if rescan {
                let (send, receive) = std::sync::mpsc::channel();
                wizard.scan = Some(receive);
                assert!(!wizard.valid());
                send.send(Inventory {
                    disks: demo(),
                    ..Default::default()
                })
                .unwrap();
                wizard.poll(&ctx);
            } else {
                wizard.back_to(8);
                wizard.page = 9;
            }
            assert!(!wizard.valid());
            assert!(!wizard
                .f
                .disk_confirmed(&wizard.inventory.disks, wizard.uefi));
        }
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
        f.confirm_disk(&wizard.inventory.disks, wizard.uefi);
        wizard.inventory.network = true;
        assert!(wizard.valid());
        let (tx, rx) = std::sync::mpsc::channel();
        wizard.recheck = Some(rx);
        assert!(!wizard.valid());
        tx.send(false).unwrap();
        wizard.poll(&ctx);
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
    fn protocol_ignores_invalid_progress_and_maps_ubuntu_configuration() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "de");
        let (tx, rx) = std::sync::mpsc::channel();
        wizard.job = Some(Job {
            events: rx,
            reply: std::sync::mpsc::channel().0,
        });
        for line in [
            "@@S configure",
            "@@P 66.0 Ubuntu",
            "@@P 41.0 old",
            "@@P NaN invalid",
            "@@P 105.0 excess",
            "@@P -1 invalid",
            "@@P x broken",
        ] {
            tx.send(Event::Line(line.into())).unwrap();
        }
        wizard.poll(&ctx);
        assert_eq!(wizard.stages.last().unwrap(), "system");
        assert_eq!(wizard.progress, 0.66);
        assert_eq!(wizard.status, "Ubuntu");
        assert!(wizard.job.is_some());
    }
    #[test]
    fn disconnected_workers_never_report_success_or_stay_busy() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.scan = Some(std::sync::mpsc::channel().1);
        wizard.page = 2;
        wizard.poll(&ctx);
        assert!(wizard.scan.is_none());
        assert!(!wizard.inventory.error.is_empty());
        assert!(!wizard.valid());
        wizard.job = Some(Job {
            events: std::sync::mpsc::channel().1,
            reply: std::sync::mpsc::channel().0,
        });
        wizard.page = 10;
        wizard.poll(&ctx);
        assert_eq!(wizard.page, 11);
        assert!(wizard.job.is_none() && !wizard.error.is_empty());
        assert!(wizard.show_log);
    }
    #[test]
    fn terms_checkbox_stays_visible_when_scrolling_or_resizing() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 1;
        for lang in ["ru", "de", "en", "es", "pl"] {
            wizard.f.language(lang);
            let consent = tr(lang, "Я прочитал(а) и принимаю условия использования");
            let hint = tr(lang, s(&cat()["tip"][1]));
            for size in [
                egui::vec2(1280., 749.),
                MIN_LAYOUT_SIZE,
                egui::vec2(800., 600.),
                egui::vec2(1366., 690.),
            ] {
                let mut first = None;
                for scroll in [false, true] {
                    let mut input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    };
                    if scroll {
                        input.events.push(egui::Event::PointerMoved(egui::pos2(
                            size.x * 0.6,
                            size.y * 0.4,
                        )));
                        input.events.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0., -720.),
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                    let frame = ctx.run(input, |ctx| wizard.shell(ctx));
                    let locate = |needle: &str| {
                        frame
                            .shapes
                            .iter()
                            .find_map(|shape| {
                                if let egui::Shape::Text(t) = &shape.shape {
                                    if t.galley.text() == needle {
                                        let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                                        assert!(
                                            shape.clip_rect.expand(1.).contains_rect(r),
                                            "clipped text: {needle}, {size:?}, {r:?}"
                                        );
                                        return Some(r);
                                    }
                                }
                                None
                            })
                            .unwrap_or_else(|| panic!("missing {needle} for {size:?}"))
                    };
                    let ack = locate(consent);
                    assert!(ack.bottom() < locate(hint).top());
                    assert_eq!(*first.get_or_insert(ack), ack);
                    assert!(!wizard.f.accepted && !wizard.valid());
                }
                let point = first.unwrap().center();
                for pressed in [true, false] {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        events: vec![
                            egui::Event::PointerMoved(point),
                            egui::Event::PointerButton {
                                pos: point,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| wizard.shell(ctx));
                }
                assert!(wizard.f.accepted && wizard.valid(), "{lang} at {size:?}");
                wizard.f.accepted = false;
            }
        }
    }

    #[test]
    fn small_drive_and_memory_hints_follow_the_selected_target() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.page = 4;
        wizard.f.mode = "whole".into();
        wizard.f.disk = "/dev/nvme0n1".into();
        wizard.inventory.disks[1]["size"] = json!(20 * GIB - 1);
        assert!(wizard.inventory.suitable().next().is_some());
        assert_eq!(wizard.navigation_tip(), DISK_TOO_SMALL);
        assert!(!wizard.valid());
        wizard.inventory.disks[1]["size"] = json!(20 * GIB);
        assert_ne!(wizard.navigation_tip(), DISK_TOO_SMALL);
        assert!(wizard.valid());
        wizard.page = 5;
        wizard.inventory.ram = 4095;
        assert!(wizard.navigation_tip().contains("Xfce"));
        wizard.inventory.ram = 4096;
        assert_eq!(wizard.navigation_tip(), s(&cat()["tip"][5]));
        wizard.f.edition(true);
        if !ubuntu() {
            assert!(wizard.navigation_tip().contains("Xfce"));
            assert!(!wizard.navigation_tip().contains("KDE"));
        }
    }

    #[test]
    fn localized_hints_fit_inside_navigation() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        let sizes = [
            MIN_LAYOUT_SIZE,
            egui::vec2(800., 600.),
            egui::vec2(1020., 690.),
            egui::vec2(1280., 720.),
        ];
        for size in sizes {
            for lang in ["ru", "en", "pl", "es", "de"] {
                wizard.f.language(lang);
                for variant in 0..14 {
                    wizard.uefi = variant != 13;
                    let page = match variant {
                        10 | 13 => 4,
                        11 | 12 => 5,
                        p => p,
                    };
                    wizard.f.edition(variant == 12);
                    wizard.inventory.ram = if variant == 11 { 2048 } else { 8192 };
                    wizard.f.disk = if variant == 10 { "/dev/sdc" } else { "" }.into();
                    if variant == 10 && wizard.f.disk_row(&wizard.inventory.disks).is_none() {
                        wizard.inventory.disks.push(json!({
                            "path":"/dev/sdc", "size":19 * GIB, "parts":[], "model":"HDD"
                        }));
                    }
                    wizard.page = page;
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    };
                    let frame = ctx.run(input, |ctx| wizard.shell(ctx));
                    let hint = tr(lang, wizard.navigation_tip());
                    if variant >= 10 && lang != "ru" {
                        assert_ne!(hint, wizard.navigation_tip());
                    }
                    let (bounds, clip) = frame
                        .shapes
                        .iter()
                        .find_map(|shape| {
                            if let egui::Shape::Text(t) = &shape.shape {
                                if t.galley.text() == hint {
                                    return Some((
                                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                                        shape.clip_rect,
                                    ));
                                }
                            }
                            None
                        })
                        .unwrap_or_else(|| panic!("missing hint for {lang}, {page}, {size:?}"));
                    assert!(
                        clip.expand(1.).contains_rect(bounds),
                        "clipped hint for {lang}, {page}, {size:?}: {bounds:?} vs {clip:?}"
                    );
                    assert!(bounds.top() > size.y * 0.65, "navigation obscures the form");
                }
            }
        }
    }

    #[test]
    fn check_all_pages_fit_the_horizontal_viewport() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.f.disk = "/dev/vda".into();
        wizard.f.mode = "whole".into();
        let mut problems = Vec::new();
        for lang in ["ru", "de", "en", "es", "pl"] {
            wizard.f.language(lang);
            for size in [
                MIN_LAYOUT_SIZE,
                egui::vec2(800., 600.),
                egui::vec2(1024., 718.),
                egui::vec2(1180., 780.),
                egui::vec2(1280., 749.),
            ] {
                for page in 0..=11 {
                    wizard.page = page;
                    let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
                    let input = egui::RawInput {
                        screen_rect: Some(viewport),
                        ..Default::default()
                    };
                    let frame = ctx.run(input, |ctx| wizard.shell(ctx));
                    assert!(!frame.shapes.is_empty());
                    for shape in frame.shapes {
                        if let egui::Shape::Text(t) = shape.shape {
                            let clip = shape.clip_rect.intersect(viewport);
                            let bounds = egui::Rect::from_min_size(t.pos, t.galley.size());
                            if bounds.bottom() <= clip.top() || bounds.top() >= clip.bottom() {
                                continue;
                            }
                            if bounds.right() > clip.right() + 1.
                                || bounds.left() < clip.left() - 1.
                            {
                                problems.push(format!(
                                    "{lang}/{page}/{size:?} {bounds:?} vs {clip:?}: {:.48}",
                                    t.galley.text()
                                ));
                            }
                        }
                    }
                }
            }
        }
        assert!(
            problems.is_empty(),
            "{} clipped labels:\n{}",
            problems.len(),
            problems.join("\n")
        );
    }
    #[test]
    fn manual_and_support_pages_fit_small_live_screens() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::new(&ctx, true, "ru");
        wizard.inventory = wizard.scan.take().unwrap().recv().unwrap();
        wizard.f.disk = "/dev/vda".into();
        wizard.f.mode = "manual".into();
        wizard.f.esp = "/dev/vda1".into();
        wizard.f.root = "/dev/vda3".into();
        wizard.error = "partition identity changed after GPT update".into();
        wizard.inventory.recovery = "interrupted".into();
        wizard.log.push_back(format!("@@E {}", "long-word".repeat(38)));
        wizard.show_log = true;
        // Only render with dummy inventory and no events, so the real export
        // controls are visible but no save, disk or network operation runs.
        wizard.dry = false;
        wizard.report = recovery::Export::Choose(vec![], "FurrOS-install".into());
        for lang in messages::SUPPORTED {
            wizard.f.language(lang);
            for size in [MIN_LAYOUT_SIZE, egui::vec2(1024., 718.), egui::vec2(1280., 800.)] {
                for page in [4,11] {
                    wizard.page = page;
                    let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO,size);
                    let mut frame=Default::default();
                    for _ in 0..3 {
                        let input = egui::RawInput {screen_rect:Some(viewport), ..Default::default()};
                        frame = ctx.run(input,|ctx|wizard.shell(ctx));
                    }
                    for shape in frame.shapes {
                        if let egui::Shape::Text(t)=shape.shape {
                            let clip=shape.clip_rect.intersect(viewport);
                            let r=egui::Rect::from_min_size(t.pos,t.galley.size());
                            if r.bottom()>clip.top() && r.top()<clip.bottom() {
                                assert!(r.right()<=clip.right()+1. && r.left()>=clip.left()-1.,
                                    "{lang}/{page} {size:?} {r:?} vs {clip:?}: {:.48}",t.galley.text());
                            }
                        }
                    }
                }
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
