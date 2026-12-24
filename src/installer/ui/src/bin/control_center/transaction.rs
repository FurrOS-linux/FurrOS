//! Package plans are derived from the embedded catalog. Only the package manager
//! runs via polkit. All desktop files are prepared as the signed-in user.
pub(crate) mod admin;
use super::*;
use std::{
    collections::VecDeque,
    io::Read,
    process::Stdio,
    sync::mpsc::{self, Receiver, Sender},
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
            Path::new(args[0]).is_file()
                && (args[0] != "/usr/bin/pkexec" || Path::new(args[2]).is_file())
        })
    })
}
fn read_lines(mut stream: impl Read, tx: &Sender<Event>) {
    let mut buffer = [0; 4096];
    let mut line = Vec::new();
    let mut escape = false;
    let mut csi = false;
    let emit = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line);
        let msg = text.trim();
        if !msg.is_empty() {
            let _ = tx.send(Event::Log(msg.chars().take(400).collect()));
        }
        line.clear();
    };
    while let Ok(n) = stream.read(&mut buffer) {
        if n == 0 {
            break;
        }
        for &byte in &buffer[..n] {
            if escape {
                escape = false;
                csi = byte == b'[';
                continue;
            }
            if csi {
                csi = !(0x40..=0x7e).contains(&byte);
                continue;
            }
            match byte {
                27 => escape = true,
                b'\r' | b'\n' => emit(&mut line),
                32..=255 if line.len() < 8192 => line.push(byte),
                _ => {}
            }
        }
    }
    emit(&mut line);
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
    run_command(args, tx, &[])
}
fn run_command(args: &[&str], tx: &Sender<Event>, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..])
        .stdin(if data.is_empty() {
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
    let mut child = cmd.spawn()?;
    drop(cmd);
    let stderr = child.stderr.take().unwrap();
    let write = std::thread::scope(|s| {
        let input = child.stdin.take();
        let writer = s.spawn(move || match input {
            Some(mut pipe) => pipe.write_all(data),
            None => Ok(()),
        });
        s.spawn(|| read_lines(stderr, tx));
        if let Some(master) = reader {
            read_lines(master, tx);
        } else {
            read_lines(child.stdout.take().unwrap(), tx);
        }
        writer.join().unwrap()
    });
    let status = child.wait()?;
    if status.success() {
        write
    } else {
        Err(io::Error::other(format!(
            "{} · {status}",
            tr("Команда завершилась с ошибкой")
        )))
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
    pub fn command(&mut self, id: &str, label: &str, mut cmd: Vec<&'static str>) {
        if self.busy() || live() {
            return;
        }
        if cmd.first() == Some(&"/usr/bin/sudo") {
            cmd.splice(..1, ["/usr/bin/pkexec", "--disable-internal-agent"]);
        }
        let (tx, rx) = mpsc::channel();
        *self = Self {
            rx: Some(rx),
            name: label.into(),
            command: true,
            expanded: matches!(id, "snapshots" | "boot-check" | "repair-check" | "game"),
            ..Default::default()
        };
        let id = id.to_owned();
        std::thread::spawn(move || {
            let result = firmware::check(&id)
                .and_then(|_| execute(&cmd, &tx))
                .map(|_| tr("Готово.").into());
            let _ = tx.send(Event::Done(result));
        });
    }
    pub fn update(&mut self, base: Base) {
        if self.busy() || live() || base == Base::Unknown {
            return;
        }
        let (tx, rx) = mpsc::channel();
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
                execute(
                    &[
                        "/usr/bin/pkexec",
                        "--disable-internal-agent",
                        updater,
                        "--center-system",
                    ],
                    &tx,
                )?;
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
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }
    pub fn begin(&mut self, base: Base, index: usize, only_profile: bool) {
        if self.busy() || live() {
            return;
        }
        let (apps, desktops) = catalog::items();
        let Some(item) = apps.iter().chain(desktops).nth(index) else {
            return;
        };
        let (tx, rx) = mpsc::channel();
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
        let Some(rx) = &self.rx else { return false };
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        loop {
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
        self.rx = None;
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
                    if self.busy() || self.result.as_ref().is_some_and(Result::is_err) {
                        ui.colored_label(
                            DIM,
                            self.lines
                                .back()
                                .map(String::as_str)
                                .unwrap_or_else(|| tr("Запуск…")),
                        );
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
    fn progress_stream_finishes_without_a_window() {
        let (reader, stdout) = progress_output().unwrap();
        let mut child = Command::new("/usr/bin/printf")
            .arg("%s")
            .arg("25%\r75%\n")
            .stdin(Stdio::null())
            .stdout(stdout)
            .spawn()
            .unwrap();
        let (tx, rx) = mpsc::channel();
        read_lines(reader, &tx);
        assert!(child.wait().unwrap().success());
        drop(tx);
        assert_eq!(rx.into_iter().count(), 2);
    }
    #[test]
    fn live_output_records_carriage_returns_and_colors() {
        let (tx, rx) = mpsc::channel();
        read_lines(&b"\x1b[32m10%\x1b[0m\r50%\r\n100%"[..], &tx);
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
    fn progress_failure_and_interruption() {
        let ctx = egui::Context::default();
        for done in [
            None,
            Some(Ok("bspwm".to_owned())),
            Some(Err(io::Error::other("offline"))),
        ] {
            let (tx, rx) = mpsc::channel();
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
