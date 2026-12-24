//! Local chooser shared by the wallpaper and companion pages.
use super::*;
use std::path::PathBuf;
#[derive(Default)]
pub(super) struct Picker {
    dir: Option<PathBuf>,
    entries: Vec<(bool, PathBuf)>,
    error: String,
}
impl Picker {
    pub fn open(&mut self, path: PathBuf) {
        self.entries.clear();
        self.error.clear();
        match fs::read_dir(&path) {
            Err(e) => self.error = e.to_string(),
            Ok(entries) => {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if entry.file_name().to_string_lossy().starts_with('.') {
                        continue;
                    }
                    if p.is_dir() {
                        self.entries.push((false, p))
                    } else if p.is_file()
                        && p.extension().and_then(|v| v.to_str()).is_some_and(|s| {
                            matches!(
                                s.to_ascii_lowercase().as_str(),
                                "png" | "jpeg" | "jpg" | "bmp" | "webp"
                            )
                        })
                    {
                        self.entries.push((true, p))
                    }
                }
                self.entries.sort();
            }
        }
        self.dir = Some(path);
    }
    pub fn show(&mut self, ui: &mut egui::Ui, folder: bool) -> Option<PathBuf> {
        let dir = self.dir.clone()?;
        let mut next = None;
        let mut selected = None;
        let mut visible = true;
        let title = if folder {
            tr("Выбрать папку")
        } else {
            tr("Своё изображение")
        };
        egui::Window::new(title)
            .open(&mut visible)
            .collapsible(false)
            .default_width(510.)
            .show(ui.ctx(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Домой")).clicked() {
                        next = env::var_os("HOME").map(PathBuf::from)
                    }
                    if ui.button(tr("Назад")).clicked() {
                        next = dir.parent().map(Path::to_owned);
                    }
                    if folder && ui.button(tr("Выбрать")).clicked() {
                        selected = Some(dir.clone())
                    }
                });
                ui.label(dir.display().to_string());
                if !self.error.is_empty() {
                    ui.colored_label(BAD, &self.error);
                }
                egui::ScrollArea::vertical()
                    .max_height(ui.ctx().screen_rect().height() * 0.5)
                    .id_salt(&dir)
                    .show(ui, |ui| {
                        for (is_file, p) in &self.entries {
                            if folder && *is_file {
                                continue;
                            }
                            let label = p.file_name().unwrap().to_string_lossy();
                            let name = if *is_file {
                                RichText::new(label).color(INK)
                            } else {
                                RichText::new(format!("{label}/")).color(AQUA)
                            };
                            if ui.selectable_label(false, name).clicked() {
                                if *is_file {
                                    selected = Some(p.clone())
                                } else {
                                    next = Some(p.clone())
                                }
                            }
                        }
                    });
            });
        if !visible || selected.is_some() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dir = None;
            self.entries.clear()
        } else if let Some(p) = next {
            self.open(p)
        }
        selected
    }
}
