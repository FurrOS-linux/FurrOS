//! Package plans are derived from the embedded catalog. Only the package manager
//! runs via polkit. All desktop files are prepared as the signed-in user.
pub(crate) mod admin;
mod command_io;
use super::*;
pub(super) use command_io::pipe;
use std::{
    collections::VecDeque,
    io::Read,
    process::Stdio,
    sync::mpsc::{self, Receiver, SyncSender as Sender},
    time::Duration,
};
enum Event {
    Log(String),
    Phase,
    Verify,
    Done(io::Result<String>),
}
#[derive(Default)]
pub(super) struct Panel {
    rx: Option<Receiver<Event>>,
    name: String,
    desktop: bool,
    pub updating: bool,
    command: bool,
    power_request: Option<&'static str>,
    queue: bool,
    queue_poll: Option<Receiver<io::Result<String>>>,
    queue_due: Option<std::time::Instant>,
    verify: bool,
    lines: VecDeque<String>,
    result: Option<io::Result<String>>,
    expanded: bool,
    fraction: Option<f32>,
}
fn plan(base: Base, index: usize) -> Option<Vec<Vec<&'static str>>> {
    let cmd = install(base, index)?;
    let mut commands = vec![];
    if let Some(remote) = flatpak_remote(&cmd) {
        commands.push(remote.to_vec());
    }
    let mut run = match cmd.as_slice() {
        ["/usr/bin/sudo", "/usr/bin/pacman", "-S", "--needed", ..] => vec![
            "/usr/bin/pkexec",
            "--disable-internal-agent",
            "/usr/bin/pacman",
            "-S",
            "--needed",
            "--noconfirm",
            "--",
        ],
        ["/usr/bin/sudo", "/usr/bin/apt-get", ..] => vec![
            "/usr/bin/pkexec",
            "--disable-internal-agent",
            "/usr/bin/apt-get",
            "--assume-yes",
            "-o",
            "APT::Status-Fd=1",
        ],
        ["/usr/bin/sudo", DESKTOP_INSTALL, _] => {
            vec!["/usr/bin/pkexec", "--disable-internal-agent"]
        }
        ["/usr/bin/flatpak", "install", "--user", "flathub", _] => vec![
            "/usr/bin/flatpak",
            "install",
            "--noninteractive",
            "--assumeyes",
        ],
        _ => return None,
    };
    let skip = match cmd[1] {
        "/usr/bin/pacman" => 4,
        DESKTOP_INSTALL => 1,
        _ => 2,
    };
    run.extend_from_slice(&cmd[skip..]);
    commands.push(run);
    Some(commands)
}
pub(super) fn available(base: Base, index: usize) -> bool {
    plan(base, index).is_some_and(|steps| {
        steps.iter().all(|args| {
            executable(args[0]) && (args[0] != "/usr/bin/pkexec" || executable(args[2]))
        })
    })
}
fn read_lines(mut stream: impl Read, tx: &Sender<Event>) -> io::Result<()> {
    let mut buffer = [0; 4096];
    let mut line = Vec::new();
    // State survives short reads. Suppress OSC titles and hyperlinks as well
    // as colour codes, without interpreting bytes inside UTF-8 text as CSI.
    #[derive(Clone, Copy)]
    enum Escape {
        Text,
        Start,
        Csi,
        Payload,
        Terminator,
    }
    let mut escape = Escape::Text;
    let emit = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line);
        let msg = text.trim();
        if !msg.is_empty() {
            let _ = tx.send(Event::Log(msg.chars().take(400).collect()));
        }
        line.clear();
    };
    let result = loop {
        let n = match stream.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => break Err(e),
        };
        for &byte in &buffer[..n] {
            escape = match (escape, byte) {
                (Escape::Text, 27) => Escape::Start,
                (Escape::Start, b'[') => Escape::Csi,
                (Escape::Start, b']' | b'P' | b'^' | b'_' | b'X') => Escape::Payload,
                (Escape::Payload | Escape::Terminator, 7) | (Escape::Terminator, b'\\') => {
                    Escape::Text
                }
                (Escape::Payload | Escape::Terminator, 27) => Escape::Terminator,
                (Escape::Payload | Escape::Terminator, _) => Escape::Payload,
                (Escape::Csi, 0x40..=0x7e) | (Escape::Start, _) => Escape::Text,
                (Escape::Csi, _) => Escape::Csi,
                (Escape::Text, _) => {
                    match byte {
                        b'\r' | b'\n' => emit(&mut line),
                        32..=126 | 128..=255 if line.len() < 8192 => line.push(byte),
                        _ => {}
                    }
                    continue;
                }
            };
        }
    };
    emit(&mut line);
    result
}
// pacman hides its progress on pipes. Give only stdout a terminal device;
// stdin remains closed and authentication stays with the graphical agent.
fn progress_output() -> io::Result<(fs::File, Stdio)> {
    use rustix::pty::{self, OpenptFlags};
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    let master = pty::openpt(flags)?;
    pty::grantpt(&master)?;
    pty::unlockpt(&master)?;
    let slave = pty::ioctl_tiocgptpeer(&master, flags)?;
    rustix::termios::tcsetwinsize(
        &slave,
        rustix::termios::Winsize {
            ws_row: 24,
            ws_col: 100,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )?;
    Ok((fs::File::from(master), Stdio::from(slave)))
}
fn execute(args: &[&str], tx: &Sender<Event>) -> io::Result<()> {
    let _ = tx.send(Event::Phase);
    if let ["/usr/bin/pkexec", "--disable-internal-agent", rest @ ..] = args {
        return admin::request(rest, &[], |msg| {
            let _ = tx.send(Event::Log(msg));
        });
    }
    command_io::local(args, tx, command_io::IDLE)
}
fn run_command(args: &[&str], tx: &Sender<Event>, data: &[u8]) -> io::Result<()> {
    let mut cmd = Command::new(args[0]);
    if args.starts_with(&["/usr/bin/pacman", "-S"]) {
        cmd.arg("-S").args(pacman_hooks()?).args(&args[2..]);
    } else {
        cmd.args(&args[1..]);
    }
    cmd.stdin(if data.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    })
    .stderr(Stdio::piped())
    .env("NO_COLOR", "1");
    let output = if args.iter().any(|a| {
        matches!(
            *a,
            "/usr/bin/pacman"
                | "/usr/bin/yay"
                | "/usr/bin/flatpak"
                | UPDATER
                | updates::COMPAT
                | "/usr/local/bin/furros-drivers"
        )
    }) {
        progress_output().ok()
    } else {
        None
    };
    let reader = if let Some((master, slave)) = output {
        cmd.stdout(slave);
        Some(master)
    } else {
        cmd.stdout(Stdio::piped());
        None
    };
    let child = cmd.spawn()?;
    drop(cmd);
    let (status, streams) = command_io::finish(child, reader, tx, data)?;
    if status.success() {
        streams
    } else {
        Err(io::Error::other(format!(
            "{} · {status}",
            tr("Команда завершилась с ошибкой")
        )))
    }
}
fn queue_state(properties: &str, pending: bool) -> io::Result<bool> {
    let get = |key: &str| properties.lines().find_map(|line| line.strip_prefix(key));
    let load = get("LoadState=").ok_or(io::ErrorKind::InvalidData)?;
    if load != "loaded" {
        return Err(io::Error::other(format!("furros-apps.service · {load}")));
    }
    let job = match get("Job=") {
        Some("") => 0,
        Some(id) => id.parse::<u32>().map_err(|_| io::ErrorKind::InvalidData)?,
        None => return Err(io::ErrorKind::InvalidData.into()),
    };
    let state = get("ActiveState=").ok_or(io::ErrorKind::InvalidData)?;
    let result = get("Result=").ok_or(io::ErrorKind::InvalidData)?;
    match state {
        "active" | "activating" if get("SubState=") != Some("auto-restart") => Ok(false),
        "inactive" if job != 0 => Ok(false),
        "inactive" if result == "success" && !pending => Ok(true),
        _ => Err(io::Error::other(format!(
            "furros-apps.service · {state} · {result} · {}",
            get("ExecMainStatus=").unwrap_or("?")
        ))),
    }
}

