//! A small uniform PNG works with the same desktop backends as a photograph.
use super::*;

const COLORS: [[u8; 3]; 10] = [
    [16, 16, 20],
    [48, 52, 64],
    [108, 117, 137],
    [245, 242, 245],
    [92, 33, 54],
    [238, 112, 163],
    [109, 77, 156],
    [39, 78, 134],
    [26, 107, 108],
    [48, 104, 74],
];

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
fn parse(text: &str) -> Option<[u8; 3]> {
    let value = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(value, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}
fn filename(rgb: [u8; 3]) -> String {
    format!("solid-{}.png", &hex(rgb)[1..])
}
fn save(dir: &Path, rgb: [u8; 3]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let dest = dir.join(filename(rgb));
    let tmp = dir.join(format!(".solid-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        image::RgbImage::from_pixel(256, 256, image::Rgb(rgb))
            .write_to(&mut file, image::ImageFormat::Png)
            .map_err(io::Error::other)?;
        file.sync_all()?;
        fs::rename(&tmp, &dest)?;
        Ok(dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[derive(Default)]
pub(super) struct Color {
    open: bool,
    rgb: [u8; 3],
    input: String,
}

impl Color {
    pub fn show(&mut self, ui: &mut egui::Ui, active: &str, enabled: bool) -> Option<[u8; 3]> {
        let saved = Path::new(active)
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("solid-"))
            .and_then(parse);
        if self.input.is_empty() && !self.open {
            self.rgb = saved.unwrap_or(COLORS[4]);
            self.input = hex(self.rgb);
        }
        let mut result = None;
        card(ui, |ui| {
            let rgb = if self.open {
                self.rgb
            } else {
                saved.unwrap_or(self.rgb)
            };
            let (rect, toggle) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.), egui::Sense::click());
            let toggle = toggle.on_hover_cursor(egui::CursorIcon::PointingHand);
            toggle.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Сплошной цвет"))
            });
            if toggle.clicked() {
                self.open = !self.open;
            }
            let tint = if toggle.hovered() || toggle.has_focus() || self.open {
                AQUA
            } else {
                INK
            };
            let p = ui.painter();
            let swatch = egui::Rect::from_center_size(
                rect.left_center() + egui::vec2(18., 0.),
                egui::vec2(36., 30.),
            );
            p.rect_filled(swatch, 7, egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            p.rect_stroke(
                swatch,
                7,
                egui::Stroke::new(1_f32, DIM),
                egui::StrokeKind::Inside,
            );
            p.text(
                rect.left_center() + egui::vec2(51., 0.),
                egui::Align2::LEFT_CENTER,
                tr("Сплошной цвет"),
                bold(16.),
                tint,
            );
            let arrow = rect.right_center() - egui::vec2(12., 0.);
            let dy = if self.open { -3. } else { 3. };
            p.add(egui::Shape::line(
                vec![
                    arrow + egui::vec2(-6., -dy),
                    arrow + egui::vec2(0., dy),
                    arrow + egui::vec2(6., -dy),
                ],
                egui::Stroke::new(2_f32, tint),
            ));
            if let Some(rgb) = saved {
                ui.colored_label(AQUA, format!("{} · {}", tr("Выбрано"), hex(rgb)));
            }
            if !self.open {
                return;
            }
            let [r, g, b] = self.rgb;
            let (preview, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 86.), egui::Sense::hover());
            ui.painter()
                .rect_filled(preview, 10, egui::Color32::from_rgb(r, g, b));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 7.;
                for color in COLORS {
                    let [r, g, b] = color;
                    let stroke = if self.rgb == color {
                        egui::Stroke::new(2_f32, AQUA)
                    } else {
                        egui::Stroke::new(1_f32, DIM)
                    };
                    if ui
                        .add(
                            egui::Button::new("")
                                .min_size(egui::vec2(32., 32.))
                                .fill(egui::Color32::from_rgb(r, g, b))
                                .stroke(stroke)
                                .corner_radius(9),
                        )
                        .on_hover_text(hex(color))
                        .clicked()
                    {
                        self.rgb = color;
                        self.input = hex(color);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.color_edit_button_srgb(&mut self.rgb).changed() {
                    self.input = hex(self.rgb);
                }
                ui.label("HEX");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.input)
                            .desired_width(96.)
                            .char_limit(7),
                    )
                    .changed()
                {
                    if let Some(rgb) = parse(&self.input) {
                        self.rgb = rgb;
                    }
                }
                let valid = parse(&self.input).is_some();
                if ui
                    .add_enabled(enabled && valid, design::button(tr("Применить цвет"), AQUA))
                    .clicked()
                {
                    result = Some(self.rgb);
                }
                if !valid {
                    ui.colored_label(WARN, tr("Введите цвет в формате #RRGGBB."));
                }
            });
        });
        result
    }
}
pub(super) fn set(rgb: [u8; 3]) -> io::Result<String> {
    let dir = home("XDG_DATA_HOME", ".local/share").join("furros/wallpapers/colors");
    let path = save(&dir, rgb)?;
    apply(path.to_str().ok_or(io::ErrorKind::InvalidInput)?, false)
}

#[test]
fn solid_color_validation_and_png() {
    assert_eq!(parse(" #00aAfF "), Some([0, 170, 255]));
    for bad in ["#abc", "##001122", "-12345", "ßffaa", "FF00GG", "11223344"] {
        assert!(parse(bad).is_none());
    }
    let dir = env::temp_dir().join(format!("furros-color-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for rgb in COLORS {
        assert_eq!(parse(&hex(rgb)), Some(rgb));
        let path = save(&dir, rgb).unwrap();
        assert_eq!(save(&dir, rgb).unwrap(), path);
        let img = image::open(path).unwrap().to_rgb8();
        assert!(img.pixels().all(|p| p.0 == rgb));
    }
    fs::remove_dir_all(dir).unwrap();
}
