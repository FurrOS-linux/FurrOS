//! Final review: keep destructive operations visually separate from preserved files.
use super::*;

fn target_label(disk: &Value, path: &str) -> String {
    rows(&disk["parts"])
        .iter()
        .find(|p| p["path"] == path)
        .map(|p| format!("{} · {}", path, volume_size(&p["size"])))
        .unwrap_or_else(|| path.to_owned())
}

fn changes(ui: &mut egui::Ui, f: &Form, disk: &Value) -> &'static str {
    let l = &f.lang;
    let model = s(&disk["model"]).trim();
    let size = volume_size(&disk["size"]);
    let device = if model.is_empty() {
        format!("{} · {size}", f.disk)
    } else {
        format!("{model} · {} · {size}", f.disk)
    };
    ui.label(Text::new(device).font(bold(17.)));
    match f.mode.as_str() {
        "manual" => {
            let root = target_label(disk, &f.root);
            let encryption = if f.encrypt { "LUKS2 · " } else { "" };
            ui.label(
                Text::new(tr(
                    l,
                    "На выделенных красным разделах все данные будут удалены.",
                ))
                .font(bold(15.))
                .color(BAD),
            );
            ui.label(
                Text::new(format!("FurrOS  /   ·   {root}   ·   {encryption}{}", f.fs))
                    .font(bold(16.))
                    .color(BAD),
            );
            if f.encrypt {
                let boot = target_label(disk, &f.boot);
                ui.label(
                    Text::new(format!("/boot   ·   {boot}   ·   ext4"))
                        .font(bold(16.))
                        .color(BAD),
                );
                "Я подтверждаю форматирование корневого раздела и /boot"
            } else {
                "Я проверил(а) раздел и готов(а) его отформатировать"
            }
        }
        "alongside" => {
            if let Some(amount) = f.free_allocation(disk) {
                let free = disk["free"].as_u64().unwrap_or_default();
                ui.label(format!(
                    "FurrOS · {}   /   {} · {}",
                    disk_size(amount),
                    tr(l, "Нераспределено"),
                    disk_size(free.saturating_sub(amount))
                ));
            } else if !f.ntfs.is_empty() {
                ui.label(
                    Text::new(format!(
                        "{}   ·   {} {} GiB",
                        f.ntfs,
                        tr(l, "Уменьшить NTFS на"),
                        f.give
                    ))
                    .font(bold(16.))
                    .color(WARN),
                );
            }
            "Я сделал(а) копию важных файлов и готов(а) ставить рядом с Windows"
        }
        _ => {
            ui.label(
                Text::new(tr(l, "Все данные на диске будут удалены"))
                    .font(bold(18.))
                    .color(BAD),
            );
            "Я понимаю, что все данные на этом диске будут удалены"
        }
    }
}

pub(super) fn show(ui: &mut egui::Ui, f: &mut Form, disks: &[Value], uefi: bool) {
    f.invalidate_stale_confirmation(disks, uefi);
    let Some(disk) = f.disk_row(disks) else {
        return;
    };
    let lang = f.lang.clone();
    let l = lang.as_str();
    let edge = if f.mode == "alongside" {
        if f.free_allocation(disk).is_some() {
            AQUA
        } else {
            WARN
        }
    } else {
        BAD
    };
    egui::Frame::NONE
        .fill(classic::SURFACE)
        .corner_radius(16)
        .inner_margin(16)
        .stroke(egui::Stroke::new(2_f32, edge))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 7.;
            let label = changes(ui, f, disk);
            if f.mode != "whole" {
                ui.colored_label(
                    AQUA,
                    format!(
                        "EFI   ·   {}   ·   {}",
                        target_label(disk, &f.esp),
                        tr(l, "Без форматирования")
                    ),
                );
            }
            ui.separator();
            let mut checked = f.disk_confirmed(disks, uefi);
            let allowed = f.disk_valid(disks, uefi) && f.fits_root(disk, uefi);
            let checkbox =
                egui::Checkbox::new(&mut checked, Text::new(tr(l, label)).font(bold(16.)));
            if ui.add_enabled(allowed, checkbox).changed() {
                if checked {
                    f.confirm_disk(disks, uefi);
                } else {
                    f.clear_confirmation();
                }
            }
            let target = f.target().to_owned();
            account_input(
                ui,
                &tr(l, "Введи {0} для подтверждения").replace("{0}", &target),
                tr(l, "Введи путь из строки выше"),
                &mut f.typed,
                false,
            );
            if !f.typed.is_empty() {
                if f.typed == target {
                    ui.colored_label(AQUA, tr(l, "Путь совпадает"));
                } else {
                    ui.colored_label(WARN, tr(l, "Путь должен точно совпадать, включая /dev/ и все цифры."));
                }
            }
        });
}
