//! Installer artwork and profiles, with user-only wallpaper and template operations.
use super::*;
#[path = "playback.rs"]
mod playback;
#[path = "../../preview.rs"]
mod preview;
#[path = "profiles.rs"]
mod profiles;
#[path = "solid.rs"]
mod solid;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{mpsc, LazyLock},
    time::Duration,
};
pub(super) static DATA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/personal.json"))).unwrap()
});
const BG_DIR: &str = "/usr/share/backgrounds/furros";
const HELPERS: &str = "/usr/lib/furros/wallpapers";
fn localized(s: &str) -> &str {
    DATA["translations"][s][i18n::locale()]
        .as_str()
        .unwrap_or(s)
}
pub(super) fn greeter() -> Option<PathBuf> {
    fs::read_link("/etc/systemd/system/display-manager.service").ok()
}
pub(super) fn profile(id: &str) -> Option<&'static Value> {
    DATA["profiles"]
        .as_array()?
        .iter()
        .find(|p| p["id"] == id && p["session"].is_string())
}
fn checked(cmd: &mut Command) -> io::Result<String> {
    let o = cmd.output()?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_owned())
    } else {
        Err(io::Error::other(format!(
            "{} · {}",
            o.status,
            String::from_utf8_lossy(&o.stderr).trim()
        )))
    }
}
pub(super) fn verified(id: &str, base: Base) -> io::Result<String> {
    let p = profile(id).ok_or(io::ErrorKind::InvalidInput)?;
    let session = if base == Base::Ubuntu {
        include_str!("../../../../rust/ubuntu-desktops.tsv")
            .lines()
            .filter_map(|s| s.split_once('\t'))
            .find(|(k, _)| *k == id)
            .and_then(|(_, v)| v.split('\t').next())
    } else {
        p["session"].as_str()
    }
    .ok_or(io::ErrorKind::InvalidInput)?;
    profiles::verify(Path::new("/"), session, p["x11"] == true, base, id)
}
pub(super) fn session_label(file: &Path, protocol: &str) -> Option<String> {
    profiles::verify_file(Path::new("/"), file, "", protocol).ok()
}
pub(super) fn prepare(id: &str, base: Base) -> io::Result<String> {
    let name = verified(id, base)?;
    let result = profiles::install(Path::new("/"), &home("XDG_CONFIG_HOME", ".config"), id)?;
    let mut msg = tr("На экране входа выбери «{}» в меню сеансов.").replace("{}", &name);
    if result > 0 {
        msg.push_str(&format!("  {} {result}", tr("Сохранено своих файлов")));
    }
    Ok(msg)
}
pub(super) fn home(var: &str, fallback: &str) -> PathBuf {
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(fallback))
}
fn current() -> String {
    for path in [
        home("XDG_CONFIG_HOME", ".config").join("furros/wallpaper.conf"),
        "/etc/furros/settings.conf".into(),
    ] {
        if let Ok(text) = fs::read_to_string(path) {
            if let Some(value) = text.lines().find_map(|s| s.strip_prefix("WALLPAPER=")) {
                return fs::canonicalize(value)
                    .unwrap_or_else(|_| value.into())
                    .to_string_lossy()
                    .into_owned();
            }
        }
    }
    String::new()
}
fn layer_player(d: &str, wayland: bool) -> bool {
    wayland
        && ["niri", "cosmic", "sway", "hyprland", "cinnamon"]
            .iter()
            .any(|id| d.contains(id))
}
#[test]
fn cinnamon_video_requires_wayland() {
    assert!(layer_player("x-cinnamon", true));
    assert!(!layer_player("x-cinnamon", false));
    assert!(!layer_player("gnome", true));
    assert!(layer_player("cosmic", true));
}

