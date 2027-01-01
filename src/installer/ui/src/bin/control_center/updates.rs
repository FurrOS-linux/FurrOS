use super::{tr, AQUA, BAD, DIM};
use eframe::egui;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

pub(super) const UPDATER: &str = "/usr/local/bin/furros-update";

pub(super) const COMPAT: &str = "/usr/lib/furros/update-center/furros-update-v1";
fn select<'a>(
    paths: impl IntoIterator<Item = &'a str>,
    supported: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    paths.into_iter().find(|p| supported(p))
}
pub(super) fn system_updater() -> Option<&'static str> {
    use std::os::unix::fs::MetadataExt;
    select([UPDATER, COMPAT], |p| {
        std::fs::symlink_metadata(p).is_ok_and(|m| {
            m.is_file()
                && m.uid() == 0
                && m.mode() & 0o022 == 0
                && m.mode() & 0o111 != 0
                && m.len() < 1048576
        }) && super::read(p)
            .lines()
            .any(|l| l.trim_start().starts_with("--center-system)"))
    })
}
pub(super) fn system_update_mode(path: &str) -> &'static str {
    if super::read(path)
        .lines()
        .any(|line| line.trim_start().starts_with("--center-full-v2)"))
    {
        "--center-full-v2"
    } else {
        "--center-system"
    }
}
#[test]
fn legacy_script_falls_back_to_packaged_updater() {
    assert_eq!(select([UPDATER, COMPAT], |_| true), Some(UPDATER));
    assert_eq!(select([UPDATER, COMPAT], |p| p == COMPAT), Some(COMPAT));
    assert_eq!(select([UPDATER, COMPAT], |_| false), None);
}
#[derive(Default)]
pub(super) enum Check {
    #[default]
    Idle,
    Pending(Receiver<Result<Report, String>>),
    Ready(Report),
    Failed(String),
}

pub(super) enum Report {
    Packages(u32),
    Sources(Vec<(&'static str, Availability)>),
}

pub(super) enum Availability {
    Count(u32),
    State(&'static str),
    Unavailable,
}

pub(super) fn separate_sources() -> bool {
    (Path::new("/usr/lib/furros/update-center/update_sources").is_file()
        || Path::new("/usr/lib/furros/update-center/update_sources.py").is_file())
        && Path::new("/etc/arch-release").is_file()
}

fn parse_sources(stdout: &[u8]) -> Option<Report> {
    let report: serde_json::Value = serde_json::from_slice(stdout).ok()?;
    let mut values = Vec::new();
    for (field, label) in [
        ("pacman", "pacman"),
        ("aur", "AUR (yay)"),
        ("flatpak-user", "Flatpak · --user"),
        ("flatpak-system", "Flatpak · --system"),
    ] {
        let value = report.get(field)?;
        let state = match value.as_str() {
            Some("unavailable") => Availability::Unavailable,
            Some("missing") => Availability::State(tr("Не установлено")),
            Some("unconfigured") => Availability::State(tr("Источники не настроены")),
            Some("disabled") => Availability::State(tr("Отключено")),
            Some("skipped") => Availability::State(tr("Проверка пропущена")),
            None => Availability::Count(value.as_u64()?.try_into().ok()?),
            _ => return None,
        };
        values.push((label, state));
    }
    Some(Report::Sources(values))
}

impl Report {
    fn failed_sources(&self) -> impl Iterator<Item = &'static str> + '_ {
        let sources = match self {
            Self::Packages(_) => &[][..],
            Self::Sources(rows) => rows.as_slice(),
        };
        sources
            .iter()
            .filter_map(|(name, state)| matches!(state, Availability::Unavailable).then_some(*name))
    }

    pub fn show(&self, ui: &mut egui::Ui) {
        match self {
            Self::Packages(0) => {
                ui.colored_label(AQUA, tr("Доступных обновлений в списке пакетов нет."));
            }
            Self::Packages(n) => {
                ui.colored_label(AQUA, format!("{} · {n}", tr("Доступно обновлений")));
            }
            Self::Sources(rows) => {
                ui.label(tr("Доступно обновлений"));
                for (name, state) in rows {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(*name);
                        match state {
                            Availability::Count(count) => ui.colored_label(AQUA, count.to_string()),
                            Availability::State(label) => ui.colored_label(DIM, *label),
                            Availability::Unavailable => {
                                ui.colored_label(BAD, tr("Проверка не удалась"))
                            }
                        };
                    });
                }
                if self.failed_sources().next().is_some() {
                    ui.colored_label(DIM, tr("Проверь подключение и доступность репозиториев."));
                    if self.failed_sources().any(|name| name == "pacman") {
                        ui.label(tr(
                            "Открой план обновления или посмотри подробности в терминале.",
                        ));
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new("furros-update --check").monospace(),
                            )
                            .selectable(true),
                        );
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Track {
    Stable,
    Testing,
    Latest,
}

impl Track {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "stable" => Some(Self::Stable),
            "testing" => Some(Self::Testing),
            "latest" => Some(Self::Latest),
            _ => None,
        }
    }

    fn option(self) -> &'static str {
        match self {
            Self::Stable => "--channel=stable",
            Self::Testing => "--channel=testing",
            Self::Latest => "--channel=latest",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Stable => tr("Стабильные"),
            Self::Testing => tr("Тестовые"),
            Self::Latest => tr("Самые свежие"),
        }
    }
}

pub(super) fn channel_updater() -> Option<&'static str> {
    system_updater().filter(|p| super::read(p).contains("update_parse_channel "))
}

pub(super) fn channel_command(mode: &str) -> bool {
    mode.strip_prefix("--channel=")
        .and_then(Track::parse)
        .is_some()
}

// The privileged worker need not share the user's locale. Let the panel
// translate these codes, leaving the full updater output in the log.
pub(super) fn channel_error(args: &[&str], code: Option<i32>) -> Option<&'static str> {
    if !matches!(args, [UPDATER | COMPAT, option] if channel_command(option)) {
        return None;
    }
    match code {
        Some(5) => Some("channel-source-unavailable"),
        Some(6) => Some("channel-conflict"),
        _ => None,
    }
}

