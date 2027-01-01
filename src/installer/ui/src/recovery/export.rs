//! New files only, on a user-mounted volume or in the temporary Live desktop.
use super::{egui, tr, PathBuf};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Destination {
    id: u64,
    path: PathBuf,
}

fn destinations(info: &str, user: &str) -> Vec<Destination> {
    if user.is_empty() || user.contains('/') || matches!(user, "." | "..") {
        return Vec::new();
    }
    let parents = [
        PathBuf::from("/run/media").join(user),
        PathBuf::from("/media").join(user),
    ];
    info.lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            if !right.split_whitespace().nth(1)?.starts_with("/dev/") {
                return None;
            }
            let mut fields = left.split_whitespace();
            let id = fields.next()?.parse().ok()?;
            let path = fields.nth(3)?.replace("\\040", " ");
            if path.contains('\\') || !fields.next()?.split(',').any(|v| v == "rw") {
                return None;
            }
            let path = PathBuf::from(path);
            if !parents.iter().any(|d| path.parent() == Some(d)) || path.file_name().is_none() {
                return None;
            }
            Some(Destination { id, path })
        })
        .collect()
}

fn available() -> Vec<Destination> {
    let mut list = destinations(
        &fs::read_to_string("/proc/self/mountinfo").unwrap_or_default(),
        &std::env::var("USER").unwrap_or_default(),
    );
    // The local shortcut is explicitly temporary. Mount IDs start at 1.
    if let Some(home) = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        for name in [
            "Desktop",
            "Рабочий стол",
            "Schreibtisch",
            "Escritorio",
            "Pulpit",
        ] {
            let path = home.join(name);
            if path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                list.push(Destination { id: 0, path });
                break;
            }
        }
    }
    list
}

fn valid_name(stem: &str) -> bool {
    !stem.is_empty()
        && stem.len() <= 160
        && stem.trim() == stem
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))
}

