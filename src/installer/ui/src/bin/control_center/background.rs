use super::*;
use std::{
    sync::mpsc::{channel, Receiver, TryRecvError},
    time::Duration,
};

const HELPER: &str = "/usr/bin/furrboot-theme";
enum Output {
    Frame(Vec<u8>),
    Saved,
    Reset,
}
#[derive(Clone)]
pub(super) struct Loader {
    pub dir: std::path::PathBuf,
    capable: bool,
    editable: bool,
}

type ActiveSprite = io::Result<Option<Vec<u8>>>;

#[derive(Default)]
pub(super) struct Background {
    slot: usize,
    loading: Option<Receiver<ActiveSprite>>,
    pub loader: Option<Loader>,
    stale: bool,
    current: Option<egui::TextureHandle>,
    saved: Option<Vec<u8>>,
    unknown: bool,
    scale: u32,
    choice: Option<usize>,
    presets: Vec<egui::TextureHandle>,
    previews: Option<Receiver<egui::ColorImage>>,
    picker: picker::Picker,
    frame: Option<(Vec<u8>, egui::TextureHandle)>,
    job: Option<Receiver<io::Result<Output>>>,
    message: String,
}
fn convert(path: &Path) -> io::Result<Output> {
    let file = fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut reader = image::ImageReader::new(io::BufReader::new(file)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(io::Error::other)?;
    sprite(img)
}
fn sprite(img: image::DynamicImage) -> io::Result<Output> {
    let img = img
        .resize(512, 512, image::imageops::FilterType::Triangle)
        .into_rgba8();
    if !img.pixels().any(|p| p[3] != 0) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut frame = image::RgbaImage::new(512, 512);
    image::imageops::overlay(
        &mut frame,
        &img,
        ((512 - img.width()) / 2).into(),
        (512 - img.height()).into(),
    );
    Ok(Output::Frame(frame.into_raw()))
}
const SLOTS: [(&str, &str); 6] = [
    ("main", "FurrOS"),
    ("snapshots", "Снимки системы"),
    ("windows", "Windows"),
    ("safe", "Безопасный режим"),
    ("kernels", "Другие ядра"),
    ("linux", "Другие системы Linux"),
];
const HIDDEN: &[u8] = b"hidden";
const DEFAULTS: [usize; 6] = [0, 1, 1, 2, 2, 2];
const PRESETS: [(&str, &[u8]); 7] = [
    (
        "Danyok",
        include_bytes!("../../../../../../bootloader/furrboot/assets/danyok.qoi"),
    ),
    (
        "Pixie",
        include_bytes!("../../../../../../bootloader/furrboot/assets/pixie_lying.qoi"),
    ),
    (
        "Danyok · Sketch",
        include_bytes!("../../../../../../bootloader/furrboot/assets/danyok_sketch.qoi"),
    ),
    (
        "Mimi",
        include_bytes!("../../../../../../bootloader/furrboot/assets/mimi.qoi"),
    ),
    (
        "Lapa",
        include_bytes!("../../../../../../bootloader/furrboot/assets/lapa.qoi"),
    ),
    (
        "Velvet",
        include_bytes!("../../../../../../bootloader/furrboot/assets/velvet.qoi"),
    ),
    (
        "Velvet-2",
        include_bytes!("../../../../../../bootloader/furrboot/assets/velvet-2.qoi"),
    ),
];
fn original(i: usize) -> image::DynamicImage {
    let img = qoi::decode(PRESETS[i].1).expect("FurrBoot asset");
    let data = img
        .px
        .into_iter()
        .flat_map(|p| p.rotate_left(8).to_be_bytes())
        .collect();
    image::DynamicImage::ImageRgba8(
        image::RgbaImage::from_raw(img.w as _, img.h as _, data).unwrap(),
    )
}
// Called by the firmware probe. Recheck both the installed loader and the
// local helper on focus or after a transaction, never from a paint callback.
pub(super) fn loader_dir() -> io::Result<Loader> {
    let uuid = firmware::loader_var("LoaderDevicePartUUID");
    if uuid.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    // Wake a systemd automount before querying mounted FAT partitions. Still
    // require the LoaderDevicePartUUID from the current boot before reading.
    for mount in ["/boot/efi/.", "/efi/.", "/boot/."] {
        let _ = fs::metadata(mount);
    }
    let mounts = output(
        "/usr/bin/findmnt",
        &["-rn", "-t", "vfat", "-o", "PARTUUID,TARGET"],
    );
    for row in mounts.lines() {
        let Some((id, mount)) = row.split_once(' ') else {
            continue;
        };
        if !uuid.eq_ignore_ascii_case(id) || !matches!(mount, "/boot/efi" | "/efi" | "/boot") {
            continue;
        }
        let dir = Path::new(mount).join("loader");
        if !dir.join("furrboot.conf").is_file() {
            continue;
        }
        let capable = supports_sprites(&dir);
        return Ok(Loader {
            dir,
            capable,
            editable: capable && read(HELPER).contains("--hide-sprite"),
        });
    }
    Err(io::ErrorKind::NotFound.into())
}
fn supports_sprites(dir: &Path) -> bool {
    let Some(esp) = dir.parent() else {
        return false;
    };
    let Ok(file) = fs::File::open(esp.join("EFI/FurrOS/furrboot.efi")) else {
        return false;
    };
    let mut bytes = Vec::new();
    use std::io::Read;
    let marker = b"sprite-main.rgba";
    file.take(16 * 1024 * 1024).read_to_end(&mut bytes).is_ok()
        && bytes.windows(marker.len()).any(|part| part == marker)
}

fn active(dir: &Path, slot: usize) -> ActiveSprite {
    let file = dir.join(format!("sprite-{}.rgba", SLOTS[slot].0));
    if !file.try_exists()? {
        let conf = fs::read_to_string(dir.join("furrboot.conf"))?;
        let key = format!("art-{}", SLOTS[slot].0);
        let art = conf
            .lines()
            .filter_map(|line| line.trim().split_once(char::is_whitespace))
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| v.trim())
            .next_back()
            .unwrap_or("");
        if art == "none" {
            return Ok(Some(HIDDEN.to_vec()));
        }
        if let Some(i) = [
            "danyok",
            "pixie",
            "danyok-sketch",
            "mimi",
            "lapa",
            "velvet",
            "velvet-2",
        ]
        .iter()
        .position(|k| *k == art)
        {
            if let Output::Frame(data) = sprite(original(i))? {
                return Ok(Some(data));
            }
        }
        return Ok(None);
    }
    let meta = file.metadata()?;
    if meta.is_file() && meta.len() == HIDDEN.len() as u64 && fs::read(&file)? == HIDDEN {
        return Ok(Some(HIDDEN.to_vec()));
    }
    if !meta.is_file() || meta.len() != 1048576 {
        return Ok(None);
    }
    let bytes = fs::read(file)?;
    Ok(
        (bytes.len() == 1048576 && bytes.iter().skip(3).step_by(4).any(|alpha| *alpha != 0))
            .then_some(bytes),
    )
}
fn scaled(data: &[u8], scale: u32) -> Vec<u8> {
    if data == HIDDEN || scale == 100 {
        return data.to_vec();
    }
    let size = 512 * scale.clamp(40, 100) / 100;
    let source = image::RgbaImage::from_raw(512, 512, data.to_vec()).unwrap();
    let small = image::imageops::resize(&source, size, size, image::imageops::FilterType::Triangle);
    let mut out = image::RgbaImage::new(512, 512);
    image::imageops::overlay(
        &mut out,
        &small,
        ((512 - size) / 2).into(),
        (512 - size).into(),
    );
    out.into_raw()
}
fn save(slot: usize, data: Option<Vec<u8>>) -> io::Result<Output> {
    let op = match data.as_deref() {
        Some(HIDDEN) => "--hide-sprite",
        Some(_) => "--sprite",
        None => "--reset-sprite",
    };
    let mut last = String::new();
    transaction::admin::request(
        &[HELPER, op, SLOTS[slot].0],
        data.as_deref().filter(|v| *v != HIDDEN).unwrap_or_default(),
        |line| last = line,
    )
    .map_err(|e| {
        if last.is_empty() {
            e
        } else {
            io::Error::other(format!("{e} · {last}"))
        }
    })?;
    Ok(if data.is_some() {
        Output::Saved
    } else {
        Output::Reset
    })
}
impl Background {
    fn prepare_presets(&mut self, ui: &mut egui::Ui) -> bool {
        if self.presets.len() == PRESETS.len() {
            return true;
        }
        let rx = self.previews.get_or_insert_with(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel(2);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                for i in 0..PRESETS.len() {
                    let img = original(i).thumbnail(340, 340).into_rgba8();
                    let preview = egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as _, img.height() as _],
                        &img,
                    );
                    if tx.send(preview).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
            rx
        });
        match rx.try_recv() {
            Ok(image) => {
                let name = PRESETS[self.presets.len()].0;
                self.presets
                    .push(ui.ctx().load_texture(name, image, ARTWORK));
                if self.presets.len() == PRESETS.len() {
                    self.previews = None;
                    return true;
                }
                ui.ctx().request_repaint();
            }
            Err(TryRecvError::Disconnected) => {
                ui.colored_label(BAD, tr("Проверка прервалась."));
                return false;
            }
            Err(TryRecvError::Empty) => {}
        }
        ui.spinner();
        false
    }
    fn select_preset(&mut self, index: usize, scale: u32) {
        self.choice = Some(index);
        self.frame = None;
        self.scale = scale;
        self.run(move || sprite(original(index)));
    }
    pub fn refresh(&mut self) {
        self.current = None;
        self.stale = self.loading.is_some();
    }

    fn run(&mut self, f: impl FnOnce() -> io::Result<Output> + Send + 'static) {
        let (tx, rx) = channel();
        self.job = Some(rx);
        self.message.clear();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }
    pub fn show(&mut self, ui: &mut egui::Ui, enabled: bool) {
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    progress::bar(ui, None, true);
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Ok(Ok(Output::Frame(bytes))) => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([512, 512], &bytes);
                    self.frame = Some((bytes, ui.ctx().load_texture("boot-preview", img, ARTWORK)));
                }
                Ok(Ok(Output::Reset)) => {
                    self.refresh();
                    self.choice = None;
                    self.scale = 100;
                    self.frame = None;
                    self.message = tr("Возвращён стандартный персонаж.").into();
                }
                Ok(Ok(Output::Saved)) => {
                    self.refresh();
                    self.choice = None;
                    self.frame = None;
                    self.scale = 100;
                    self.message = tr("Персонаж появится при следующей загрузке.").into()
                }
                Ok(Err(e)) => self.message = e.to_string(),
                Err(_) => self.message = tr("Проверка прервалась.").into(),
            }
            self.job = None;
        }
        let before = self.slot;
        let compact = ui.available_width() < 550.;
        ui.horizontal_wrapped(|ui| {
            design::title(ui, tr("Персонаж для пункта меню"), 19.);
            egui::ComboBox::from_id_salt("sprite-slot")
                .width(ui.available_width().clamp(165., 270.))
                .selected_text(tr(SLOTS[self.slot].1))
                .show_ui(ui, |ui| {
                    for (i, (_, label)) in SLOTS.iter().enumerate() {
                        ui.selectable_value(&mut self.slot, i, tr(label));
                    }
                });
        });
        if before != self.slot {
            self.refresh();
            self.frame = None;
            self.choice = None;
            self.message.clear();
            self.scale = 100
        }
        let slot = self.slot;
        if !self.prepare_presets(ui) {
            return;
        }
        if self.current.is_none() {
            let loader = self.loader.clone();
            let rx = self.loading.get_or_insert_with(|| {
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let dir = loader.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound));
                    let _ = tx.send(dir.and_then(|loader| active(&loader.dir, slot)));
                });
                rx
            });
            let state = match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    ui.spinner();
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(TryRecvError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
                Ok(state) => state,
            };
            self.loading = None;
            if std::mem::take(&mut self.stale) {
                ui.ctx().request_repaint();
                return;
            }
            self.unknown = state.is_err();
            self.saved = state.ok().flatten();
            self.current = Some(if self.saved.as_deref() == Some(HIDDEN) {
                self.presets[0].clone()
            } else if let Some(bytes) = &self.saved {
                ui.ctx().load_texture(
                    "saved-sprite",
                    egui::ColorImage::from_rgba_unmultiplied([512, 512], bytes),
                    ARTWORK,
                )
            } else {
                self.presets[DEFAULTS[slot]].clone()
            });
        }
        if self.scale == 0 {
            self.scale = 100;
        }
        let current = self.current.clone().unwrap();
        let preview = |ui: &mut egui::Ui, t: &egui::TextureHandle, scale: u32, label: &str| {
            ui.vertical_centered(|ui| {
                let h = (ui.available_width() * 0.72)
                    .clamp(72., 158.)
                    .min(ui.available_width());
                let (rect, _) = ui
                    .allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 12., egui::Color32::from_rgb(28, 17, 25));
                let size = t.size_vec2()
                    * ((h - 8.).max(1.) / t.size_vec2().max_elem())
                    * (scale as f32 / 100.);
                let area = egui::Align2::CENTER_BOTTOM
                    .anchor_size(rect.center_bottom() - egui::vec2(0., 4.), size);
                if scale == 0 {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        tr("Без персонажа"),
                        normal(13.),
                        DIM,
                    );
                } else {
                    egui::Image::new((t.id(), size)).paint_at(ui, area);
                }
                ui.colored_label(AQUA, label);
            });
        };
        let capable = self.loader.as_ref().is_some_and(|loader| loader.capable);
        let label = if self.saved.is_some() && !capable {
            tr("Не применено")
        } else if self.unknown {
            tr("По умолчанию")
        } else {
            tr("Применено")
        };
        let layout = |ui: &mut egui::Ui, this: &mut Self| {
            let width =
                ((ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.).clamp(34., 115.);
            let mut selected_preset = None;
            ui.horizontal_wrapped(|ui| {
                for (i, t) in this.presets.iter().enumerate() {
                    let selected = this.choice == Some(i)
                        || (this.frame.is_none() && this.saved.is_none() && i == DEFAULTS[slot]);
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(width, width.min(86.)),
                        egui::Sense::click(),
                    );
                    let color = if selected {
                        AQUA
                    } else if response.hovered() {
                        PINK
                    } else {
                        CARD
                    };
                    ui.painter()
                        .rect_filled(rect, 10., egui::Color32::from_rgb(50, 32, 43));
                    ui.painter().rect_stroke(
                        rect,
                        10.,
                        egui::Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, color),
                        egui::StrokeKind::Inside,
                    );
                    let size = t.size_vec2() * ((rect.height() - 12.) / t.size_vec2().max_elem());
                    egui::Image::new((t.id(), size))
                        .paint_at(ui, egui::Rect::from_center_size(rect.center(), size));
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(PRESETS[i].0)
                        .clicked()
                    {
                        selected_preset = Some(i);
                    }
                }
            });
            if let Some(i) = selected_preset {
                this.select_preset(i, 100);
            }
            let hidden = this
                .frame
                .as_ref()
                .map(|(bytes, _)| bytes.as_slice())
                .or(this.saved.as_deref())
                == Some(HIDDEN);
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(hidden, tr("Без персонажа")).clicked() {
                    this.choice = None;
                    this.frame = Some((HIDDEN.to_vec(), current.clone()));
                    this.message.clear();
                }
                if ui.button(tr("Своё изображение")).clicked() {
                    this.picker.open(personal::home("HOME", ""));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 74.).clamp(60., 220.);
                if ui
                    .add_enabled(
                        !hidden,
                        egui::Slider::new(&mut this.scale, 40..=100).suffix(" %"),
                    )
                    .changed()
                    && this.frame.is_none()
                {
                    if let Some(bytes) = &this.saved {
                        this.frame = Some((bytes.clone(), current.clone()));
                    } else {
                        this.select_preset(DEFAULTS[slot], this.scale);
                    }
                }
                if this.frame.is_some() && ui.button(tr("Отмена")).clicked() {
                    this.frame = None;
                    this.choice = None;
                    this.scale = 100;
                }
            });
        };
        let draw = |ui: &mut egui::Ui, this: &Self| {
            let applied = if this.saved.as_deref() == Some(HIDDEN) {
                0
            } else {
                100
            };
            if let Some((bytes, t)) = &this.frame {
                ui.columns(2, |cells| {
                    preview(&mut cells[0], &current, applied, label);
                    preview(
                        &mut cells[1],
                        t,
                        if bytes == HIDDEN { 0 } else { this.scale },
                        tr("Предпросмотр"),
                    );
                });
            } else {
                preview(ui, &current, applied, label);
            }
        };
        if compact {
            draw(ui, self);
            layout(ui, self);
        } else {
            ui.columns(2, |cells| {
                draw(&mut cells[0], self);
                layout(&mut cells[1], self);
            });
        }
        let supported = enabled && self.loader.as_ref().is_some_and(|loader| loader.editable);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    supported && self.frame.is_some(),
                    design::button(tr("Применить спрайт"), AQUA),
                )
                .clicked()
            {
                let data = self.frame.as_ref().unwrap().0.clone();
                let scale = self.scale;
                self.run(move || save(slot, Some(scaled(&data, scale))));
            }
            if ui
                .add_enabled(
                    supported && self.job.is_none(),
                    egui::Button::new(tr("Вернуть оригинал")),
                )
                .clicked()
            {
                self.run(move || save(slot, None));
            }
        });
        if !supported {
            ui.colored_label(
                DIM,
                tr("Для замены персонажа нужен обновлённый FurrBoot в режиме UEFI."),
            );
        }
        if self.job.is_none() {
            if let Some(path) = self.picker.show(ui, false) {
                self.frame = None;
                self.choice = None;
                self.scale = 100;
                self.run(move || convert(&path));
            }
        }
        if self.job.is_some() {
            ui.ctx().request_repaint();
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_the_slot_keeps_previews_and_discards_an_in_flight_result() {
        let ctx = egui::Context::default();
        crate::skin::fonts(&ctx);
        let (tx, rx) = channel();
        let texture = ctx.load_texture("fixture", egui::ColorImage::new([1, 1], AQUA), ARTWORK);
        let mut panel = Background {
            slot: 1,
            loading: Some(rx),
            current: Some(texture.clone()),
            presets: vec![texture.clone(); PRESETS.len()],
            ..Default::default()
        };
        panel.refresh();
        tx.send(Ok(Some(HIDDEN.to_vec()))).unwrap();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| panel.show(ui, false));
        });
        assert!(panel.current.is_none() && panel.saved.is_none());
        assert!(panel.loading.is_none() && !panel.stale);
        assert!(panel.presets.iter().all(|t| t.id() == texture.id()));
    }

    #[test]
    fn selecting_a_builtin_keeps_the_requested_scale() {
        let mut panel = Background::default();
        panel.select_preset(2, 55);
        let result = panel
            .job
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(30));
        let Ok(Ok(Output::Frame(bytes))) = result else {
            panic!()
        };
        assert_eq!(bytes.len(), 512 * 512 * 4);
        assert_eq!(panel.scale, 55);
        assert_eq!(panel.choice, Some(2));
    }

    #[test]
    fn builtins_and_scale() {
        assert_eq!(scaled(HIDDEN, 65), HIDDEN);
        for i in 0..PRESETS.len() {
            let Output::Frame(bytes) = sprite(original(i)).unwrap() else {
                panic!()
            };
            assert_eq!(scaled(&bytes, 40).len(), 1048576);
            assert_eq!(scaled(&bytes, 100), bytes);
        }
    }
    #[test]
    fn converts_and_rejects_non_images() {
        let Output::Frame(frame) = convert(Path::new(
            "../../../profile/airootfs/usr/share/furros/boot-themes/night.jpg",
        ))
        .unwrap() else {
            panic!()
        };
        assert_eq!(frame.len(), 1048576);
        assert!(convert(Path::new("Cargo.toml")).is_err());
    }
}