pub(super) fn channel_notice(message: &str) -> Option<&'static str> {
    match message {
        "channel-source-unavailable" => Some(tr("Не удалось проверить источник обновлений. Проверь подключение и повтори позже. Канал остался прежним.")),
        "channel-conflict" => Some(tr("Не удалось сменить канал. Проверь журнал. Выбранный выпуск может быть старее установленного.")),
        _ => None,
    }
}

#[test]
fn only_channel_switch_errors_have_channel_notices() {
    for path in [UPDATER, COMPAT] {
        for option in ["--channel=latest", "--channel=testing", "--channel=stable"] {
            for code in [5, 6] {
                let key = channel_error(&[path, option], Some(code)).unwrap();
                assert!(channel_notice(key).is_some());
            }
            assert!(channel_error(&[path, option], Some(1)).is_none());
            assert!(channel_error(&[path, option], None).is_none());
        }
        assert!(channel_error(&[path, "--check"], Some(5)).is_none());
    }
    assert!(channel_error(&["pacman", "--channel=stable"], Some(5)).is_none());
    assert!(channel_notice("diagnostic").is_none());
}

#[derive(Default)]
pub(super) struct ChannelPicker {
    loaded: bool,
    pending: Option<Receiver<Option<Track>>>,
    current: Option<Track>,
    selected: Option<Track>,
    refresh: bool,
}