fn save(
    dest: &Destination,
    stem: &str,
    text: &str,
    current: impl FnOnce() -> Vec<Destination>,
) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    // Keep the original directory open across the second mount check. If the
    // stick is removed, never fall back to writing into the underlying Live root.
    if !valid_name(stem) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = File::open(&dest.path)?;
    if !current().contains(dest) {
        return Err(io::ErrorKind::NotFound.into());
    }
    use std::os::unix::fs::MetadataExt;
    let original = dir.metadata()?;
    let latest = dest.path.symlink_metadata()?;
    if !latest.is_dir() || (original.dev(), original.ino()) != (latest.dev(), latest.ino()) {
        return Err(io::ErrorKind::NotFound.into());
    }
    let opened = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()));
    for index in 1..=99 {
        let name = format!("{stem}-{index:02}.txt");
        let mut file = match OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(opened.join(&name))
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        if let Err(e) = writeln!(file, "{text}").and_then(|_| file.sync_all()) {
            let _ = fs::remove_file(opened.join(&name));
            return Err(e);
        }
        return Ok(dest.path.join(name));
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

pub struct SavedFile {
    pub path: PathBuf,
    pub local: bool,
    pub snapshot: String,
}

#[derive(Default)]
pub enum Export {
    #[default]
    Closed,
    Choose(Vec<Destination>, String),
    Saving(Receiver<io::Result<SavedFile>>),
    Saved(SavedFile),
    Failed,
}

fn open_folder(path: &std::path::Path) -> bool {
    let program = if std::path::Path::new("/usr/bin/thunar").is_file() {
        "/usr/bin/thunar"
    } else {
        "/usr/bin/xdg-open"
    };
    let Ok(mut child) = std::process::Command::new(program).arg(path).spawn() else {
        return false;
    };
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}

impl Export {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Saving(_))
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        if let Self::Saving(rx) = self {
            *self = match rx.try_recv() {
                Ok(Ok(file)) => Self::Saved(file),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
                _ => Self::Failed,
            };
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        lang: &str,
        text: &str,
        journal: bool,
        show_log: Option<&mut bool>,
    ) {
        use crate::{bold, Color, Text, AQUA, BAD, CARD, DIM, INK, SIDE, SURFACE, WARN};
        if self.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr(lang, "Сохраняю файл…"));
            });
        }
        let mut open = false;
        let mut reset = false;
        let mut save_to = None;
        ui.horizontal_wrapped(|ui| {
            let button = |label: &str, main: bool| {
                egui::Button::new(
                    Text::new(tr(lang, label).to_owned())
                        .font(bold(15.))
                        .color(if main { SIDE } else { INK }),
                )
                .fill(if main { AQUA } else { CARD })
                .corner_radius(10)
                .min_size(egui::vec2(120., 36.))
            };
            if let Some(log) = show_log {
                if ui
                    .add(button(
                        if *log {
                            "Скрыть журнал"
                        } else {
                            "Показать журнал"
                        },
                        false,
                    ))
                    .clicked()
                {
                    *log = !*log;
                }
            }
            if ui
                .add_enabled(
                    !self.busy(),
                    button(
                        if journal {
                            "Сохранить журнал"
                        } else {
                            "Сохранить сводку"
                        },
                        true,
                    ),
                )
                .clicked()
            {
                if matches!(self, Self::Choose(..)) {
                    reset = true;
                } else {
                    open = true;
                }
            }
            let copied = egui::Id::new(("export-copied", journal, text));
            if ui
                .add(button(
                    if journal {
                        "Копировать журнал"
                    } else {
                        "Скопировать сводку"
                    },
                    false,
                ))
                .clicked()
            {
                ui.ctx().copy_text(text.to_owned());
                let now = ui.input(|i| i.time);
                ui.data_mut(|d| d.insert_temp(copied, now));
            }
            let now = ui.input(|i| i.time);
            if ui
                .data(|d| d.get_temp::<f64>(copied))
                .is_some_and(|t| now - t < 2.5)
            {
                ui.colored_label(AQUA, tr(lang, "Скопировано"));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
            }
        });
        if open {
            let name = if journal { "FurrOS-install" } else { "FurrOS-summary" };
            *self = Self::Choose(available(), name.into());
        }
        if reset {
            *self = Self::Closed;
        }
        match self {
            Self::Choose(paths, stem) => {
                egui::Frame::NONE.fill(SURFACE).corner_radius(12).inner_margin(14).show(ui,|ui|{
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y=9.;
                    ui.label(Text::new(tr(lang,"Куда сохранить файл?")).font(bold(18.)));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang,"Имя файла"));
                        ui.add(egui::TextEdit::singleline(stem).desired_width(200.).char_limit(64));
                        ui.colored_label(DIM,tr(lang,"Номер и .txt добавятся автоматически."));
                    });
                    if !valid_name(stem) {
                        ui.colored_label(BAD,tr(lang,"Используй буквы, цифры, пробелы, дефис или подчёркивание."));
                    }
                    if journal {
                        ui.colored_label(DIM,tr(lang,"В файл войдут этапы установки, прогресс и известные ошибки. Личные данные и необработанный вывод не копируются."));
                    }
                    ui.horizontal_wrapped(|ui| {
                        for dest in paths.iter() {
                            let local = dest.id == 0;
                            let label = if local {
                                tr(lang,"Рабочий стол Live").to_owned()
                            } else {
                                dest.path.file_name().unwrap_or_default().to_string_lossy().to_string()
                            };
                            let b=egui::Button::new(Text::new(label).color(if local {INK} else {SIDE}).font(bold(15.)))
                                .min_size(egui::vec2(134.,38.)).fill(if local {CARD} else {AQUA});
                            if ui.add_enabled(valid_name(stem),b).on_hover_text(dest.path.display().to_string()).clicked() {
                                save_to=Some((dest.clone(),stem.clone()));
                            }
                        }
                    });
                    if paths.iter().any(|d| d.id==0) {
                        ui.colored_label(WARN,tr(lang,"Рабочий стол Live очистится при перезагрузке. Перенеси файл на другой носитель."));
                    }
                    ui.label(tr(lang,"Чтобы сохранить на флешку, открой её в файловом менеджере и обнови список."));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr(lang,"Открыть папку")).clicked() {
                            if let Some(home) = std::env::var_os("HOME") {open_folder(std::path::Path::new(&home));}
                        }
                        if ui.button(tr(lang,"Обновить список")).clicked() {*paths=available();}
                        if ui.button(tr(lang,"Отмена")).clicked() {reset=true;}
                    });
                });
            }
            Self::Saved(file) => {
                let path = &file.path;
                let current = file.snapshot == text;
                let message = match (journal, current) {
                    (true, true) => "Журнал сохранён",
                    (false, true) => "Сводка сохранена",
                    (true, false) => "В журнале есть новые записи. Сохрани его ещё раз.",
                    (false, false) => "Сводка изменилась. Сохрани её ещё раз.",
                };
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(if current { AQUA } else { WARN }, tr(lang, message));
                    ui.add(
                        egui::Label::new(Text::new(path.display().to_string()).color(INK)).wrap(),
                    );
                    if let Some(dir) = path.parent() {
                        if ui.button(tr(lang, "Открыть папку")).clicked() && !open_folder(dir)
                        {
                            ui.colored_label(
                                Color::LIGHT_RED,
                                tr(lang, "Не удалось открыть папку."),
                            );
                        }
                    }
                });
                if file.local {
                    ui.colored_label(WARN,tr(lang,"Рабочий стол Live очистится при перезагрузке. Перенеси файл на другой носитель."));
                }
            }
            Self::Failed => {
                ui.colored_label(BAD,tr(lang,"Не удалось записать файл. Проверь носитель и свободное место или скопируй текст."));
            }
            _ => (),
        }
        if reset {
            *self = Self::Closed;
        }
        if let Some((selected, stem)) = save_to {
            let (tx, rx) = channel();
            let text = text.to_owned();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let result = save(&selected, &stem, &text, available).map(|path| SavedFile {
                    path,
                    local: selected.id == 0,
                    snapshot: text,
                });
                let _ = tx.send(result);
                ctx.request_repaint();
            });
            *self = Self::Saving(rx);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_list_mounted_writable_user_volumes() {
        let mounts = r"52 1 8:2 / / rw - btrfs /dev/vda2 rw
53 1 0:42 / /run/media/user/session rw - tmpfs tmpfs rw
54 1 8:4 / /mnt/furros rw - ext4 /dev/vda4 rw
55 1 8:5 / /media/other/Data rw - ext4 /dev/vda5 rw
56 1 8:6 / /run/media/user/ReadOnly ro - vfat /dev/vda6 ro
57 1 8:7 / /media/user/Extra/Data rw - ext4 /dev/vda7 rw
58 1 8:8 / /run/media/user/My\040USB rw,nosuid - exfat /dev/vda8 rw
59 1 8:9 / /media/user/Backup rw - vfat /dev/vda9 rw
60 1 0:3 / /media/user/Net rw - nfs server:/data rw
61 1 8:11 / /run/media/user/Bad\012Name rw - vfat /dev/vda11 rw";
        let found = destinations(mounts, "user");
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[0],
            Destination {
                id: 58,
                path: "/run/media/user/My USB".into()
            }
        );
        assert_eq!(
            found[1],
            Destination {
                id: 59,
                path: "/media/user/Backup".into()
            }
        );
        for user in ["", "..", "user/Extra", "somebody"] {
            assert!(destinations(mounts, user).is_empty());
        }
    }

    #[test]
    fn preserves_older_summaries_and_rejects_replaced_media() {
        let path = std::env::temp_dir().join(format!("f47-summary-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let d = Destination {
            id: 1,
            path: path.clone(),
        };
        let replaced = Destination {
            id: 2,
            path: path.clone(),
        };
        for name in [
            "",
            ".",
            "../report",
            "D:\\f",
            "name.log",
            "/escape",
            "bad\nname",
        ] {
            assert!(save(&d, name, "bad", || vec![d.clone()]).is_err());
        }
        assert!(valid_name("Установка FurrOS"));
        assert!(save(&d, "FurrOS-install", "missing", Vec::new).is_err());
        assert!(save(&d, "FurrOS-install", "changed", || vec![replaced]).is_err());
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
        let a = save(&d, "FurrOS-install", "one", || vec![d.clone()]).unwrap();
        let b = save(&d, "FurrOS-install", "two", || vec![d.clone()]).unwrap();
        assert_ne!(a, b);
        assert_eq!(fs::read_to_string(&a).unwrap(), "one\n");
        assert_eq!(fs::read_to_string(&b).unwrap(), "two\n");
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(path).unwrap();
    }
}
