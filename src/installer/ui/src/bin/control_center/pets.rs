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
#[path = "pets/dialog.rs"]
mod dialog;
#[path = "pets/release.rs"]
mod release;
#[path = "pets/wayland.rs"]
mod wayland;
#[path = "pets/x11.rs"]
mod x11;

fn socket() -> io::Result<PathBuf> {
    let root = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(root.join("furros-companion.sock"))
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
type Clips = [(usize, usize); 6];
#[cfg(test)]
fn frames(dir: &Path, size: u32) -> Result<Vec<RgbaImage>> {
    load_frames(dir, size, &mut [(0, 0); 6])
}
fn load_frames(dir: &Path, size: u32, clips: &mut Clips) -> Result<Vec<RgbaImage>> {
    *clips = [(0, 4), (4, 4), (8, 1), (9, 1), (10, 1), (11, 1)];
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
        ]
        .into_iter()
        .enumerate()
        {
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
    message: String,
    child: Option<std::process::Child>,
    running: bool,
    restart: Option<Instant>,
    applied: Option<(usize, u32, u32)>,
    last: Instant,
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
            message: String::new(),
            child: None,
            running: false,
            restart: None,
            applied: None,
            last: Instant::now() - Duration::from_secs(2),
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
    fn reload(&mut self) {
        self.list = vec![("FurrOS · Mint".into(), "@kitten".into())];
        self.list.extend(packs(&directory()));
        if directory() != release::path() {
            let shipped = packs(&release::path());
            self.list.extend(
                shipped
                    .iter()
                    .filter(|(_, path)| {
                        !path
                            .file_name()
                            .and_then(|v| v.to_str())
                            .and_then(|s| s.strip_suffix("-grid"))
                            .is_some_and(|stem| shipped.iter().any(|(_, p)| p.ends_with(stem)))
                    })
                    .cloned(),
            );
        }
        self.selected = 0;
        if let Ok(bytes) = fs::read(file().with_file_name("companion.json")) {
            if let Ok(settings) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                self.selected = self
                    .list
                    .iter()
                    .position(|(_, dir)| {
                        settings["pack"]
                            .as_str()
                            .is_some_and(|p| same_pack(Path::new(p), dir))
                    })
                    .unwrap_or_default();
                if let Some(size) = settings["size"].as_u64() {
                    self.size = size.clamp(48, 240) as u32
                }
                if let Some(speed) = settings["speed"].as_u64() {
                    self.speed = speed.clamp(10, 400) as u32
                }
            }
        }
        self.applied = Some((self.selected, self.size, self.speed));
        self.thumbs.clear();
    }
    fn start(&mut self) -> io::Result<()> {
        if send(b"ping").is_ok() {
            return Err(io::Error::other(tr("Сначала останови чибика.")));
        }
        let settings = file().with_file_name("companion.json");
        fs::create_dir_all(settings.parent().unwrap())?;
        let data = serde_json::json!({"pack":self.list[self.selected].1,"size":self.size,"speed":self.speed});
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
            for key in [
                "DISPLAY",
                "WAYLAND_DISPLAY",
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
            runner.arg("--").arg(exe);
            runner
        } else {
            use std::os::unix::process::CommandExt;
            let mut direct = Command::new(exe);
            direct.process_group(0);
            direct
        };
        self.child = Some(
            cmd.arg("--companion")
                .arg(&self.list[self.selected].1)
                .arg(self.size.to_string())
                .arg(self.speed.to_string())
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped())
                .spawn()?,
        );
        self.applied = Some((self.selected, self.size, self.speed));
        self.running = true;
        self.last = Instant::now();
        Ok(())
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(path) = self.picker.show(ui, true) {
            match choose(path) {
                Ok(()) => {
                    self.reload();
                    self.message.clear()
                }
                Err(e) => self.message = e.to_string(),
            }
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
        if self.list.is_empty() {
            self.reload()
        }
        if self.last.elapsed() > Duration::from_millis(750) {
            self.running = send(b"ping").is_ok();
            self.last = Instant::now();
        }
        if self
            .child
            .as_mut()
            .is_some_and(|c| c.try_wait().ok().flatten().is_some())
        {
            if let Ok(o) = self.child.take().unwrap().wait_with_output() {
                if !o.status.success() {
                    self.message = String::from_utf8_lossy(&o.stderr).into_owned();
                }
            }
            self.running = false;
        }
        if let Some(since) = self.restart {
            if send(b"ping").is_err() {
                self.restart = None;
                self.message = self
                    .start()
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_default();
            } else if since.elapsed() > Duration::from_secs(3) {
                self.restart = None;
                self.message = tr("Сначала останови чибика.").into();
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(80));
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        if self.thumbs.is_empty() {
            for (_, dir) in &self.list {
                let mut clips = [(0, 0); 6];
                let tex = load_frames(dir, 128, &mut clips).ok().map(|v| {
                    ui.ctx().load_texture(
                        dir.to_string_lossy(),
                        egui::ColorImage::from_rgba_unmultiplied(
                            [128, 128],
                            v[clips[2].0].as_raw(),
                        ),
                        egui::TextureOptions::NEAREST,
                    )
                });
                self.thumbs.push(tex);
            }
        }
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
                            if let Some(t) = &self.thumbs[idx] {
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
                if self.running {
                    design::badge(ui, tr("На рабочем столе"), AQUA);
                }
            });
            ui.add_enabled_ui(self.restart.is_none(), |ui| {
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
                if self.restart.is_some() {
                    ui.spinner();
                } else if self.running {
                    if self.applied != Some((self.selected, self.size, self.speed))
                        && ui
                            .add_enabled(
                                self.thumbs[self.selected].is_some(),
                                design::button(tr("Применить изменения"), AQUA),
                            )
                            .clicked()
                    {
                        if send(b"stop").is_ok() {
                            self.restart = Some(Instant::now());
                        }
                    }
                    if ui.add(design::button(tr("Остановить"), PINK)).clicked() {
                        let _ = send(b"stop");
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
                tr("Перетаскивай чибика мышкой. Клик — разговор или прыжок, правая кнопка — закрыть."),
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
            } else if !release::path().is_dir()
                && ui
                    .add(design::button(tr("Загрузить наборы FurrFX · 3,9 МБ"), PINK))
                    .clicked()
            {
                self.download = Some(std::thread::spawn(release::fetch));
            }
            if ui
                .add_enabled(!self.running, egui::Button::new(tr("Выбрать папку")))
                .on_hover_text(tr(
                    "Выбери папку chibis из FurrFX. Поддерживаются PNG и сетка sheet.png.",
                ))
                .clicked()
            {
                self.picker.open(personal::home("HOME", ""));
            }
            if ui
                .add_enabled(!self.running, egui::Button::new(tr("Обновить список")))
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
struct Motion {
    clips: Clips,
    action: usize,
    talk: dialog::Talk,
    x: f32,
    right: bool,
    speed: f32,
    size: i32,
    tick: Instant,
    start: Instant,
    jump: Option<Instant>,
    stop: bool,
    drag: Option<(f32, f32)>,
    height: f32,
    moved: bool,
    velocity: f32,
}
impl Motion {
    fn press(&mut self, x: f32, y: f32) {
        self.drag = Some((x, y));
        self.jump = None;
        self.velocity = 0.;
        self.moved = false;
    }
    fn motion(&mut self, x: f32, y: f32) {
        if let Some((u, v)) = self.drag {
            if (x - u).abs() + (y - v).abs() > 3. || self.moved {
                self.x += x - u;
                self.height = (self.height + v - y).clamp(0., 3000.);
                self.talk.hide();
                self.moved = true;
            }
        }
    }
    fn release(&mut self) {
        if self.drag.take().is_some() && !self.moved && !self.talk.click() {
            self.jump = Some(Instant::now())
        }
    }
    fn step(&mut self, width: i32) -> (i32, i32, usize) {
        let (x, y, action) = self.pose(width);
        if self.action != action {
            self.action = action;
            self.start = Instant::now();
        }
        let (base, n) = self.clips[action];
        (
            x,
            y,
            base + (self.start.elapsed().as_millis() / self.talk.frame_ms % n as u128) as usize,
        )
    }
    fn pose(&mut self, width: i32) -> (i32, i32, usize) {
        let dt = self.tick.elapsed().as_secs_f32().min(0.1);
        self.tick = Instant::now();
        let edge = (width - self.size).max(0) as f32;
        self.x = self.x.clamp(0., edge);
        if self.drag.is_some() {
            return (
                self.x as i32,
                self.height as i32,
                if self.moved { 4 } else { 2 },
            );
        }
        if self.height > 0. {
            self.velocity += 1250. * dt;
            self.height = (self.height - self.velocity * dt).max(0.);
            return (self.x as i32, self.height as i32, 5);
        }
        if self.jump.is_none() {
            let action = self.talk.tick(dt, &mut self.right);
            if action != 0 {
                return (self.x as i32, 0, action);
            }
        }
        self.x = (self.x + dt * self.speed * if self.right { 1. } else { -1. }).clamp(0., edge);
        if self.x >= edge {
            self.right = false
        } else if self.x <= 0. {
            self.right = true
        }
        if let Some(t) = self.jump {
            let u = t.elapsed().as_secs_f32() / 0.72;
            if u < 1. {
                return (self.x as i32, (4. * u * (1. - u) * 110.) as i32, 3);
            }
            self.jump = None
        }
        (self.x as i32, 0, if self.right { 0 } else { 1 })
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
fn stopped(s: &UnixDatagram) -> bool {
    let mut b = [0; 16];
    while let Ok(n) = s.recv(&mut b) {
        if &b[..n] == b"stop" {
            return true;
        }
    }
    false
}
pub(super) fn run(args: &[String]) -> Result<()> {
    let [dir, size, speed] = args else {
        return Err("Invalid arguments".into());
    };
    let size = size.parse::<u32>()?.clamp(48, 240);
    let mut clips = [(0, 0); 6];
    let frames: Vec<_> = load_frames(Path::new(dir), size, &mut clips)?
        .iter()
        .map(pixels)
        .collect();
    let mut m = Motion {
        clips,
        action: 0,
        talk: dialog::Talk::load(Path::new(dir)),
        x: 24.,
        right: true,
        speed: speed.parse::<u32>()?.clamp(10, 400) as f32,
        size: size as i32,
        tick: Instant::now(),
        start: Instant::now(),
        jump: None,
        stop: false,
        drag: None,
        height: 0.,
        moved: false,
        velocity: 0.,
    };
    let path = socket()?;
    let lock = fs::File::create(path.with_extension("lock"))?;
    lock.try_lock()?;
    if path.exists() {
        fs::remove_file(&path)?
    }
    let socket = UnixDatagram::bind(&path)?;
    socket.set_nonblocking(true)?;
    let result = if env::var_os("WAYLAND_DISPLAY").is_some() {
        wayland::show(&socket, &mut m, &frames)
    } else {
        x11::show(&socket, &mut m, &frames)
    };
    let _ = fs::remove_file(path);
    result
}

#[test]
fn companion_inputs_and_small_displays() {
    let mut m = Motion {
        clips: [(0, 4), (4, 4), (8, 1), (9, 1), (10, 1), (11, 1)],
        action: 0,
        talk: dialog::Talk::load(Path::new("@kitten")),
        x: 10.,
        right: true,
        speed: 70.,
        size: 96,
        tick: Instant::now(),
        start: Instant::now(),
        jump: None,
        stop: false,
        drag: None,
        height: 0.,
        moved: false,
        velocity: 0.,
    };
    assert_eq!(m.step(50).0, 0);
    m.press(5., 6.);
    m.motion(30., -60.);
    assert_eq!(m.step(800), (25, 66, 10));
    m.release();
    assert_eq!(m.step(800).2, 11);
    for _ in 0..8 {
        m.tick = Instant::now() - Duration::from_millis(100);
        m.step(800);
    }
    assert_eq!(m.height, 0.);
    m.press(1., 1.);
    m.release();
    assert_eq!(m.step(800).2, 9);
    let all = frames(Path::new("@kitten"), 64).unwrap();
    assert_eq!(all.len(), 12);
    assert_eq!(pixels(&all[0]).len(), 64 * 64 * 4);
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
