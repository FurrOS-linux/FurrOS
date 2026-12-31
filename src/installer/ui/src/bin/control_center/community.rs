use super::*;
use std::os::unix::net::UnixDatagram;
use std::sync::mpsc::{self, Receiver};

const LINKS: [(&str, &str); 5] = [
    ("furros.xyz", "https://furros.xyz"),
    ("Discord", "https://discord.gg/ZA3GuBYKwG"),
    ("Telegram", "https://t.me/FurrOS_Linux"),
    ("Boosty", "https://boosty.to/furroslinux"),
    ("GitHub", "https://github.com/FurrOS-linux/FurrOS"),
];

pub(super) fn route(args: &[String]) -> (usize, usize) {
    let name = args
        .first()
        .and_then(|s| Path::new(s).file_name()?.to_str())
        .unwrap_or("");
    let key = args
        .windows(2)
        .find(|a| matches!(a[0].as_str(), "--section" | "--tab"))
        .map(|a| a[1].as_str())
        .unwrap_or_else(|| name.strip_prefix("furros-").unwrap_or(name))
        .trim()
        .to_lowercase();
    match key.as_str() {
        "ach" | "achievements" | "достижения" | "награды" => (0, 1),
        "pack" | "стая" | "staya" | "boosty" => (0, 2),
        "wallpapers-app" | "customization" | "wallpapers" | "обои" => (6, 0),
        "live-wallpapers" | "живые обои" => (6, 1),
        "update-center" => (1, 0),
        _ => (section(&key).unwrap_or(0), 0),
    }
}
// Match furros-wallpaper. A missing X screen number means screen zero.
// Keep nonzero screens, other X servers and external Wayland sockets separate.
fn display_names(runtime: &Path, wayland: Option<&str>, x11: &str) -> (String, Option<String>) {
    if let Some(name) = wayland.filter(|s| !s.is_empty()) {
        let path = Path::new(name);
        let short = path.strip_prefix(runtime).unwrap_or(path);
        if let Some(s) = short.to_str().filter(|s| !s.is_empty() && !s.contains('/')) {
            return (
                s.into(),
                Some(runtime.join(s).to_string_lossy().into_owned()),
            );
        }
        return (name.into(), None);
    }
    let base = x11.strip_suffix(".0").unwrap_or(x11);
    if let Some((_, n)) = base.rsplit_once(':') {
        if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) {
            return (base.into(), Some(format!("{base}.0")));
        }
    }
    (x11.into(), None)
}
// Only navigation crosses this user-private socket. Never forward a command or path.
pub(super) fn instance(target: (usize, usize)) -> Option<UnixDatagram> {
    let dir = env::var_os("XDG_RUNTIME_DIR")?;
    let runtime = Path::new(&dir);
    let (name, previous) = display_names(
        runtime,
        crate::wayland_display().as_deref(),
        &env::var("DISPLAY").unwrap_or_default(),
    );
    let address =
        |name: &str| runtime.join(format!("furros-control-{}.sock", name.replace('/', "_")));
    let path = address(&name);
    let send = |to: &Path| -> io::Result<usize> {
        let sock = UnixDatagram::unbound()?;
        sock.set_nonblocking(true)?;
        sock.send_to(&[target.0 as u8, target.1 as u8], to)
    };
    // A window opened before upgrade may still listen on the previous path.
    if let Some(old) = previous.as_deref().map(address) {
        if !path.exists() && old.exists() && send(&old).is_ok() {
            std::process::exit(0);
        }
    }
    match UnixDatagram::bind(&path) {
        Ok(socket) => Some(socket),
        Err(e) if e.kind() == io::ErrorKind::AddrInUse => match send(&path) {
            Ok(_) => std::process::exit(0),
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                use std::os::unix::fs::FileTypeExt;
                if !fs::symlink_metadata(&path).ok()?.file_type().is_socket() {
                    return None;
                }
                fs::remove_file(&path).ok()?;
                UnixDatagram::bind(path).ok()
            }
            _ => None,
        },
        _ => None,
    }
}
type Badges = Vec<(bool, String, String, String)>;
#[derive(Default)]
pub(super) struct Panel {
    pub tab: usize,
    pub visited: bool,
    tray: tray::Tray,
    pub nav: Option<Receiver<(usize, usize)>>,
    names: Option<Vec<String>>,
    badges: Option<Badges>,
    loading: Option<Receiver<Badges>>,
}
impl Panel {
    pub fn listen(&mut self, socket: UnixDatagram, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.nav = Some(rx);
        std::thread::spawn(move || {
            let mut msg = [0u8; 3];
            while let Ok(n) = socket.recv(&mut msg) {
                if n != 2 || msg[0] as usize >= PAGES.len() || msg[1] > 2 {
                    continue;
                }
                if tx.send((msg[0] as usize, msg[1] as usize)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }
    pub fn reset(&mut self) {
        self.names = None;
        self.badges = None;
    }
    pub fn links(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Школа Лапы")).clicked() {
                let _ = launch("/usr/local/bin/furros-academy", &[]);
            }
            self.tray.show(ui);
            for (name, url) in LINKS {
                if ui.link(name).clicked() {
                    let _ = launch("/usr/bin/xdg-open", &[url]);
                }
            }
        });
    }
    pub fn pack(&mut self, ui: &mut egui::Ui, personal: &mut personal::Panel) {
        let names = self.names.get_or_insert_with(|| {
            read("/usr/share/furros-staya/names.txt")
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.starts_with('#'))
                .map(str::to_owned)
                .collect()
        });
        community_art::banner(ui, personal, None, names.is_empty());
        community_art::supporters(ui, names);
    }
    pub fn achievements(&mut self, ui: &mut egui::Ui, personal: &mut personal::Panel) {
        if self.badges.is_none() && self.loading.is_none() {
            let (tx, rx) = mpsc::channel();
            self.loading = Some(rx);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let json = output(
                    "/usr/lib/furros/academy/furros-achievements",
                    &["rows", i18n::locale()],
                );
                let _ = tx.send(serde_json::from_str(&json).unwrap_or_default());
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(rows) => {
                    self.badges = Some(rows);
                    self.loading = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.badges = Some(Vec::new());
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        let Some(rows) = &self.badges else {
            ui.spinner();
            return;
        };
        let count = rows.iter().filter(|r| r.0).count();
        if rows.is_empty() {
            ui.label(tr("Достижения недоступны"));
        } else {
            community_art::banner(ui, personal, Some((count, rows.len())), false);
            community_art::collection(ui, rows);
        }
        if ui.button(tr("Обновить сведения")).clicked() {
            self.reset();
        }
    }
}
impl Center {
    pub fn navigate(&mut self, (page, tab): (usize, usize)) {
        self.page = page;
        if page == 0 {
            self.community.tab = tab;
            self.community.reset();
        }
        if page == 6 {
            self.personal.group = tab.min(1);
        }
        self.note.clear();
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn one_window_per_screen() {
        let root = std::path::Path::new("/run/user/1000");
        let x = |v| super::display_names(root, None, v);
        let w = |v| super::display_names(root, Some(v), ":0.0");
        assert_eq!(x(":5"), x(":5.0"));
        assert_ne!(x(":5"), x(":5.1"));
        assert_ne!(x(":5"), x(":6"));
        assert_eq!(x("localhost:12.0"), x("localhost:12"));
        assert_ne!(x("localhost:12"), x(":12"));
        assert_eq!(w("wayland-0"), w("/run/user/1000/wayland-0"));
        assert_ne!(w("wayland-0"), w("wayland-1"));
        assert_ne!(w("wayland-0"), w("/run/other/wayland-0"));
        assert_ne!(w("wayland-0"), w("/run/user/1000/nested/wayland-0"));
        assert_eq!(w(""), x(":0"));
    }
    #[test]
    fn routes() {
        for (args, target) in [
            ("furros-about --tab ach", (0, 1)),
            ("furros-about --tab pack", (0, 2)),
            ("furros-customization", (6, 0)),
            ("furros-wallpapers-app", (6, 0)),
            ("center --section live-wallpapers", (6, 1)),
            ("center --section boot", (5, 0)),
        ] {
            assert_eq!(
                super::route(
                    &args
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                ),
                target
            );
        }
    }
}
