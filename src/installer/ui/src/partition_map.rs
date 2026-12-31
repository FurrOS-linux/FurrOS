use super::*;
mod choices;
pub(super) use choices::table;

const MIB: u64 = 1 << 20;
const MIN: u64 = 20 * GIB;
const FREE_COLOR: Color = Color::from_rgb(99, 83, 106);
const EFI_COLOR: Color = Color::from_rgb(235, 181, 108);
const NTFS_COLOR: Color = Color::from_rgb(109, 172, 238);
const OTHER_COLOR: Color = Color::from_rgb(187, 141, 205);

fn partition_kind(part: &Value) -> (&str, Color) {
    let fs = s(&part["fstype"]);
    if s(&part["parttype"]).eq_ignore_ascii_case(ESP) {
        ("EFI", EFI_COLOR)
    } else if s(&part["parttype"]).eq_ignore_ascii_case(MSR) {
        ("MSR", Color::from_rgb(170, 172, 190))
    } else if s(&part["parttype"]).eq_ignore_ascii_case("de94bba4-06d1-4d40-a16a-bfd50179d6ac")
        || s(&part["parttype"]).eq_ignore_ascii_case("0x27")
    {
        ("Windows RE", OTHER_COLOR)
    } else if fs.eq_ignore_ascii_case("bitlocker") {
        ("BitLocker", NTFS_COLOR)
    } else if fs == "ntfs" {
        ("NTFS", NTFS_COLOR)
    } else {
        (fs, OTHER_COLOR)
    }
}

