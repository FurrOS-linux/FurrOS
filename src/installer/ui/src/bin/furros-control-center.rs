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
#[path = "control_center/catalog.rs"]
mod catalog;
#[path = "control_center/firmware.rs"]
mod firmware;
use std::collections::BTreeSet;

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
    let item = catalog::items()
        .0
        .iter()
        .chain(&catalog::items().1)
        .nth(index)?;
    let (mut cmd, pkgs) = match base {
        Base::Ubuntu => (
            vec![
                "/usr/bin/sudo",
                "/usr/bin/apt-get",
                "--no-remove",
                "install",
            ],
            &item.ubuntu,
        ),
        Base::Arch => (
            vec!["/usr/bin/sudo", "/usr/bin/pacman", "-S", "--needed"],
            &item.arch,
        ),
        _ => return None,
    };
    if pkgs.is_empty() {
        return None;
    }
    if let [package] = pkgs.as_slice() {
        if let Some(id) = package.strip_prefix('@') {
            return Some(vec!["/usr/bin/flatpak", "install", "--user", "flathub", id]);
        }
    }
    cmd.extend(pkgs.iter().map(String::as_str));
    Some(cmd)
}
fn action(id: &str, b: Base) -> Option<Vec<&'static str>> {
    if let Some(i) = id.strip_prefix("pkg-") {
        return install(b, i.parse().ok()?);
    }
    if let Some(command) = firmware::action(id) {
        return Some(command);
    }
    Some(match id {
        "logout" => logout_command()?,
        "game-status" => vec!["/usr/bin/gamemoded", "-s"],
        "hardware" => vec!["/usr/bin/lspci", "-nnk"],
        "firmware" => vec!["/usr/bin/fwupdmgr", "get-devices"],
        "disk-info" => vec!["/usr/bin/lsblk", "-o", "NAME,FSTYPE,SIZE,MOUNTPOINTS"],
        "power-saver" | "balanced" | "performance" => vec![
            "/usr/bin/powerprofilesctl",
            "set",
            match id {
                "power-saver" => "power-saver",
                "balanced" => "balanced",
                _ => "performance",
            },
        ],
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
    if (cmd[0] == "/usr/bin/sudo" && !matches!(id, "snapshots" | "boot-check" | "repair-check"))
        || id == "logout"
        || matches!(cmd[0], "/usr/bin/flatpak" | "/usr/bin/powerprofilesctl")
    {
        if id == "logout" {
            println!("Перед выходом сохрани открытые документы.");
        } else if id == "repair" {
            println!("FurrBoot обновит файлы на системном разделе EFI. Новая запись может стать первой в порядке загрузки.");
        }
        println!("Подтвердить действие? [y/N]");
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !answer.trim().eq_ignore_ascii_case("y") {
            return Ok(());
        }
    }
    firmware::check(id)?;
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
        ("/usr/bin/foot", "-e"),
        ("/usr/bin/alacritty", "-e"),
        ("/usr/bin/kgx", "--"),
        ("/usr/bin/mate-terminal", "-x"),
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
fn logout_command() -> Option<Vec<&'static str>> {
    let desktop = env::var("XDG_CURRENT_DESKTOP").ok()?.to_ascii_lowercase();
    if desktop.contains("kde") {
        let qdbus = ["/usr/bin/qdbus6", "/usr/lib/qt6/bin/qdbus"]
            .into_iter()
            .find(|p| Path::new(p).is_file())?;
        Some(vec![
            qdbus,
            "org.kde.LogoutPrompt",
            "/LogoutPrompt",
            "promptLogout",
        ])
    } else if desktop.contains("cinnamon") {
        Some(vec!["/usr/bin/cinnamon-session-quit", "--logout"])
    } else if desktop.contains("gnome") {
        Some(vec!["/usr/bin/gnome-session-quit", "--logout"])
    } else if desktop.contains("xfce") {
        Some(vec!["/usr/bin/xfce4-session-logout"])
    } else {
        None
    }
}
fn appearance_tools() -> &'static [&'static str] {
    let desktop = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if desktop.contains("kde") {
        &["/usr/bin/systemsettings"]
    } else if desktop.contains("gnome") {
        &["/usr/bin/gnome-control-center", "/usr/bin/gnome-tweaks"]
    } else if desktop.contains("xfce") {
        &["/usr/bin/xfce4-appearance-settings"]
    } else if desktop.contains("cinnamon") {
        &["/usr/bin/cinnamon-settings"]
    } else if desktop.contains("lxqt") {
        &["/usr/bin/lxqt-config-appearance"]
    } else if desktop.contains("mate") {
        &["/usr/bin/mate-appearance-properties"]
    } else if desktop.contains("cosmic") {
        &["/usr/bin/cosmic-settings"]
    } else {
        &["/usr/bin/nwg-look", "/usr/bin/lxappearance"]
    }
}

