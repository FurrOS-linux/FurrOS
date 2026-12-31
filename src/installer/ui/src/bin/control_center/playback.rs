//! Playback controls for sessions managed by the FurrOS wallpaper service.
use super::*;
use std::time::Instant;

const PLAYER: &str = "/usr/local/bin/furros-wallpaper";

#[derive(Default)]
pub(super) struct Playback {
    state: Option<String>,
    receiver: Option<mpsc::Receiver<String>>,
    updated: Option<Instant>,
}

fn has_line(text: &str, value: &str) -> bool {
    text.lines().any(|line| line == value)
}

fn supported(desktop: &str, wayland: bool) -> bool {
    layer_player(desktop, wayland)
        || (!wayland
            && ["i3", "bspwm", "qtile", "awesome"]
                .iter()
                .any(|name| desktop.contains(name)))
}

fn action(text: &str) -> Option<(&'static str, &'static str)> {
    if has_line(text, "PauseReason=user") {
        Some(("--resume", "Снять мою паузу"))
    } else if has_line(text, "Player=video") {
        Some(("--pause", "Поставить на паузу"))
    } else if has_line(text, "Desired=video")
        && !text.lines().any(|s| s.starts_with("PauseReason="))
    {
        Some(("--retry", "Запустить видео снова"))
    } else {
        None
    }
}

impl Playback {
    pub fn invalidate(&mut self) {
        self.receiver = None;
        self.updated = None;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.receiver {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                result => {
                    self.receiver = None;
                    self.state = result.ok().filter(|s| !s.is_empty());
                    self.updated = Some(Instant::now());
                }
            }
        }
        ctx.request_repaint_after(Duration::from_secs(3));
        if self
            .updated
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.receiver = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let state = output(PLAYER, &["--status"]);
            if tx.send(state).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, idle: bool) -> Option<Vec<&'static str>> {
        if idle {
            self.poll(ui.ctx());
        }
        let state = self.state.as_deref()?;
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Профиль видео"));
            for (id, label) in [
                ("auto", "Авто"),
                ("economy", "Экономия до 24 кадр/с"),
                ("quality", "Качество"),
            ] {
                let active = has_line(state, &format!("Profile={id}"));
                if ui
                    .add_enabled(
                        idle && !active,
                        design::button(tr(label), if active { AQUA } else { CARD }),
                    )
                    .clicked()
                {
                    command = Some(vec!["--profile", id]);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let paused = state.lines().any(|s| s.starts_with("PauseReason="));
            let label = if has_line(state, "Desired=missing") {
                "Файл видео не найден"
            } else if has_line(state, "Desired=static") && !has_line(state, "Player=video") {
                "Статичные обои"
            } else if paused && has_line(state, "ActiveState=active") {
                "На паузе"
            } else if has_line(state, "Player=video") {
                "Видео запущено"
            } else {
                "Видео не запущено"
            };
            ui.label(tr(label));
            for (reason, note) in [
                ("game", "Игра"),
                ("covered", "Окно закрывает фон"),
                ("display", "Экран выключен"),
                ("session", "Сеанс неактивен"),
            ] {
                if has_line(state, &format!("PauseReason={reason}")) {
                    ui.weak(tr(note));
                }
            }
            if let Some((flag, label)) = action(state) {
                if ui
                    .add_enabled(idle, design::button(tr(label), CARD))
                    .clicked()
                {
                    command = Some(vec![flag]);
                }
            }
        });
        command
    }
}

impl Panel {
    pub(super) fn playback_controls(&mut self, ui: &mut egui::Ui) {
        let desktop = env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_lowercase();
        let wayland = crate::wayland_display().is_some();
        if !supported(&desktop, wayland) {
            return;
        }
        if let Some(args) = self.playback.show(ui, self.job.is_none()) {
            self.start(move || {
                checked(
                    Command::new("/usr/bin/timeout")
                        .args(["-k", "2", "40", PLAYER])
                        .args(args),
                )?;
                Ok(tr("Готово.").into())
            });
        }
    }
}

#[test]
fn respect_automatic_holds_and_native_players() {
    assert!(supported("cosmic", true));
    assert!(supported("i3", false));
    assert!(!supported("plasma", true));
    assert!(!supported("gnome", false));
    assert_eq!(action("Player=idle\nPauseReason=game"), None);
    assert_eq!(action("Desired=video\nPlayer=idle\nPauseReason=game"), None);
    assert_eq!(action("Desired=video\nPlayer=idle").unwrap().0, "--retry");
    assert_eq!(action("Desired=missing\nPlayer=idle"), None);
    assert_eq!(action("Desired=static\nPlayer=idle"), None);
    assert_eq!(
        action("Player=video\nPauseReason=game").unwrap().0,
        "--pause"
    );
    assert_eq!(
        action("Player=video\nPauseReason=game\nPauseReason=user")
            .unwrap()
            .0,
        "--resume"
    );
}