pub fn summary(part: &Value) -> String {
    let name = match s(&part["label"]) {
        "" => s(&part["path"]).trim_start_matches("/dev/"),
        label => label,
    };
    let kind = match s(&part["fstype"]) {
        "" => partition_kind(part).0,
        fs => fs,
    };
    let size = volume_size(&part["size"]);
    if kind.is_empty() {
        format!("{name} ({size})")
    } else {
        format!("{name} ({kind}, {size})")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Segment {
    start: u64,
    size: u64,
    label: String,
    color: Color,
}

impl Segment {
    fn new(start: u64, size: u64, label: impl Into<String>, color: Color) -> Self {
        Self {
            start,
            size,
            label: label.into(),
            color,
        }
    }

    fn end(&self) -> u64 {
        self.start + self.size
    }
}

struct Handle {
    start: u64,
    size: u64,
    reverse: bool,
    max_gib: u64,
}

impl Handle {
    fn boundary(&self, amount: u64) -> u64 {
        self.start
            + if self.reverse {
                self.size - amount
            } else {
                amount
            }
    }

    fn uses_entire_region(&self, boundary: f64) -> bool {
        !self.reverse && boundary >= self.boundary(self.size) as f64
    }

    fn allocation(&self, boundary: f64) -> u64 {
        let offset = boundary - self.start as f64;
        let bytes = if self.reverse {
            self.size as f64 - offset
        } else {
            offset
        };
        ((bytes / GIB as f64).round() as u64).clamp(20, self.max_gib)
    }
}

fn existing(disk: &Value, size: u64, lang: &str) -> Option<Vec<Segment>> {
    let mut parts = rows(&disk["parts"])
        .iter()
        .chain(rows(&disk["read_only_parts"]))
        .map(|part| {
            // lsblk START uses Linux's 512-byte sectors.
            let start = part["start"].as_u64()?.checked_mul(512)?;
            let len = part["size"].as_u64()?;
            if len == 0 || start.checked_add(len)? > size {
                return None;
            }
            let (kind, color) = partition_kind(part);
            let name = s(&part["path"]).trim_start_matches("/dev/");
            let label = if kind.is_empty() {
                name.into()
            } else {
                format!("{name} · {kind}")
            };
            Some(Segment::new(start, len, label, color))
        })
        .collect::<Option<Vec<_>>>()?;
    parts.sort_by_key(|part| part.start);
    let mut cursor = 0;
    let mut result = Vec::new();
    for part in parts {
        if part.start < cursor {
            return None;
        }
        // Ignore small alignment gaps and partition table overhead.
        if part.start - cursor >= GIB / 10 {
            result.push(Segment::new(
                cursor,
                part.start - cursor,
                tr(lang, "Нераспределено"),
                FREE_COLOR,
            ));
        }
        cursor = part.end();
        result.push(part);
    }
    if size - cursor >= GIB / 10 {
        result.push(Segment::new(
            cursor,
            size - cursor,
            tr(lang, "Нераспределено"),
            FREE_COLOR,
        ));
    }
    Some(result)
}

type Allocation = (Handle, u64);

fn alongside_source(form: &Form, disk: &Value) -> Option<Allocation> {
    let free = disk["free"].as_u64().unwrap_or(0);
    if disk["gpt"] != true {
        return None;
    }
    if free >= MIN {
        let amount = form.free_allocation(disk)?;
        let gap = &disk["gap"];
        let unit = gap["unit"]
            .as_u64()
            .filter(|n| matches!(n, 512 | 1024 | 2048 | 4096))?;
        let start = gap["range"][0].as_u64()?.checked_mul(unit)?;
        let end = gap["range"][1]
            .as_u64()?
            .checked_add(1)?
            .checked_mul(unit)?;
        if end.checked_sub(start)? != free {
            return None;
        }
        return Some((
            Handle {
                start,
                size: free,
                reverse: false,
                max_gib: free / GIB,
            },
            amount,
        ));
    }
    if form.keep_windows {
        return None;
    }
    let part = rows(&disk["parts"])
        .iter()
        .find(|part| part["path"] == form.ntfs && part["fstype"] == "ntfs")?;
    let size = part["size"].as_u64()?;
    let max_gib = part["room"].as_u64()? / GIB;
    if !(20..=max_gib).contains(&form.give) {
        return None;
    }
    let amount = form.give.checked_mul(GIB)?;
    let start = part["start"].as_u64()?.checked_mul(512)?;
    // The backend rounds both the surviving NTFS length and the free-space
    // boundary to MiB. An unaligned extent cannot use this exact-tail preview.
    if amount >= size || start % MIB != 0 || size % MIB != 0 {
        return None;
    }
    Some((
        Handle {
            start,
            size,
            reverse: true,
            max_gib,
        },
        amount,
    ))
}

fn planned(
    form: &Form,
    disk: &Value,
    size: u64,
    before: &[Segment],
    uefi: bool,
) -> Option<(Vec<Segment>, Option<Allocation>)> {
    let root = |start, bytes| Segment::new(start, bytes, format!("FurrOS · / · {}", form.fs), AQUA);
    match form.mode.as_str() {
        "whole" if size >= MIN => {
            let start = MIB + if uefi { 0 } else { MIB };
            let mut after = Vec::new();
            if !uefi {
                after.push(Segment::new(MIB, MIB, "BIOS boot", OTHER_COLOR));
            }
            let boot = boot_bytes();
            after.push(Segment::new(start, boot, "EFI", EFI_COLOR));
            after.push(root(start + boot, form.estimated_root_bytes(disk, uefi)?));
            Some((after, None))
        }
        "manual" if uefi && !form.root.is_empty() => {
            let mut after = before.to_vec();
            for part in rows(&disk["parts"]) {
                let role = if part["path"] == form.root && form.eligible(part, "root") {
                    "/"
                } else if form.encrypt && part["path"] == form.boot && form.eligible(part, "boot") {
                    "/boot"
                } else {
                    continue;
                };
                let start = part["start"].as_u64()?.checked_mul(512)?;
                let item = after
                    .iter_mut()
                    .find(|item| item.start == start && item.color != FREE_COLOR)?;
                *item = if role == "/" {
                    root(start, item.size)
                } else {
                    Segment::new(start, item.size, "FurrOS · /boot", AQUA)
                };
            }
            Some((after, None))
        }
        "alongside" if uefi => {
            let (handle, amount) = alongside_source(form, disk)?;
            let boundary = handle.boundary(amount);
            let start = if handle.reverse {
                boundary
            } else {
                handle.start
            };
            let end = start.checked_add(amount)?;
            let mut after = before.to_vec();
            let index = after.iter().position(|part| {
                part.start <= start
                    && end <= part.end()
                    && part.color
                        == if handle.reverse {
                            NTFS_COLOR
                        } else {
                            FREE_COLOR
                        }
            })?;
            let old = after.remove(index);
            if start > old.start {
                after.push(Segment::new(
                    old.start,
                    start - old.start,
                    &old.label,
                    old.color,
                ));
            }
            if end < old.end() {
                after.push(Segment::new(end, old.end() - end, &old.label, old.color));
            }
            let boot = if form.fs == "btrfs" && !form.encrypt {
                0
            } else {
                boot_bytes()
            };
            if boot > 0 {
                after.push(Segment::new(start, boot, "FurrOS · /boot", AQUA));
            }
            after.push(root(start + boot, amount - boot));
            after.sort_by_key(|part| part.start);
            Some((after, Some((handle, amount))))
        }
        _ => None,
    }
}

fn map(ui: &mut egui::Ui, heading: &str, size: u64, segments: &[Segment]) -> egui::Rect {
    ui.strong(heading);
    let (bar, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.), egui::Sense::hover());
    ui.painter().rect_filled(bar, 0., SIDE);
    for part in segments {
        let x = |bytes| bar.left() + bar.width() * (bytes as f64 / size as f64) as f32;
        let rect = egui::Rect::from_min_max(
            egui::pos2(x(part.start), bar.top()),
            egui::pos2(
                x(part.end()).max(x(part.start) + 1.).min(bar.right()),
                bar.bottom(),
            ),
        );
        let paint = rect.shrink2(egui::vec2(if rect.width() > 5. { 1. } else { 0. }, 1.));
        ui.painter().rect_filled(paint, 4., part.color);
        let size = disk_size(part.size);
        let label = format!("{} · {size}", part.label);
        let font = bold(14.);
        let galley = ui
            .painter()
            .layout_no_wrap(label.clone(), font.clone(), SIDE);
        if rect.width() > galley.size().x + 24. {
            ui.painter()
                .galley(rect.center() - galley.size() * 0.5, galley, SIDE);
        } else if rect.width() > 100. {
            ui.painter()
                .text(rect.center(), egui::Align2::CENTER_CENTER, size, font, SIDE);
        }
        if rect.width() > 1. {
            ui.interact(
                rect,
                ui.id().with((heading, part.start)),
                egui::Sense::hover(),
            )
            .on_hover_text(label);
        }
    }
    bar
}

pub(super) fn show(ui: &mut egui::Ui, lang: &str, form: &mut Form, disk: &Value, uefi: bool) {
    let size = disk["size"].as_u64().unwrap_or(0);
    if size == 0 {
        return;
    }
    let Some(before) = existing(disk, size, lang) else {
        ui.colored_label(DIM, tr(lang, "Геометрия разделов недоступна."));
        return;
    };
    ui.spacing_mut().item_spacing.y = 6.;
    map(ui, tr(lang, "До установки"), size, &before);
    let Some((after, adjust)) = planned(form, disk, size, &before, uefi) else {
        return;
    };
    let bar = map(ui, tr(lang, "После установки"), size, &after);
    ui.horizontal_wrapped(|ui| {
        for part in after.iter().filter(|p| {
            p.color == AQUA
                || (p.color == FREE_COLOR && p.size >= GIB / 10)
                || (form.mode == "whole" && p.color == EFI_COLOR)
        }) {
            ui.label(
                Text::new(format!("{} · {}", part.label, disk_size(part.size)))
                    .color(if part.color == FREE_COLOR {
                        DIM
                    } else {
                        part.color
                    })
                    .font(bold(14.)),
            );
        }
    });
    let Some((handle, amount)) = adjust else {
        return;
    };
    if handle.max_gib <= 20 && (handle.reverse || handle.size == MIN) {
        return;
    }
    let id = ui.make_persistent_id(("partition-boundary", &form.disk, &form.ntfs));
    let boundary = handle.boundary(amount);
    let x = bar.left() + bar.width() * (boundary as f64 / size as f64) as f32;
    let grip =
        egui::Rect::from_center_size(egui::pos2(x, bar.center().y), egui::vec2(12., bar.height()));
    let response = ui
        .interact(grip, id, egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text(tr(lang, "Перетащи границу, чтобы изменить размер FurrOS"));
    ui.painter().rect_filled(
        grip,
        4.,
        if response.hovered() || response.dragged() {
            PINK
        } else {
            SIDE
        },
    );
    ui.painter().vline(
        x,
        bar.top() + 6. ..=bar.bottom() - 6.,
        egui::Stroke::new(2_f32, AQUA),
    );
    if response.dragged() && bar.width() > 0. {
        if let Some(pointer) = response.interact_pointer_pos() {
            if response.drag_started() {
                let origin = ui
                    .input(|input| input.pointer.press_origin())
                    .unwrap_or(pointer);
                ui.data_mut(|data| data.insert_temp(id, (origin.x, boundary)));
            }
            if let Some((anchor, initial)) = ui.data(|data| data.get_temp::<(f32, u64)>(id)) {
                if (pointer.x - anchor).abs() >= 1. || boundary != initial {
                    let bytes = initial as f64
                        + (pointer.x - anchor) as f64 * size as f64 / bar.width() as f64;
                    let gib = handle.allocation(bytes);
                    if handle.reverse {
                        form.give = gib;
                    } else {
                        form.allocation_gib = (!handle.uses_entire_region(bytes)).then_some(gib);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reserved_partition_without_filesystem_shows_its_role() {
        let mut part = json!({"path":"/dev/sda2","parttype":MSR.to_uppercase(),"size":16*MIB});
        assert_eq!(summary(&part), "sda2 (MSR, 16 MiB)");
        part["parttype"] = json!("");
        part["fstype"] = json!("");
        assert_eq!(summary(&part), "sda2 (16 MiB)");
        part["fstype"] = json!("vfat");
        part["label"] = json!("ESP");
        assert_eq!(summary(&part), "ESP (vfat, 16 MiB)");
    }

    #[test]
    fn preview_matches_whole_disk_gpt_and_root_estimate() {
        let disk = demo().remove(0);
        let mut form = Form::new("ru", false);
        form.mode = "whole".into();
        let size = disk["size"].as_u64().unwrap();
        for uefi in [true, false] {
            let (after, _) = planned(&form, &disk, size, &[], uefi).unwrap();
            let root = after.last().unwrap();
            let boot = &after[after.len() - 2];
            assert_eq!(boot.size, 2 * GIB);
            assert_eq!(boot.end(), root.start);
            assert_eq!(Some(root.size), form.estimated_root_bytes(&disk, uefi));
            assert_eq!(root.end(), size - MIB);
        }
    }

    #[test]
    fn aligned_gap_is_split_from_the_left_without_moving_partitions() {
        let mut disk = demo().remove(0);
        disk["free"] = json!(30 * GIB);
        disk["gap"] = json!({"unit":4096,"range":[226*GIB/4096,256*GIB/4096-1]});
        let mut form = Form::new("ru", false);
        form.mode = "alongside".into();
        form.allocation_gib = Some(22);
        let before = existing(&disk, 256 * GIB, "ru").unwrap();
        let (after, adjust) = planned(&form, &disk, 256 * GIB, &before, true).unwrap();
        let (handle, bytes) = adjust.unwrap();
        assert_eq!(handle.boundary(bytes), 248 * GIB);
        assert!(after.contains(&before[1]));
        assert_eq!(handle.allocation(0.), 20);
        assert_eq!(handle.allocation((300 * GIB) as f64), 30);
        form.encrypt = true;
        let (after, _) = planned(&form, &disk, 256 * GIB, &before, true).unwrap();
        let boot = after.iter().find(|p| p.start == 226 * GIB).unwrap();
        assert_eq!(boot.size, 2 * GIB);
        let root = after.iter().find(|p| p.start == boot.end()).unwrap();
        assert_eq!(root.size, 20 * GIB);
        assert!(after.contains(&before[0]));
    }

    #[test]
    fn dragging_to_end_restores_the_fractional_free_region() {
        let handle = Handle {
            start: 5 * GIB,
            size: 20 * GIB + MIB,
            reverse: false,
            max_gib: 20,
        };
        let end = (handle.start + handle.size) as f64;
        assert!(handle.uses_entire_region(end));
        assert!(!handle.uses_entire_region(end - MIB as f64));
        assert_eq!(handle.allocation(end), 20);
    }

    #[test]
    fn ntfs_reclaims_only_the_tail_of_the_selected_partition() {
        let disk = demo().remove(0);
        let mut form = Form::new("ru", false);
        form.mode = "alongside".into();
        form.ntfs = "/dev/vda2".into();
        form.give = 40;
        let before = existing(&disk, 256 * GIB, "ru").unwrap();
        let (after, adjust) = planned(&form, &disk, 256 * GIB, &before, true).unwrap();
        let (handle, bytes) = adjust.unwrap();
        let boundary = handle.boundary(bytes);
        assert!(after
            .iter()
            .any(|part| part.color == NTFS_COLOR && part.end() == boundary));
        assert!(after
            .iter()
            .any(|part| part.color == AQUA && part.start == boundary));
        assert_eq!(handle.allocation(0.), 60);
        assert_eq!(handle.allocation(f64::MAX), 20);
        form.keep_windows = true;
        assert!(planned(&form, &disk, 256 * GIB, &before, true).is_none());
    }
}