struct Center {
    page: usize,
    query: String,
    note: String,
    installed: Option<(BTreeSet<String>, BTreeSet<String>)>,
    inventory: Option<std::sync::mpsc::Receiver<(BTreeSet<String>, BTreeSet<String>)>>,
    power: String,
    boot_entry: usize,
    timeout: usize,
    theme: usize,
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
            installed: None,
            inventory: None,
            power: String::new(),
            boot_entry: 0,
            timeout: 0,
            theme: 0,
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
            (
                "Тип сеанса",
                env::var("XDG_SESSION_TYPE").unwrap_or_default(),
            ),
            (
                "Режим загрузки",
                if Path::new("/sys/firmware/efi").is_dir() {
                    "UEFI"
                } else {
                    "BIOS"
                }
                .into(),
            ),
            (
                "Файловая система",
                output("/usr/bin/findmnt", &["-n", "-o", "FSTYPE", "/"]),
            ),
            ("Диск", output("/usr/bin/df", &["-h", "/"])),
        ];
    }
    fn refresh_inventory(&mut self) {
        if self.inventory.is_some() {
            return;
        }
        let base = self.base;
        let (sender, receiver) = std::sync::mpsc::channel();
        self.inventory = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(catalog::installed(base));
        });
    }
    fn result(&mut self, r: io::Result<()>) {
        self.note = match r {
            Ok(()) => "Открыто в отдельном окне".into(),
            Err(e) => format!("Не удалось открыть инструмент. {e}"),
        };
    }
    fn task(&mut self, ui: &mut egui::Ui, label: &str, id: &str) {
        if let Some(cmd) = action(id, self.base) {
            let enabled = !self.live
                && firmware::check(id).is_ok()
                && Path::new(cmd[usize::from(cmd[0] == "/usr/bin/sudo")]).is_file()
                && Path::new(cmd[0]).is_file();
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
    fn boot_settings(&mut self, ui: &mut egui::Ui) {
        let entries = firmware::loader_var("LoaderEntries");
        if entries.is_empty() || !firmware::loader_var("LoaderInfo").starts_with("FurrBoot ") {
            ui.label("Чтобы менять систему по умолчанию и таймер, загрузись через FurrBoot.");
        } else {
            for (label, variable, choices, selected) in [
                (
                    "Система по умолчанию",
                    "LoaderEntryDefault",
                    firmware::ENTRIES,
                    &mut self.boot_entry,
                ),
                (
                    "Таймер",
                    "LoaderConfigTimeout",
                    firmware::TIMEOUTS,
                    &mut self.timeout,
                ),
            ] {
                let current = firmware::loader_var(variable);
                let current = choices
                    .iter()
                    .find(|row| row.2 == current)
                    .map_or(current.as_str(), |row| row.1);
                ui.label(format!("{label} · {current}"));
                egui::ComboBox::from_id_salt(label)
                    .selected_text(choices[*selected].1)
                    .show_ui(ui, |ui| {
                        for (i, row) in choices.iter().enumerate() {
                            if choices != firmware::ENTRIES
                                || row.2.is_empty()
                                || entries.split('\0').any(|entry| row.2 == entry)
                            {
                                ui.selectable_value(selected, i, row.1);
                            }
                        }
                    });
            }
            self.task(
                ui,
                "Применить систему",
                firmware::ENTRIES[self.boot_entry].0,
            );
            self.task(ui, "Применить таймер", firmware::TIMEOUTS[self.timeout].0);
        }
        if Path::new("/sys/firmware/efi/efivars").is_dir() {
            ui.label(format!("Тема при загрузке · {}", firmware::theme()));
            egui::ComboBox::from_id_salt("boot-theme")
                .selected_text(firmware::THEMES[self.theme].1)
                .show_ui(ui, |ui| {
                    for (i, row) in firmware::THEMES.iter().enumerate() {
                        ui.selectable_value(&mut self.theme, i, row.1);
                    }
                });
            self.task(ui, "Применить тему", firmware::THEMES[self.theme].0);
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
                self.task(ui, "Устройства PCI и используемые модули", "hardware");
                self.task(ui, "Поддерживаемые устройства fwupd", "firmware");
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
                    ui.label("На экране входа открой меню сеансов и выбери рабочий стол. Сохрани текущий менеджер входа, если при установке появится запрос. Если настроен автовход, сначала отключи его в настройках экрана входа.");
                    self.task(ui, "Выйти к экрану входа", "logout");
                } else {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text("Название или имя пакета"),
                    );
                }
                if self.installed.is_none() && self.inventory.is_none() {
                    self.refresh_inventory();
                }
                if ui
                    .add_enabled(
                        self.inventory.is_none(),
                        egui::Button::new("Обновить состояние пакетов"),
                    )
                    .clicked()
                {
                    self.refresh_inventory();
                }
                ui.label("Пакеты из подключённых репозиториев и Flathub. Проверь зависимости в терминале.");
                let (apps, sessions) = catalog::items();
                let items = if desktop { sessions } else { apps };
                let query = self.query.to_lowercase();
                let mut count = 0;
                for (i, item) in items.iter().enumerate() {
                    let pkgs = match self.base {
                        Base::Arch => &item.arch,
                        Base::Ubuntu => &item.ubuntu,
                        Base::Unknown => continue,
                    };
                    if !desktop
                        && !item.name.to_lowercase().contains(&query)
                        && !pkgs.iter().any(|name| name.to_lowercase().contains(&query))
                    {
                        continue;
                    }
                    if pkgs.is_empty() && !desktop {
                        continue;
                    }
                    count += 1;
                    let idx = if desktop { apps.len() + i } else { i };
                    let status = match (&self.installed, pkgs.is_empty()) {
                        (_, true) => "Для этой основы нет набора пакетов",
                        (None, false) => "Проверка…",
                        (Some((system, flatpak)), false) => {
                            let n = pkgs
                                .iter()
                                .filter(|name| {
                                    name.strip_prefix('@').map_or_else(
                                        || system.contains(name.as_str()),
                                        |id| flatpak.contains(id),
                                    )
                                })
                                .count();
                            if n == pkgs.len() {
                                "Установлено"
                            } else if n > 0 {
                                "Установлено частично"
                            } else {
                                "Доступно к установке при наличии в источнике"
                            }
                        }
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&item.name);
                        ui.weak(status);
                        if status != "Установлено" && !pkgs.is_empty() {
                            self.task(ui, "Установить", &format!("pkg-{idx}"));
                        }
                        ui.weak(pkgs.join(" · "));
                    });
                }
                if count == 0 {
                    ui.label("Совпадений нет.");
                }
            }
            5 => {
                self.boot_settings(ui);
                self.task(ui, "Проверить меню", "boot-check");
            }
            6 => {
                self.gui(
                    ui,
                    "Обои и оформление FurrOS",
                    &["/usr/local/bin/furros-customization"],
                );
                self.gui(ui, "Цвета, курсоры и темы", appearance_tools());
                if env::var("XDG_CURRENT_DESKTOP")
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains("gnome")
                {
                    self.gui(
                        ui,
                        "Курсор, значки и оформление GNOME",
                        &["/usr/bin/gnome-tweaks"],
                    );
                }
            }
            7 => {
                ui.label(format!(
                    "Текущий профиль · {}",
                    if self.power.is_empty() {
                        "—"
                    } else {
                        &self.power
                    }
                ));
                if ui.button("Проверить профиль").clicked() {
                    self.power = output("/usr/bin/powerprofilesctl", &["get"]);
                }
                for (label, mode) in [
                    ("Экономия", "power-saver"),
                    ("Баланс", "balanced"),
                    ("Производительность", "performance"),
                ] {
                    self.task(ui, label, mode);
                }
                ui.label("Для игры в Steam задай параметры запуска gamemoderun %command%. GameMode и профили питания доступны в разделе приложений.");
                self.task(ui, "Активность GameMode", "game-status");
                self.task(ui, "Проверить GameMode", "game");
            }
            _ => {
                ui.label("Для снимков нужен корневой раздел Btrfs с конфигурацией Snapper root.");
                self.task(ui, "Создать снимок Btrfs", "snapshot");
                self.task(ui, "Список снимков", "snapshots");
                self.gui(
                    ui,
                    "Восстановление из снимка",
                    &["/usr/bin/btrfs-assistant"],
                );
                self.task(ui, "Ошибки текущей загрузки", "diagnose");
                self.task(ui, "Диски и точки монтирования", "disk-info");
                self.task(ui, "Проверить меню FurrBoot", "boot-check");
                self.task(ui, "Пересобрать меню FurrBoot", "boot");
                self.task(
                    ui,
                    "Проверить восстановление файла и записи UEFI",
                    "repair-check",
                );
                self.task(ui, "Восстановить файл и запись FurrBoot в UEFI", "repair");
                ui.label("На BIOS доступна пересборка меню. Восстановление BIOS с повреждённым загрузочным сектором выполняется из Live USB.");
            }
        }
    }
}
impl eframe::App for Center {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(receiver) = &self.inventory {
            match receiver.try_recv() {
                Ok(data) => {
                    self.installed = Some(data);
                    self.inventory = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.installed = Some(Default::default());
                    self.inventory = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(150))
                }
            }
        }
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
        let (apps, sessions) = catalog::items();
        for idx in 0..apps.len() + sessions.len() {
            let cmd = install(Base::Arch, idx).unwrap();
            assert_eq!(
                cmd[..4],
                ["/usr/bin/sudo", "/usr/bin/pacman", "-S", "--needed"]
            );
        }
        assert!(action("timeout-15", Base::Arch).is_none());
        assert!(action("theme-neon;reboot", Base::Arch).is_none());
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
