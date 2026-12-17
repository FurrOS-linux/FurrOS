//! FurrOS installed-system control center. No shell expansion or user-supplied package names.
use eframe::egui::{self, Color32, RichText};
use std::{env, fs, io, path::Path, process::Command};

const EXEC: &str = "/usr/local/bin/furros-control-center";
const UPDATE: &str = "/usr/lib/furros/update-center/center.py";
const PAGES: [&str; 9] = [
    "Система",
    "Обновления",
    "Драйверы",
    "Приложения",
    "Рабочий стол",
    "FurrBoot",
    "Оформление",
    "Производительность",
    "Восстановление",
];
type Item = (&'static str, &'static str, &'static str);
const APPS: &[Item] = &[
    ("Firefox", "firefox", "firefox"),
    ("Chromium", "chromium", "chromium-browser"),
    ("VLC", "vlc", "vlc"),
    ("OBS Studio", "obs-studio", "obs-studio"),
    ("GIMP", "gimp", "gimp"),
    ("Krita", "krita", "krita"),
    ("Inkscape", "inkscape", "inkscape"),
    ("Blender", "blender", "blender"),
    ("LibreOffice", "libreoffice-fresh", "libreoffice"),
    ("Thunderbird", "thunderbird", "thunderbird"),
    ("FileZilla", "filezilla", "filezilla"),
    ("Git", "git", "git"),
    ("GameMode", "gamemode", "gamemode"),
    (
        "Профили питания",
        "power-profiles-daemon",
        "power-profiles-daemon",
    ),
];
const SESSIONS: &[Item] = &[
    (
        "KDE Plasma",
        "plasma-desktop plasma-nm konsole dolphin",
        "kde-plasma-desktop",
    ),
    (
        "GNOME",
        "gnome-shell gnome-session nautilus gnome-terminal",
        "gnome-session gnome-shell nautilus gnome-terminal",
    ),
    ("Xfce", "xfce4 xfce4-terminal", "xfce4 xfce4-terminal"),
    (
        "Hyprland",
        "hyprland waybar kitty xdg-desktop-portal-hyprland",
        "hyprland waybar kitty xdg-desktop-portal-hyprland",
    ),
    ("Cinnamon", "cinnamon nemo", "cinnamon-desktop-environment"),
    ("MATE", "mate mate-terminal", "mate-desktop-environment"),
    ("LXQt", "lxqt", "lxqt"),
    ("Sway", "sway waybar foot", "sway waybar foot"),
];
#[derive(Clone, Copy, Debug, PartialEq)]
enum Base {
    Arch,
    Ubuntu,
    Unknown,
}
fn detect(os: &str) -> Base {
    let ids: Vec<_> = os
        .lines()
        .filter_map(|s| s.strip_prefix("ID_LIKE=").or_else(|| s.strip_prefix("ID=")))
        .flat_map(|s| s.trim_matches(['"', '\'']).split_whitespace())
        .collect();
    if ids.contains(&"ubuntu") {
        Base::Ubuntu
    } else if ids.contains(&"arch") {
        Base::Arch
    } else {
        Base::Unknown
    }
}
fn read(p: &str) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
fn output(p: &str, args: &[&str]) -> String {
    Command::new(p)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}
fn base() -> Base {
    detect(&read("/etc/os-release"))
}
fn live() -> bool {
    Path::new("/run/archiso").exists() || Path::new("/usr/share/furros/ubuntu-live").exists()
}
fn install(base: Base, index: usize) -> Option<Vec<&'static str>> {
    let &(_, arch, ubuntu) = APPS.iter().chain(SESSIONS).nth(index)?;
    let (mut cmd, pkgs) = match base {
        Base::Ubuntu => (
            vec![
                "/usr/bin/sudo",
                "/usr/bin/apt-get",
                "--no-remove",
                "install",
            ],
            ubuntu,
        ),
        Base::Arch => (
            vec!["/usr/bin/sudo", "/usr/bin/pacman", "-S", "--needed"],
            arch,
        ),
        _ => return None,
    };
    cmd.extend(pkgs.split_whitespace());
    Some(cmd)
}
fn action(id: &str, b: Base) -> Option<Vec<&'static str>> {
    if let Some(i) = id.strip_prefix("pkg-") {
        return install(b, i.parse().ok()?);
    }
    Some(match id {
        "history" => vec![
            "/usr/bin/tail",
            "-n",
            "90",
            match b {
                Base::Ubuntu => "/var/log/apt/history.log",
                Base::Arch => "/var/log/pacman.log",
                _ => return None,
            },
        ],
        "drivers" if b == Base::Ubuntu => vec!["/usr/bin/ubuntu-drivers", "devices"],
        "driver-install" if b == Base::Ubuntu => {
            vec!["/usr/bin/sudo", "/usr/bin/ubuntu-drivers", "install"]
        }
        "snapshot" => vec![
            "/usr/bin/sudo",
            "/usr/bin/snapper",
            "-c",
            "root",
            "create",
            "-d",
            "FurrOS Control Center",
        ],
        "snapshots" => vec!["/usr/bin/sudo", "/usr/bin/snapper", "-c", "root", "list"],
        "boot" => vec!["/usr/bin/sudo", "/usr/bin/furrboot-update"],
        "boot-check" => vec!["/usr/bin/sudo", "/usr/bin/furrboot-update", "--dry-run"],
        "diagnose" => vec![
            "/usr/bin/journalctl",
            "-b",
            "-p",
            "err",
            "-n",
            "70",
            "--no-pager",
        ],
        "game" => vec!["/usr/bin/gamemoded", "-t"],
        _ => return None,
    })
}
fn terminal(id: &str) -> io::Result<()> {
    let cmd = action(id, base()).ok_or(io::ErrorKind::InvalidInput)?;
    if live() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    println!("{}", cmd.join(" "));
    if cmd[0] == "/usr/bin/sudo" {
        println!("Подтвердить действие? [y/N]");
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !answer.trim().eq_ignore_ascii_case("y") {
            return Ok(());
        }
    }
    let status = Command::new(cmd[0]).args(&cmd[1..]).status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "Команда завершилась с ошибкой {status}"
        )));
    }
    println!("Готово.");
    Ok(())
}
fn launch(p: &str, args: &[&str]) -> io::Result<()> {
    let mut child = Command::new(p).args(args).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
fn console(id: &str) -> io::Result<()> {
    for (p, flag) in [
        ("/usr/bin/konsole", "-e"),
        ("/usr/bin/gnome-terminal", "--"),
        ("/usr/bin/xfce4-terminal", "-x"),
        ("/usr/bin/x-terminal-emulator", "-e"),
        ("/usr/bin/kitty", "-e"),
        ("/usr/bin/foot", "--"),
        ("/usr/bin/xterm", "-e"),
    ] {
        if Path::new(p).is_file() {
            return launch(p, &[flag, EXEC, "--action", id]);
        }
    }
    Err(io::Error::other("Установи эмулятор терминала"))
}
fn sessions() -> Vec<String> {
    let mut names: Vec<_> = ["/usr/share/wayland-sessions", "/usr/share/xsessions"]
        .iter()
        .flat_map(|p| fs::read_dir(p).into_iter().flatten().flatten())
        .filter_map(|f| {
            f.file_name()
                .to_str()?
                .strip_suffix(".desktop")
                .map(str::to_string)
        })
        .collect();
    names.sort();
    names.dedup();
    names
}
struct Center {
    page: usize,
    query: String,
    note: String,
    info: Vec<(&'static str, String)>,
    base: Base,
    live: bool,
}
impl Center {
    fn new() -> Self {
        let mut c = Self {
            page: 0,
            query: String::new(),
            note: String::new(),
            info: vec![],
            base: base(),
            live: live(),
        };
        c.refresh();
        c
    }
    fn refresh(&mut self) {
        self.info = vec![
            (
                "FurrOS",
                read("/usr/share/furros/build-version").trim().into(),
            ),
            ("Основа", format!("{:?}", self.base)),
            ("Ядро", output("/usr/bin/uname", &["-r"])),
            (
                "Процессор",
                read("/proc/cpuinfo")
                    .lines()
                    .find(|l| l.starts_with("model name"))
                    .and_then(|l| l.split_once(':'))
                    .map(|v| v.1.trim().to_owned())
                    .unwrap_or_default(),
            ),
            (
                "Память",
                read("/proc/meminfo")
                    .lines()
                    .next()
                    .unwrap_or("")
                    .replace("MemTotal:", "")
                    .trim()
                    .into(),
            ),
            ("Сеанс", env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()),
            ("Диск", output("/usr/bin/df", &["-h", "/"])),
        ];
    }
    fn result(&mut self, r: io::Result<()>) {
        self.note = match r {
            Ok(()) => "Открыто в отдельном окне".into(),
            Err(e) => format!("Не удалось открыть инструмент. {e}"),
        };
    }
    fn task(&mut self, ui: &mut egui::Ui, label: &str, id: &str) {
        if let Some(cmd) = action(id, self.base) {
            let enabled =
                !self.live && Path::new(cmd[usize::from(cmd[0] == "/usr/bin/sudo")]).is_file();
            if ui
                .add_enabled(enabled, egui::Button::new(label))
                .on_hover_text(cmd.join(" "))
                .clicked()
            {
                self.result(console(id));
            }
        }
    }
    fn gui(&mut self, ui: &mut egui::Ui, label: &str, paths: &[&str]) {
        let found = paths.iter().find(|p| Path::new(p).is_file());
        if ui
            .add_enabled(found.is_some() && !self.live, egui::Button::new(label))
            .on_disabled_hover_text("Инструмент недоступен в этой системе")
            .clicked()
        {
            if let Some(path) = found {
                self.result(launch(path, &[]));
            }
        }
    }
    fn show(&mut self, ui: &mut egui::Ui) {
        ui.heading(PAGES[self.page]);
        ui.add_space(12.);
        match self.page {
            0 => {
                for (label, value) in &self.info {
                    ui.strong(*label);
                    ui.label(if value.is_empty() { "—" } else { value });
                    ui.add_space(6.);
                }
                if ui.button("Обновить сведения").clicked() {
                    self.refresh();
                }
            }
            1 => {
                self.gui(ui, "Проверить и установить обновления", &[UPDATE]);
                self.task(ui, "История пакетов", "history");
                self.gui(ui, "Снимки и откат Btrfs", &["/usr/bin/btrfs-assistant"]);
                self.task(ui, "Показать снимки Snapper", "snapshots");
            }
            2 => {
                if self.base == Base::Ubuntu {
                    self.task(ui, "Найти совместимые драйверы", "drivers");
                    self.task(ui, "Установить рекомендованные драйверы", "driver-install");
                } else {
                    self.gui(
                        ui,
                        "Обнаружение и установка драйверов",
                        &["/usr/local/bin/furros-drivers"],
                    );
                }
            }
            3 | 4 => {
                let desktop = self.page == 4;
                if desktop {
                    ui.label(format!("Доступные сеансы · {}", sessions().join(", ")));
                    ui.label("После установки выйди из системы и выбери сеанс на экране входа. Сохрани текущий менеджер входа, если появится запрос. Для автологина сначала отключи автоматический вход.");
                } else {
                    ui.text_edit_singleline(&mut self.query);
                }
                ui.label("Установка из подключённых репозиториев. Проверь список зависимостей в терминале. Доступность зависит от основы и подключённых источников.");
                let items = if desktop { SESSIONS } else { APPS };
                for (i, (name, _, _)) in items.iter().enumerate() {
                    if !desktop && !name.to_lowercase().contains(&self.query.to_lowercase()) {
                        continue;
                    }
                    let idx = if desktop { APPS.len() + i } else { i };
                    ui.horizontal_wrapped(|ui| {
                        self.task(ui, &format!("Установить · {name}"), &format!("pkg-{idx}"));
                        if let Some(cmd) = install(self.base, idx) {
                            ui.weak(cmd[4..].join(" "));
                        }
                    });
                }
            }
            5 => {
                self.gui(ui, "Система по умолчанию и таймер", &[UPDATE]);
                ui.label("Для выбора темы нажми T в меню FurrBoot при загрузке. Выбор сохраняется в UEFI.");
                self.task(ui, "Проверить меню", "boot-check");
            }
            6 => {
                self.gui(
                    ui,
                    "Обои и оформление FurrOS",
                    &["/usr/local/bin/furros-customization"],
                );
                self.gui(
                    ui,
                    "Цвета, курсоры и темы",
                    &[
                        "/usr/bin/systemsettings",
                        "/usr/bin/gnome-control-center",
                        "/usr/bin/xfce4-settings-manager",
                        "/usr/bin/lxqt-config",
                        "/usr/bin/mate-control-center",
                    ],
                );
            }
            7 => {
                ui.label("Профиль питания");
                for (label, mode) in [
                    ("Экономия", "power-saver"),
                    ("Баланс", "balanced"),
                    ("Производительность", "performance"),
                ] {
                    if ui
                        .add_enabled(
                            !self.live && Path::new("/usr/bin/powerprofilesctl").exists(),
                            egui::Button::new(label),
                        )
                        .clicked()
                    {
                        self.note = match Command::new("/usr/bin/powerprofilesctl")
                            .args(["set", mode])
                            .output()
                        {
                            Ok(o) if o.status.success() => label.into(),
                            Ok(o) => String::from_utf8_lossy(&o.stderr).into_owned(),
                            Err(e) => e.to_string(),
                        };
                    }
                }
                ui.label("Для игры в Steam задай параметры запуска gamemoderun %command%. GameMode и профили питания доступны в разделе приложений.");
                self.task(ui, "Проверить GameMode", "game");
            }
            _ => {
                self.task(ui, "Создать снимок Btrfs", "snapshot");
                self.task(ui, "Список снимков", "snapshots");
                self.gui(
                    ui,
                    "Восстановление из снимка",
                    &["/usr/bin/btrfs-assistant"],
                );
                self.task(ui, "Ошибки текущей загрузки", "diagnose");
                self.task(ui, "Проверить меню FurrBoot", "boot-check");
                self.task(ui, "Пересобрать меню FurrBoot", "boot");
                ui.label("Пересборка обновляет меню и копии ядер. Для восстановления удалённой записи UEFI используй мастер FurrBoot в Windows.");
            }
        }
    }
}
impl eframe::App for Center {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(
                RichText::new("FurrOS  /  Центр управления")
                    .color(Color32::from_rgb(255, 154, 194)),
            );
            ui.horizontal_wrapped(|ui| {
                for (i, name) in PAGES.iter().enumerate() {
                    if ui.selectable_label(self.page == i, *name).clicked() {
                        self.page = i;
                        self.note.clear();
                    }
                }
            });
            ui.separator();
            if self.live {
                ui.label("Live · управление пакетами доступно после установки.");
            }
            if !self.note.is_empty() {
                ui.label(&self.note);
            }
            egui::ScrollArea::vertical().show(ui, |ui| self.show(ui));
        });
    }
}
fn main() -> eframe::Result {
    let args: Vec<_> = env::args().collect();
    if args.len() == 3 && args[1] == "--action" {
        let r = terminal(&args[2]);
        if let Err(e) = &r {
            eprintln!("{e}");
        }
        println!("Нажми Enter для выхода");
        let _ = io::stdin().read_line(&mut String::new());
        std::process::exit(i32::from(r.is_err()))
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([850., 590.])
            .with_min_inner_size([320., 240.]),
        ..Default::default()
    };
    eframe::run_native(
        "FurrOS Control Center",
        opts,
        Box::new(|cc| {
            cc.egui_ctx
                .set_pixels_per_point(cc.egui_ctx.pixels_per_point() * 1.15);
            cc.egui_ctx.style_mut(|s| {
                s.spacing.item_spacing = egui::vec2(10., 10.);
                s.spacing.button_padding = egui::vec2(12., 8.);
            });
            Ok(Box::new(Center::new()))
        }),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whitelist() {
        assert_eq!(detect("ID_LIKE=\"ubuntu debian\""), Base::Ubuntu);
        assert_eq!(detect("ID_LIKE=arch"), Base::Arch);
        for id in ["pkg-999", "pkg--1", "pkg-0;reboot", "bash", "../update"] {
            assert!(action(id, Base::Arch).is_none());
        }
        assert!(install(Base::Unknown, 0).is_none());
        for idx in 0..APPS.len() + SESSIONS.len() {
            for b in [Base::Arch, Base::Ubuntu] {
                let cmd = install(b, idx).unwrap();
                assert!(cmd.len() > 4);
                assert!(cmd[4..]
                    .iter()
                    .all(|p| p.bytes().all(|v| v.is_ascii_alphanumeric() || v == b'-')));
            }
        }
    }
    #[test]
    fn render_pages() {
        let ctx = egui::Context::default();
        let mut app = Center::new();
        for b in [Base::Ubuntu, Base::Arch] {
            app.base = b;
            for page in 0..PAGES.len() {
                app.page = page;
                let out = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.show(ui));
                });
                assert!(!out.shapes.is_empty());
            }
        }
    }
}