fn player(d: &str) -> bool {
    if d.contains("plasma") || d.contains("kde") {
        return Path::new(
            "/usr/share/plasma/wallpapers/luisbocanegra.smart.video.wallpaper.reborn",
        )
        .is_dir();
    }
    if ["awesome", "qtile", "bspwm", "i3"]
        .iter()
        .any(|id| d.contains(id))
    {
        return ["/usr/bin/xwinwrap", "/usr/bin/mpv"]
            .iter()
            .all(|p| Path::new(p).is_file());
    }
    layer_player(d, crate::wayland_display().is_some()) && Path::new("/usr/bin/mpvpaper").is_file()
}
fn verified_clip(path: &Path, metadata: &Value) -> bool {
    let Some(size) = metadata["size"].as_u64().filter(|n| *n > 0) else {
        return false;
    };
    let Some(sum) = metadata["sha256"].as_str().filter(|s| s.len() == 64) else {
        return false;
    };
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == size)
    {
        return false;
    }
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    Command::new("/usr/bin/sha256sum")
        .stdin(file)
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout.get(..64) == Some(sum.as_bytes()))
}
#[test]
fn local_videos_require_matching_hash_and_length() {
    let dir = env::temp_dir().join(format!("furros-video-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("test.mp4");
    fs::write(&file, b"abc").unwrap();
    let row = serde_json::json!({"size":3, "sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"});
    assert!(verified_clip(&file, &row));
    fs::write(&file, b"xyz").unwrap();
    assert!(!verified_clip(&file, &row));
    assert!(!verified_clip(&file, &Value::Null));
    fs::remove_dir_all(dir).unwrap();
}
fn video(stem: &str) -> Option<PathBuf> {
    if !DATA["animated"].as_array()?.iter().any(|v| v[0] == stem) {
        return None;
    }
    let name = format!("{stem}.mp4");
    let manifest: Value =
        serde_json::from_slice(&fs::read(format!("{BG_DIR}/animated/video-manifest.json")).ok()?)
            .ok()?;
    let metadata = &manifest["videos"][&name];
    for dir in [
        format!("{BG_DIR}/animated"),
        "/var/lib/furros/wallpapers".into(),
    ] {
        let p = Path::new(&dir).join(&name);
        if verified_clip(&p, metadata) {
            return Some(p);
        }
    }
    let dest = home("XDG_CACHE_HOME", ".cache")
        .join("furros/wallpapers")
        .join(&name);
    let ok = Command::new(format!("{HELPERS}/furros-wallpaper-assets"))
        .arg(format!("{BG_DIR}/animated/video-manifest.json"))
        .arg(name)
        .arg(&dest)
        .status()
        .is_ok_and(|s| s.success());
    (ok && verified_clip(&dest, metadata)).then_some(dest)
}
fn apply(path: &str, animated: bool) -> io::Result<String> {
    let p = Path::new(path);
    if !p.is_absolute() || !p.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut cmd = Command::new("/usr/local/bin/furros-set-wallpaper");
    cmd.arg(p);
    let mut message = tr("Готово.");
    if animated {
        let desktop = output("/usr/local/bin/furros-desktop", &[]).to_lowercase();
        if !player(&desktop) {
            message = tr("Нет подходящего проигрывателя. Применён кадр.")
        } else if let Some(v) = video(p.file_stem().and_then(|v| v.to_str()).unwrap_or("")) {
            cmd.arg(v);
        } else {
            message = tr("Видео недоступно. Применён кадр.")
        }
    }
    checked(&mut cmd)?;
    Ok(message.into())
}
type WallpaperList = std::sync::Arc<[(String, String, bool, String)]>;

fn decode_preview(reader: impl io::BufRead + io::Seek) -> Option<egui::ColorImage> {
    let img = preview::decode(reader, 720, 440).ok()?.into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}

fn read_preview(path: &str) -> Option<egui::ColorImage> {
    let file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 32 * 1024 * 1024 {
        return None;
    }
    decode_preview(io::BufReader::new(file))
}

#[test]
fn preview_limits_reject_bad_images() {
    assert!(decode_preview(io::Cursor::new(b"missing image")).is_none());
    for (width, valid) in [(16, true), (8193, false)] {
        let mut data = io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(width, 2)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        data.set_position(0);
        assert_eq!(decode_preview(data).is_some(), valid);
    }
}

#[test]
fn gallery_does_not_upscale_small_previews() {
    for (width, height) in [(16, 2), (360, 203), (720, 440)] {
        let mut data = io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(width, height)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        data.set_position(0);
        let img = decode_preview(data).unwrap();
        assert_eq!(img.size, [width as usize, height as usize]);
    }
}

const PACKS: [(&str, &str, &str, egui::Color32); 6] = [
    ("yuki", "Юки", "essagod · Reny · крыжовник", PINK),
    ("lapa", "Лапа", "LapaLilPup", AQUA),
    ("danyok", "Данёк", "FurrOS", PINK),
    ("mimi", "Мими", "crispytyph", WARN),
    ("pixie", "Пикси", "dentola69", PINK),
    ("", "FurrOS", "", AQUA),
];

// A single background may belong to more than one character's collection.
fn in_pack(path: &str, key: &str, animated: bool) -> bool {
    if animated {
        return key.is_empty();
    }
    let stem = Path::new(path)
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let has = |tag: &str| stem.split('-').any(|word| word == tag);
    if key.is_empty() {
        !PACKS.iter().any(|(tag, ..)| !tag.is_empty() && has(tag))
    } else {
        has(key)
    }
}

#[test]
fn shared_wallpaper_is_listed_in_both_character_collections() {
    let groups = |path, animated| {
        PACKS
            .iter()
            .filter(|(key, ..)| in_pack(path, key, animated))
            .map(|p| p.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(groups("furros-yuki.png", false), ["yuki"]);
    assert_eq!(
        groups("/usr/share/backgrounds/furros/furros-yuki-danyok.png", false),
        ["yuki", "danyok"]
    );
    assert_eq!(groups("furros-danyok-lemon.png", false), ["danyok"]);
    assert_eq!(groups("furros-pixie-lying.png", false), ["pixie"]);
    assert_eq!(groups("/yuki/furros-default.png", false), [""]);
    assert_eq!(groups("furros-yuki-danyok.mp4", true), [""]);
}

fn gallery(animated: bool) -> WallpaperList {
    let mut entries = vec![];
    if animated {
        for row in DATA["animated"].as_array().unwrap() {
            let stem = row[0].as_str().unwrap();
            let path = format!("{BG_DIR}/animated/{stem}.png");
            if Path::new(&path).is_file() && !Path::new(&path).is_symlink() {
                entries.push((path, row[1].as_str().unwrap().to_string(), row[2] == true));
            }
        }
    } else {
        let mut names: Vec<_> = fs::read_dir(BG_DIR)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file() && !p.is_symlink() && p.extension().is_some_and(|ext| ext == "png")
            })
            .collect();
        names.sort_by_key(|p| {
            DATA["wallpapers"]
                .as_array()
                .unwrap()
                .iter()
                .position(|v| v[0] == p.file_name().unwrap().to_string_lossy().as_ref())
                .unwrap_or(usize::MAX)
        });
        for p in names {
            let name = p.file_name().unwrap().to_string_lossy();
            if matches!(
                name.as_ref(),
                "current.png" | "furros-velvet.png" | "furros-velvet-2.png"
            ) {
                continue;
            }
            let title = DATA["wallpapers"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v[0] == name.as_ref())
                .and_then(|v| v[1].as_str())
                .filter(|s| i18n::locale() == "ru" || tr(s) != *s)
                .map(|s| tr(s).to_owned())
                .unwrap_or_else(|| {
                    name.trim_start_matches("furros-")
                        .trim_end_matches(".png")
                        .replace('-', " ")
                });
            entries.push((p.to_string_lossy().into_owned(), title, false));
        }
    }
    entries
        .into_iter()
        .map(|(path, name, flash)| {
            let thumbnail =
                Path::new("/usr/share/furros/thumbs").join(Path::new(&path).file_name().unwrap());
            let preview = if thumbnail.is_file() && !thumbnail.is_symlink() {
                thumbnail.to_string_lossy().into_owned()
            } else {
                path.clone()
            };
            (path, name, flash, preview)
        })
        .collect()
}

#[derive(Default)]
struct Gallery {
    loaded: Option<(std::time::Instant, WallpaperList)>,
    pending: Option<mpsc::Receiver<WallpaperList>>,
}

impl Gallery {
    fn entries(&mut self, ctx: &egui::Context, animated: bool) -> Option<WallpaperList> {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(list) => {
                    self.loaded = Some((std::time::Instant::now(), list));
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.loaded = Some((std::time::Instant::now(), Default::default()));
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.pending.is_none()
            && self
                .loaded
                .as_ref()
                .is_none_or(|(time, _)| time.elapsed() >= Duration::from_secs(30))
        {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(gallery(animated));
                ctx.request_repaint();
            });
        }
        self.loaded.as_ref().map(|(_, list)| list.clone())
    }
}

#[derive(Default)]
pub(super) struct Panel {
    galleries: [Gallery; 2],
    picker: picker::Picker,
    textures: HashMap<String, (u64, Option<egui::TextureHandle>)>,
    texture_clock: u64,
    decoding: HashMap<String, mpsc::Receiver<Option<egui::ColorImage>>>,
    active: Option<String>,
    animated: bool,
    playback: playback::Playback,
    solid: solid::Color,
    pub(super) group: usize,
    choice: Option<usize>,
    job: Option<mpsc::Receiver<io::Result<String>>>,
    message: String,
    failed: bool,
}
impl Panel {
    fn start(&mut self, job: impl FnOnce() -> io::Result<String> + Send + 'static) {
        if self.job.is_some() {
            return;
        }
        self.message.clear();
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.poll_images(ctx);
        let Some(rx) = &self.job else { return };
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose)
        }
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            Ok(Ok(s)) => {
                self.message = s;
                self.failed = false;
                self.active = None;
            }
            other => {
                self.failed = true;
                self.message = other
                    .unwrap_or_else(|_| Err(io::ErrorKind::Interrupted.into()))
                    .unwrap_err()
                    .to_string();
            }
        }
        self.job = None;
        self.playback.invalidate();
    }
    fn status(&self, ui: &mut egui::Ui) {
        if self.job.is_some() {
            ui.label(tr("Применяем настройки…"));
            progress::bar(ui, None, true);
        } else if !self.message.is_empty() {
            ui.colored_label(if self.failed { BAD } else { AQUA }, &self.message);
        }
    }
    pub fn texture(&mut self, ui: &egui::Ui, path: &str) -> Option<egui::TextureHandle> {
        self.texture_clock = self.texture_clock.wrapping_add(1);
        if let Some((access, texture)) = self.textures.get_mut(path) {
            *access = self.texture_clock;
            return texture.clone();
        }
        if self.decoding.len() < 2 && !self.decoding.contains_key(path) {
            let (tx, rx) = mpsc::sync_channel(1);
            self.decoding.insert(path.to_owned(), rx);
            let name = path.to_owned();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let image = read_preview(&name);
                let _ = tx.send(image);
                ctx.request_repaint();
            });
        }
        None
    }
    fn poll_images(&mut self, ctx: &egui::Context) {
        let ready: Vec<_> = self
            .decoding
            .iter()
            .filter_map(|(path, rx)| match rx.try_recv() {
                Ok(image) => Some((path.clone(), image)),
                Err(mpsc::TryRecvError::Disconnected) => Some((path.clone(), None)),
                Err(mpsc::TryRecvError::Empty) => None,
            })
            .collect();
        for (path, image) in ready {
            self.decoding.remove(&path);
            let handle = image.map(|pixels| ctx.load_texture(&path, pixels, ARTWORK));
            // At most 64 RGBA thumbnails of 720 x 440, including failed lookups.
            if self.textures.len() >= 64 {
                if let Some(old) = self
                    .textures
                    .iter()
                    .min_by_key(|(_, (access, _))| *access)
                    .map(|(key, _)| key.clone())
                {
                    self.textures.remove(&old);
                }
            }
            self.texture_clock = self.texture_clock.wrapping_add(1);
            self.textures.insert(path, (self.texture_clock, handle));
        }
    }
    pub fn controls(&mut self, ui: &mut egui::Ui, appearance: impl FnOnce(&mut egui::Ui)) {
        ui.horizontal_wrapped(|ui| {
            for (i, key) in ["Обои", "Живые обои"].iter().enumerate() {
                if ui
                    .add(design::button(
                        tr(key),
                        if i == self.group { AQUA } else { CARD },
                    ))
                    .clicked()
                {
                    self.group = i;
                }
            }
            if self.group == 0
                && ui
                    .add_enabled(
                        self.job.is_none(),
                        design::button(tr("Своё изображение"), PINK),
                    )
                    .clicked()
            {
                self.picker.open(home("HOME", ""))
            }
            appearance(ui);
        });
        self.animated = self.group == 1;
        if let Some(p) = self.picker.show(ui, false) {
            self.start(move || apply(p.to_str().ok_or(io::ErrorKind::InvalidInput)?, false))
        }
        self.status(ui);
    }
    pub fn wallpapers(&mut self, ui: &mut egui::Ui) {
        let active = self.active.get_or_insert_with(current).clone();
        if !self.animated {
            if let Some(rgb) = self.solid.show(ui, &active, self.job.is_none()) {
                self.start(move || solid::set(rgb));
            }
        }
        if self.animated {
            self.playback_controls(ui);
            ui.colored_label(
                WARN,
                tr("В некоторых видео есть вспышки. При отсутствии видео останется кадр."),
            );
        }
        let Some(entries) =
            self.galleries[usize::from(self.animated)].entries(ui.ctx(), self.animated)
        else {
            ui.spinner();
            return;
        };
        if entries.is_empty() {
            ui.weak(tr("Совпадений нет."));
        }
        let cols = (ui.available_width() / 230.).floor().clamp(1., 3.) as usize;
        for (key, label, credit, color) in PACKS {
            let group: Vec<_> = entries
                .iter()
                .filter(|(p, ..)| in_pack(p, key, self.animated))
                .collect();
            if group.is_empty() {
                continue;
            }
            if !self.animated {
                let strip = egui::Frame::NONE
                    .fill(SURFACE)
                    .corner_radius(14)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let avatar = match key {
                                "pixie" => {
                                    "/usr/share/furros/pixie/pixie-lying-small.png".to_owned()
                                }
                                "" => "/usr/share/furros/furros-logo.png".to_owned(),
                                _ => format!("/usr/share/furros/avatars/furros-{key}.png"),
                            };
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(48., 48.), egui::Sense::hover());
                            if ui.is_rect_visible(rect.expand(80.)) {
                                if let Some(t) = self.texture(ui, &avatar) {
                                    egui::Image::new((t.id(), rect.size()))
                                        .corner_radius(24)
                                        .paint_at(ui, rect);
                                    ui.painter().circle_stroke(
                                        rect.center(),
                                        25.,
                                        egui::Stroke::new(2_f32, color),
                                    );
                                }
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.;
                                design::title(ui, tr(label), 20.);
                                if !credit.is_empty() {
                                    ui.colored_label(DIM, tr(credit));
                                }
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| design::badge(ui, &group.len().to_string(), color),
                            );
                        });
                    });
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(
                        strip.response.rect.min,
                        egui::vec2(5., strip.response.rect.height()),
                    ),
                    3,
                    color,
                );
            }
            for row in group.chunks(cols) {
                ui.columns(cols, |cols| {
                    for (ui, (path, title, flash, preview)) in
                        cols.iter_mut().zip(row.iter().copied())
                    {
                        let selected = active == *path;
                        let w = ui.available_width();
                        let tile = egui::Rect::from_min_size(
                            ui.next_widget_position(),
                            egui::vec2(w, w * 9. / 16.),
                        );
                        let Some(t) = ui
                            .is_rect_visible(tile.expand(80.))
                            .then(|| self.texture(ui, preview))
                            .flatten()
                        else {
                            ui.allocate_space(egui::vec2(w, w * 9. / 16.));
                            if self.animated {
                                ui.label(title.as_str());
                            }
                            continue;
                        };
                        let (r, resp) = ui
                            .allocate_exact_size(egui::vec2(w, w * 9. / 16.), egui::Sense::click());
                        let resp = resp
                            .on_hover_text(title)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        egui::Image::new((t.id(), r.size()))
                            .corner_radius(14)
                            .paint_at(ui, r);
                        ui.painter().rect_stroke(
                            r,
                            14,
                            egui::Stroke::new(
                                3_f32,
                                if selected {
                                    PINK
                                } else if resp.hovered() || resp.has_focus() {
                                    AQUA
                                } else {
                                    SIDE
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if selected || *flash {
                            let msg = if *flash {
                                tr("Вспышки")
                            } else {
                                tr("Выбрано")
                            };
                            let gal = ui.painter().layout_no_wrap(msg.into(), bold(13.), SIDE);
                            let start = r.min + egui::vec2(10., 10.);
                            ui.painter().rect_filled(
                                egui::Rect::from_min_size(start, gal.size() + egui::vec2(18., 8.)),
                                8,
                                if *flash { WARN } else { PINK },
                            );
                            ui.painter().galley(start + egui::vec2(9., 4.), gal, SIDE);
                        }
                        if self.animated {
                            ui.label(RichText::new(title).font(bold(15.)));
                        }
                        if resp.clicked() && self.job.is_none() {
                            let path = path.clone();
                            let live = self.animated;
                            self.start(move || apply(&path, live));
                        }
                    }
                });
            }
        }
    }
}
impl Center {
    fn desktop_status(&self, id: &str) -> Status {
        if self.ready_desktops.iter().any(|d| d == id) {
            Status::Installed
        } else if self.inventory.is_some() && self.installed.is_none() {
            Status::Checking
        } else {
            Status::Missing
        }
    }
    pub(super) fn desktop_controls(&mut self, ui: &mut egui::Ui) {
        let current = env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_lowercase();
        ui.horizontal_wrapped(|ui| {
            design::badge(
                ui,
                &format!(
                    "{} · {}",
                    tr("Текущий сеанс"),
                    if current.is_empty() {
                        "—".to_owned()
                    } else {
                        current.to_uppercase()
                    }
                ),
                PINK,
            );
            if ui
                .add_enabled(
                    self.inventory.is_none(),
                    egui::Button::new(tr("Обновить список")),
                )
                .clicked()
            {
                self.refresh_inventory();
            }
        });
        if !self.sessions.is_empty() {
            ui.colored_label(
                AQUA,
                format!("{} · {}", tr("Установлено"), self.sessions.join(" · ")),
            );
        }
        ui.collapsing(tr("Как сменить сеанс"),|ui|{
 ui.label(tr("На экране входа открой меню сеансов и выбери рабочий стол. Сохрани текущий менеджер входа, если при установке появится запрос. Если настроен автовход, сначала отключи его в настройках экрана входа."));

 self.task(ui,tr("Выйти к экрану входа"),"logout");
 });
        self.personal.status(ui);
        design::tabs(
            ui,
            &mut self.desktop_tab,
            &["Рабочие столы", "Плиточные менеджеры окон"],
        );
    }
    pub(super) fn desktops(&mut self, ui: &mut egui::Ui, items: &[catalog::Item], offset: usize) {
        let current = env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_lowercase();
        let cols = (ui.available_width() / 250.).floor().clamp(1., 3.) as usize;
        let list: Vec<_> = items
            .iter()
            .enumerate()
            .filter(|(_, d)| {
                let tiling = DATA["tiling"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == &d.id);
                tiling == (self.desktop_tab == 1)
                    && match self.base {
                        Base::Ubuntu => !d.ubuntu.is_empty(),
                        Base::Arch => true,
                        _ => false,
                    }
            })
            .collect();
        let mut reveal = false;
        for row in list.chunks(cols) {
            ui.columns(cols, |cols| {
                for (ui, (idx, item)) in cols.iter_mut().zip(row) {
                    let Some(d) = profile(&item.id) else { continue };
                    let status = self.desktop_status(&item.id);
                    let active = current.contains(&item.id)
                        || (item.id == "kde" && current.contains("plasma"));
                    let on = self.personal.choice == Some(*idx);
                    let frame = design::panel(on || active).inner_margin(11).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.;
                        if let Some(t) = self
                            .personal
                            .texture(ui, &format!("/usr/share/furros/previews/{}.png", item.id))
                        {
                            let w = ui.available_width();
                            ui.add(
                                egui::Image::new((t.id(), egui::vec2(w, w * 0.56)))
                                    .corner_radius(10),
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            design::title(ui, localized(&item.name), 18.);
                            if active {
                                design::badge(ui, tr("Текущий сеанс"), PINK)
                            } else if status == Status::Installed {
                                design::badge(ui, tr("Установлено"), AQUA)
                            } else if status == Status::Partial {
                                ui.colored_label(WARN, tr("Установлено частично"));
                            }
                        });
                        ui.colored_label(
                            DIM,
                            format!(
                                "{}   ·   ~{} MiB",
                                if d["x11"] == true { "X11" } else { "Wayland" },
                                d["ram"]
                            ),
                        );
                        ui.label(
                            RichText::new(if on {
                                tr("Свернуть")
                            } else {
                                tr("Подробнее")
                            })
                            .color(AQUA)
                            .font(bold(15.)),
                        );
                    });
                    let r = ui
                        .interact(
                            frame.response.rect,
                            ui.id().with(&item.id),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() || r.has_focus() {
                        ui.painter().rect_stroke(
                            r.rect,
                            17,
                            egui::Stroke::new(2.5_f32, AQUA),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if r.clicked() {
                        reveal = !on;
                        self.personal.choice = if on { None } else { Some(*idx) };
                    }
                }
            });
            if let Some((idx, item)) = row.iter().find(|(i, _)| self.personal.choice == Some(*i)) {
                let d = profile(&item.id).unwrap();
                let pkgs = if self.base == Base::Ubuntu {
                    &item.ubuntu
                } else {
                    &item.arch
                };
                let status = self.desktop_status(&item.id);
                let detail = design::panel(false).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    design::title(ui, &item.name, 21.);
                    ui.label(localized(d["blurb"].as_str().unwrap_or("")));
                    if self.base == Base::Ubuntu {
                        if let Some((_, host)) = item.archive() {
                            ui.colored_label(WARN,format!("{} · {host}",tr("Будет подключён сторонний источник для этого рабочего стола")));
                        }
                    }
                    ui.collapsing(format!("{} · {}", tr("Пакеты"), pkgs.len()), |ui| {
                        ui.label(pkgs.join(" · "));
                    });
                    match status {
                        Status::Installed => {
                            if ui
                                .add_enabled(
                                    !self.live
                                        && !self.transaction.busy()
                                        && self.personal.job.is_none(),
                                    design::button(tr("Применить профиль FurrOS"), AQUA),
                                )
                                .clicked()
                            {
                                self.transaction.begin(self.base, offset + idx, true);
                                ui.ctx().request_repaint();
                            }
                        }
                        Status::Missing | Status::Partial => {
                            self.task(ui, tr("Установить"), &format!("pkg-{}", offset + idx))
                        }
                        Status::Checking => {
                            ui.spinner();
                        }
                        _ => {
                            ui.colored_label(WARN, tr("Статус неизвестен"));
                        }
                    }
                });
                if reveal {
                    detail.response.scroll_to_me(Some(egui::Align::Center));
                }
            }
        }
    }
}