impl ChannelPicker {
    pub fn invalidate(&mut self) {
        *self = Self::default();
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        panel: &mut super::transaction::Panel,
        busy: bool,
    ) -> bool {
        if self.refresh && !panel.busy() {
            self.invalidate();
        }
        if !self.loaded && self.pending.is_none() {
            let (tx, rx) = channel();
            self.pending = Some(rx);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let found = channel_updater().and_then(|path| {
                    let result = Command::new("/usr/bin/timeout")
                        .args(["-k", "1", "10", path, "--channel"])
                        .stdin(Stdio::null())
                        .output()
                        .ok()?;
                    if !result.status.success() {
                        return None;
                    }
                    Track::parse(std::str::from_utf8(&result.stdout).ok()?.trim())
                });
                let _ = tx.send(found);
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.pending {
            let found = match rx.try_recv() {
                Ok(found) => found,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(200));
                    return false;
                }
            };
            self.pending = None;
            self.current = found;
            self.selected = found;
            self.loaded = true;
        }
        let Some(current) = self.current else {
            return false;
        };
        ui.separator();
        let title = tr("Канал обновлений FurrOS");
        ui.horizontal_wrapped(|ui| {
            ui.strong(title);
            ui.colored_label(AQUA, current.label());
        });
        let mut started = false;
        ui.add_enabled_ui(!busy && !panel.busy(), |ui| {
            ui.horizontal_wrapped(|ui| {
                for mode in [Track::Stable, Track::Testing, Track::Latest] {
                    ui.selectable_value(&mut self.selected, Some(mode), mode.label());
                }
            });
            let selected = self.selected.unwrap_or(current);
            ui.colored_label(
                DIM,
                match selected {
                    Track::Stable => tr("Только стабильные выпуски. Пакеты не откатываются."),
                    Track::Testing => {
                        tr("Только тестовые выпуски, включая беты и RC. Возможны ошибки.")
                    }
                    Track::Latest => {
                        tr("Самый новый выпуск из обоих каналов. Возможен переход на бету.")
                    }
                },
            );
            if selected != current {
                ui.label(tr("Смена канала проверит источник без установки пакетов."));
                if ui.button(tr("Применить канал")).clicked() {
                    if let Some(path) = channel_updater() {
                        panel.command(
                            "channel",
                            title,
                            vec!["/usr/bin/sudo", path, selected.option()],
                        );
                        self.refresh = true;
                        started = true;
                        ui.ctx().request_repaint();
                    }
                }
            }
        });
        started
    }
}

#[test]
fn channel_actions_are_limited_to_the_three_supported_choices() {
    for mode in [Track::Stable, Track::Testing, Track::Latest] {
        assert!(channel_command(mode.option()));
        assert_eq!(Track::parse(&mode.option()[10..]), Some(mode));
    }
    for bad in [
        "--channel=",
        "--latest",
        "--channel=testing --notify",
        "--channel=nightly",
        "--channel=../../etc",
        "--channel=custom",
        "--channel=stable\n",
    ] {
        assert!(!channel_command(bad));
    }
}

#[derive(Default)]
pub(super) struct Reminders {
    frequency: String,
    refresh: bool,
}

impl Reminders {
    pub fn show(&mut self, ui: &mut egui::Ui, panel: &mut super::transaction::Panel, busy: bool) {
        if self.frequency.is_empty() || self.refresh && !panel.busy() {
            let config = std::env::var_os("XDG_CONFIG_HOME")
                .map(std::path::PathBuf::from)
                .filter(|dir| dir.is_absolute())
                .or_else(|| std::env::var_os("HOME").map(|dir| Path::new(&dir).join(".config")));
            self.frequency = config
                .map(
                    |dir| match std::fs::read_to_string(dir.join("furros/update-frequency")) {
                        Ok(value) => value.trim().to_owned(),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "daily".into(),
                        _ => "unknown".into(),
                    },
                )
                .filter(|s| !s.is_empty())
                .unwrap_or("unknown".into());
            self.refresh = false;
        }
        let title = tr("Напоминания об обновлениях pacman");
        ui.label(title);
        ui.add_enabled_ui(!busy && !panel.busy(), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (id, label, option) in [
                    ("daily", tr("Ежедневно"), "--schedule=daily"),
                    ("weekly", tr("Раз в неделю"), "--schedule=weekly"),
                    ("off", tr("Отключено"), "--schedule=off"),
                ] {
                    if ui.selectable_label(self.frequency == id, label).clicked()
                        && self.frequency != id
                    {
                        panel.command("reminders", title, vec![UPDATER, option]);
                        self.refresh = true;
                        ui.ctx().request_repaint();
                    }
                }
            });
        });
    }
}