fn observe_queue() -> io::Result<String> {
    let properties = output(
        "/usr/bin/systemctl",
        &[
            "show",
            "furros-apps.service",
            "--all",
            "--property=LoadState,ActiveState,SubState,Job,Result,ExecMainStatus",
        ],
    );
    let pending = Path::new("/var/lib/furros/flatpak-queue").try_exists()?;
    Ok(if queue_state(&properties, pending)? {
        tr("Готово.")
    } else {
        tr("В очереди Flathub")
    }
    .into())
}

fn check_window_manager(target: &str, installed: Option<&str>) -> io::Result<()> {
    let names =
        installed.ok_or_else(|| io::Error::other(tr("Не удалось проверить пакеты Plasma.")))?;
    if target == "kde" && names.lines().any(|name| name == "deepin-kwin") {
        return Err(io::Error::other(tr(
            "Plasma требует замены deepin-kwin. Установка остановлена для сохранения Deepin.",
        )));
    }
    if target == "deepin"
        && names
            .lines()
            .any(|name| matches!(name, "kwin" | "kwin-x11"))
    {
        return Err(io::Error::other(tr(
            "Deepin требует замены KWin. Установка остановлена для сохранения Plasma.",
        )));
    }
    Ok(())
}

pub(super) fn check_desktop(base: Base, id: &str) -> io::Result<()> {
    if base != Base::Arch {
        return Ok(());
    }
    let names = catalog::local_query(&["/usr/bin/pacman", "-Qq"]);
    if matches!(id, "deepin" | "kde") {
        check_window_manager(id, names.as_deref())?;
    }
    if personal::profile(id).is_some_and(|p| p["x11"] == true)
        && names
            .as_ref()
            .is_some_and(|text| text.lines().any(|n| n == "nvidia-580xx-utils"))
    {
        let reply = Command::new("/usr/bin/python3")
            .args(["-I", XORG_GUARD, "--check-x11"])
            .stdin(Stdio::null())
            .output()?;
        if !reply.status.success() {
            return Err(io::Error::other(
                String::from_utf8_lossy(&reply.stderr).trim().to_owned(),
            ));
        }
    }
    Ok(())
}

