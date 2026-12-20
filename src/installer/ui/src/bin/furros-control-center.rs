//! FurrOS installed-system control center. No shell expansion or user-supplied package names.
use eframe::egui::{self, RichText};
use std::{env, fs, io, path::Path, process::Command};

#[path = "../skin.rs"]
mod skin;
use skin::*;
#[path = "control_center/i18n.rs"]
mod i18n;
#[path = "control_center/reports.rs"]
mod reports;
#[path = "control_center/updates.rs"]
mod updates;
use i18n::tr;
use updates::{Check, UPDATER};

const EXEC: &str = "/usr/local/bin/furros-control-center";
const DESKTOP_INSTALL: &str = "/usr/lib/furros/install-desktop";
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
const SECTIONS: [&str; 9] = [
    "system",
    "updates",
    "drivers",
    "apps",
    "desktops",
    "boot",
    "appearance",
    "power",
    "recovery",
];
#[path = "control_center/catalog.rs"]
mod catalog;
#[path = "control_center/firmware.rs"]
mod firmware;
use catalog::Status;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Base {
    Arch,
    Ubuntu,
    Unknown,
}
impl Base {
    fn label(self) -> &'static str {
        match self {
            Base::Arch => "Arch Linux",
            Base::Ubuntu => "Ubuntu LTS",
            Base::Unknown => tr("Не определена"),
        }
    }
}
fn memory(text: &str) -> String {
    text.lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))
        .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
        .map(|kib| format!("{:.1} {}", kib as f64 / 1_048_576., tr("ГиБ")))
        .unwrap_or_default()
}
fn root_space(text: &str) -> String {
    let Some(line) = text.lines().last() else {
        return String::new();
    };
    let mut fields = line.split_whitespace().map(str::parse::<u64>);
    match (fields.next(), fields.next()) {
        (Some(Ok(free)), Some(Ok(total))) if total >= free && total > 0 => format!(
            "{:.1} {} {:.1} {}",
            free as f64 / 1_073_741_824.,
            tr("из"),
            total as f64 / 1_073_741_824.,
            tr("ГиБ")
        ),
        _ => String::new(),
    }
}