fn result(success: bool, stdout: &[u8], stderr: &[u8]) -> Result<u32, String> {
    if success {
        let value = std::str::from_utf8(stdout).unwrap_or_default().trim();
        if value.bytes().all(|c| c.is_ascii_digit()) {
            if let Ok(count) = value.parse() {
                return Ok(count);
            }
        }
    }
    let message: String = String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(super::tr("Проверь подключение и доступность репозиториев."))
        .chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect();
    Err(message)
}

impl Check {
    pub fn start(&mut self, ctx: egui::Context) {
        if matches!(self, Self::Pending(_)) {
            return;
        }
        let (tx, rx) = channel();
        *self = Self::Pending(rx);
        std::thread::spawn(move || {
            let updater = system_updater().unwrap_or(UPDATER);
            let sources = updater == UPDATER && separate_sources();
            let checked = Command::new("/usr/bin/timeout")
                .args([
                    "-k",
                    "5",
                    "90",
                    updater,
                    if sources { "--sources-json" } else { "--check" },
                ])
                .stdin(Stdio::null())
                .output()
                .map_err(|e| e.to_string())
                .and_then(|o| {
                    if matches!(o.status.code(), Some(124 | 137)) {
                        Err(super::tr("Сервер не ответил за 90 секунд. Попробуй ещё раз.").into())
                    } else if sources && o.status.success() {
                        parse_sources(&o.stdout).ok_or_else(|| tr("Проверка не удалась").into())
                    } else {
                        result(o.status.success(), &o.stdout, &o.stderr).map(Report::Packages)
                    }
                });
            let _ = tx.send(checked);
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Self::Pending(rx) = self {
            match rx.try_recv() {
                Ok(Ok(n)) => *self = Self::Ready(n),
                Ok(Err(message)) => *self = Self::Failed(message),
                Err(TryRecvError::Disconnected) => {
                    *self = Self::Failed(super::tr("Проверка прервалась.").into())
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(500)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unavailable_sources_are_distinct_from_zero() {
        let data = br#"{"pacman":0,"aur":"unavailable","flatpak-user":"disabled","flatpak-system":"missing"}"#;
        let Some(Report::Sources(rows)) = parse_sources(data) else {
            panic!()
        };
        assert!(matches!(rows[0].1, Availability::Count(0)));
        assert!(matches!(rows[1].1, Availability::Unavailable));
        assert!(matches!(rows[2].1, Availability::State(_)));
        assert!(parse_sources(br#"{"pacman":0}"#).is_none());
        assert!(
            parse_sources(br#"{"pacman":-1,"aur":0,"flatpak-user":0,"flatpak-system":0}"#)
                .is_none()
        );
    }

    #[test]
    fn hints_only_apply_to_failed_sources() {
        let data = br#"{"pacman":"unavailable","aur":"missing","flatpak-user":0,"flatpak-system":"unavailable"}"#;
        let failed = parse_sources(data).unwrap();
        assert_eq!(
            failed.failed_sources().collect::<Vec<_>>(),
            ["pacman", "Flatpak · --system"]
        );
        let data = br#"{"pacman":0,"aur":"missing","flatpak-user":"disabled","flatpak-system":"unconfigured"}"#;
        assert!(parse_sources(data)
            .unwrap()
            .failed_sources()
            .next()
            .is_none());
        assert!(Report::Packages(1).failed_sources().next().is_none());
    }

    #[test]
    fn a_failed_refresh_is_never_an_empty_update_list() {
        assert_eq!(result(true, b"0\n", b""), Ok(0));
        assert_eq!(result(true, b" 23\n", b""), Ok(23));
        for data in [
            b"".as_slice(),
            b"0\n1",
            b"-1",
            b"error",
            b"+4",
            b"999999999999999",
        ] {
            assert!(result(true, data, b"").is_err());
        }
        assert_eq!(
            result(false, b"0\n", b"apt\nfailed\n"),
            Err("failed".into())
        );
        let mut check = Check::Pending(channel().1);
        check.poll(&egui::Context::default());
        assert!(matches!(check, Check::Failed(_)));
    }
}
