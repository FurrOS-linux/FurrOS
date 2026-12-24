//! Installer artwork and profiles, with user-only wallpaper and template operations.
use super::*;
#[path = "profiles.rs"]
mod profiles;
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
fn profile(id: &str) -> Option<&'static Value> {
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
    ["niri", "cosmic", "sway", "hyprland"]
        .iter()
        .any(|id| d.contains(id))
        && Path::new("/usr/bin/mpvpaper").is_file()
}
fn video(stem: &str) -> Option<PathBuf> {
    if !DATA["animated"].as_array()?.iter().any(|v| v[0] == stem) {
        return None;
    }
    let name = format!("{stem}.mp4");
    for dir in [
        format!("{BG_DIR}/animated"),
        "/var/lib/furros/wallpapers".into(),
    ] {
        let p = Path::new(&dir).join(&name);
        if p.is_file() {
            return Some(p);
        }
    }
    let dest = home("XDG_CACHE_HOME", ".cache")
        .join("furros/wallpapers")
        .join(&name);
    let ok = Command::new("/usr/bin/python3")
        .arg("-I")
        .arg(format!("{HELPERS}/furros_wallpaper_assets.py"))
        .arg(format!("{BG_DIR}/animated/video-manifest.json"))
        .arg(name)
        .arg(&dest)
        .status()
        .is_ok_and(|s| s.success());
    (ok && dest.is_file()).then_some(dest)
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
#[derive(Default)]
pub(super) struct Panel {
    picker: picker::Picker,
    textures: HashMap<String, Option<egui::TextureHandle>>,
    active: Option<String>,
    animated: bool,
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
        let img = self
            .textures
            .entry(path.into())
            .or_insert_with(|| {
                let img = image::open(path).ok()?.thumbnail(720, 440).into_rgba8();
                Some(ui.ctx().load_texture(
                    path,
                    egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    ),
                    ARTWORK,
                ))
            })
            .as_ref()?;
        Some(img.clone())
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
        let mut entries = vec![];
        if self.animated {
            ui.colored_label(
                WARN,
                tr("В некоторых видео есть вспышки. При отсутствии видео останется кадр."),
            );
            for row in DATA["animated"].as_array().unwrap() {
                let stem = row[0].as_str().unwrap();
                let path = format!("{BG_DIR}/animated/{stem}.png");
                if Path::new(&path).is_file() {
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
                    .filter(|_| i18n::locale() == "ru")
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        name.trim_start_matches("furros-")
                            .trim_end_matches(".png")
                            .replace('-', " ")
                    });
                entries.push((p.to_string_lossy().into_owned(), title, false));
            }
        }
        if entries.is_empty() {
            ui.weak(tr("Совпадений нет."));
        }
        let packs = [
            ("lapa", "Лапа", "LapaLilPup", AQUA),
            ("danyok", "Данёк", "FurrOS", PINK),
            ("mimi", "Мими", "crispytyph", WARN),
            ("pixie", "Пикси", "dentola69", PINK),
            ("", "FurrOS", "", AQUA),
        ];
        let cols = (ui.available_width() / 230.).floor().clamp(1., 3.) as usize;
        for (key, label, credit, color) in packs {
            let group: Vec<_> = entries
                .iter()
                .filter(|(p, _, _)| {
                    if self.animated {
                        key.is_empty()
                    } else {
                        packs
                            .iter()
                            .find(|(k, ..)| p.contains(k))
                            .is_some_and(|t| t.0 == key)
                    }
                })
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
                            if let Some(t) = self.texture(ui, &avatar) {
                                let r = ui.add(
                                    egui::Image::new((t.id(), egui::vec2(48., 48.)))
                                        .corner_radius(24),
                                );
                                ui.painter().circle_stroke(
                                    r.rect.center(),
                                    25.,
                                    egui::Stroke::new(2_f32, color),
                                );
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.;
                                design::title(ui, tr(label), 20.);
                                if !credit.is_empty() {
                                    ui.colored_label(DIM, credit);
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
                    for (ui, (path, title, flash)) in cols.iter_mut().zip(row.iter().copied()) {
                        let thumb = format!(
                            "/usr/share/furros/thumbs/{}",
                            Path::new(path).file_name().unwrap().to_string_lossy()
                        );
                        let selected = active == *path;
                        let Some(t) = self.texture(
                            ui,
                            if Path::new(&thumb).is_file() {
                                &thumb
                            } else {
                                path
                            },
                        ) else {
                            continue;
                        };
                        let w = ui.available_width();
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