fn card(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(SURFACE)
        .corner_radius(14)
        .inner_margin(14)
        .stroke(egui::Stroke::new(2_f32, SIDE))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            content(ui);
        });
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
    let desktop = index >= catalog::items().0.len();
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
    if desktop && base == Base::Ubuntu {
        if let Some((id, _)) = item.archive() {
            return Some(vec!["/usr/bin/sudo", DESKTOP_INSTALL, id]);
        }
        cmd.insert(3, "--no-install-recommends");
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
        "update" if matches!(b, Base::Ubuntu | Base::Arch) => vec![UPDATER],
        "queue" if b == Base::Ubuntu => vec![
            "/usr/bin/sudo",
            "/usr/bin/systemctl",
            "--no-block",
            "start",
            "furros-apps.service",
        ],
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
fn flatpak_remote(cmd: &[&str]) -> Option<[&'static str; 6]> {
    // The first-login queue registers a system remote. --user installations
    // need a separate user remote even on a machine with system apps.
    matches!(cmd, ["/usr/bin/flatpak", "install", "--user", "flathub", _]).then_some([
        "/usr/bin/flatpak",
        "remote-add",
        "--user",
        "--if-not-exists",
        "flathub",
        "/usr/share/furros/flathub.flatpakrepo",
    ])
}
fn terminal(id: &str) -> io::Result<()> {
    let cmd = action(id, base()).ok_or(io::ErrorKind::InvalidInput)?;
    if live() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let remote = flatpak_remote(&cmd);
    if let Some(add) = remote {
        println!("{}", add.join(" "));
    }
    println!("{}", cmd.join(" "));
    if cmd.get(1) == Some(&DESKTOP_INSTALL) {
        let (_, host) = catalog::items()
            .1
            .iter()
            .filter_map(|s| s.archive())
            .find(|(desktop, _)| *desktop == cmd[2])
            .ok_or(io::ErrorKind::InvalidInput)?;
        println!(
            "{} · {host}",
            tr("Будет подключён сторонний источник для этого рабочего стола")
        );
    }
    if (cmd[0] == "/usr/bin/sudo" && !matches!(id, "snapshots" | "boot-check" | "repair-check"))
        || matches!(id, "logout" | "update")
        || matches!(cmd[0], "/usr/bin/flatpak" | "/usr/bin/powerprofilesctl")
    {
        if id == "logout" {
            println!("{}", tr("Перед выходом сохрани открытые документы."));
        } else if id == "repair" {
            println!("{}",tr("FurrBoot обновит файлы на системном разделе EFI. Новая запись может стать первой в порядке загрузки."));
        }
        println!("{}", tr("Подтвердить действие? [y/N]"));
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !answer.trim().eq_ignore_ascii_case("y") {
            return Ok(());
        }
    }
    firmware::check(id)?;
    if let Some(add) = remote {
        let status = Command::new(add[0]).args(&add[1..]).status()?;
        if !status.success() {
            return Err(io::Error::other(format!("Flathub · {status}")));
        }
    }
    let status = Command::new(cmd[0]).args(&cmd[1..]).status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "{} · {status}",
            tr("Команда завершилась с ошибкой")
        )));
    }
    println!("{}", tr("Готово."));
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
    Err(io::Error::other(tr("Установи эмулятор терминала")))
}
fn session_name(source: &str, locale: &str, protocol: &str) -> Option<String> {
    let localized = format!("Name[{locale}]");
    let mut name = None;
    let mut translated = None;
    let mut entry = false;
    let mut has_exec = false;
    for line in source.lines().map(str::trim) {
        if line.starts_with('[') {
            entry = line == "[Desktop Entry]";
            continue;
        }
        if !entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() || value.chars().any(char::is_control) {
            continue;
        }
        match key.trim() {
            "Hidden" | "NoDisplay" if value.eq_ignore_ascii_case("true") => return None,
            "Exec" => has_exec = true,
            "Name" => name = Some(value),
            key if key == localized => translated = Some(value),
            _ => {}
        }
    }
    if !has_exec {
        return None;
    }
    let name = match translated.or(name)? {
        // The Russian xfce.desktop translation on Ubuntu is just “Session”.
        "Сеанс" | "Session" => name?,
        label => label,
    };
    if name
        .to_ascii_lowercase()
        .contains(&protocol.to_ascii_lowercase())
    {
        Some(name.to_string())
    } else {
        Some(format!("{name} ({protocol})"))
    }
}

