//! FurrOS installed-system control center. No shell expansion or user-supplied package names.
extern crate alloc;
mod gfx {
    pub struct Image {
        pub w: usize,
        pub h: usize,
        pub px: Vec<u32>,
    }
}
#[path = "../../../../../bootloader/furrboot/src/qoi.rs"]
mod qoi;
use eframe::egui::{self, RichText};
use std::{env, fs, io, path::Path, process::Command};

#[path = "../skin.rs"]
mod skin;
#[path = "control_center/tray.rs"]
mod tray;
use skin::*;
#[path = "control_center/i18n.rs"]
mod i18n;
#[path = "control_center/reports.rs"]
mod reports;
#[path = "control_center/updates.rs"]
mod updates;
use i18n::tr;
use updates::{Check, UPDATER};

#[path = "control_center/background.rs"]
mod background;
#[path = "control_center/community.rs"]
mod community;
#[path = "control_center/community_art.rs"]
mod community_art;
#[path = "control_center/design.rs"]
mod design;
#[path = "control_center/desktop_cli.rs"]
mod desktop_cli;
#[path = "control_center/language.rs"]
mod language;
#[path = "control_center/navigation.rs"]
mod navigation;
#[path = "control_center/picker.rs"]
mod picker;
#[path = "control_center/progress.rs"]
mod progress;
#[path = "control_center/transaction.rs"]
mod transaction;
const DESKTOP_INSTALL: &str = "/usr/lib/furros/install-desktop";
#[path = "control_center/personal.rs"]
mod personal;
#[path = "control_center/pets.rs"]
mod pets;
const PAGES: [&str; 10] = [
    "Система",
    "Обновления",
    "Драйверы",
    "Приложения",
    "Рабочий стол",
    "FurrBoot",
    "Оформление",
    "Производительность",
    "Восстановление",
    "Чибики",
];
const SECTIONS: [&str; 10] = [
    "system",
    "updates",
    "drivers",
    "apps",
    "desktops",
    "boot",
    "appearance",
    "power",
    "recovery",
    "chibis",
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
    design::panel(false).show(ui, |ui| {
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
fn executable(path: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
fn read(p: &str) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
fn output(p: &str, args: &[&str]) -> String {
    Command::new("/usr/bin/timeout")
        .args(["-k", "2", "8", p])
        .args(args)
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}
fn graphics_cards(get: impl Fn(&str, &[&str]) -> String) -> String {
    let names = get("/usr/lib/furros/drivers/furros-hardware", &["--gpu-names"]);
    if !names.is_empty() {
        return names;
    }
    // A package update can reach Control Center before the new driver helper.
    // Match PCI display classes independently of the translated device type.
    get("/usr/bin/lspci", &["-nn"])
        .lines()
        .filter_map(|line| {
            let (_, rest) = line.split_once(" [03")?;
            let (class, name) = rest.split_once("]: ")?;
            (class.len() == 2 && class.bytes().all(|c| c.is_ascii_hexdigit()))
                .then_some(name.trim())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn base() -> Base {
    detect(&read("/etc/os-release"))
}
fn snapshot_boot(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|param| param == "systemd.volatile=overlay")
}

fn volatile_root() -> bool {
    static SNAPSHOT: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| snapshot_boot(&read("/proc/cmdline")));
    *SNAPSHOT
}

fn live() -> bool {
    volatile_root()
        || Path::new("/run/archiso").exists()
        || Path::new("/usr/share/furros/ubuntu-live").exists()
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
            POWER_CTL,
            "set",
            match id {
                "power-saver" => "power-saver",
                "balanced" => "balanced",
                _ => "performance",
            },
        ],
        "update-plan" if b == Base::Arch => vec![UPDATER, "--plan"],
        "update-history" if b == Base::Arch => vec![UPDATER, "--history"],
        "update-keys" if b == Base::Arch => vec![UPDATER, "--verify-keys"],
        "driver-verify" if b == Base::Arch => vec!["/usr/local/bin/furros-drivers", "--verify"],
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
        "drivers" if b == Base::Arch => vec!["/usr/local/bin/furros-drivers"],
        "driver-install" if b == Base::Arch => vec![
            "/usr/bin/sudo",
            "/usr/local/bin/furros-drivers",
            "--install",
            "--noconfirm",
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
        "boot" => vec![
            "/usr/bin/sudo",
            "/usr/bin/furrboot-update",
            "--require-installed",
        ],
        "boot-check" => vec![
            "/usr/bin/sudo",
            "/usr/bin/furrboot-update",
            "--require-installed",
            "--dry-run",
        ],
        "session-memory" => vec!["/usr/local/bin/furros-session-report", "memory"],
        "session-previous" => vec!["/usr/local/bin/furros-session-report", "previous"],
        "session-apps" if b == Base::Arch => vec!["/usr/local/bin/furros-session-report", "apps"],
        "session-catalog" => vec!["/usr/local/bin/furros-session-report", "catalog"],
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
fn launch(p: &str, args: &[&str]) -> io::Result<()> {
    let mut child = Command::new(p).args(args).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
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
            if let Some(label) = personal::session_label(&path, protocol) {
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
    if desktop.contains("cosmic") {
        Some(vec![
            "/usr/bin/busctl",
            "--user",
            "call",
            "com.system76.CosmicSession",
            "/com/system76/CosmicSession",
            "com.system76.CosmicSession",
            "Exit",
        ])
    } else if desktop.contains("bspwm") {
        Some(vec!["/usr/bin/bspc", "quit"])
    } else if desktop.contains("sway") {
        Some(vec!["/usr/bin/swaymsg", "exit"])
    } else if desktop.contains("hyprland") {
        Some(vec!["/usr/bin/hyprctl", "dispatch", "exit"])
    } else if desktop.contains("niri") {
        Some(vec!["/usr/bin/niri", "msg", "action", "quit"])
    } else if desktop.contains("i3") {
        Some(vec!["/usr/bin/i3-msg", "exit"])
    } else if desktop.contains("mate") {
        Some(vec!["/usr/bin/mate-session-save", "--logout-dialog"])
    } else if desktop.contains("lxqt") {
        Some(vec!["/usr/bin/lxqt-leave", "--logout"])
    } else if desktop.contains("kde") {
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

const ALIASES:[&str;10]=["about info сведения система версия ядро память железо hardware", "update upgrade обновления обновить пакеты pacman aur flatpak furros-update", "driver драйверы видеокарта графика nvidia amd intel firmware", "app программы приложения установка магазин software", "desktop session рабочий стол окружение сеанс оболочка kde plasma gnome cosmic bspwm niri тайлинг плиточный hyprland i3 sway xfce", "furrboot загрузчик boot efi uefi загрузка таймер windows", "wallpaper wallpapers обои фон оформление темы цвета курсор живые обои customization", "performance профиль производительность питание батарея gamemode", "restore восстановление откат резервные копии снимки snapper btrfs логи диагностика", "chibi чибики чибик питомец питомцы pet pets furrfx маскот"];
fn section(q: &str) -> Option<usize> {
    let q = q.trim().to_lowercase();
    SECTIONS.iter().position(|v| *v == q).or_else(|| {
        (0..PAGES.len()).find(|&i| {
            tr(PAGES[i]).to_lowercase() == q
                || PAGES[i].to_lowercase() == q
                || ALIASES[i].split_whitespace().any(|a| a == q)
        })
    })
}
type Summary = (String, Vec<(&'static str, String)>);
type InventoryResult = (catalog::Inventory, Vec<String>, Vec<String>);

struct Probe<T> {
    pending: Option<std::sync::mpsc::Receiver<T>>,
    repeat: Option<fn() -> T>,
}
impl<T: Send + 'static> Probe<T> {
    fn new() -> Self {
        Self {
            pending: None,
            repeat: None,
        }
    }
    fn start(&mut self, work: fn() -> T) {
        if self.pending.is_some() {
            self.repeat = Some(work);
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
    }
    fn poll(&mut self, ctx: &egui::Context) -> Option<T> {
        let result = self.pending.as_ref()?.try_recv();
        if matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return None;
        }
        self.pending = None;
        if let Some(work) = self.repeat.take() {
            self.start(work);
            ctx.request_repaint();
            return None;
        }
        result.ok()
    }
}

#[derive(Default)]
struct Power {
    current: String,
    profiles: Vec<String>,
}
const POWER_CTL: &str = "/usr/bin/powerprofilesctl";
impl Power {
    fn parse(list: &str, current: String) -> Self {
        let profiles = list
            .lines()
            .filter_map(|line| {
                let id = line
                    .trim()
                    .trim_start_matches('*')
                    .trim()
                    .strip_suffix(':')?;
                matches!(id, "power-saver" | "balanced" | "performance").then(|| id.to_owned())
            })
            .collect();
        Self { profiles, current }
    }
    fn load() -> Self {
        Self::parse(&output(POWER_CTL, &["list"]), output(POWER_CTL, &["get"]))
    }
    fn confirm(requested: &str, actual: &str) -> io::Result<()> {
        if actual == requested {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "{} {requested} · {}",
                tr("Не удалось подтвердить профиль питания"),
                if actual.is_empty() {
                    tr("Недоступно")
                } else {
                    actual
                }
            )))
        }
    }
    fn supports(&self, id: &str) -> bool {
        !self.current.is_empty() && self.profiles.iter().any(|mode| mode == id)
    }
}

struct Center {
    language_job: Probe<language::Languages>,
    languages: language::Languages,
    summary_job: Probe<Summary>,
    firmware_job: Probe<firmware::Settings>,
    boot_loaded: bool,
    power_job: Probe<Power>,
    power_checked: Option<std::time::Instant>,
    inventory_dirty: bool,
    community: community::Panel,
    personal: personal::Panel,
    pets: pets::Panel,
    startup_window: skin::StartupWindow,
    updates: Check,
    reminders: updates::Reminders,
    channel_picker: updates::ChannelPicker,
    report: reports::Panel,
    page: usize,
    query: String,
    note: String,
    installed: Option<catalog::Inventory>,
    inventory: Option<std::sync::mpsc::Receiver<InventoryResult>>,
    focused: bool,
    only_installed: bool,
    boot_state: firmware::Settings,
    sessions: Vec<String>,
    ready_desktops: Vec<String>,
    transaction: transaction::Panel,
    desktop_tab: usize,
    version: String,
    power: Power,
    boot_entry: usize,
    timeout: usize,
    theme: usize,
    background: background::Background,
    info: Vec<(&'static str, String)>,
    base: Base,
    live: bool,
}
impl Center {
    fn new() -> Self {
        let mut c = Self {
            community: Default::default(),
            personal: Default::default(),
            pets: Default::default(),
            startup_window: Default::default(),
            updates: Check::Idle,
            reminders: Default::default(),
            channel_picker: Default::default(),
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
            ready_desktops: vec![],
            transaction: Default::default(),
            desktop_tab: 0,
            version: String::new(),
            power: Power::default(),
            language_job: Probe::new(),
            languages: Default::default(),
            summary_job: Probe::new(),
            firmware_job: Probe::new(),
            boot_loaded: false,
            power_job: Probe::new(),
            power_checked: None,
            inventory_dirty: false,
            boot_entry: 0,
            timeout: 0,
            theme: 0,
            background: Default::default(),
            info: vec![],
            base: base(),
            live: live(),
        };
        c.refresh();
        c
    }
    fn refresh(&mut self) {
        self.language_job.start(language::Languages::load);
        self.summary_job.start(Self::summary);
    }
    fn summary() -> Summary {
        let build = read("/usr/share/furros/build-version").trim().to_owned();
        let os = read("/etc/os-release");
        let field = |key: &str| {
            os.lines()
                .find_map(|line| line.strip_prefix(key))
                .unwrap_or("")
                .trim_matches(char::from(34))
        };
        let mut version = field("PRETTY_NAME=").to_owned();
        if !field("BUILD_ID=").is_empty() {
            version.push_str(&format!(" ({})", field("BUILD_ID=")));
        }
        let loader = firmware::loader_var("LoaderInfo");
        let loader = if !loader.is_empty() {
            loader
        } else if Path::new("/boot/limine/limine-bios.sys").exists()
            || (!Path::new("/sys/firmware/efi").is_dir() && Path::new("/usr/bin/limine").exists())
        {
            "Limine".into()
        } else if Path::new("/boot/grub/grub.cfg").exists() {
            "GRUB".into()
        } else {
            String::new()
        };
        let info = vec![
            (tr("Версия"), version),
            (tr("Загрузчик"), loader),
            (tr("Видеокарта"), graphics_cards(output)),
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
        (build, info)
    }
    fn refresh_inventory(&mut self) {
        if self.inventory.is_some() {
            self.inventory_dirty = true;
            return;
        }
        self.inventory_dirty = false;
        let base = self.base;
        let (sender, receiver) = std::sync::mpsc::channel();
        self.inventory = Some(receiver);
        std::thread::spawn(move || {
            let ready = catalog::items()
                .1
                .iter()
                .filter(|item| personal::verified(&item.id, base).is_ok())
                .map(|item| item.id.clone())
                .collect();
            let _ = sender.send((catalog::installed(base), sessions(), ready));
        });
    }
    fn result(&mut self, r: io::Result<()>) {
        self.note = match r {
            Ok(()) => tr("Открыто в отдельном окне").into(),
            Err(e) => format!("{} {e}", tr("Не удалось открыть инструмент.")),
        };
    }
    fn task(&mut self, ui: &mut egui::Ui, label: &str, id: &str) {
        if let Some(index) = id.strip_prefix("pkg-").and_then(|v| v.parse().ok()) {
            if ui
                .add_enabled(
                    !self.live
                        && !self.transaction.busy()
                        && transaction::available(self.base, index),
                    design::button(label, AQUA),
                )
                .on_disabled_hover_text(tr("Инструмент недоступен в этой системе"))
                .clicked()
            {
                self.transaction.begin(self.base, index, false);
                ui.ctx().request_repaint();
            }
            return;
        }
        if let Some(cmd) = action(id, self.base) {
            let report = reports::available(id);
            let supported = if matches!(id, "power-saver" | "balanced" | "performance") {
                self.power.supports(id) && self.power.current != id
            } else if id.starts_with("default-") || id.starts_with("timeout-") {
                !self.boot_state.entries.is_empty()
            } else {
                firmware::check(id).is_ok()
            };
            let ready = match cmd.as_slice() {
                ["/usr/bin/sudo", helper, ..] => {
                    self.base != Base::Unknown
                        && executable("/usr/bin/pkexec")
                        && executable(helper)
                }
                [program, ..] => executable(program),
                _ => false,
            };
            let enabled = (id != "queue" || !self.transaction.queue_pending())
                && (report || !self.live)
                && (report || !self.transaction.busy())
                && !(report && self.report.busy())
                && supported
                && ready;
            let unavailable = if self.live && !report {
                tr("Изменения недоступны в Live и во временном снимке.")
            } else if !ready {
                tr("Инструмент недоступен в этой системе")
            } else if !supported && firmware::action(id).is_some() {
                tr("Действие недоступно для текущей системы или меню загрузки")
            } else {
                tr("Недоступно")
            };
            if ui
                .add_enabled(
                    enabled,
                    design::button(
                        label,
                        if id.starts_with("pkg-") || id.starts_with("theme-") || id == "update" {
                            AQUA
                        } else {
                            CARD
                        },
                    ),
                )
                .on_hover_text(cmd.join(" "))
                .on_disabled_hover_text(unavailable)
                .clicked()
            {
                if report {
                    self.note.clear();
                    self.report.start(ui.ctx().clone(), self.base, id, label);
                } else if id == "logout" {
                    self.result(launch(cmd[0], &cmd[1..]));
                } else {
                    self.note.clear();
                    self.transaction.command(id, label, cmd);
                    ui.ctx().request_repaint();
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
        if !self.boot_state.efi {
            ui.label(tr("Для настроек FurrBoot нужны 64-битная UEFI и доступ к переменным EFI. Сохрани текущий загрузчик."));
            return;
        }
        if self.boot_state.entries.is_empty() {
            ui.label(tr(
                "Чтобы менять систему по умолчанию и таймер, загрузись через FurrBoot.",
            ));
            return;
        }
        let count = if ui.available_width() > 570. { 2 } else { 1 };
        for row in [0, 1].chunks(count) {
            ui.columns(count, |cols| {
                for (ui, &index) in cols.iter_mut().zip(row) {
                    let (label, apply, choices, selected) = if index == 0 {
                        (
                            tr("Система по умолчанию"),
                            tr("Применить систему"),
                            firmware::ENTRIES,
                            &mut self.boot_entry,
                        )
                    } else {
                        (
                            tr("Таймер"),
                            tr("Применить таймер"),
                            firmware::TIMEOUTS,
                            &mut self.timeout,
                        )
                    };
                    design::title(ui, label, 18.);
                    let choice_text=|i:usize|if index==1&&i==0{self.boot_state.timer_label()}else{tr(choices[i].1).to_owned()};
                    egui::ComboBox::from_id_salt(label)
                        .width(ui.available_width().min(330.))
                        .selected_text(choice_text(*selected))
                        .show_ui(ui, |ui| {
                            for (i, choice) in choices.iter().enumerate() {
                                if index == 1
                                    || choice.2.is_empty()
                                    || self
                                        .boot_state
                                        .entries
                                        .split('\0')
                                        .any(|entry| entry == choice.2)
                                {
                                    ui.selectable_value(selected, i, choice_text(i));
                                }
                            }
                        });
                    let command = choices[*selected].0;
                    self.task(ui, apply, command);
                    if index==1{ui.colored_label(DIM,tr("Через это время запустится система по умолчанию. Движение мыши или нажатие клавиши остановит отсчёт."));}
                }
            });
        }
    }
    fn boot_themes(&mut self, ui: &mut egui::Ui) {
        if !self.boot_state.efi {
            return;
        }
        ui.add_space(6.);
        card(ui, |ui| {
            self.background
                .show(ui, !self.live && !self.boot_state.entries.is_empty())
        });
        design::title(ui, tr("Тема при загрузке"), 22.);
        let cols = (ui.available_width() / 220.).floor().clamp(1., 3.) as usize;
        for (row, choices) in firmware::THEMES.chunks(cols).enumerate() {
            ui.columns(cols, |cells| {
                for (j, (ui, choice)) in cells.iter_mut().zip(choices).enumerate() {
                    let idx = row * cols + j;
                    let frame = design::panel(self.theme == idx)
                        .inner_margin(9)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 6.;
                            if let Some(t) = self.personal.texture(
                                ui,
                                &format!("/usr/share/furros/boot-themes/{}.jpg", choice.2),
                            ) {
                                let w = ui.available_width();
                                ui.add(
                                    egui::Image::new((t.id(), egui::vec2(w, w * 0.625)))
                                        .corner_radius(10),
                                );
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(tr(choice.1)).font(bold(17.)));
                                if self.boot_state.theme == choice.1 {
                                    ui.colored_label(AQUA, tr("Выбрано"));
                                }
                            });
                        });
                    let r = ui.interact(
                        frame.response.rect,
                        ui.id().with(choice.0),
                        egui::Sense::click(),
                    );
                    if r.hovered() || r.has_focus() {
                        ui.painter().rect_stroke(
                            r.rect,
                            17,
                            egui::Stroke::new(2.5_f32, AQUA),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if r.clicked() {
                        self.theme = idx;
                    }
                }
            });
        }
        self.task(ui, tr("Применить тему"), firmware::THEMES[self.theme].0);
    }
    fn updates_page(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.live
            && self.base != Base::Unknown
            && (Path::new(UPDATER).is_file() || Path::new(updates::COMPAT).is_file());
        let checking = matches!(self.updates, Check::Pending(_));
        card(ui, |ui| {
            match &self.updates {
                Check::Idle => {
                    ui.label(tr("Проверь список пакетов или запусти обновление сразу."));
                }
                Check::Pending(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Проверяю пакеты…"));
                    });
                }
                Check::Ready(report) => report.show(ui),
                Check::Failed(e) => {
                    ui.colored_label(BAD, tr("Проверка не удалась"));
                    ui.label(e);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        enabled && !checking && !self.transaction.busy(),
                        egui::Button::new(tr("Проверить обновления")),
                    )
                    .clicked()
                {
                    self.updates.start(ui.ctx().clone());
                    self.channel_picker.invalidate();
                }
                if ui
                    .add_enabled(
                        enabled && !checking && !self.transaction.busy(),
                        design::button(tr("Обновить сейчас"), AQUA),
                    )
                    .clicked()
                {
                    self.updates = Check::Idle;
                    self.transaction.update(self.base);
                    self.channel_picker.invalidate();
                    ui.ctx().request_repaint();
                }
            });
            if enabled
                && self
                    .channel_picker
                    .show(ui, &mut self.transaction, checking)
            {
                self.updates = Check::Idle;
            }
            if enabled && self.base == Base::Arch && updates::separate_sources() {
                ui.separator();
                self.reminders.show(ui, &mut self.transaction, checking);
            } else {
                let info = if self.base == Base::Ubuntu {
                    tr("Проверка использует текущие списки APT. При запуске обновления APT скачает свежие списки.")
                } else {
                    tr("Счётчик учитывает пакеты pacman. При обновлении также проверяются установленные yay и Flatpak.")
                };
                ui.colored_label(DIM, info);
            }
        });
        card(ui, |ui| {
            ui.label(RichText::new(tr("История и восстановление")).font(bold(18.)));
            ui.horizontal_wrapped(|ui| {
                if self.base == Base::Arch && !self.live {
                    self.task(ui, tr("План обновления"), "update-plan");
                    self.task(ui, tr("История обновлений"), "update-history");
                    if Path::new("/usr/lib/furros/update-center/update_keys").is_file()
                        || Path::new("/usr/lib/furros/update-center/update_keys.py").is_file()
                    {
                        ui.add_enabled_ui(!checking && !self.transaction.busy(), |ui| {
                            self.task(ui, tr("Проверить ключи пакетов"), "update-keys");
                        });
                    }
                }
                self.task(ui, tr("История пакетов"), "history");
                self.gui(ui, tr("Откат Btrfs"), &["/usr/bin/btrfs-assistant"]);
                self.task(ui, tr("Снимки Snapper"), "snapshots");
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

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        match self.page {
            3 => {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .desired_width(ui.available_width().min(300.))
                            .hint_text(tr("Название или имя пакета")),
                    );
                    ui.checkbox(&mut self.only_installed, tr("Только установленные"));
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
            }
            4 => self.desktop_controls(ui),
            6 => {
                let mut result = None;
                self.personal.controls(ui, |ui| {
                    let tools = appearance_tools();
                    for &tool in tools {
                        if !Path::new(tool).is_file() {
                            continue;
                        }
                        let label = if tool == "/usr/bin/gnome-tweaks" {
                            tr("Курсор, значки и оформление GNOME")
                        } else {
                            tr("Цвета, курсоры и темы")
                        };
                        if ui
                            .add_enabled(!self.live, design::button(label, CARD))
                            .clicked()
                        {
                            let args: &[&str] = match tool {
                                "/usr/bin/cosmic-settings" | "/usr/bin/gnome-control-center" => {
                                    &["appearance"]
                                }
                                "/usr/bin/cinnamon-settings" => &["themes"],
                                _ => &[],
                            };
                            result = Some(launch(tool, args));
                        }
                        if tool != "/usr/bin/gnome-control-center" {
                            break;
                        }
                    }
                });
                if let Some(r) = result {
                    self.result(r);
                }
            }
            _ => {}
        }
    }
    fn show(&mut self, ui: &mut egui::Ui) {
        match self.page {
            0 => {
                if !self.community.visited && !self.live && !cfg!(test) {
                    self.community.visited = true;
                    let _ = launch(
                        "/usr/lib/furros/academy/furros-achievements",
                        &["unlock", "about"],
                    );
                }
                let old = self.community.tab;
                design::tabs(
                    ui,
                    &mut self.community.tab,
                    &["Система", "Достижения", "Стая"],
                );
                if old != self.community.tab {
                    self.community.reset();
                }
                if self.community.tab != 0 {
                    if self.community.tab == 1 {
                        self.community.achievements(ui, &mut self.personal)
                    } else {
                        self.community.pack(ui, &mut self.personal)
                    }
                    return;
                }
                self.welcome(ui);
                if self.language_job.pending.is_none() {
                    self.languages.show(ui, &mut self.transaction);
                }
                if self.summary_job.pending.is_some() {
                    ui.spinner();
                }
                card(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.;
                    for (i, (label, value)) in self.info.iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        let width = ui.available_width();
                        let value = if value.is_empty() { "—" } else { value };
                        if width < 390. {
                            ui.colored_label(DIM, *label);
                            ui.label(RichText::new(value).font(bold(15.)));
                        } else {
                            ui.horizontal_top(|ui| {
                                ui.add_sized(
                                    [width * 0.35, 22.],
                                    egui::Label::new(RichText::new(*label).color(DIM))
                                        .halign(egui::Align::Min)
                                        .wrap(),
                                );
                                ui.add(
                                    egui::Label::new(RichText::new(value).font(bold(15.))).wrap(),
                                );
                            });
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Обновить сведения")).clicked() {
                        self.note.clear();
                        self.refresh();
                    }
                    if ui
                        .add_enabled(
                            !self.info.is_empty(),
                            egui::Button::new(tr("Скопировать сведения")),
                        )
                        .clicked()
                    {
                        ui.ctx().copy_text(self.system_summary());
                        self.note = tr("Сведения о системе скопированы.").into();
                    }
                });
                self.community.links(ui);
            }
            1 => self.updates_page(ui),
            2 => {
                card(ui, |ui| {
                    design::title(ui, tr("Оборудование"), 20.);
                    self.task(ui, tr("Устройства PCI и используемые модули"), "hardware");
                    self.task(ui, tr("Поддерживаемые устройства fwupd"), "firmware");
                });
                card(ui, |ui| {
                    design::title(ui, tr("Драйверы"), 20.);
                    self.task(ui, tr("Найти совместимые драйверы"), "drivers");
                    self.task(ui, tr("Проверить модули ядра"), "driver-verify");
                    ui.colored_label(DIM, tr(
                        "Установка может заменить драйверы и пересобрать модули ядра. Сохрани работу перед перезагрузкой.",
                    ));
                    self.task(
                        ui,
                        tr("Установить рекомендованные драйверы"),
                        "driver-install",
                    );
                });
            }
            3 | 4 => {
                let desktop = self.page == 4;
                if self.installed.is_none() && self.inventory.is_none() {
                    self.refresh_inventory();
                }
                if self.installed.as_ref().is_some_and(|db| !db.healthy()) {
                    ui.colored_label(
                        WARN,
                        tr("Не удалось прочитать список установленных пакетов. Повтори проверку."),
                    );
                }
                if !desktop {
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
                if desktop {
                    self.desktops(ui, sessions, apps.len());
                    return;
                }
                let items = apps;
                let query = self.query.to_lowercase();
                let mut matched = vec![];
                for (i, item) in items.iter().enumerate() {
                    let pkgs = match self.base {
                        Base::Arch => &item.arch,
                        Base::Ubuntu => &item.ubuntu,
                        Base::Unknown => continue,
                    };
                    if !tr(&item.name).to_lowercase().contains(&query)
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
                    if self.only_installed && state != Status::Installed {
                        continue;
                    }
                    matched.push((i, item, pkgs, state));
                }
                let columns = (ui.available_width() / 315.).floor().clamp(1., 3.) as usize;
                for row in matched.chunks(columns) {
                    ui.columns(columns, |cols| {
                        for (ui, &(idx, item, pkgs, state)) in cols.iter_mut().zip(row) {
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
                    });
                }
                if matched.is_empty() && self.inventory.is_none() {
                    ui.label(tr("Совпадений нет."));
                }
            }
            5 => {
                if self.firmware_job.pending.is_some() {
                    ui.spinner();
                    return;
                }
                card(ui, |ui| self.boot_settings(ui));
                self.boot_themes(ui);
            }
            6 => self.personal.wallpapers(ui),
            7 => {
                card(ui, |ui| {
                    ui.label(format!(
                        "{} · {}",
                        tr("Текущий профиль"),
                        if self.power.current.is_empty() {
                            "—"
                        } else {
                            &self.power.current
                        }
                    ));
                    if ui.button(tr("Проверить профиль")).clicked() {
                        self.power_job.start(Power::load);
                    }
                    ui.horizontal_wrapped(|ui| {
                        for (label, mode) in [
                            (tr("Экономия"), "power-saver"),
                            (tr("Баланс"), "balanced"),
                            (tr("Производительность"), "performance"),
                        ] {
                            self.task(ui, label, mode);
                        }
                    });
                });
                card(ui, |ui| {
                    design::title(ui, "GameMode", 20.);
                    ui.label(tr("Для игры в Steam задай параметры запуска gamemoderun %command%. GameMode и профили питания доступны в разделе приложений."));
                    self.task(ui, tr("Активность GameMode"), "game-status");
                    self.task(ui, tr("Проверить GameMode"), "game");
                });
            }
            9 => self.pets.show(ui),
            _ => {
                card(ui, |ui| {
                    design::title(ui, "Btrfs · Snapper", 20.);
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
                });
                card(ui, |ui| {
                    design::title(ui, tr("Диагностика"), 20.);
                    self.task(ui, tr("Ошибки текущей загрузки"), "diagnose");
                    if self.base == Base::Arch {
                        self.task(ui, tr("События прошлой загрузки"), "session-previous");
                        self.task(ui, tr("Память и подкачка"), "session-memory");
                        self.task(ui, tr("Проверить приложения Flatpak"), "session-apps");
                        self.task(ui, tr("Проверить ярлыки приложений"), "session-catalog");
                    }
                    self.task(ui, tr("Диски и точки монтирования"), "disk-info");
                });
                card(ui, |ui| {
                    design::title(ui, "FurrBoot", 20.);
                    if Path::new("/sys/firmware/efi").is_dir() && !firmware::supports_furrboot() {
                        ui.colored_label(WARN, tr("Для FurrBoot нужна 64-битная UEFI. Не меняй загрузчик через эту страницу, если прошивка 32-битная или её разрядность неизвестна."));
                        return;
                    }
                    ui.colored_label(DIM, tr(
                        "Проверка покажет план без записи на диск. Пересборка обновит меню ядер и снимков.",
                    ));
                    self.task(ui, tr("Проверить меню FurrBoot"), "boot-check");
                    self.task(ui, tr("Пересобрать меню FurrBoot"), "boot");
                    self.task(
                        ui,
                        tr("Проверить восстановление файла и записи UEFI"),
                        "repair-check",
                    );
                    ui.colored_label(WARN,tr("FurrBoot обновит файлы на системном разделе EFI. Новая запись может стать первой в порядке загрузки."));
                    self.task(
                        ui,
                        tr("Восстановить файл и запись FurrBoot в UEFI"),
                        "repair",
                    );
                    ui.label(tr("На BIOS доступна пересборка меню. Восстановление BIOS с повреждённым загрузочным сектором выполняется из Live USB."));
                });
            }
        }
    }
}
impl eframe::App for Center {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.startup_window.apply(ctx, false);
        self.personal.poll(ctx);
        self.report.poll(ctx);
        if self.transaction.poll(ctx) {
            if let Some(current) = self.transaction.power_result() {
                // Commit the readback in the same frame as the result banner. A probe that
                // started before the command must never replace it with an older profile.
                self.power.current = current.into();
                self.power_checked = Some(std::time::Instant::now());
                self.power_job.start(Power::load);
            } else {
                self.language_job.start(language::Languages::load);
                self.boot_loaded = false;
                self.power_checked = None;
                self.refresh_inventory();
            }
        }
        if let Some(languages) = self.language_job.poll(ctx) {
            self.languages = languages;
        }
        if let Some((version, info)) = self.summary_job.poll(ctx) {
            self.version = version;
            self.info = info;
        }
        if let Some(settings) = self.firmware_job.poll(ctx) {
            self.background.loader = settings.loader.clone();
            self.background.refresh();
            self.boot_state = settings;
            (self.boot_entry, self.timeout, self.theme) = self.boot_state.selected();
        }
        if let Some(power) = self.power_job.poll(ctx) {
            self.power = power;
            self.power_checked = Some(std::time::Instant::now());
        }
        let focused = ctx.input(|state| state.focused);
        let regained = focused && !self.focused;
        self.focused = focused;
        if let Some(receiver) = &self.inventory {
            match receiver.try_recv() {
                Ok((data, sessions, ready)) => {
                    self.inventory = None;
                    if self.inventory_dirty {
                        self.refresh_inventory();
                    } else {
                        self.installed = Some(data);
                        self.sessions = sessions;
                        self.ready_desktops = ready;
                    }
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
        let wide = ctx.screen_rect().width() >= 830.;
        let previous = self.page;
        if let Some(target) = self
            .community
            .nav
            .as_ref()
            .and_then(|rx| rx.try_iter().last())
        {
            self.navigate(target);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if wide {
            egui::SidePanel::left("sections")
                .exact_width(244.)
                .resizable(false)
                .frame(egui::Frame::NONE.fill(SIDE).inner_margin(14))
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        if let Some(t) = self
                            .personal
                            .texture(ui, "/usr/share/furros/furros-lockup.png")
                        {
                            ui.image((t.id(), t.size_vec2() * (154. / t.size_vec2().x)));
                        }
                    });
                    ui.painter().vline(
                        ui.max_rect().right() + 13.,
                        ui.max_rect().y_range(),
                        egui::Stroke::new(3_f32, MAROON),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("section-scroll")
                        .show(ui, |ui| navigation::sections(ui, &mut self.page));
                });
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(if wide { 22 } else { 12 }),
            )
            .show(ctx, |ui| {
                let pad = ((ui.available_width() - 1230.) / 2.).max(0.);

                if !wide {
                    let logo = self.personal.texture(ui, "/usr/share/furros/furros-lockup.png");
                    navigation::header(ui, &mut self.page, logo.as_ref());
                    ui.separator();
                }
                if self.page != previous {
                    self.note.clear();
                    self.report.hide();
                }
                if matches!(self.page, 3 | 4) && (regained || self.page != previous) {
                    self.refresh_inventory();
                }
                if self.page == 5 && (regained || self.page != previous || !self.boot_loaded) {
                    self.boot_loaded = true;
                    self.firmware_job.start(firmware::Settings::load);
                }
                if self.page == 7 {
                    let interval = std::time::Duration::from_secs(10);
                    if regained || self.page != previous || self.power_checked.is_none() ||
                        self.power_checked.is_some_and(|last| last.elapsed() >= interval)
                    {
                        self.power_checked = Some(std::time::Instant::now());
                        self.power_job.start(Power::load);
                    }
                    ctx.request_repaint_after(interval);
                }
                self.transaction.show(ui);
                if self.live {
                    ui.colored_label(
                        WARN,
                        if volatile_root() {
                            tr("Временный снимок. Сохрани файлы отдельно и выбери обычный пункт FurrOS в меню загрузки.")
                        } else {
                            tr("Live · управление пакетами доступно после установки.")
                        },
                    );
                }
                if !self.note.is_empty() {
                    ui.colored_label(DIM, &self.note);
                }
                let pin = ui.available_height() > 530.
                    && ui.available_width() > 710.
                    && matches!(self.page, 3 | 6);
                if pin {
                    let width = ui.available_width() - 2. * pad - 16.;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.add_space(pad);
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            ui.spacing_mut().item_spacing.x = 16.;
                            design::heading(ui, self.page);
                            self.toolbar(ui);
                        });
                    });
                }
                let tab = match self.page {
                    0 => self.community.tab,
                    6 => self.personal.group,
                    4 => self.desktop_tab,
                    _ => 0,
                };
                egui::ScrollArea::vertical()
                    .id_salt(("content", self.page, tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let w = (ui.available_width() - 16. - pad * 2.).max(110.);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.add_space(pad);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.x = 16.;
                                ui.set_width(w);
                                if wide && self.page != 0 && !pin {
                                    design::heading(ui, self.page);
                                }
                                if !pin {
                                    self.toolbar(ui);
                                }
                                self.show(ui);
                                self.report.show(ui);
                                ui.add_space(22.);
                            });
                        });
                    });
            });
    }
}
fn wayland_display() -> Option<String> {
    env::var("WAYLAND_DISPLAY").ok().filter(|v| !v.is_empty())
}

fn main() -> eframe::Result {
    transaction::admin::entry();
    let args: Vec<_> = env::args().collect();
    if let Some(words) = desktop_cli::select(&args) {
        if let Err(e) = desktop_cli::run(words) {
            eprintln!("furros-de · {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.len() == 2 && args[1] == "--version" {
        println!(
            "furros-control-center {}",
            include_str!("../../../../../VERSION").trim()
        );
        return Ok(());
    }
    if args.len() == 2 && args[1] == "--tray" {
        use std::os::unix::process::CommandExt;
        let err = Command::new("/usr/lib/furros/academy/furros-lapa")
            .arg("--center-tray")
            .exec();
        eprintln!("Cannot start Lapa: {err}");
        std::process::exit(1);
    }
    if args.get(1).is_some_and(|s| s == "--companion") {
        if let Err(e) = pets::run(&args[2..]) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let target = community::route(&args);
    let listener = community::instance(target);
    // RandR guesses DPI from panel dimensions when the X11 session has no DPI setting.
    // Avoid a double-sized UI on small Full HD laptop panels. Respect explicit overrides.
    if env::var_os("WINIT_X11_SCALE_FACTOR").is_none()
        && wayland_display().is_none()
        && env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
    {
        if let Ok((conn, screen)) = x11rb::connect(None) {
            use x11rb::{
                connection::Connection,
                protocol::xproto::{AtomEnum, ConnectionExt},
            };
            let root = &conn.setup().roots[screen];
            let has_dpi = conn
                .get_property(
                    false,
                    root.root,
                    AtomEnum::RESOURCE_MANAGER,
                    AtomEnum::STRING,
                    0,
                    65536,
                )
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|r| String::from_utf8_lossy(&r.value).contains("Xft.dpi"));
            if !has_dpi
                && root.width_in_pixels <= 1920
                && root.height_in_pixels <= 1200
                && root.width_in_millimeters > 0
            {
                env::set_var("WINIT_X11_SCALE_FACTOR", "1");
            }
        }
    }
    let opts = eframe::NativeOptions {
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_app_id("furros-control-center")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../../../../../profile/airootfs/usr/share/icons/hicolor/128x128/apps/furros.png")).unwrap_or_else(|_|skin::icon()))
            .with_inner_size([1024., 700.])
            .with_min_inner_size([320., 240.]),
        ..Default::default()
    };
    eframe::run_native(
        "FurrOS Control Center",
        opts,
        Box::new(move |cc| {
            design::style(&cc.egui_ctx);
            let mut center = Center::new();
            center.navigate(target);
            if let Some(socket) = listener {
                center.community.listen(socket, cc.egui_ctx.clone());
            }
            Ok(Box::new(center))
        }),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summary_reads_native_graphics_names_and_supports_older_installs() {
        let names = graphics_cards(|cmd, args| {
            assert_eq!(cmd, "/usr/lib/furros/drivers/furros-hardware");
            assert_eq!(args, ["--gpu-names"]);
            "AMD Radeon, NVIDIA GeForce GTX 1050".into()
        });
        assert_eq!(names, "AMD Radeon, NVIDIA GeForce GTX 1050");
        let fallback = graphics_cards(|cmd, args| match cmd {
            "/usr/lib/furros/drivers/furros-hardware" => String::new(),
            "/usr/bin/lspci" => {
                assert_eq!(args, ["-nn"]);
                "00:02.0 VGA [0300]: Intel\n01:00.0 3D [0302]: NVIDIA\n01:00.1 Audio [0403]: HDMI\n02:00.0 Display [0380]: AMD".into()
            }
            _ => panic!("unexpected program {cmd}"),
        });
        assert_eq!(fallback, "Intel, NVIDIA, AMD");
        assert!(graphics_cards(|_, _| String::new()).is_empty());
    }

    #[test]
    fn snapshot_flag_is_a_whole_boot_parameter() {
        assert!(snapshot_boot("rw systemd.volatile=overlay\tquiet"));
        assert!(!snapshot_boot("note=systemd.volatile=overlay"));
        assert!(!snapshot_boot("systemd.volatile=overlay-test"));
        assert!(!snapshot_boot("rootflags=subvol=@ rw"));
    }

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
    fn search_sections() {
        for (i, key) in SECTIONS.iter().enumerate() {
            assert_eq!(section(key), Some(i));
        }
        for (word, i) in [
            ("чибик", 9),
            ("FurrFX", 9),
            ("обои", 6),
            ("boot", 5),
            ("bspwm", 4),
            ("обновить", 1),
        ] {
            assert_eq!(section(word), Some(i));
        }
    }
    #[test]
    fn superseded_probe_never_publishes_old_data() {
        let ctx = egui::Context::default();
        let mut probe = Probe::new();
        let (tx, rx) = std::sync::mpsc::channel();
        probe.pending = Some(rx);
        probe.start(|| 2);
        probe.start(|| 3);
        tx.send(1).unwrap();
        assert_eq!(probe.poll(&ctx), None);
        assert_eq!(
            probe
                .pending
                .take()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap(),
            3
        );
    }
    #[test]
    fn power_change_requires_readback() {
        assert!(Power::confirm("balanced", "balanced").is_ok());
        assert!(Power::confirm("performance", "balanced").is_err());
        assert!(Power::confirm("power-saver", "").is_err());
    }
    #[test]
    fn power_profiles_follow_service_capabilities() {
        let state = Power::parse(
            "* balanced:\n  Driver: placeholder\n  power-saver:\n",
            "balanced".into(),
        );
        assert!(state.supports("balanced") && state.supports("power-saver"));
        assert!(!state.supports("performance"));
        assert!(!Power::parse("balanced:", String::new()).supports("balanced"));
    }
    #[test]
    fn render_pages() {
        let ctx = egui::Context::default();
        design::style(&ctx);
        let mut app = Center::new();
        for b in [Base::Ubuntu, Base::Arch] {
            app.base = b;
            for page in 0..PAGES.len() {
                app.page = page;
                for size in [[540., 480.], [880., 680.], [1230., 920.]] {
                    let out = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                size.into(),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                app.toolbar(ui);
                                app.show(ui);
                                assert!(ui.min_rect().is_finite());
                            });
                        },
                    );
                    assert!(!out.shapes.is_empty());
                }
            }
        }
    }
}
