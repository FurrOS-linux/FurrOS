//! Small, unprivileged companion. Packs are data only. Never run pack scripts.
use super::*;
use image::{imageops::FilterType, Rgba, RgbaImage};
use std::{
    io::Write,
    os::unix::net::UnixDatagram,
    path::PathBuf,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[path = "pets/behavior.rs"]
mod behavior;
#[path = "pets/dialog.rs"]
mod dialog;
#[path = "pets/flight.rs"]
mod flight;
#[path = "pets/gestures.rs"]
mod gestures;
#[path = "pets/packs_ui.rs"]
mod packs_ui;
#[path = "pets/presence.rs"]
mod presence;
use behavior::Motion;
use presence::Status;

#[derive(Clone, Copy, Default, PartialEq)]
struct Preferences {
    float: bool,
    roam: bool,
}
impl Preferences {
    fn read(value: &serde_json::Value) -> Self {
        Self {
            float: value["float"].as_bool().unwrap_or(false),
            roam: value["roam"].as_bool().unwrap_or(false),
        }
    }
}
#[path = "pets/release.rs"]
mod release;
#[path = "pets/wayland.rs"]
mod wayland;
#[path = "pets/x11.rs"]
mod x11;

fn session_key(wayland: Option<String>, x11: Option<String>) -> io::Result<String> {
    use std::hash::{Hash, Hasher};
    let display = wayland
        .filter(|s| !s.is_empty())
        .map(|s| ("wayland", s))
        .or_else(|| x11.filter(|s| !s.is_empty()).map(|s| ("x11", s)))
        .ok_or(io::ErrorKind::NotFound)?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    display.hash(&mut hash);
    Ok(format!("furros-companion-{:016x}", hash.finish()))
}
fn session() -> io::Result<String> {
    session_key(crate::wayland_display(), env::var("DISPLAY").ok())
}
#[test]
fn separate_companion_sessions() {
    let key = |w: &str| session_key(Some(w.to_owned()), Some(":1".into())).unwrap();
    assert_ne!(key("wayland-0"), key("wayland-1"));
    assert_ne!(key(":1"), key(""));
    assert!(!key("/tmp/example").contains('/'));
    assert_eq!(key(""), session_key(None, Some(":1".into())).unwrap());
    assert_ne!(key(""), session_key(None, Some(":2".into())).unwrap());
    assert!(session_key(Some(String::new()), Some(String::new())).is_err());
    assert!(session_key(None, None).is_err());
}
fn socket() -> io::Result<PathBuf> {
    let root = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(root.join(format!("{}.sock", session()?)))
}
fn send(data: &[u8]) -> io::Result<()> {
    let sender = UnixDatagram::unbound()?;
    sender.set_nonblocking(true)?;
    sender.send_to(data, socket()?)?;
    Ok(())
}
fn file() -> PathBuf {
    personal::home("XDG_CONFIG_HOME", ".config").join("furros/chibis-dir")
}
fn directory() -> PathBuf {
    fs::read_to_string(file())
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| personal::home("XDG_DATA_HOME", ".local/share").join("FurrFX/chibis"))
}
fn choose(mut path: PathBuf) -> io::Result<()> {
    if path.join("bin/chibis").is_dir() {
        path.push("bin")
    }
    if path.join("chibis").is_dir() {
        path.push("chibis")
    }
    if !path.is_absolute() || packs(&path).is_empty() {
        return Err(io::Error::other(tr("Нет совместимых пакетов FurrFX.")));
    }
    fs::create_dir_all(file().parent().unwrap())?;
    fs::write(file(), path.as_os_str().as_encoded_bytes())
}
fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .filter_map(|s| s.split('#').next()?.trim().split_once(':'))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.trim().trim_matches(['"', '\'']))
}
fn packs(root: &Path) -> Vec<(String, PathBuf)> {
    let mut dirs = vec![root.to_owned()];
    dirs.extend(
        fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .take(100)
            .map(|e| e.path()),
    );
    let mut result = vec![];
    for dir in dirs {
        let conf = dir.join("conf.yml");
        if !conf
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 65536)
        {
            continue;
        }
        let Ok(txt) = fs::read_to_string(conf) else {
            continue;
        };
        if let Some(name) = field(&txt, "name") {
            let credit = field(&txt, "author").unwrap_or("FurrFX");
            if dir.join("assets/idle.png").is_file() || dir.join("assets/sheet.png").is_file() {
                result.push((format!("{name} · {credit}"), dir));
            }
        }
    }
    result.sort();
    result
}
// Original 16x16 pixel kitten. Paws alternate and the tail flicks while walking.
fn kitten(frame: usize) -> RgbaImage {
    let mut img = RgbaImage::new(16, 16);
    for (y, row) in [
        "                ",
        "   ##      ##   ",
        "   #p######p#   ",
        "   #ppaaaaap#   ",
        "  #aaaaaaaaaa#  ",
        "  #a##aaaa##a#  ",
        "  #a##awwa##a#  ",
        "  #ppwwppwwpp#  ",
        "   #awwwwwwa#   ",
        "    ##pppp##    ",
        " #  #aappaa#    ",
        " #a##aawwaa#    ",
        "  #aaaawwwaa#   ",
        "   #########    ",
    ]
    .iter()
    .enumerate()
    {
        for (x, c) in row.bytes().enumerate() {
            let color = match c {
                b'#' => [44, 20, 43, 255],
                b'a' => [127, 240, 240, 255],
                b'p' => [255, 140, 190, 255],
                b'w' => [255, 243, 234, 255],
                _ => continue,
            };
            img.put_pixel(x as u32, y as u32, Rgba(color));
        }
    }
    for x in [5, 10] {
        for k in 0..2 {
            img.put_pixel(
                x + k,
                14 + u32::from((frame + x as usize) % 2 == 0),
                Rgba([255, 140, 190, 255]),
            );
        }
    }
    if frame % 2 == 0 {
        img.put_pixel(1, 9, Rgba([255, 140, 190, 255]));
    }
    img
}
fn decode(path: &Path) -> Result<RgbaImage> {
    if !path.is_file() || path.metadata()?.len() > 12 * 1024 * 1024 {
        return Err("Invalid PNG".into());
    }
    let mut reader = image::ImageReader::open(path)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(67108864);
    reader.limits(limits);
    Ok(reader.decode()?.into_rgba8())
}
// Six classic FurrFX clips, then optional hover and directional flight clips.
type Clips = [(usize, usize); 9];
#[cfg(test)]
fn frames(dir: &Path, size: u32) -> Result<Vec<RgbaImage>> {
    load_frames(dir, size, &mut [(0, 0); 9])
}
fn load_frames(dir: &Path, size: u32, clips: &mut Clips) -> Result<Vec<RgbaImage>> {
    pack_frames(dir, size, clips, false)
}
fn pack_frames(dir: &Path, size: u32, clips: &mut Clips, playback: bool) -> Result<Vec<RgbaImage>> {
    *clips = [
        (0, 4),
        (4, 4),
        (8, 1),
        (9, 1),
        (10, 1),
        (11, 1),
        (0, 0),
        (0, 0),
        (0, 0),
    ];
    let mut images = vec![];
    let built_in = dir == Path::new("@kitten");
    if built_in {
        for i in 0..12 {
            let img = kitten(i);
            images.push(if (4..8).contains(&i) {
                image::imageops::flip_horizontal(&img)
            } else {
                img
            });
        }
    } else {
        let conf_path = dir.join("conf.yml");
        if !conf_path.is_file() || conf_path.metadata()?.len() > 65536 {
            return Err("Invalid pack".into());
        }
        let conf = fs::read_to_string(conf_path)?;
        let sheet = if field(&conf, "assets_type") == Some("grid") {
            let count = |key| {
                field(&conf, key)
                    .and_then(|v| v.parse::<u32>().ok())
                    .filter(|n| (1..=128).contains(n))
                    .ok_or("Grid")
            };
            Some((
                decode(&dir.join("assets/sheet.png"))?,
                count("columns")?,
                count("rows")?,
            ))
        } else {
            None
        };
        for (slot, key) in [
            "walk-right",
            "walk-left",
            "idle",
            "speaking",
            "drag",
            "fall",
            "hover",
            "fly-right",
            "fly-left",
        ]
        .into_iter()
        .enumerate()
        {
            if slot >= 6 && field(&conf, key).is_none() {
                continue;
            }
            let default_path = format!("assets/{key}.png");
            let fallback = if sheet.is_some() {
                field(&conf, "nofile")
                    .or_else(|| field(&conf, "idle"))
                    .unwrap_or("0")
            } else {
                &default_path
            };
            let values = field(&conf, key)
                .unwrap_or(fallback)
                .trim_matches(['[', ']'])
                .split(',')
                .map(|s| s.trim().trim_matches(['"', char::from(39)]))
                .collect::<Vec<_>>();
            if values.len() > 64 || images.len() + values.len() > 128 {
                return Err("Too many frames".into());
            }
            clips[slot] = (images.len(), values.len());
            for token in values {
                let img = if let Some((sheet, c, r)) = &sheet {
                    let index = token.parse::<u32>().unwrap_or(0);
                    let (w, h) = (sheet.width() / c, sheet.height() / r);
                    if index >= c * r || w == 0 || h == 0 {
                        return Err("Invalid grid index".into());
                    }
                    image::imageops::crop_imm(sheet, index % c * w, index / c * h, w, h).to_image()
                } else {
                    let name = token
                        .strip_prefix("assets/")
                        .filter(|s| {
                            !s.contains('/')
                                && (s.ends_with(".png")
                                    || s.ends_with(".jpg")
                                    || s.ends_with(".jpeg"))
                        })
                        .unwrap_or("idle.png");
                    let p = dir.join("assets").join(name);
                    decode(
                        if p.is_file() {
                            p
                        } else if dir.join("assets/nofile.png").is_file() {
                            dir.join("assets/nofile.png")
                        } else {
                            dir.join("assets/idle.png")
                        }
                        .as_path(),
                    )?
                };
                let factor = size as f32 / img.width().max(img.height()) as f32;
                let scaled = image::imageops::resize(
                    &img,
                    ((img.width() as f32 * factor).round() as u32).max(1),
                    ((img.height() as f32 * factor).round() as u32).max(1),
                    FilterType::Triangle,
                );
                let mut canvas = RgbaImage::new(size, size);
                image::imageops::overlay(
                    &mut canvas,
                    &scaled,
                    ((size - scaled.width()) / 2).into(),
                    (size - scaled.height()).into(),
                );
                images.push(canvas);
            }
        }
        if playback {
            flight::legacy_wings(dir, &conf, &mut images, clips);
        }
    }
    Ok(images
        .into_iter()
        .map(|img| {
            image::imageops::resize(
                &img,
                size,
                size,
                if built_in {
                    FilterType::Nearest
                } else {
                    FilterType::Triangle
                },
            )
        })
        .collect())
}
pub(super) struct Panel {
    picker: picker::Picker,
    download: Option<std::thread::JoinHandle<io::Result<()>>>,
    list: Vec<(String, PathBuf)>,
    selected: usize,
    size: u32,
    speed: u32,
    thumbs: Vec<Option<egui::TextureHandle>>,
    scan: Option<std::sync::mpsc::Receiver<io::Result<packs_ui::Catalog>>>,
    decoding: Option<std::sync::mpsc::Receiver<packs_ui::Preview>>,
    stamps: Vec<Option<packs_ui::Stamp>>,
    waiting: Vec<bool>,
    shipped: bool,
    message: String,
    child: Option<std::sync::mpsc::Receiver<io::Result<std::process::Output>>>,
    monitor: presence::Monitor,
    stopping: Option<(Instant, bool)>,
    prefs: Preferences,
    applied: Option<(usize, u32, u32, Preferences)>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            list: vec![],
            picker: Default::default(),
            download: None,
            selected: 0,
            size: 96,
            speed: 70,
            thumbs: vec![],
            decoding: None,
            scan: None,
            stamps: vec![],
            waiting: vec![],
            shipped: false,
            message: String::new(),
            child: None,
            monitor: presence::Monitor::default(),
            stopping: None,
            prefs: Preferences::default(),
            applied: None,
        }
    }
}
fn same_pack(path: &Path, candidate: &Path) -> bool {
    if path == candidate {
        return true;
    }
    path.starts_with(release::path())
        && candidate.starts_with(release::path())
        && path.to_str().and_then(|s| s.strip_suffix("-grid")) == candidate.to_str()
}
impl Panel {
    fn stop(&mut self, restart: bool) {
        match send(b"stop") {
            Ok(()) => {
                self.stopping = Some((Instant::now(), restart));
                self.message.clear();
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    fn start(&mut self) -> io::Result<()> {
        if self.child.is_some() || presence::occupied(&socket()?)? {
            return Err(io::Error::other(tr("Сначала останови чибика.")));
        }
        let settings = file().with_file_name("companion.json");
        fs::create_dir_all(settings.parent().unwrap())?;
        let data = serde_json::json!({"pack":self.list[self.selected].1,"size":self.size,"speed":self.speed,"float":self.prefs.float,"roam":self.prefs.roam});
        fs::write(settings, data.to_string())?;
        let exe = env::current_exe()?;
        // A graphical launcher can stop the entire app cgroup on window close.
        // Let the session manager own the companion, independent of this window.
        let mut cmd = if Path::new("/usr/bin/systemd-run").is_file()
            && env::var_os("XDG_RUNTIME_DIR")
                .is_some_and(|p| PathBuf::from(p).join("systemd/private").exists())
        {
            let mut runner = Command::new("/usr/bin/systemd-run");
            runner.args([
                "--user",
                "--quiet",
                "--collect",
                "--wait",
                "--no-ask-password",
                "--service-type=exec",
                "--description=FurrOS Companion",
                "--expand-environment=no",
            ]);
            runner.arg(format!("--unit={}.service", session()?));
            for key in [
                "DISPLAY",
                "XAUTHORITY",
                "XDG_SESSION_TYPE",
                "XDG_CURRENT_DESKTOP",
                "XDG_CONFIG_HOME",
                "XDG_DATA_HOME",
            ] {
                if env::var_os(key).is_some() {
                    runner.arg(format!("--setenv={key}"));
                }
            }
            if crate::wayland_display().is_some() {
                runner.arg("--setenv=WAYLAND_DISPLAY");
            } else {
                runner.arg("--property=UnsetEnvironment=WAYLAND_DISPLAY");
            }
            runner.arg("--").arg(exe);
            runner
        } else {
            use std::os::unix::process::CommandExt;
            let mut direct = Command::new(exe);
            direct.process_group(0);
            direct
        };
        let child = cmd
            .arg("--companion")
            .arg(&self.list[self.selected].1)
            .arg(self.size.to_string())
            .arg(self.speed.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _ = tx.send(child.wait_with_output());
        });
        self.child = Some(rx);
        self.applied = Some((self.selected, self.size, self.speed, self.prefs));
        self.monitor.started(Instant::now());
        Ok(())
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(path) = self.picker.show(ui, true) {
            self.message.clear();
            self.scan_packs(Some(path));
        }
        if self.download.as_ref().is_some_and(|job| job.is_finished()) {
            let result = self
                .download
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(io::ErrorKind::Interrupted.into()));
            match result {
                Ok(()) => {
                    self.reload();
                    self.message = tr("Готово.").into()
                }
                Err(e) => self.message = e.to_string(),
            }
        }
        if self.list.is_empty() && self.scan.is_none() {
            self.reload();
        }
        if !self.catalog_ready(ui.ctx()) {
            ui.spinner();
            return;
        }
        if let Some(rx) = &self.child {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                result => {
                    self.child = None;
                    self.monitor = presence::Monitor::default();
                    match result {
                        Ok(Ok(o)) if !o.status.success() => {
                            self.message = String::from_utf8_lossy(&o.stderr).into_owned()
                        }
                        Ok(Err(e)) => self.message = e.to_string(),
                        _ => {}
                    }
                }
            }
        }
        if let Some((since, restart)) = self.stopping {
            if self.child.is_none()
                && socket()
                    .and_then(|p| presence::occupied(&p))
                    .is_ok_and(|v| !v)
            {
                self.stopping = None;
                self.monitor = presence::Monitor::default();
                if restart {
                    self.message = self
                        .start()
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_default();
                }
            } else if since.elapsed() > Duration::from_secs(3) {
                self.stopping = None;
                self.message = tr("Остановка чибика не подтверждена.").into();
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(80));
            }
        }
        let now = Instant::now();
        let status = socket()
            .map(|p| self.monitor.poll(&p, now))
            .unwrap_or(Status::Unconfirmed);
        let idle = status == Status::Offline && self.child.is_none() && self.stopping.is_none();
        ui.ctx().request_repaint_after(self.monitor.delay(now));
        let count = (ui.available_width() / 174.).floor().clamp(1., 4.) as usize;
        let ids: Vec<_> = (0..self.list.len()).collect();
        for row in ids.chunks(count.min(ids.len())) {
            ui.columns(count.min(ids.len()), |cols| {
                for (ui, &idx) in cols.iter_mut().zip(row) {
                    let on = self.selected == idx;
                    let (name, artist) = self.list[idx]
                        .0
                        .split_once(" · ")
                        .unwrap_or((&self.list[idx].0, ""));
                    let (name, artist) = if idx == 0 {
                        ("Mint", "FurrOS")
                    } else {
                        (name, artist)
                    };
                    let frame = design::panel(on).inner_margin(10).show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.spacing_mut().item_spacing.y = 5.;
                            let h = ui.available_width().min(112.);
                            if self.waiting[idx] {
                                ui.spinner();
                            } else if let Some(t) = &self.thumbs[idx] {
                                ui.image((t.id(), egui::vec2(h, h)));
                            } else {
                                ui.colored_label(WARN, tr("Нет совместимых пакетов FurrFX."));
                            }
                            ui.label(
                                RichText::new(name)
                                    .color(if on { PINK } else { INK })
                                    .font(bold(19.)),
                            );
                            ui.label(RichText::new(artist).font(normal(14.)).color(DIM));
                        });
                    });
                    let r =
                        ui.interact(frame.response.rect, ui.id().with(idx), egui::Sense::click());
                    if r.hovered() || r.has_focus() {
                        ui.painter().rect_stroke(
                            r.rect,
                            17,
                            egui::Stroke::new(2.5_f32, AQUA),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if r.clicked() {
                        self.selected = idx;
                        self.message.clear();
                    }
                }
            });
        }
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                design::title(ui, tr("Настройки чибика"), 20.);
                match status {
                    Status::Responding => design::badge(ui, tr("Чибик отвечает"), AQUA),
                    Status::Checking => design::badge(ui, tr("Проверяем связь с чибиком…"), DIM),
                    Status::Unconfirmed => design::badge(ui, tr("Чибик не отвечает"), WARN),
                    Status::Offline => {}
                }
            });
            ui.add_enabled_ui(self.stopping.is_none(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(
                        &mut self.prefs.float,
                        tr("Парить на месте после перетаскивания"),
                    );
                    if self.prefs.float {
                        ui.checkbox(&mut self.prefs.roam, tr("Летать поблизости и возвращаться"));
                    }
                });
                let cols = if ui.available_width() > 560. { 2 } else { 1 };
                for group in [
                    ("Размер", &mut self.size, 48..=240),
                    ("Скорость", &mut self.speed, 10..=400),
                ]
                .chunks_mut(cols)
                {
                    ui.columns(cols, |cols| {
                        for (ui, (label, value, range)) in cols.iter_mut().zip(group) {
                            ui.spacing_mut().slider_width =
                                (ui.available_width() - 148.).clamp(70., 265.);
                            ui.add(egui::Slider::new(*value, range.clone()).text(tr(label)));
                        }
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                if self.stopping.is_some() {
                    ui.spinner();
                } else if !idle {
                    if status == Status::Responding
                        && self.applied != Some((self.selected, self.size, self.speed, self.prefs))
                        && ui
                            .add_enabled(
                                self.thumbs[self.selected].is_some(),
                                design::button(tr("Применить изменения"), AQUA),
                            )
                            .clicked()
                    {
                        self.stop(true);
                    }
                    if ui.add(design::button(tr("Остановить"), PINK)).clicked() {
                        self.stop(false);
                    }
                } else if ui
                    .add_enabled(
                        self.thumbs[self.selected].is_some(),
                        design::button(tr("Показать на рабочем столе"), AQUA),
                    )
                    .clicked()
                {
                    self.message = self
                        .start()
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_default();
                }
            });
            ui.colored_label(
                DIM,
                tr("Чибик живёт на одном экране. Перетаскивай его мышкой. Клик — разговор или прыжок, правая кнопка — закрыть."),
            );
        });
        if !self.message.is_empty() {
            ui.colored_label(WARN, &self.message);
        }
        if self.download.is_some() {
            progress::bar(ui, release::fraction(), true);
        }
        ui.horizontal_wrapped(|ui| {
            if self.download.is_some() {
                ui.label("GitHub · FurrFX");
            } else if !self.shipped
                && ui
                    .add(design::button(tr("Загрузить наборы FurrFX · 3,9 МБ"), PINK))
                    .clicked()
            {
                self.download = Some(std::thread::spawn(release::fetch));
            }
            if ui
                .add_enabled(
                    idle && self.download.is_none(),
                    egui::Button::new(tr("Выбрать папку")),
                )
                .on_hover_text(tr(
                    "Выбери папку chibis из FurrFX. Поддерживаются PNG и сетка sheet.png.",
                ))
                .clicked()
            {
                self.picker.open(personal::home("HOME", ""));
            }
            if ui
                .add_enabled(
                    idle && self.download.is_none(),
                    egui::Button::new(tr("Обновить список")),
                )
                .clicked()
            {
                self.reload();
            }
            ui.hyperlink_to(
                "FurrFX · @fuckmemrix",
                "https://github.com/alexmoondev/furrfx/releases/tag/pre-release",
            );
        });
    }
}
fn pixels(img: &RgbaImage) -> Vec<u8> {
    img.pixels()
        .flat_map(|p| {
            let [r, g, b, a] = p.0;
            let mul = |c| ((c as u16 * a as u16 + 127) / 255) as u8;
            [mul(b), mul(g), mul(r), a]
        })
        .collect()
}
fn stopped(s: &UnixDatagram, m: &mut Motion) -> bool {
    m.stop || presence::drain(s)
}
pub(super) fn run(args: &[String]) -> Result<()> {
    let [dir, size, speed] = args else {
        return Err("Invalid arguments".into());
    };
    let size = size.parse::<u32>()?.clamp(48, 240);
    let mut clips = [(0, 0); 9];
    let sprites = pack_frames(Path::new(dir), size, &mut clips, true)?;
    let frames: Vec<_> = sprites.iter().map(pixels).collect();
    drop(sprites);
    let prefs = fs::read(file().with_file_name("companion.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .map(|v| Preferences::read(&v))
        .unwrap_or_default();
    let mut m = Motion::new(clips, Path::new(dir), speed.parse()?, size, prefs);
    let path = socket()?;
    let lock = fs::File::create(path.with_extension("lock"))?;
    lock.try_lock()?;
    if let Ok(meta) = path.symlink_metadata() {
        use std::os::unix::fs::FileTypeExt;
        if !meta.file_type().is_socket() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        fs::remove_file(&path)?
    }
    let socket = UnixDatagram::bind(&path)?;
    socket.set_nonblocking(true)?;
    let result = if crate::wayland_display().is_some() {
        wayland::show(&socket, &mut m, &frames)
    } else {
        x11::show(&socket, &mut m, &frames)
    };
    let _ = fs::remove_file(path);
    result
}

#[test]
fn grid_settings_select_the_matching_release_card() {
    let dir = release::path();
    assert!(same_pack(&dir.join("wing-grid"), &dir.join("wing")));
    assert!(!same_pack(&dir.join("wing-grid"), &dir.join("pur2")));
    assert!(!same_pack(
        Path::new("/custom/wing-grid"),
        Path::new("/custom/wing")
    ));
}