fn sessions() -> Vec<String> {
    let mut names = vec![];
    for (path, protocol) in [
        ("/usr/share/wayland-sessions", "Wayland"),
        ("/usr/share/xsessions", "X11"),
    ] {
        for file in fs::read_dir(path).into_iter().flatten().flatten() {
            let path = file.path();
            if path.extension().is_none_or(|e| e != "desktop")
                || file.file_name() == "lightdm-xsession.desktop"
                || !path
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() <= 262144)
            {
                continue;
            }
            if let Some(label) = fs::read_to_string(path)
                .ok()
                .and_then(|text| session_name(&text, i18n::locale(), protocol))
            {
                names.push(label);
            }
        }
    }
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
    startup_window: skin::StartupWindow,
    updates: Check,
    report: reports::Panel,
    page: usize,
    query: String,
    note: String,
    installed: Option<catalog::Inventory>,
    inventory: Option<std::sync::mpsc::Receiver<catalog::Inventory>>,
    focused: bool,
    only_installed: bool,
    boot_state: firmware::Settings,
    sessions: Vec<String>,
    logo: Option<egui::TextureHandle>,
    version: String,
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
            startup_window: Default::default(),
            updates: Check::Idle,
            report: reports::Panel::default(),
            page: 0,
            query: String::new(),
            note: String::new(),
            installed: None,
            inventory: None,
            focused: false,
            only_installed: false,
            boot_state: firmware::Settings::default(),
            sessions: vec![],
            logo: None,
            version: String::new(),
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
        self.version = read("/usr/share/furros/build-version").trim().to_owned();
        self.info = vec![
            (tr("Ядро"), output("/usr/bin/uname", &["-r"])),
            (
                tr("Процессор"),
                read("/proc/cpuinfo")
                    .lines()
                    .find(|l| l.starts_with("model name"))
                    .and_then(|l| l.split_once(':'))
                    .map(|v| v.1.trim().to_owned())
                    .unwrap_or_default(),
            ),
            (tr("Память"), memory(&read("/proc/meminfo"))),
            (
                tr("Сеанс"),
                env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            ),
            (
                tr("Тип сеанса"),
                env::var("XDG_SESSION_TYPE").unwrap_or_default(),
            ),
            (
                tr("Режим загрузки"),
                if Path::new("/sys/firmware/efi").is_dir() {
                    "UEFI"
                } else {
                    "BIOS"
                }
                .into(),
            ),
            (
                tr("Файловая система"),
                output("/usr/bin/findmnt", &["-n", "-o", "FSTYPE", "/"]),
            ),
            (
                tr("Свободно на /"),
                root_space(&output("/usr/bin/df", &["-B1", "--output=avail,size", "/"])),
            ),
        ];
    }
    fn refresh_inventory(&mut self) {
        if self.inventory.is_some() {
            return;
        }
        let base = self.base;
        self.sessions = sessions();
        let (sender, receiver) = std::sync::mpsc::channel();
        self.inventory = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(catalog::installed(base));
        });
    }
    fn result(&mut self, r: io::Result<()>) {
        self.note = match r {
            Ok(()) => tr("Открыто в отдельном окне").into(),
            Err(e) => format!("{} {e}", tr("Не удалось открыть инструмент.")),
        };
    }
    fn task(&mut self, ui: &mut egui::Ui, label: &str, id: &str) {
        if let Some(cmd) = action(id, self.base) {
            let report = reports::available(id);
            let supported = if id.starts_with("default-") || id.starts_with("timeout-") {
                !self.boot_state.entries.is_empty()
            } else {
                firmware::check(id).is_ok()
            };
            let enabled = (report || !self.live)
                && !(report && self.report.busy())
                && supported
                && Path::new(cmd[usize::from(cmd[0] == "/usr/bin/sudo")]).is_file()
                && Path::new(cmd[0]).is_file();
            if ui
                .add_enabled(enabled, egui::Button::new(label))
                .on_hover_text(cmd.join(" "))
                .clicked()
            {
                if report {
                    self.note.clear();
                    self.report.start(ui.ctx().clone(), self.base, id, label);
                } else {
                    self.result(console(id));
                }
            }
        }
    }
    fn gui(&mut self, ui: &mut egui::Ui, label: &str, paths: &[&str]) {
        let found = paths.iter().find(|p| Path::new(p).is_file());
        if ui
            .add_enabled(found.is_some() && !self.live, egui::Button::new(label))
            .on_disabled_hover_text(tr("Инструмент недоступен в этой системе"))
            .clicked()
        {
            if let Some(path) = found {
                self.result(launch(path, &[]));
            }
        }
    }
    fn boot_settings(&mut self, ui: &mut egui::Ui) {
        let entries = &self.boot_state.entries;
        if entries.is_empty() {
            ui.label(tr(
                "Чтобы менять систему по умолчанию и таймер, загрузись через FurrBoot.",
            ));
        } else {
            for (label, current, choices, selected) in [
                (
                    tr("Система по умолчанию"),
                    &self.boot_state.default,
                    firmware::ENTRIES,
                    &mut self.boot_entry,
                ),
                (
                    tr("Таймер"),
                    &self.boot_state.timeout,
                    firmware::TIMEOUTS,
                    &mut self.timeout,
                ),
            ] {
                let current = choices
                    .iter()
                    .find(|row| row.2 == current)
                    .map_or(current.as_str(), |row| tr(row.1));
                ui.label(format!("{label} · {current}"));
                egui::ComboBox::from_id_salt(label)
                    .selected_text(tr(choices[*selected].1))
                    .show_ui(ui, |ui| {
                        for (i, row) in choices.iter().enumerate() {
                            if choices != firmware::ENTRIES
                                || row.2.is_empty()
                                || entries.split('\0').any(|entry| row.2 == entry)
                            {
                                ui.selectable_value(selected, i, tr(row.1));
                            }
                        }
                    });
            }
            self.task(
                ui,
                tr("Применить систему"),
                firmware::ENTRIES[self.boot_entry].0,
            );
            self.task(
                ui,
                tr("Применить таймер"),
                firmware::TIMEOUTS[self.timeout].0,
            );
        }
        if self.boot_state.efi {
            ui.label(format!(
                "{} · {}",
                tr("Тема при загрузке"),
                tr(&self.boot_state.theme)
            ));
            egui::ComboBox::from_id_salt("boot-theme")
                .selected_text(tr(firmware::THEMES[self.theme].1))
                .show_ui(ui, |ui| {
                    for (i, row) in firmware::THEMES.iter().enumerate() {
                        ui.selectable_value(&mut self.theme, i, tr(row.1));
                    }
                });
            self.task(ui, tr("Применить тему"), firmware::THEMES[self.theme].0);
        }
    }
    fn updates_page(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.live && self.base != Base::Unknown && Path::new(UPDATER).is_file();
        let checking = matches!(self.updates, Check::Pending(_));
        card(ui, |ui| {
            match &self.updates {
                Check::Idle => {
                    ui.label(tr("Проверка покажет число доступных обновлений. Установку нужно подтвердить отдельно."));
                }
                Check::Pending(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Проверяю пакеты…"));
                    });
                }
                Check::Ready(0) => {
                    ui.colored_label(AQUA, tr("Доступных обновлений в списке пакетов нет."));
                }
                Check::Ready(n) => {
                    ui.label(
                        RichText::new(format!("{} · {n}", tr("Доступно обновлений")))
                            .font(bold(20.))
                            .color(AQUA),
                    );
                }
                Check::Failed(e) => {
                    ui.colored_label(BAD, tr("Проверка не удалась"));
                    ui.label(e);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        enabled && !checking,
                        egui::Button::new(tr("Проверить обновления")),
                    )
                    .clicked()
                {
                    self.updates.start(ui.ctx().clone());
                }
                ui.add_enabled_ui(!checking, |ui| {
                    self.task(ui, tr("Запустить furros-update"), "update")
                });
            });
            ui.colored_label(DIM, if self.base == Base::Ubuntu {
                tr("Проверка использует текущие списки APT. При запуске обновления APT скачает свежие списки.")
            } else {
                tr("Счётчик учитывает пакеты pacman. При обновлении также проверяются установленные yay и Flatpak.")
            });
        });
        card(ui, |ui| {
            ui.label(RichText::new(tr("История и восстановление")).font(bold(18.)));
            ui.horizontal_wrapped(|ui| {
                self.task(ui, tr("История пакетов"), "history");
                self.gui(ui, tr("Откат Btrfs"), &["/usr/bin/btrfs-assistant"]);
                self.task(ui, tr("Снимки Snapper"), "snapshots");
            });
            self.gui(ui, tr("Дополнительные настройки обновлений"), &[UPDATE]);
        });
    }

    fn identity(&mut self, ui: &mut egui::Ui) {
        let logo = self.logo.get_or_insert_with(|| {
            let icon = skin::icon();
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            ui.ctx().load_texture("furros-logo", pixels, skin::ARTWORK)
        });
        egui::Frame::NONE
            .fill(CARD)
            .inner_margin(16)
            .corner_radius(14)
            .stroke(egui::Stroke::new(2_f32, SIDE))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.;
                    if ui.available_width() >= 265. {
                        ui.image((logo.id(), egui::vec2(54., 54.)));
                    }
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("FurrOS {}", self.version)).font(bold(22.)),
                            )
                            .wrap(),
                        );
                        let os = if self.base == Base::Ubuntu {
                            "Ubuntu 26.04 LTS"
                        } else {
                            self.base.label()
                        };
                        ui.colored_label(
                            AQUA,
                            if self.live {
                                format!("{os} · Live")
                            } else {
                                os.to_owned()
                            },
                        );
                    });
                });
            });
    }

    fn system_summary(&self) -> String {
        let mut lines = vec![format!("FurrOS {} · {}", self.version, self.base.label())];
        lines.extend(
            self.info
                .iter()
                .filter(|(_, value)| !value.is_empty())
                .map(|(key, value)| format!("{key} · {value}")),
        );
        lines.join("\n")
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        match self.page {
            0 => {
                self.identity(ui);
                let columns = if ui.available_width() >= 488. { 2 } else { 1 };
                for block in self.info.chunks(columns) {
                    ui.columns(columns, |cols| {
                        for (col, (label, value)) in cols.iter_mut().zip(block) {
                            card(col, |ui| {
                                ui.label(RichText::new(*label).color(DIM).font(normal(14.)));
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(if value.is_empty() { "—" } else { value })
                                            .font(bold(16.)),
                                    )
                                    .wrap(),
                                );
                            });
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Обновить сведения")).clicked() {
                        self.note.clear();
                        self.refresh();
                    }
                    if ui.button(tr("Скопировать сведения")).clicked() {
                        ui.ctx().copy_text(self.system_summary());
                        self.note = tr("Сведения о системе скопированы.").into();
                    }
                });
            }
            1 => self.updates_page(ui),
            2 => {
                self.task(ui, tr("Устройства PCI и используемые модули"), "hardware");
                self.task(ui, tr("Поддерживаемые устройства fwupd"), "firmware");
                if self.base == Base::Ubuntu {
                    self.task(ui, tr("Найти совместимые драйверы"), "drivers");
                    self.task(
                        ui,
                        tr("Установить рекомендованные драйверы"),
                        "driver-install",
                    );
                } else {
                    self.gui(
                        ui,
                        tr("Обнаружение и установка драйверов"),
                        &["/usr/local/bin/furros-drivers"],
                    );
                }
            }
            3 | 4 => {
                let desktop = self.page == 4;
                if desktop {
                    if !self.sessions.is_empty() {
                        ui.label(RichText::new(tr("Доступные сеансы")).font(bold(17.)));
                        ui.horizontal_wrapped(|ui| {
                            for session in &self.sessions {
                                ui.weak(session);
                            }
                        });
                    }
                    ui.label(tr("На экране входа открой меню сеансов и выбери рабочий стол. Сохрани текущий менеджер входа, если при установке появится запрос. Если настроен автовход, сначала отключи его в настройках экрана входа."));
                    self.task(ui, tr("Выйти к экрану входа"), "logout");
                } else {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text(tr("Название или имя пакета")),
                    );
                }
                if self.installed.is_none() && self.inventory.is_none() {
                    self.refresh_inventory();
                }
                if ui
                    .add_enabled(
                        self.inventory.is_none(),
                        egui::Button::new(tr("Обновить состояние пакетов")),
                    )
                    .clicked()
                {
                    self.refresh_inventory();
                }
                if self.installed.as_ref().is_some_and(|db| !db.healthy()) {
                    ui.colored_label(
                        WARN,
                        tr("Не удалось прочитать список установленных пакетов. Повтори проверку."),
                    );
                }
                if !desktop {
                    ui.checkbox(&mut self.only_installed, tr("Только установленные"));
                    let pending = self.installed.as_ref().map_or(0, |db| db.pending());
                    if pending > 0 {
                        card(ui, |ui| {
                            ui.colored_label(
                                AQUA,
                                format!("{} · {pending}", tr("В очереди Flathub")),
                            );
                            ui.label(tr(
                                "FurrOS установит выбранные приложения при подключении к сети.",
                            ));
                            self.task(ui, tr("Продолжить загрузку"), "queue");
                        });
                    }
                }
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
                        && !tr(&item.name).to_lowercase().contains(&query)
                        && !pkgs.iter().any(|name| name.to_lowercase().contains(&query))
                    {
                        continue;
                    }
                    if pkgs.is_empty() {
                        continue;
                    }
                    let state = self
                        .installed
                        .as_ref()
                        .map_or(Status::Checking, |db| db.status(pkgs));
                    if !desktop && self.only_installed && state != Status::Installed {
                        continue;
                    }
                    count += 1;
                    let idx = if desktop { apps.len() + i } else { i };
                    let source = if pkgs[0].starts_with('@') {
                        "Flathub"
                    } else if self.base == Base::Ubuntu {
                        "APT"
                    } else {
                        "pacman"
                    };
                    let (status, color) = match state {
                        Status::Checking => (tr("Проверка…"), DIM),
                        Status::Installed => (tr("Установлено"), AQUA),
                        Status::Partial => (tr("Установлено частично"), WARN),
                        Status::Missing => ("", DIM),
                        Status::Queued => (tr("В очереди Flathub"), PINK),
                        Status::Unknown => (tr("Статус неизвестен"), WARN),
                    };
                    card(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(tr(&item.name)).font(bold(17.)));
                            if !status.is_empty() {
                                ui.colored_label(color, status);
                            }
                            if matches!(state, Status::Missing | Status::Partial) {
                                self.task(ui, tr("Установить"), &format!("pkg-{idx}"));
                            }
                        });
                        if desktop && self.base == Base::Ubuntu {
                            if let Some((_, host)) = item.archive() {
                                ui.colored_label(
                                    WARN,
                                    format!("{} · {host}", tr("Сторонний источник")),
                                );
                            }
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{} · {}",
                                    source,
                                    pkgs.join(" · ").trim_start_matches('@')
                                ))
                                .font(normal(13.))
                                .color(DIM),
                            )
                            .wrap(),
                        );
                    });
                }
                if count == 0 && self.inventory.is_none() {
                    ui.label(tr("Совпадений нет."));
                }
            }
            5 => {
                self.boot_settings(ui);
                self.task(ui, tr("Проверить меню"), "boot-check");
            }
            6 => {
                self.gui(
                    ui,
                    tr("Обои и оформление FurrOS"),
                    &["/usr/local/bin/furros-customization"],
                );
                self.gui(ui, tr("Цвета, курсоры и темы"), appearance_tools());
                if env::var("XDG_CURRENT_DESKTOP")
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains("gnome")
                {
                    self.gui(
                        ui,
                        tr("Курсор, значки и оформление GNOME"),
                        &["/usr/bin/gnome-tweaks"],
                    );
                }
            }
            7 => {
                ui.label(format!(
                    "{} · {}",
                    tr("Текущий профиль"),
                    if self.power.is_empty() {
                        "—"
                    } else {
                        &self.power
                    }
                ));
                if ui.button(tr("Проверить профиль")).clicked() {
                    self.power = output("/usr/bin/powerprofilesctl", &["get"]);
                }
                for (label, mode) in [
                    (tr("Экономия"), "power-saver"),
                    (tr("Баланс"), "balanced"),
                    (tr("Производительность"), "performance"),
                ] {
                    self.task(ui, label, mode);
                }
                ui.label(tr("Для игры в Steam задай параметры запуска gamemoderun %command%. GameMode и профили питания доступны в разделе приложений."));
                self.task(ui, tr("Активность GameMode"), "game-status");
                self.task(ui, tr("Проверить GameMode"), "game");
            }
            _ => {
                ui.label(tr(
                    "Для снимков нужен корневой раздел Btrfs с конфигурацией Snapper root.",
                ));
                self.task(ui, tr("Создать снимок Btrfs"), "snapshot");
                self.task(ui, tr("Список снимков"), "snapshots");
                self.gui(
                    ui,
                    tr("Восстановление из снимка"),
                    &["/usr/bin/btrfs-assistant"],
                );
                self.task(ui, tr("Ошибки текущей загрузки"), "diagnose");
                self.task(ui, tr("Диски и точки монтирования"), "disk-info");
                self.task(ui, tr("Проверить меню FurrBoot"), "boot-check");
                self.task(ui, tr("Пересобрать меню FurrBoot"), "boot");
                self.task(
                    ui,
                    tr("Проверить восстановление файла и записи UEFI"),
                    "repair-check",
                );
                self.task(
                    ui,
                    tr("Восстановить файл и запись FurrBoot в UEFI"),
                    "repair",
                );
                ui.label(tr("На BIOS доступна пересборка меню. Восстановление BIOS с повреждённым загрузочным сектором выполняется из Live USB."));
            }
        }
    }
}
impl eframe::App for Center {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.startup_window.apply(ctx, false);
        let focused = ctx.input(|state| state.focused);
        let regained = focused && !self.focused;
        self.focused = focused;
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
        self.updates.poll(ctx);
        let wide = ctx.screen_rect().width() >= 700.;
        let previous = self.page;
        if wide {
            egui::SidePanel::left("sections")
                .exact_width(228.)
                .resizable(false)
                .frame(egui::Frame::NONE.fill(SIDE).inner_margin(14))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label(RichText::new("Furr").font(bold(31.)));
                        ui.label(RichText::new("OS").font(bold(31.)).color(PINK));
                    });
                    ui.colored_label(DIM, tr("Центр управления"));
                    ui.add_space(10.);
                    egui::ScrollArea::vertical()
                        .id_salt("section-scroll")
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 5.;
                            for (i, name) in PAGES.iter().enumerate() {
                                let selected = self.page == i;
                                let button =
                                    egui::Button::new(
                                        RichText::new(tr(name))
                                            .font(bold(15.))
                                            .color(if selected { INK } else { DIM }),
                                    )
                                    .fill(if selected { MAROON } else { SIDE })
                                    .stroke(egui::Stroke::NONE)
                                    .corner_radius(10)
                                    .min_size(egui::vec2(ui.available_width() - 12., 42.));
                                let response = ui.add(button);
                                if response.hovered() || selected || response.has_focus() {
                                    ui.painter().rect_filled(
                                        egui::Rect::from_center_size(
                                            response.rect.left_center() + egui::vec2(4., 0.),
                                            egui::vec2(4., 21.),
                                        ),
                                        2,
                                        if selected { PINK } else { AQUA },
                                    );
                                }
                                if response.clicked() {
                                    self.page = i;
                                }
                            }
                        });
                });
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(if wide { 22 } else { 12 }),
            )
            .show(ctx, |ui| {
                if wide {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr(PAGES[self.page])).font(bold(28.)));
                        if self.page != 0 {
                            ui.colored_label(AQUA, self.base.label());
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("FurrOS").font(bold(21.)).color(PINK));
                        egui::ComboBox::from_id_salt("section")
                            .width(185.)
                            .selected_text(tr(PAGES[self.page]))
                            .show_ui(ui, |ui| {
                                for (i, name) in PAGES.iter().enumerate() {
                                    ui.selectable_value(&mut self.page, i, tr(name));
                                }
                            });
                    });
                }
                if self.page != previous {
                    self.note.clear();
                    self.report = reports::Panel::default();
                }
                if matches!(self.page, 3 | 4) && (regained || self.page != previous) {
                    self.refresh_inventory();
                }
                if self.page == 5
                    && (regained
                        || self.page != previous
                        || !self.boot_state.efi && Path::new("/sys/firmware/efi/efivars").is_dir())
                {
                    self.boot_state = firmware::Settings::load();
                    (self.boot_entry, self.timeout, self.theme) = self.boot_state.selected();
                }
                if self.live {
                    ui.colored_label(
                        WARN,
                        tr("Live · управление пакетами доступно после установки."),
                    );
                }
                if !self.note.is_empty() {
                    ui.colored_label(DIM, &self.note);
                }
                ui.add_space(4.);
                egui::ScrollArea::vertical()
                    .id_salt(("content", self.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 16.).max(110.));
                        self.show(ui);
                        self.report.show(ui);
                    });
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
        println!("{}", tr("Нажми Enter для выхода"));
        let _ = io::stdin().read_line(&mut String::new());
        std::process::exit(i32::from(r.is_err()))
    }
    let page = args
        .windows(2)
        .find(|a| a[0] == "--section")
        .and_then(|a| SECTIONS.iter().position(|name| *name == a[1]))
        .unwrap_or(0);
    let opts = eframe::NativeOptions {
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_app_id("furros-control-center")
            .with_icon(skin::icon())
            .with_inner_size([998., 680.])
            .with_min_inner_size([320., 240.]),
        ..Default::default()
    };
    eframe::run_native(
        "FurrOS Control Center",
        opts,
        Box::new(move |cc| {
            skin::style(&cc.egui_ctx);
            let mut center = Center::new();
            center.page = page;
            Ok(Box::new(center))
        }),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_labels_follow_the_login_screen_without_running_commands() {
        let file = "[Desktop Entry]\nName=Plasma (Wayland)\nName[de]=Plasma-Sitzung\nExec=startplasma-wayland\n";
        assert_eq!(
            session_name(file, "de", "Wayland").unwrap(),
            "Plasma-Sitzung (Wayland)"
        );
        assert_eq!(
            session_name(file, "ru", "Wayland").unwrap(),
            "Plasma (Wayland)"
        );
        let xfce = "[Desktop Entry]\nName=Xfce Session\nName[ru]=Сеанс\nExec=startxfce4\n[Desktop Action Other]\nName=Other\n";
        assert_eq!(
            session_name(xfce, "ru", "X11").unwrap(),
            "Xfce Session (X11)"
        );
        for line in ["Hidden=true", "NoDisplay=true"] {
            assert!(session_name(&format!("{file}{line}"), "ru", "Wayland").is_none());
        }
        assert!(session_name("[Desktop Entry]\nName=Broken", "ru", "X11").is_none());
    }

    #[test]
    fn ubuntu_desktops_activate_only_the_two_opt_in_archives() {
        let (apps, sessions) = catalog::items();
        let mut selected = vec![];
        for (i, s) in sessions.iter().enumerate() {
            let Some(cmd) = install(Base::Ubuntu, apps.len() + i) else {
                assert!(s.ubuntu.is_empty());
                continue;
            };
            if cmd[1] == DESKTOP_INSTALL {
                assert_eq!(cmd.len(), 3);
                selected.push(cmd[2]);
            } else {
                assert_eq!(
                    cmd[..5],
                    [
                        "/usr/bin/sudo",
                        "/usr/bin/apt-get",
                        "--no-remove",
                        "--no-install-recommends",
                        "install"
                    ]
                );
            }
        }
        selected.sort_unstable();
        assert_eq!(selected, ["cosmic", "niri"]);
    }
    #[test]
    fn whitelist() {
        assert_eq!(detect("ID_LIKE=\"ubuntu debian\""), Base::Ubuntu);
        assert_eq!(detect("ID_LIKE=arch"), Base::Arch);
        for id in ["pkg-999", "pkg--1", "pkg-0;reboot", "bash", "../update"] {
            assert!(action(id, Base::Arch).is_none());
        }
        assert!(install(Base::Unknown, 0).is_none());
        assert!(flatpak_remote(&["/usr/bin/sudo", "/usr/bin/apt-get"]).is_none());
        assert!(flatpak_remote(&[
            "/usr/bin/flatpak",
            "install",
            "--user",
            "flathub",
            "org.mozilla.Thunderbird"
        ])
        .is_some());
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
    fn system_units_and_native_updater() {
        assert_eq!(memory("MemTotal: 1048576 kB"), format!("1.0 {}", tr("ГиБ")));
        assert_eq!(
            root_space("Avail Size\n1073741824 2147483648\n"),
            format!("1.0 {} 2.0 {}", tr("из"), tr("ГиБ"))
        );
        assert_eq!(root_space("invalid"), "");
        assert_eq!(action("update", Base::Arch), Some(vec![UPDATER]));
        assert_eq!(action("update", Base::Ubuntu), Some(vec![UPDATER]));
        assert!(action("update", Base::Unknown).is_none());
    }
    #[test]
    fn render_pages() {
        let ctx = egui::Context::default();
        skin::style(&ctx);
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
