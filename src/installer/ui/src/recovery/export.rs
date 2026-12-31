//! Optional, user-initiated export to a volume already opened in the file manager.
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
    destinations(
        &fs::read_to_string("/proc/self/mountinfo").unwrap_or_default(),
        &std::env::var("USER").unwrap_or_default(),
    )
}

fn save(
    dest: &Destination,
    text: &str,
    current: impl FnOnce() -> Vec<Destination>,
) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    // Keep the original directory open across the second mount check. If the
    // stick is removed, never fall back to writing into the underlying Live root.
    let dir = File::open(&dest.path)?;
    if !current().contains(dest) {
        return Err(io::ErrorKind::NotFound.into());
    }
    let opened = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()));
    for index in 1..=99 {
        let name = format!("FurrOS-install-{index:02}.txt");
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
        writeln!(file, "{text}")?;
        file.sync_all()?;
        return Ok(dest.path.join(name));
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[derive(Default)]
pub enum Export {
    #[default]
    Closed,
    Choose(Vec<Destination>),
    Saving(Receiver<io::Result<PathBuf>>),
    Saved(PathBuf),
    Failed,
}

impl Export {
    pub fn show(&mut self, ui: &mut egui::Ui, lang: &str, text: &str) {
        if let Self::Saving(rx) = self {
            *self = match rx.try_recv() {
                Ok(Ok(path)) => Self::Saved(path),
                Err(TryRecvError::Empty) => {
                    ui.label(tr(lang, "Сохраняю сводку…"));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
                _ => Self::Failed,
            };
        }
        match self {
            Self::Choose(paths) => {
                ui.label(tr(lang,"Подключи другой носитель и открой его в файловом менеджере. Выбери папку для нового файла. Существующие файлы останутся на месте."));
                if paths.is_empty() {
                    ui.label(tr(lang, "Нет подключённых папок для записи."));
                }
                for dest in paths {
                    if ui.button(dest.path.display().to_string()).clicked() {
                        let (tx, rx) = channel();
                        let selected = dest.clone();
                        let text = text.to_owned();
                        std::thread::spawn(move || {
                            let _ = tx.send(save(&selected, &text, available));
                        });
                        *self = Self::Saving(rx);
                        ui.ctx().request_repaint();
                        return;
                    }
                }
            }
            Self::Saved(path) => {
                ui.label(tr(
                    lang,
                    "Сводка сохранена. Перед отключением извлеки носитель через файловый менеджер.",
                ));
                ui.label(path.display().to_string());
            }
            Self::Failed => {
                ui.label(tr(lang,"Не удалось сохранить сводку. Проверь носитель и свободное место или сфотографируй экран."));
            }
            _ => (),
        }
        let label = if matches!(self, Self::Choose(_)) {
            "Обновить список носителей"
        } else {
            "Сохранить сводку на другой носитель"
        };
        if ui.button(tr(lang, label)).clicked() {
            *self = Self::Choose(available());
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
        assert!(save(&d, "missing", Vec::new).is_err());
        assert!(save(&d, "changed", || vec![replaced]).is_err());
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
        let a = save(&d, "one", || vec![d.clone()]).unwrap();
        let b = save(&d, "two", || vec![d.clone()]).unwrap();
        assert_ne!(a, b);
        assert_eq!(fs::read_to_string(&a).unwrap(), "one\n");
        assert_eq!(fs::read_to_string(&b).unwrap(), "two\n");
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(path).unwrap();
    }
}
