//! Selection and consequences share one row, including tiny EFI/MSR partitions
//! that cannot be labelled at their actual scale on the proportional bar.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Effect {
    Wipe,
    Efi,
    Root,
    Boot,
    Shrink(u64),
    Keep,
}

fn effect(f: &Form, part: &Value) -> Effect {
    let path = s(&part["path"]);
    if f.mode == "whole" {
        return Effect::Wipe;
    }
    if path.is_empty() {
        return Effect::Keep;
    }
    if f.esp == path && f.eligible(part, "esp") {
        return Effect::Efi;
    }
    if f.mode == "manual" {
        if f.root == path && f.eligible(part, "root") {
            return Effect::Root;
        }
        if f.encrypt && f.boot == path && f.eligible(part, "boot") {
            return Effect::Boot;
        }
    }
    if f.mode == "alongside" && !f.keep_windows && f.ntfs == path && part["fstype"] == "ntfs" {
        if let Some(len) = f
            .give
            .checked_mul(GIB)
            .filter(|n| *n >= MIN && Some(*n) <= part["room"].as_u64())
        {
            if let Some(after) = part["size"].as_u64().and_then(|b| b.checked_sub(len)) {
                return Effect::Shrink(after);
            }
        }
    }
    Effect::Keep
}

fn assign(f: &mut Form, role: &str, path: &str) {
    // Switching role must not silently assign a replacement partition.
    let slot = match role {
        "esp" => &mut f.esp,
        "root" => &mut f.root,
        "boot" => &mut f.boot,
        _ => return,
    };
    if *slot == path {
        slot.clear();
    } else {
        *slot = path.into();
        if role == "root" && f.boot == path {
            f.boot.clear();
        }
        if role == "boot" && f.root == path {
            f.root.clear();
        }
    }
    f.clear_confirmation();
}

fn roles(ui: &mut egui::Ui, f: &mut Form, l: &str, part: &Value) {
    let path = s(&part["path"]);
    let mut choice = false;
    for (role, title) in [("esp", "EFI"), ("root", "FurrOS  /"), ("boot", "/boot")] {
        if f.mode == "whole"
            || (role != "esp" && f.mode != "manual")
            || (role == "boot" && !f.encrypt)
            || path.is_empty()
            || !f.eligible(part, role)
        {
            continue;
        }
        choice = true;
        let active = match role {
            "esp" => f.esp == path,
            "root" => f.root == path,
            _ => f.boot == path,
        };
        let highlight = if role == "esp" { AQUA } else { BAD };
        let label = if active {
            format!("      {title}")
        } else {
            format!("+  {title}")
        };
        let button = egui::Button::new(Text::new(label).font(bold(14.)).color(if active {
            SIDE
        } else {
            INK
        }))
        .fill(if active { highlight } else { CARD })
        .stroke(egui::Stroke::new(
            1_f32,
            if active {
                highlight
            } else {
                DIM.gamma_multiply(0.55)
            },
        ))
        .min_size(egui::vec2(80., 30.))
        .corner_radius(8);
        let pick = ui.add(button).ripple(ui).on_hover_text(tr(
            l,
            if active {
                "Снять выбор"
            } else if role == "esp" {
                "Раздел EFI будет использован без форматирования."
            } else {
                "При установке все данные этого раздела будут удалены."
            },
        ));
        if active {
            // Nunito does not have a checkmark on every Live image.
            let mark = egui::pos2(pick.rect.left() + 13., pick.rect.center().y);
            ui.painter().add(egui::Shape::line(
                vec![
                    mark + egui::vec2(-5., 0.),
                    mark + egui::vec2(-1., 4.),
                    mark + egui::vec2(6., -5.),
                ],
                egui::Stroke::new(2.2_f32, SIDE),
            ));
        }
        if pick.clicked() {
            assign(f, role, path);
        }
    }
    let change = effect(f, part);
    let (label, color) = match change {
        Effect::Efi => (tr(l, "Без форматирования").to_owned(), AQUA),
        Effect::Boot => (format!("{} · ext4", tr(l, "Форматировать")), BAD),
        Effect::Root => (
            format!(
                "{} · {}{}",
                tr(l, "Форматировать"),
                if f.encrypt { "LUKS2 · " } else { "" },
                f.fs
            ),
            BAD,
        ),
        Effect::Wipe => (tr(l, "Удалить раздел").to_owned(), BAD),
        Effect::Shrink(new) => (
            format!("{} {}", tr(l, "Уменьшить до"), disk_size(new)),
            WARN,
        ),
        Effect::Keep if choice => return,
        Effect::Keep if !part["mountpoint"].is_null() => (tr(l, "Смонтирован").to_owned(), DIM),
        Effect::Keep => (tr(l, "Без изменений").to_owned(), DIM),
    };
    ui.label(Text::new(label).color(color).font(bold(14.)));
}