const XORG_GUARD: &str = "/usr/lib/furros/update-center/xorg_guard.py";

// Resolve optional pacman flags inside the authenticated worker too. Never accept
// package hooks or arbitrary directories from the GUI or the command line.
pub(super) fn pacman_hooks() -> io::Result<Vec<&'static str>> {
    let names = catalog::local_query(&["/usr/bin/pacman", "-Qq"])
        .ok_or_else(|| io::Error::other("pacman -Qq"))?;
    if !names.lines().any(|n| n == "nvidia-580xx-utils") {
        return Ok(vec![]);
    }
    let flags = catalog::local_query(&["/usr/bin/python3", "-I", XORG_GUARD, "--hook-dirs"])
        .ok_or_else(|| io::Error::other("furros-update · Xorg"))?;
    let system = "--hookdir=/etc/pacman.d/hooks";
    let guard = "--hookdir=/usr/lib/furros/update-center";
    match flags.lines().collect::<Vec<_>>().as_slice() {
        [a] if *a == guard => Ok(vec![guard]),
        [a, b] if *a == system && *b == guard => Ok(vec![system, guard]),
        _ => Err(io::Error::other("furros-update · HookDir")),
    }
}

fn perform(base: Base, index: usize, only_profile: bool, tx: &Sender<Event>) -> io::Result<String> {
    let (apps, desktops) = catalog::items();
    let de = index.checked_sub(apps.len()).and_then(|i| desktops.get(i));
    if live() || index >= apps.len() + desktops.len() || only_profile && de.is_none() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let before = personal::greeter();
    if !only_profile {
        if let Some(item) = de {
            check_desktop(base, &item.id)?;
        }
        for args in plan(base, index).ok_or(io::ErrorKind::InvalidInput)? {
            execute(&args, tx)?;
        }
    }
    if let Some(item) = de {
        let _ = tx.send(Event::Verify);
        if before != personal::greeter() {
            return Err(io::Error::other(tr(
                "Изменился менеджер входа. Проверь настройки перед выходом.",
            )));
        }
        return personal::prepare(&item.id, base);
    }
    Ok(tr("Готово.").into())
}
impl Panel {
    pub fn language(&mut self, locale: String) {
        if self.busy() || volatile_root() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(256);
        *self = Self {
            rx: Some(rx),
            name: tr("Язык системы").into(),
            command: true,
            ..Default::default()
        };
        std::thread::spawn(move || {
            let result = language::apply(&locale).map(|_| tr("Готово.").into());
            let _ = tx.send(Event::Done(result));
        });
    }
    pub fn command(&mut self, id: &str, label: &str, mut cmd: Vec<&'static str>) {
        if self.busy() || live() {
            return;
        }
        if cmd.first() == Some(&"/usr/bin/sudo") {
            cmd.splice(..1, ["/usr/bin/pkexec", "--disable-internal-agent"]);
        }
        let (tx, rx) = mpsc::sync_channel(256);
        *self = Self {
            rx: Some(rx),
            name: label.into(),
            command: true,
            power_request: match cmd.as_slice() {
                [POWER_CTL, "set", requested] => Some(*requested),
                _ => None,
            },
            queue: id == "queue",
            expanded: matches!(id, "snapshots" | "boot-check" | "repair-check" | "game"),
            ..Default::default()
        };
        let id = id.to_owned();
        std::thread::spawn(move || {
            let result = firmware::check(&id)
                .and_then(|_| execute(&cmd, &tx))
                .and_then(|_| match cmd.as_slice() {
                    [POWER_CTL, "set", requested] => {
                        Power::confirm(requested, &output(POWER_CTL, &["get"]))
                    }
                    _ => Ok(()),
                })
                .and_then(|_| {
                    if id == "queue" {
                        Ok(tr("В очереди Flathub").into())
                    } else {
                        Ok(tr("Готово.").into())
                    }
                });
            let _ = tx.send(Event::Done(result));
        });
    }
    pub fn update(&mut self, base: Base) {
        if self.busy() || live() || base == Base::Unknown {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(256);
        *self = Self {
            rx: Some(rx),
            name: "FurrOS".into(),
            updating: true,
            ..Default::default()
        };
        std::thread::spawn(move || {
            let result = (|| -> io::Result<String> {
                let Some(updater) = updates::system_updater() else {
                    return Err(io::Error::other(tr(
                        "Сначала обнови furros-update для работы в центре.",
                    )));
                };
                let mode = updates::system_update_mode(updater);
                execute(
                    &["/usr/bin/pkexec", "--disable-internal-agent", updater, mode],
                    &tx,
                )?;
                if mode == "--center-full-v2" {
                    return Ok(tr("Готово.").into());
                }
                if base == Base::Arch && Path::new("/usr/bin/yay").is_file() {
                    let _ = tx.send(Event::Log("AUR".into()));
                    execute(
                        &[
                            "/usr/bin/yay",
                            "-Sua",
                            "--noconfirm",
                            "--sudo",
                            "/usr/bin/pkexec",
                            "--sudoflags=--disable-internal-agent",
                        ],
                        &tx,
                    )?;
                }
                if Path::new("/usr/bin/flatpak").is_file() {
                    let _ = tx.send(Event::Log("Flatpak".into()));
                    execute(
                        &[
                            "/usr/bin/flatpak",
                            "update",
                            "--noninteractive",
                            "--assumeyes",
                        ],
                        &tx,
                    )?;
                }
                Ok(tr("Готово.").into())
            })();
            let _ = tx.send(Event::Done(result));
        });
    }
    // A successful power command includes the worker's readback of the active profile.
    pub fn power_result(&self) -> Option<&'static str> {
        let requested = self.power_request?;
        Some(if self.result.as_ref()?.is_ok() {
            requested
        } else {
            ""
        })
    }
    pub fn queue_pending(&self) -> bool {
        self.queue_due.is_some() || self.queue_poll.is_some()
    }
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }
    fn progress_detail(&self) -> Option<&str> {
        let last = self.lines.back().map(String::as_str);
        match &self.result {
            None if self.busy() => Some(last.unwrap_or_else(|| tr("Запуск…"))),
            Some(Err(_)) => last,
            _ => None,
        }
    }
    pub fn begin(&mut self, base: Base, index: usize, only_profile: bool) {
        if self.busy() || live() {
            return;
        }
        let (apps, desktops) = catalog::items();
        let Some(item) = apps.iter().chain(desktops).nth(index) else {
            return;
        };
        let (tx, rx) = mpsc::sync_channel(256);
        *self = Self {
            rx: Some(rx),
            name: tr(&item.name).into(),
            desktop: index >= apps.len(),
            verify: only_profile,
            ..Default::default()
        };
        std::thread::spawn(move || {
            let result = perform(base, index, only_profile, &tx);
            let _ = tx.send(Event::Done(result));
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        if let Some(due) = self.queue_due {
            let delay = due.saturating_duration_since(std::time::Instant::now());
            if !delay.is_zero() {
                ctx.request_repaint_after(delay);
                return false;
            }
            self.queue_due = None;
            let (tx, rx) = mpsc::sync_channel(1);
            self.queue_poll = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(observe_queue());
            });
        }
        if let Some(rx) = &self.queue_poll {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::Interrupted.into()),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                    return false;
                }
            };
            self.queue_poll = None;
            let pending = result
                .as_deref()
                .is_ok_and(|msg| msg == tr("В очереди Flathub"));
            self.result = Some(result);
            if pending {
                self.queue_due = Some(std::time::Instant::now() + Duration::from_secs(3));
                ctx.request_repaint_after(Duration::from_secs(3));
            }
            return !pending;
        }
        let Some(rx) = &self.rx else { return false };
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        for _ in 0..64 {
            match rx.try_recv() {
                Ok(Event::Phase) => self.fraction = None,
                Ok(Event::Log(line)) => {
                    let fraction = progress::fraction(&line);
                    if let Some(value) = fraction {
                        self.fraction = Some(value.min(0.99));
                        if self
                            .lines
                            .back()
                            .is_some_and(|s| progress::fraction(s).is_some())
                        {
                            self.lines.pop_back();
                        }
                    } else if line.starts_with("::") {
                        self.fraction = None;
                    }
                    if self.lines.len() == 120 {
                        self.lines.pop_front();
                    }
                    self.lines.push_back(line);
                }
                Ok(Event::Verify) => {
                    self.verify = true;
                    self.fraction = None;
                }
                Ok(Event::Done(result)) => {
                    self.result = Some(result);
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.result = Some(Err(io::ErrorKind::Interrupted.into()));
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(110));
                    return false;
                }
            }
        }
        if self.result.is_none() {
            ctx.request_repaint();
            return false;
        }
        self.rx = None;
        if self.queue && self.result.as_ref().is_some_and(Result::is_ok) {
            self.queue_due = Some(std::time::Instant::now() + Duration::from_millis(500));
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        true
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if !self.busy() && self.result.is_none() {
            return;
        }
        let mut dismiss = false;
        let mut logout = false;
        egui::ScrollArea::vertical()
            .id_salt("transaction")
            .max_height((ui.available_height() * 0.48).max(85.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                card(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.;
                    ui.horizontal_wrapped(|ui| {
                        design::title(ui, &self.name, 19.);
                        let (label, color) = match &self.result {
                            Some(Ok(msg)) if self.queue => (msg.as_str(), AQUA),
                            Some(Ok(_)) => (tr("Готово."), AQUA),
                            Some(Err(_)) if self.command => (tr("Ошибка"), BAD),
                            None if self.command => (tr("Выполняется"), AQUA),
                            Some(Err(_)) if self.updating => (tr("Ошибка обновления"), BAD),
                            Some(Err(_)) => (tr("Ошибка установки"), BAD),
                            None if self.updating => (tr("Обновления"), AQUA),
                            None if self.verify => (tr("Проверка сеанса"), PINK),
                            None => (tr("Установка"), AQUA),
                        };
                        design::badge(ui, label, color);
                    });
                    if let Some(result) = &self.result {
                        match result {
                            Ok(msg) if self.desktop => {
                                ui.label(msg);
                                ui.label(tr("Перед выходом сохрани открытые документы."));
                            }
                            Ok(_) => {}
                            Err(e) => {
                                ui.colored_label(BAD, e.to_string());
                            }
                        }
                        ui.horizontal_wrapped(|ui| {
                            if self.desktop
                                && result.is_ok()
                                && logout_command().is_some_and(|cmd| Path::new(cmd[0]).is_file())
                            {
                                logout = ui
                                    .add(design::button(tr("Выйти к экрану входа"), AQUA))
                                    .clicked();
                            }
                            dismiss = ui
                                .button(if self.desktop && result.is_ok() {
                                    tr("Остаться в сеансе")
                                } else {
                                    tr("Закрыть")
                                })
                                .clicked();
                        });
                    }
                    if let Some(detail) = self.progress_detail() {
                        ui.colored_label(DIM, detail);
                    }
                    if !self.lines.is_empty()
                        && ui
                            .selectable_label(
                                self.expanded,
                                if self.updating {
                                    tr("Журнал обновления")
                                } else {
                                    if self.command {
                                        tr("Журнал")
                                    } else {
                                        tr("Журнал установки")
                                    }
                                },
                            )
                            .clicked()
                    {
                        self.expanded = !self.expanded;
                    }
                    if self.busy() || self.result.as_ref().is_some_and(Result::is_ok) {
                        if self.busy() && self.fraction.is_some() {
                            ui.colored_label(DIM, tr("Прогресс текущего этапа"));
                        }
                        progress::bar(
                            ui,
                            if self.busy() { self.fraction } else { Some(1.) },
                            self.busy(),
                        );
                    }
                    if self.expanded {
                        egui::ScrollArea::vertical()
                            .id_salt("activity-log")
                            .max_height(130.)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &self.lines {
                                    ui.label(RichText::new(line).monospace().size(13.));
                                }
                            });
                    }
                });
            });
        if logout {
            if let Some(cmd) = logout_command() {
                match launch(cmd[0], &cmd[1..]) {
                    Ok(()) => dismiss = true,
                    _ => self
                        .lines
                        .push_back(tr("Не удалось открыть инструмент.").into()),
                }
            }
        }
        if dismiss {
            *self = Default::default();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_command_without_output_does_not_keep_starting_label() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut panel = Panel {
            rx: Some(rx),
            ..Default::default()
        };
        assert_eq!(panel.progress_detail(), Some(tr("Запуск…")));
        tx.send(Event::Done(Err(io::Error::other("denied"))))
            .unwrap();
        assert!(panel.poll(&egui::Context::default()));
        assert_eq!(panel.progress_detail(), None);
        panel.lines.push_back("diagnostic".into());
        assert_eq!(panel.progress_detail(), Some("diagnostic"));
    }
    #[test]
    fn only_a_confirmed_profile_can_be_displayed_on_completion() {
        let ctx = egui::Context::default();
        for success in [true, false] {
            let (tx, rx) = mpsc::sync_channel(1);
            let mut panel = Panel {
                power_request: Some("balanced"),
                rx: Some(rx),
                ..Default::default()
            };
            assert_eq!(panel.power_result(), None);
            let result = if success {
                Ok(String::new())
            } else {
                Err(io::Error::other("readback failed"))
            };
            tx.send(Event::Done(result)).unwrap();
            assert!(panel.poll(&ctx));
            assert_eq!(
                panel.power_result(),
                Some(if success { "balanced" } else { "" })
            );
        }
        let other = Panel {
            result: Some(Ok(String::new())),
            ..Default::default()
        };
        assert_eq!(other.power_result(), None);
    }
    #[test]
    fn queue_acceptance_is_not_completion() {
        let loaded = "LoadState=loaded\nJob=\n";
        let started = format!("{loaded}ActiveState=active\nSubState=running\nResult=success");
        assert!(!queue_state(&started, true).unwrap());
        let done = format!("{loaded}ActiveState=inactive\nResult=success");
        assert!(queue_state(&done, false).unwrap());
        assert!(queue_state(&done, true).is_err());
        let failed = format!("{loaded}ActiveState=failed\nResult=exit-code\nExecMainStatus=78");
        assert!(queue_state(&failed, true)
            .unwrap_err()
            .to_string()
            .contains("78"));
        let retry =
            format!("{loaded}ActiveState=activating\nSubState=auto-restart\nResult=exit-code");
        assert!(queue_state(&retry, true).is_err());
        assert!(queue_state("", false).is_err());
    }
    #[test]
    fn queue_waits_for_an_inactive_unit_with_a_start_job() {
        let waiting =
            "LoadState=loaded\nActiveState=inactive\nSubState=dead\nJob=56\nResult=success";
        assert!(!queue_state(waiting, true).unwrap());
        assert!(!queue_state(waiting, false).unwrap());
        assert!(queue_state(&waiting.replace("Job=56", "Job=0"), false).unwrap());
    }
    #[test]
    fn queue_needs_a_loaded_unit_and_valid_job_state() {
        let state = "ActiveState=inactive\nSubState=dead\nResult=success\nExecMainStatus=0";
        for status in [
            "LoadState=not-found\nJob=",
            "LoadState=masked\nJob=",
            "LoadState=error\nJob=",
            "LoadState=loaded\nJob=?",
            "LoadState=loaded",
            "Job=",
        ] {
            assert!(
                queue_state(&format!("{status}\n{state}"), false).is_err(),
                "{status}"
            );
        }
    }
    #[test]
    fn queued_job_failure_refreshes_inventory() {
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::sync_channel(1);
        let mut panel = Panel {
            queue: true,
            queue_poll: Some(rx),
            ..Default::default()
        };
        assert!(panel.queue_pending());
        assert!(!panel.busy());
        tx.send(Err(io::Error::other("exit 78"))).unwrap();
        assert!(panel.poll(&ctx));
        assert!(!panel.queue_pending());
        assert!(panel.result.unwrap().is_err());
    }
    #[test]
    fn deepin_preserves_plasma() {
        for names in [Some("linux\nkwin\n"), Some("kwin-x11\n"), None] {
            assert!(check_window_manager("deepin", names).is_err());
        }
        assert!(check_window_manager("deepin", Some("linux\nfurros-deepin-kwin\n")).is_ok());
        assert!(check_window_manager("kde", Some("linux\ndeepin-kwin\n")).is_err());
        assert!(check_window_manager("kde", Some("linux\nkwin\n")).is_ok());
        assert!(check_window_manager("deepin", Some("linux\ndeepin-kwin\n")).is_ok());
    }
    #[test]
    fn progress_stream_finishes_without_a_window() {
        let (reader, stdout) = progress_output().unwrap();
        let mut child = Command::new("/usr/bin/printf")
            .arg("%s")
            .arg("25%\r75%\n")
            .stdin(Stdio::null())
            .stdout(stdout)
            .spawn()
            .unwrap();
        let (tx, rx) = mpsc::sync_channel(256);
        let ended = std::sync::OnceLock::new();
        command_io::read_pty(reader, &ended, &tx).unwrap();
        assert!(child.wait().unwrap().success());
        drop(tx);
        assert_eq!(rx.into_iter().count(), 2);
    }
    #[test]
    fn live_output_records_carriage_returns_and_colors() {
        let (tx, rx) = mpsc::sync_channel(256);
        read_lines(&b"\x1b[32m10%\x1b[0m\r50%\r\n100%"[..], &tx).unwrap();
        drop(tx);
        let rows: Vec<_> = rx
            .into_iter()
            .filter_map(|e| {
                if let Event::Log(line) = e {
                    Some(line)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(rows, ["10%", "50%", "100%"]);
    }
    #[test]
    fn progress_discards_title_and_link_across_reads() {
        let (tx, rx) = mpsc::sync_channel(4);
        let first = &b"\x1b]0;title\x07\x1b]8;;https://example.invalid/path\x1b"[..];
        let last =
            "\\\u{041b}\u{0430}\u{043f}\u{0430}\x1b]8;;\x1b\\\r\x1bPprivate\nvalue\x1b\\done\n"
                .as_bytes();
        read_lines(first.chain(last), &tx).unwrap();
        drop(tx);
        let rows: Vec<_> = rx
            .into_iter()
            .filter_map(|event| match event {
                Event::Log(line) => Some(line),
                _ => None,
            })
            .collect();
        assert_eq!(rows, ["\u{041b}\u{0430}\u{043f}\u{0430}", "done"]);
    }

    #[test]
    fn progress_failure_and_interruption() {
        let ctx = egui::Context::default();
        for done in [
            None,
            Some(Ok("bspwm".to_owned())),
            Some(Err(io::Error::other("offline"))),
        ] {
            let (tx, rx) = mpsc::sync_channel(256);
            let mut panel = Panel {
                rx: Some(rx),
                desktop: true,
                name: "bspwm".into(),
                ..Default::default()
            };
            for i in 0..140 {
                tx.send(Event::Log(i.to_string())).unwrap();
            }
            tx.send(Event::Verify).unwrap();
            assert!(!panel.poll(&ctx));
            assert_eq!(panel.lines.len(), 64);
            assert!(!panel.poll(&ctx));
            assert!(!panel.poll(&ctx));
            assert!(panel.verify && panel.busy());
            assert_eq!(panel.lines.len(), 120);
            let success = matches!(done, Some(Ok(_)));
            if let Some(result) = done {
                tx.send(Event::Done(result)).unwrap();
            }
            drop(tx);
            assert!(panel.poll(&ctx));
            assert_eq!(panel.result.as_ref().unwrap().is_ok(), success);
            assert!(!panel.busy());
        }
    }
    #[test]
    fn package_plans_are_direct_and_noninteractive() {
        let (apps, desktops) = catalog::items();
        for base in [Base::Arch, Base::Ubuntu] {
            for index in 0..apps.len() + desktops.len() {
                let Some(original) = install(base, index) else {
                    continue;
                };
                let steps = plan(base, index).unwrap();
                let last = steps.last().unwrap();
                assert_eq!(last.last(), original.last());
                assert!(!last.contains(&"/usr/bin/sudo"));
                if base == Base::Arch {
                    assert_eq!(last[2], "/usr/bin/pacman");
                    assert_eq!(&last[7..], &original[4..]);
                }
            }
        }
        assert!(plan(Base::Arch, usize::MAX).is_none());
    }
}