fn row(ui: &mut egui::Ui, f: &mut Form, l: &str, part: &Value, read_only: bool) {
    let (kind, color) = partition_kind(part);
    let path = s(&part["path"]);
    let role = if kind.is_empty() {
        tr(l, "ФС не определена")
    } else {
        kind
    };
    let size = volume_size(&part["size"]);
    let change = if read_only && f.mode != "whole" {
        Effect::Keep
    } else {
        effect(f, part)
    };
    let (edge, fill) = match change {
        Effect::Root | Effect::Boot | Effect::Wipe => (BAD, Color::from_rgb(63, 26, 34)),
        Effect::Efi => (AQUA, Color::from_rgb(29, 48, 53)),
        Effect::Shrink(_) => (WARN, CARD),
        _ => (CARD, SURFACE),
    };
    let wide = ui.available_width() >= 605.
        || (ui.available_width() >= 480.
            && change == Effect::Keep
            && matches!(kind, "NTFS" | "MSR" | "Windows RE" | "BitLocker"));
    let inner = egui::Frame::NONE
        .fill(fill)
        .corner_radius(11)
        .stroke(egui::Stroke::new(1_f32, edge))
        .inner_margin(egui::Margin::symmetric(12, 7));
    inner.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.;
        ui.spacing_mut().item_spacing.x = 9.;
        let info = |ui: &mut egui::Ui| {
            ui.horizontal_wrapped(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(10., 10.), egui::Sense::hover());
                ui.painter().rect_filled(dot, 3, color);
                ui.label(Text::new(path).font(bold(15.)).color(INK));
                ui.colored_label(color, role);
                ui.label(Text::new(&size).color(DIM).font(normal(14.)));
                if !s(&part["label"]).is_empty() {
                    ui.add(
                        egui::Label::new(Text::new(s(&part["label"])).color(DIM).font(normal(13.)))
                            .wrap(),
                    );
                }
            });
        };
        let mut actions = |ui: &mut egui::Ui| {
            ui.horizontal_wrapped(|ui| {
                if read_only && f.mode != "whole" {
                    ui.colored_label(DIM, tr(l, "Только чтение"));
                } else {
                    roles(ui, f, l, part);
                }
            });
        };
        if wide {
            ui.columns(2, |cols| {
                info(&mut cols[0]);
                actions(&mut cols[1]);
            });
        } else {
            info(ui);
            actions(ui);
        }
    });
}

pub(crate) fn table(ui: &mut egui::Ui, l: &str, f: &mut Form, disk: &Value) {
    let mut all: Vec<_> = rows(&disk["parts"])
        .iter()
        .map(|p| (p, false))
        .chain(rows(&disk["read_only_parts"]).iter().map(|p| (p, true)))
        .collect();
    all.sort_by_key(|(p, _)| p["start"].as_u64().unwrap_or(u64::MAX));
    let manual = f.mode == "manual";
    if all.is_empty() && !manual {
        return;
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        ui.label(Text::new(tr(l,"Что изменится на диске")).font(bold(19.)));
        if manual {
            ui.label(tr(l,"EFI нужен для загрузчика. Для FurrOS выбери раздел от 20 ГиБ кнопкой «+ FurrOS /»."));
            if f.encrypt {
                ui.colored_label(WARN,format!("{}  /boot ≥ {} GiB", tr(l,"Для LUKS2 нужен отдельный раздел"),boot_bytes()/GIB));
            }
        }
        for (part,ro) in all { row(ui,f,l,part,ro); }
        if manual {
            if f.root.is_empty() {
                if !rows(&disk["parts"]).iter().any(|p| f.eligible(p,"root")) {
                    ui.colored_label(WARN,tr(l,"Нет подходящего раздела для FurrOS. Проверь разметку или выбери другой диск."));
                }
            } else {
                ui.label(Text::new(tr(l,"На выделенных красным разделах все данные будут удалены.")).font(bold(15.)).color(BAD));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn show_what_happens_to_each_partition_in_each_mode() {
        let disk = demo().remove(0);
        let mut f = Form::new("ru", false);
        f.mode = "manual".into();
        let p = rows(&disk["parts"]);
        f.disk = "/dev/vda".into();
        f.confirm_disk(&demo(), true);
        assert!(f.disk_confirmed(&demo(), true));
        f.typed = "vda".into();
        assign(&mut f, "esp", "/dev/vda1");
        assign(&mut f, "root", "/dev/vda3");
        assert_eq!(effect(&f, &p[0]), Effect::Efi);
        assert_eq!(effect(&f, &p[1]), Effect::Keep);
        assert_eq!(effect(&f, &p[2]), Effect::Root);
        assert!(!f.disk_confirmed(&demo(), true) && f.typed.is_empty());
        assign(&mut f, "boot", "/dev/vda3");
        assert!(f.root.is_empty());
        assign(&mut f, "root", "/dev/vda3");
        assert!(f.boot.is_empty());
        assign(&mut f, "root", "/dev/vda3");
        assert_eq!(effect(&f, &p[2]), Effect::Keep);
        f.mode = "alongside".into();
        f.ntfs = "/dev/vda2".into();
        f.give = 30;
        assert_eq!(effect(&f, &p[1]), Effect::Shrink(90 * GIB));
        f.keep_windows = true;
        assert_eq!(effect(&f, &p[1]), Effect::Keep);
        f.mode = "whole".into();
        assert!(p.iter().all(|part| effect(&f, part) == Effect::Wipe));
    }
}
