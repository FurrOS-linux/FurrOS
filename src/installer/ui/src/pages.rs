use super::*;
use classic::{bold, normal};

pub(super) const IA32_RUNTIME_ERROR: &str = "Ошибка служб UEFI 32 бит. Перезагрузи Live через «32-bit UEFI compatibility». В этом режиме нельзя установить систему на общий EFI-раздел. Сохрани свои данные.";
pub(super) const EFI_VARIABLES: &str = "Нет доступа к записям загрузки UEFI. Для установки рядом с другой системой или на свои разделы запусти Live в обычном режиме UEFI. «Весь диск» удалит данные.";

fn recovery_message(status: &str) -> &'static str {
    match status {
        "audited" => "Предыдущая установка прошла проверку. Перед перезагрузкой проверь в терминале, что её разделы размонтированы.",
        "verified" => "Предыдущая установка прошла проверку, разделы размонтированы. Можно загрузить FurrOS.",
        "downloading" => "Загрузка прервалась после разметки. Система ещё не установлена. Проверь разделы перед повтором.",
        "windows-resize" => "Сжатие Windows было прервано. Проверь файловую систему NTFS и разметку перед установкой.",
        _ => "Установка не завершена. Повторный запуск в этой сессии Live заблокирован. Перед новой попыткой проверь разделы и сохрани нужные файлы.",
    }
}

fn package_choice(q: &Value) -> Option<&'static str> {
    if q.get("action").is_some() {
        return None;
    }
    match q["detail"].as_str()? {
        "conflicting packages before partitioning" => Some("Пакеты этого дополнения конфликтуют с выбранными. Можно пропустить дополнение или прервать установку и изменить выбор. Названия пакетов есть в журнале."),
        "cannot verify package conflicts" => Some("Не удалось проверить совместимость пакетов. Разметка не менялась. Сохрани журнал установки."),
        _ => None,
    }
}

#[test]
fn package_conflict_distinguishes_an_optional_prompt_from_an_error() {
    let error = "conflicting packages before partitioning";
    let mut q = serde_json::json!({"title":"gaming","detail":error});
    let key = package_choice(&q).unwrap();
    let msg = format!("gaming: {error}");
    for lang in ["ru", "en", "es", "de", "pl"] {
        let prompt = tr(lang, key);
        assert_ne!(feedback::advice(lang, error).unwrap(), prompt);
        assert_ne!(install_warning(lang, &msg), msg);
        if lang != "ru" {
            assert_ne!(prompt, key);
            for e in [error, "cannot verify package conflicts"] {
                assert_ne!(feedback::advice(lang, e), feedback::advice("ru", e));
            }
        }
    }
    q["action"] = Value::from("retry");
    assert_eq!(package_choice(&q), None);
}

fn nouveau_choice(q: &Value) -> Option<&'static str> {
    if q["title"] != "NVIDIA 580xx" || q.get("action").is_some() {
        return None;
    }
    let cause = q["detail"].as_str()?.strip_suffix(". Fallback: nouveau.")?;
    if cause.starts_with("Xorg video ABI ") && cause.contains("incompatible with NVIDIA") {
        Some("Эта версия Xorg несовместима с NVIDIA 580xx. Экран входа X11 может не запуститься. Можно продолжить с открытым драйвером Nouveau. В играх производительность может быть ниже.")
    } else if matches!(
        cause,
        "This NVIDIA 580xx version has not been verified with the selected Xorg video ABI"
            | "cannot determine Xorg video driver ABI"
    ) {
        Some("Совместимость NVIDIA 580xx с выбранной версией Xorg не подтверждена. Чтобы снизить риск чёрного экрана при входе в X11, можно продолжить с драйвером Nouveau.")
    } else {
        Some("Не удалось подготовить драйвер NVIDIA 580xx. Можно продолжить с открытым драйвером Nouveau. Подробности есть в журнале установки.")
    }
}

#[test]
fn legacy_driver_choice_is_explicit_and_localized() {
    let mut prompt = serde_json::json!({
        "title":"NVIDIA 580xx",
        "detail":"Xorg video ABI 28 or newer is incompatible with NVIDIA 580 through 580.196.11. Fallback: nouveau."
    });
    let text = nouveau_choice(&prompt).unwrap();
    for lang in ["ru", "en", "de", "es", "pl"] {
        let translated = tr(lang, text);
        assert!(translated.contains("X11") && translated.contains("Nouveau"));
        if lang != "ru" {
            assert_ne!(translated, text);
        }
    }
    for cause in [
        "This NVIDIA 580xx version has not been verified with the selected Xorg video ABI",
        "cannot determine Xorg video driver ABI",
    ] {
        prompt["detail"] = Value::from(format!("{cause}. Fallback: nouveau."));
        let warning = nouveau_choice(&prompt).unwrap();
        for lang in ["ru", "en", "de", "es", "pl"] {
            let translated = tr(lang, warning);
            assert!(translated.contains("X11") && translated.contains("Nouveau"));
            assert_ne!(translated, tr(lang, text));
            if lang != "ru" {
                assert_ne!(translated, warning);
            }
        }
    }
    prompt["detail"] = Value::from("optional driver missing. Fallback: nouveau.");
    assert!(!nouveau_choice(&prompt).unwrap().contains("Xorg"));
    prompt["action"] = Value::from("retry");
    assert_eq!(nouveau_choice(&prompt), None);
    assert_eq!(
        nouveau_choice(&serde_json::json!({"title":"Other","detail":text})),
        None
    );
}

fn btrfs_hint(ubuntu: bool) -> &'static str {
    if ubuntu {
        "Сжатие и снимки системы: можно откатиться, если обновление что-то сломает"
    } else {
        "Сжатие данных. Для снимков перед обновлениями выбери «Снимки системы». Для установки этой функции нужен интернет."
    }
}

fn install_warning<'a>(lang: &str, warning: &'a str) -> &'a str {
    if warning.ends_with(": conflicting packages before partitioning") {
        tr(lang, "Дополнение пропущено из-за конфликта пакетов.")
    } else if warning == "No online FurrOS repository enabled. Check the project mirrors." {
        tr(
            lang,
            "Репозиторий FurrOS не подключён. Перед обновлением проверь список зеркал.",
        )
    } else if matches!(
        warning,
        "GRUB: could not register the firmware entry. Use EFI/BOOT/BOOTX64.EFI on the installation disk."
            | "FurrBoot: firmware entry unavailable. Use EFI/BOOT/BOOTX64.EFI on the installation disk."
    ) {
        tr(lang, "В меню UEFI выбери диск с FurrOS. Для ручного запуска с него открой EFI/BOOT/BOOTX64.EFI.")
    } else if warning == "GRUB: could not register the firmware entry. Use EFI/BOOT/BOOTIA32.EFI on the installation disk." {
        tr(lang, "В меню UEFI выбери диск с FurrOS. Для ручного запуска с него открой EFI/BOOT/BOOTIA32.EFI.")
    } else if warning=="GRUB: 32-bit UEFI compatibility selected by default (efi=noruntime)."{
        tr(lang,"GRUB сохранит выбранный режим совместимости с 32-битной UEFI (efi=noruntime). Для обычной загрузки выбери первый пункт в меню GRUB.")
    } else if warning=="GRUB: if startup stalls, select 32-bit UEFI compatibility (efi=noruntime)."{
        tr(lang,"Если загрузка зависнет, перезапусти компьютер и выбери в GRUB «Совместимость с 32-битной UEFI» (efi=noruntime).")
    } else if warning=="GRUB: 32-bit UEFI compatibility entry not confirmed. If startup stalls, try efi=noruntime."{
        tr(lang,"Пункт совместимости UEFI не подтверждён. Если загрузка зависнет, в GRUB нажми E, допиши efi=noruntime в конце строки linux и нажми Ctrl+X.")
    } else if (warning.starts_with("NVIDIA 580xx: ") || warning.starts_with("NVIDIA: "))
        && warning.ends_with(". Fallback: nouveau.")
    {
        tr(lang, "Для видеокарты NVIDIA выбран драйвер Nouveau.")
    } else {
        warning
    }
}

#[test]
fn repository_warning_and_snapshot_choice_are_localized() {
    let msg = "No online FurrOS repository enabled. Check the project mirrors.";
    let hint = btrfs_hint(false);
    assert_ne!(hint, btrfs_hint(true));
    for lang in ["ru", "en", "de", "es", "pl"] {
        let warning = install_warning(lang, msg);
        assert!(warning.contains("FurrOS"));
        assert_ne!(warning, msg);
        assert!(tr(lang, hint).contains(tr(lang, "Снимки системы")));
        if lang != "ru" {
            assert_ne!(warning, install_warning("ru", msg));
            assert_ne!(tr(lang, hint), hint);
        }
        let fallback = install_warning(lang, "NVIDIA 580xx: Xorg. Fallback: nouveau.");
        assert!(fallback.contains("Nouveau"));
        assert_eq!(
            install_warning(lang, "NVIDIA: Incomplete DKMS. Fallback: nouveau."),
            fallback
        );
        for file in ["BOOTX64.EFI", "BOOTIA32.EFI"] {
            let line = format!("GRUB: could not register the firmware entry. Use EFI/BOOT/{file} on the installation disk.");
            let text = install_warning(lang, &line);
            assert_ne!(text, line);
            assert!(text.contains(file));
            if lang != "ru" {
                assert_ne!(text, install_warning("ru", &line));
            }
        }
        for (msg,manual) in [("GRUB: 32-bit UEFI compatibility selected by default (efi=noruntime).",false),("GRUB: if startup stalls, select 32-bit UEFI compatibility (efi=noruntime).",false),("GRUB: 32-bit UEFI compatibility entry not confirmed. If startup stalls, try efi=noruntime.",true)]{
            let hint=install_warning(lang,msg);
            assert_ne!(hint,msg);
            assert!(hint.contains("efi=noruntime") && hint.contains("GRUB"));
            assert_eq!(hint.contains("Ctrl+X"),manual);
            if lang!="ru"{assert_ne!(hint,install_warning("ru",msg));}
        }
        assert_eq!(install_warning(lang, "Unknown warning"), "Unknown warning");
    }
}

fn niri_needs_gpu(desktop: &str) -> bool {
    desktop == "niri"
        && super::ubuntu()
        && !std::fs::read_dir("/dev/dri").is_ok_and(|nodes| {
            nodes
                .flatten()
                .any(|node| node.file_name().to_string_lossy().starts_with("renderD"))
        })
}

const NIRI_GPU_WARNING: &str = "Для Niri не найдено устройство 3D-ускорения. Автовход отключён. Включите 3D в виртуальной машине или выберите Xfce на экране входа.";

fn radio(ui: &mut egui::Ui, selected: bool, label: &str) -> bool {
    let response = ui
        .horizontal(|ui| {
            let rect = ui
                .allocate_exact_size(egui::vec2(28., 28.), egui::Sense::hover())
                .0;
            ui.painter().circle(
                rect.center(),
                12.5,
                if selected { AQUA } else { CARD },
                egui::Stroke::new(3_f32, SIDE),
            );
            ui.add(egui::Label::new(label).wrap().selectable(false));
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.clicked()
}

fn account_input(ui: &mut egui::Ui, label: &str, hint: &str, value: &mut String, hidden: bool) {
    ui.spacing_mut().item_spacing.y = 6.;
    ui.label(Text::new(label).font(bold(16.)));
    egui::Frame::NONE
        .fill(classic::SURFACE)
        .corner_radius(10)
        .stroke(egui::Stroke::new(3_f32, SIDE))
        .inner_margin(egui::Margin::symmetric(13, 7))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(value)
                    .frame(false)
                    .desired_width(ui.available_width())
                    .password(hidden)
                    .hint_text(hint)
                    .char_limit(256),
            );
        });
}
fn field(ui: &mut egui::Ui, label: &str, value: &mut String, password: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.add_sized([185., 32.], egui::Label::new(label));
        ui.add(
            egui::TextEdit::singleline(value)
                .password(password)
                .desired_width(290.)
                .char_limit(256),
        );
    });
}
pub(super) fn choice(ui: &mut egui::Ui, lang: &str, items: &Value, current: &mut String) {
    egui::ComboBox::from_id_salt(ui.next_auto_id())
        .width(ui.available_width().min(465.))
        .icon(|_, _, _, _, _| {})
        .selected_text(
            rows(items)
                .iter()
                .find(|v| v[0] == *current)
                .map(|v| tr(lang, s(&v[1])))
                .unwrap_or(current),
        )
        .show_ui(ui, |ui| {
            for v in rows(items) {
                ui.selectable_value(current, s(&v[0]).to_owned(), tr(lang, s(&v[1])));
            }
        });
}
pub(super) fn card(
    ui: &mut egui::Ui,
    active: bool,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    egui::Frame::NONE
        .fill(if active { CARD } else { classic::SURFACE })
        .inner_margin(10)
        .corner_radius(16)
        .shadow(egui::Shadow {
            offset: [4, 4],
            blur: 0,
            spread: 0,
            color: SIDE,
        })
        .stroke(egui::Stroke::new(3_f32, if active { PINK } else { SIDE }))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            body(ui);
        })
        .response
}
fn choice_card(ui: &mut egui::Ui, selected: bool, body: impl FnOnce(&mut egui::Ui)) -> bool {
    card(ui, selected, |ui| {
        ui.style_mut().interaction.selectable_labels = false;
        body(ui);
    })
    .interact(egui::Sense::click())
    .card_ripple(ui)
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}
fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(Text::new(text).font(bold(20.)));
}
fn zone_matches(zone: &str, query: &str) -> bool {
    if query.is_empty() || zone.to_lowercase().contains(query) {
        return true;
    }
    // Keep the canonical IANA name in the plan even for local spelling and aliases.
    static NAMES: std::sync::LazyLock<std::collections::BTreeMap<String, Vec<String>>> =
        std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!("../resources/zone-aliases.json")).unwrap()
        });
    NAMES
        .get(zone)
        .is_some_and(|aliases| aliases.iter().any(|name| name.contains(query)))
}

// Recenter just the active entry after the first frame, a zoom change or clearing
// a filter. A persistent key per list lets the user scroll away afterwards.
fn selection_anchor(ui: &egui::Ui, filtered: bool) -> Option<egui::Id> {
    let key = ui.id().with("visible-selection");
    if filtered {
        ui.data_mut(|d| d.remove::<egui::Id>(key));
        return None;
    }
    Some(key)
}

fn reveal(ui: &egui::Ui, key: Option<egui::Id>, response: &egui::Response, value: &str) {
    let Some(key) = key else {
        return;
    };
    let position = ui.id().with((
        value,
        ui.ctx().pixels_per_point().to_bits(),
        ui.available_width().round() as u32,
    ));
    if ui.data(|d| d.get_temp::<egui::Id>(key)) != Some(position) {
        if !response.clicked() {
            response.scroll_to_me_animation(
                Some(egui::Align::Center),
                egui::style::ScrollAnimation::none(),
            );
        }
        ui.data_mut(|d| d.insert_temp(key, position));
    }
}

fn search(ui: &mut egui::Ui, hint: &str, query: &mut String) {
    egui::Frame::NONE
        .fill(classic::SURFACE)
        .corner_radius(10)
        .stroke(egui::Stroke::new(3_f32, SIDE))
        .inner_margin(egui::Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(query)
                    .frame(false)
                    .desired_width(ui.available_width())
                    .hint_text(hint),
            );
        });
}
#[derive(Copy, Clone)]
enum Status {
    Ok,
    Warn,
    Bad,
    Wait,
}
fn offline_label() -> &'static str {
    if super::ubuntu() {
        "Установить с ISO без интернета · Xfce или KDE Plasma"
    } else {
        "Установить Xfce с ISO (можно без интернета)"
    }
}
fn network_check(offline: bool, connected: bool) -> (Status, &'static str) {
    if connected {
        (
            Status::Ok,
            if super::ubuntu() {
                "Репозиторий Ubuntu доступен."
            } else {
                "Зеркало Arch Linux доступно."
            },
        )
    } else if offline && super::ubuntu() {
        (Status::Warn, "Подключись к Wi-Fi или вставь кабель Ethernet. Xfce и KDE Plasma можно установить и без сети.")
    } else if offline {
        (Status::Warn, "Подключись к Wi-Fi или вставь кабель Ethernet. Можно продолжить без сети и установить Xfce.")
    } else {
        (Status::Bad, "Для загрузки пакетов подключись к Wi-Fi или вставь кабель Ethernet и повтори проверку.")
    }
}

fn mark(ui: &mut egui::Ui, status: Status) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(36., 32.), egui::Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let line = |x, y, u, v, col| {
        p.line_segment(
            [c + egui::vec2(x, y), c + egui::vec2(u, v)],
            egui::Stroke::new(4_f32, col),
        );
    };
    match status {
        Status::Ok => {
            let green = Color::from_rgb(120, 230, 160);
            line(-9., 0., -2., 7., green);
            line(-3., 7., 10., -8., green);
        }
        Status::Warn => {
            line(0., -10., 0., 3., WARN);
            p.circle_filled(c + egui::vec2(0., 9.), 2.5, WARN);
        }
        Status::Bad => {
            line(-8., -8., 8., 8., BAD);
            line(-8., 8., 8., -8., BAD);
        }
        Status::Wait => {
            for x in [-8., 0., 8.] {
                p.circle_filled(c + egui::vec2(x, 0.), 2., DIM);
            }
        }
    }
}
impl Wizard {
    fn check_connection(&mut self, ui: &mut egui::Ui) {
        let l = self.f.lang.as_str();
        if self.recheck.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr(l, "Проверяю…"));
            });
        } else if !self.inventory.network {
            ui.colored_label(BAD, tr(l, network_check(false, false).1));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(tr(l, "Проверить сеть снова"))
                    .ripple(ui)
                    .clicked()
                {
                    self.recheck = Some(process::recheck(ui.ctx().clone()));
                }
                if self.page == 6
                    && self.f.offline
                    && ui
                        .button(tr(l, "Убрать дополнения, требующие сети"))
                        .ripple(ui)
                        .clicked()
                {
                    self.f.apps.retain(|a| !Form::needs_download(a));
                }
            });
            self.live_controls(ui);
        }
    }

    pub fn body(&mut self, ui: &mut egui::Ui) {
        let lang = self.f.lang.clone();
        let l = lang.as_str();
        match self.page {
            0 => self.welcome(ui),
            1 => {
                card(ui, false, |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(11, 4))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 12.;
                            for (index, line) in s(&cat()["terms"][l])
                                .lines()
                                .filter(|x| !x.trim().is_empty())
                                .enumerate()
                            {
                                if index == 0 {
                                    ui.label(Text::new(line).font(bold(17.)));
                                    continue;
                                }
                                let mut job = egui::text::LayoutJob::default();
                                for (i, piece) in line.split("**").enumerate() {
                                    job.append(
                                        piece,
                                        0.,
                                        egui::TextFormat::simple(
                                            if i % 2 == 1 { bold(15.) } else { normal(15.) },
                                            INK,
                                        ),
                                    );
                                }
                                ui.add(egui::Label::new(job).wrap().selectable(true));
                            }
                        });
                });
            }
            2 => {
                use Status::{Bad, Ok, Wait, Warn};
                let inv = &self.inventory;
                let busy = self.scan.is_some();
                let disks: Vec<_> = inv
                    .suitable()
                    .map(|d| {
                        format!(
                            "{} ({})",
                            d["model"].as_str().unwrap_or(s(&d["path"])).trim(),
                            volume_size(&d["size"])
                        )
                    })
                    .collect();
                if !inv.recovery.is_empty() {
                    let msg = tr(l, recovery_message(&inv.recovery));
                    let can_finish = matches!(inv.recovery.as_str(), "audited" | "verified");
                    ui.colored_label(if can_finish { WARN } else { BAD }, msg);
                    if !self.dry && !busy && self.job.is_none() && can_finish {
                        let label =
                            tr(l, "Проверить размонтирование и завершить без переустановки");
                        if ui.button(label).ripple(ui).clicked() {
                            self.error.clear();
                            self.job = Some(process::finish_recovery(ui.ctx().clone()));
                            self.started = std::time::Instant::now();
                            self.page = 10;
                            return;
                        }
                    }
                    recovery::show_summary(
                        ui,
                        l,
                        inv,
                        self.uefi,
                        (!self.dry).then_some(&mut self.report),
                    );
                } else if inv.disks.iter().any(|d| d["furros_signatures"] == true) {
                    ui.colored_label(WARN, tr(l, "На диске найдены метки FurrOS. Они могут остаться после сбоя. Проверь содержимое диска до разметки."));
                    recovery::show_summary(
                        ui,
                        l,
                        inv,
                        self.uefi,
                        (!self.dry).then_some(&mut self.report),
                    );
                }
                let disk_msg = if !inv.error.is_empty() || disks.is_empty() {
                    format!(
                        "{}\n{}",
                        tr(l, inv.disk_problem()),
                        tr(l, "Для помощи пришли вывод команды: {0}")
                            .replace("{0}", "lsblk -o NAME,TYPE,SIZE,RO,TRAN,MODEL,FSTYPE")
                    )
                } else {
                    tr(l, "Нашла {0} шт.: ").replace("{0}", &disks.len().to_string())
                        + &disks.join(", ")
                };
                let (ram, msg) = if inv.ram < crate::ram::MIN_MIB {
                    (Bad, "{0}: слишком мало, нужно хотя бы 2 ГБ")
                } else if inv.ram < 4096 {
                    (
                        Warn,
                        "{0}: хватит, но лучше выбрать лёгкую оболочку (Xfce, LXQt)",
                    )
                } else {
                    (Ok, "{0}: с запасом")
                };
                let notes = rows(&inv.gpu);
                let mut gpu = notes
                    .iter()
                    .map(|row| {
                        let mut line = tr(l, s(&row[1])).to_owned();
                        for (n, arg) in rows(&row[2]).iter().enumerate() {
                            line = line.replace(&format!("{{{n}}}"), s(arg));
                        }
                        line
                    })
                    .collect::<Vec<_>>()
                    .join(
                        "
",
                    );
                if gpu.is_empty() {
                    gpu = tr(
                        l,
                        if inv.gpu.is_array() {
                            "Всё в порядке"
                        } else {
                            "Не удалось определить видеокарту"
                        },
                    )
                    .into();
                }
                let (network, message) = network_check(self.f.offline, inv.network);
                ui.spacing_mut().item_spacing.y = 10.5;
                for (title, state, detail) in [
                    ("Интернет", network, tr(l, message).to_owned()),
                    (
                        "Режим загрузки",
                        if !inv.boot_allowed(self.f.keep_windows) {
                            Bad
                        } else if inv.no_efi_vars {
                            Warn
                        } else {
                            Ok
                        },
                        tr(
                            l,
                            if inv.secure {
                                "Отключи Secure Boot"
                            } else if inv.ia32_runtime_error {
                                IA32_RUNTIME_ERROR
                            } else if inv.firmware_error {
                                "Не удалось подобрать загрузчик для этой UEFI. Попробуй актуальный образ Arch Offline."
                            } else if inv.no_efi_vars {
                                EFI_VARIABLES
                            } else if inv.ia32 {
                                "UEFI 32 бит. Для запуска системы будет установлен GRUB IA32."
                            } else if self.uefi {
                                "UEFI: современный режим, всё отлично"
                            } else {
                                "Legacy BIOS: установлю совместимый загрузчик"
                            },
                        )
                        .to_owned(),
                    ),
                    (
                        "Оперативная память",
                        ram,
                        tr(l, msg).replace("{0}", &format!("{:.1} GiB", inv.ram as f64 / 1024.)),
                    ),
                    (
                        "Подходящий диск",
                        if disks.is_empty() || !inv.error.is_empty() {
                            Bad
                        } else {
                            Ok
                        },
                        disk_msg,
                    ),
                    (
                        "Видеокарта",
                        if !inv.gpu.is_array() || notes.iter().any(|r| r[0] == "warn") {
                            Warn
                        } else {
                            Ok
                        },
                        gpu,
                    ),
                    (
                        "Питание",
                        if inv.battery { Warn } else { Ok },
                        tr(
                            l,
                            if inv.battery {
                                "Ноутбук работает от батареи. Лучше подключить зарядку"
                            } else {
                                "Всё в порядке"
                            },
                        )
                        .to_owned(),
                    ),
                ] {
                    egui::Frame::NONE
                        .fill(classic::SURFACE)
                        .corner_radius(16)
                        .inner_margin(egui::Margin::symmetric(9, 5))
                        .stroke(egui::Stroke::new(3_f32, SIDE))
                        .shadow(egui::Shadow {
                            offset: [4, 4],
                            blur: 0,
                            spread: 0,
                            color: SIDE,
                        })
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                mark(ui, if busy { Wait } else { state });
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.;
                                    ui.label(Text::new(tr(l, title)).font(bold(15.)));
                                    ui.label(
                                        Text::new(if busy {
                                            tr(l, "Проверяю…")
                                        } else {
                                            &detail
                                        })
                                        .font(normal(13.))
                                        .color(DIM),
                                    );
                                });
                            });
                        });
                }
                if !busy && !inv.error.is_empty() {
                    ui.collapsing(
                        tr(l, "Подробности проверки дисков"),
                        |ui| {
                            ui.monospace(&inv.error);
                        },
                    );
                }
                if self.offline_available
                    && !self.f.offline
                    && !inv.network
                    && !busy
                    && ui.button(tr(l, offline_label())).ripple(ui).clicked()
                {
                    self.f.edition(true);
                }
                self.live_controls(ui);
                if classic::button(ui, tr(l, "Повторить все проверки"), 244., CARD, !busy)
                {
                    self.f.clear_disk();
                    self.scan = Some(process::scan(ui.ctx().clone(), self.dry));
                }
            }
            3 => {
                let f = &mut self.f;
                ui.spacing_mut().item_spacing = egui::vec2(23., 10.);
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    ui.horizontal_wrapped(|ui| title(ui, tr(l, "Часовой пояс")));
                    search(ui, tr(l, "Поиск города"), &mut self.filters[0]);
                    let q = self.filters[0].trim().to_lowercase().replace(' ', "_");
                    card(ui, false, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("zones")
                            .max_height(298.)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                let mut found = false;
                                let anchor = selection_anchor(ui, !q.is_empty());
                                for zone in &self.inventory.zones {
                                    if zone_matches(zone, &q) {
                                        found = true;
                                        let selected = f.timezone == *zone;
                                        let label = ui.painter().layout(
                                            zone.replace('_', " "),
                                            normal(15.),
                                            INK,
                                            (ui.available_width() - 28.).max(60.),
                                        );
                                        let (rect, row) = ui.allocate_exact_size(
                                            egui::vec2(
                                                ui.available_width(),
                                                (label.size().y + 6.).max(30.),
                                            ),
                                            egui::Sense::click(),
                                        );
                                        if selected || row.clicked() {
                                            reveal(ui, anchor, &row, zone);
                                        }
                                        if selected || row.hovered() {
                                            ui.painter().rect_filled(
                                                rect,
                                                7,
                                                if selected { classic::MAROON } else { CARD },
                                            );
                                        }
                                        ui.painter().galley(
                                            rect.left_center()
                                                + egui::vec2(10., -label.size().y * 0.5),
                                            label,
                                            INK,
                                        );
                                        if row.clicked() {
                                            f.timezone.clone_from(zone);
                                        }
                                    }
                                }
                                if !found {
                                    ui.colored_label(DIM, tr(l, "Ничего не найдено"));
                                }
                            });
                    });
                    let ui = &mut cols[1];
                    ui.horizontal_wrapped(|ui| {
                        title(ui, tr(l, "Раскладки"));
                        ui.colored_label(AQUA, f.layouts.join(" + "));
                    });
                    search(ui, tr(l, "Поиск раскладки"), &mut self.filters[1]);
                    let q = self.filters[1].trim().to_lowercase();
                    ui.spacing_mut().icon_width = 20.;
                    ui.spacing_mut().icon_width_inner = 14.;
                    card(ui, false, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("layouts")
                            .max_height(212.)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.;
                                ui.visuals_mut().widgets.inactive.fg_stroke =
                                    egui::Stroke::new(2.5_f32, AQUA);
                                let mut found = false;
                                let anchor = selection_anchor(ui, !q.is_empty());
                                for row in rows(&cat()["keyboards"]) {
                                    let id = s(&row[0]);
                                    let variant = tr(l, s(&row[2]));
                                    let label = if variant.is_empty() {
                                        format!("{}   ({id})", s(&row[1]))
                                    } else {
                                        format!("{} — {variant}   ({id})", s(&row[1]))
                                    };
                                    if !label.to_lowercase().contains(&q) {
                                        continue;
                                    }
                                    found = true;
                                    let mut on = f.layouts.iter().any(|k| k == id);
                                    let response = ui.add_enabled(
                                        on || f.layouts.len() < 4,
                                        egui::Checkbox::new(&mut on, label),
                                    );
                                    if response.changed() {
                                        select(&mut f.layouts, id, on);
                                    }
                                    if f.layouts.first().is_some_and(|k| k == id) {
                                        reveal(ui, anchor, &response, id);
                                    }
                                }
                                if !found {
                                    ui.colored_label(DIM, tr(l, "Ничего не найдено"));
                                }
                            });
                    });
                    ui.label(tr(l, "Переключение раскладки"));
                    choice(ui, l, &cat()["toggles"], &mut f.toggle);
                    search(
                        ui,
                        tr(l, "Попробуй напечатать что-нибудь тут"),
                        &mut self.filters[2],
                    );
                });
            }
            4 => self.disk(ui),
            5 => {
                ui.add_space(8.);
                if self.offline_available {
                    let mut offline = self.f.offline;
                    if ui.checkbox(&mut offline, tr(l, offline_label())).changed() {
                        self.f.edition(offline);
                        self.f.suggest_light_desktop(self.inventory.ram);
                    }
                }
                if !self.f.offline {
                    self.check_connection(ui);
                }
                let light = self.f.prefer_xfce(self.inventory.ram);
                if light {
                    let hint = if self.f.offline && !super::ubuntu() {
                        "Автономная установка Arch поддерживает Xfce."
                    } else if self.f.offline {
                        "Мало памяти. Попробуй Xfce."
                    } else {
                        "Мало памяти. В первую очередь попробуй Xfce или LXQt."
                    };
                    ui.colored_label(AQUA, tr(l, hint));
                }
                if let Some(de) = rows(&cat()["desktops"])
                    .iter()
                    .find(|d| d["id"] == self.f.desktop)
                {
                    ui.colored_label(
                        DIM,
                        format!(
                            "{} · {}",
                            tr(l, s(&de["name"])),
                            tr(
                                l,
                                if rows(&cat()["video"]).contains(&de["id"]) {
                                    "Поддерживает живые обои"
                                } else {
                                    "Только статичные обои"
                                }
                            )
                        ),
                    );
                }
                let n = if ui.available_width() > 660. { 3 } else { 2 };
                ui.spacing_mut().item_spacing = egui::vec2(18., 13.);
                ui.colored_label(
                    DIM,
                    tr(l,if self.f.desktop=="console"{"Только терминал. Графический рабочий стол можно установить позже."}else if rows(&cat()["tiling"]).contains(&json!(self.f.desktop)){"Окна раскладываются автоматически. Горячие клавиши можно изучить в «Школе Лапы» (Super+F1)."}else{"Рабочий стол с окнами и панелями, управляется мышью."}),
                );
                if niri_needs_gpu(&self.f.desktop) {
                    ui.colored_label(WARN, tr(l, NIRI_GPU_WARNING));
                }
                let groups=[
                    ("Рабочие столы","Привычная работа мышкой: панели, меню, значки"),
                    ("Плиточные менеджеры окон","Окна сами раскладываются по экрану, управление в основном с клавиатуры. FurrOS ставит готовые конфиги с панелью и подсказкой по клавишам"),
                    ("Без графики","")];
                if !self.dry
                    && !Path::new("/usr/share/backgrounds/furros/animated/video-manifest.json")
                        .exists()
                {
                    ui.colored_label(DIM, tr(l, "В этом образе нет файлов живых обоев."));
                }
                for (idx, (name, subtitle)) in groups.iter().enumerate() {
                    title(ui, tr(l, name));
                    if !subtitle.is_empty() {
                        ui.colored_label(DIM, tr(l, subtitle));
                    }
                    let mut items: Vec<_> = rows(&cat()["desktops"])
                        .iter()
                        .filter(|d| {
                            let kind = if d["id"] == "console" {
                                2
                            } else if rows(&cat()["tiling"]).contains(&d["id"]) {
                                1
                            } else {
                                0
                            };
                            kind == idx
                        })
                        .collect();
                    if light {
                        items.sort_by_key(|d| d["id"] != "xfce");
                    }
                    for group in items.chunks(n) {
                        ui.columns(n, |cols| {
                            for (ui, d) in cols.iter_mut().zip(group) {
                                let id = s(&d["id"]);
                                let enabled = !self.f.offline
                                    || id == "xfce"
                                    || (super::ubuntu() && model::ubuntu_apps::offline_desktop(id));
                                if !enabled {
                                    ui.disable();
                                }
                                if choice_card(ui, self.f.desktop == id, |ui| {
                                    ui.spacing_mut().item_spacing.y = 6.;
                                    ui.set_min_height(282.);
                                    self.picture(
                                        ui,
                                        &format!("previews/{id}.png"),
                                        ui.available_width(),
                                    );
                                    let label = tr(l, s(&d["name"]));
                                    let tag = if light && id == "kde" {
                                        tr(l, "Гибкая настройка")
                                    } else {
                                        tr(l, s(&d["tag"]))
                                    };
                                    let highlight = id == "kde" && !light;
                                    let w = ui
                                        .painter()
                                        .layout_no_wrap(tag.into(), bold(12.), INK)
                                        .size()
                                        .x
                                        + 20.;
                                    let nw = ui
                                        .painter()
                                        .layout_no_wrap(label.into(), bold(17.), INK)
                                        .size()
                                        .x;
                                    let stacked = w + nw + 5. > ui.available_width();
                                    let (r, _) = ui.allocate_exact_size(
                                        egui::vec2(
                                            ui.available_width(),
                                            if stacked { 48. } else { 23. },
                                        ),
                                        egui::Sense::hover(),
                                    );
                                    let painter = ui.painter();
                                    painter.text(
                                        r.left_top() + egui::vec2(0., 11.),
                                        egui::Align2::LEFT_CENTER,
                                        label,
                                        bold(17.),
                                        INK,
                                    );
                                    let chip = egui::Rect::from_min_size(
                                        egui::pos2((r.right() - w).max(r.left()), r.bottom() - 23.),
                                        egui::vec2(w.min(r.width()), 23.),
                                    );
                                    painter.rect_filled(
                                        chip,
                                        9.,
                                        if highlight { AQUA } else { classic::MAROON },
                                    );
                                    painter.text(
                                        chip.center(),
                                        egui::Align2::CENTER_CENTER,
                                        tag,
                                        bold(12.),
                                        if highlight { SIDE } else { INK },
                                    );
                                    ui.label(
                                        Text::new(tr(l, s(&d["blurb"])))
                                            .font(normal(14.))
                                            .color(DIM),
                                    );
                                    if let Some(ram) = d["ram"].as_u64() {
                                        ui.label(
                                            Text::new(
                                                tr(l, "{0} · Около {1} МБ ОЗУ")
                                                    .replace("{0}", tr(l, s(&d["level"])))
                                                    .replace("{1}", &ram.to_string()),
                                            )
                                            .font(normal(14.))
                                            .color(DIM),
                                        );
                                    }
                                    ui.colored_label(
                                        DIM,
                                        tr(
                                            l,
                                            if rows(&cat()["video"]).contains(&d["id"]) {
                                                "Поддерживает живые обои"
                                            } else {
                                                "Только статичные обои"
                                            },
                                        ),
                                    );
                                }) && enabled
                                {
                                    self.f.desktop_chosen = true;
                                    if self.f.desktop != id {
                                        self.f.desktop = id.into();
                                        self.f.video.clear();
                                    }
                                }
                            }
                        });
                    }
                }
            }
            6 => {
                if self.f.offline && super::ubuntu() {
                    ui.colored_label(DIM, tr(l, "Программы с ISO доступны без интернета. Пакеты APT скачаются до разметки диска, а приложения из Flathub — после установки, когда появится сеть."));
                } else if self.f.offline {
                    ui.colored_label(WARN, tr(l, "Дополнения требуют сети"));
                }
                if self.f.requires_network(super::ubuntu()) {
                    self.check_connection(ui);
                }
                ui.spacing_mut().item_spacing = egui::vec2(16., 14.);
                if std::mem::take(&mut self.focus_kernel) {
                    ui.scroll_to_cursor_animation(
                        Some(egui::Align::Min),
                        egui::style::ScrollAnimation::none(),
                    );
                }
                if super::ubuntu() {
                    title(ui, tr(l, "Ядро"));
                } else {
                    title(ui, tr(l, "Ядро по умолчанию"));
                    ui.horizontal_wrapped(|ui| {
                        for row in rows(&cat()["kernels"]) {
                            if radio(ui, self.f.kernel == row["id"], tr(l, s(&row["name"]))) {
                                self.f.kernel = s(&row["id"]).into();
                            }
                        }
                    });
                }
                if let Some(k) = rows(&cat()["kernels"])
                    .iter()
                    .find(|k| k["id"] == self.f.kernel)
                {
                    ui.colored_label(DIM, tr(l, s(&k["blurb"])));
                }
                let apps = rows(&cat()["apps"]);
                if !self.f.offline {
                    if super::ubuntu() {
                        ui.colored_label(DIM, tr(l, "Chromium и приложения из Flathub загрузятся после установки при подключении к сети."));
                    }
                    title(ui, tr(l, "Браузер"));
                    ui.horizontal_wrapped(|ui| {
                        for app in apps.iter().filter(|a| a["group"] == "browser") {
                            let id = s(&app["id"]);
                            if radio(
                                ui,
                                self.f.apps.iter().any(|a| a == id),
                                tr(l, s(&app["name"])),
                            ) {
                                self.f.apps.retain(|a| !a.starts_with("browser-"));
                                self.f.apps.push(id.into());
                            }
                        }
                    });
                }
                if self.f.offline {
                    let mut chromium = self.f.apps.iter().any(|a| a == "browser-chromium");
                    if ui
                        .checkbox(&mut chromium, tr(l, "Добавить Chromium"))
                        .changed()
                    {
                        select(&mut self.f.apps, "browser-chromium", chromium);
                    }
                }
                let n = if ui.available_width() > 660. { 3 } else { 2 };
                for (kind, heading) in [("", "Наборы"), ("bypass", "Обход блокировок")]
                {
                    if super::ubuntu() && kind == "bypass" {
                        continue;
                    }
                    title(ui, tr(l, heading));
                    if !kind.is_empty() {
                        ui.colored_label(DIM,tr(l,"Для сборки из AUR нужен интернет. Zapret2 запускается при загрузке системы, TG WS Proxy — из меню приложений."));
                    }
                    let items: Vec<_> = apps.iter().filter(|a| s(&a["group"]) == kind).collect();
                    for group in items.chunks(n) {
                        let width = (ui.available_width() + ui.spacing().item_spacing.x) / n as f32
                            - ui.spacing().item_spacing.x
                            - 26.;
                        let h = group
                            .iter()
                            .map(|app| {
                                ui.painter()
                                    .layout(tr(l, s(&app["blurb"])).into(), normal(14.), DIM, width)
                                    .size()
                                    .y
                                    + 42.
                            })
                            .fold(81_f32, f32::max)
                            + if super::ubuntu() { 24. } else { 0. };
                        ui.columns(n, |cols| {
                            for (ui, app) in cols.iter_mut().zip(group) {
                                let id = s(&app["id"]);
                                let on = self.f.apps.iter().any(|a| a == id);
                                let enabled = id != "snapshots" || self.f.fs == "btrfs";
                                if !enabled {
                                    ui.disable();
                                }
                                let clicked = choice_card(ui, on, |ui| {
                                    ui.set_min_height(h);
                                    ui.spacing_mut().item_spacing.y = 10.;
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(
                                            egui::vec2(26., 26.),
                                            egui::Sense::hover(),
                                        );
                                        classic::panel(
                                            ui,
                                            r,
                                            if on { AQUA } else { CARD },
                                            SIDE,
                                            7,
                                            false,
                                        );
                                        ui.label(Text::new(tr(l, s(&app["name"]))).font(bold(15.)));
                                    });
                                    if super::ubuntu() {
                                        use model::ubuntu_apps::{selection, Source};
                                        if let Some((origin, _)) = selection(id) {
                                            let (color, label) = match origin {
                                                Source::Image => (AQUA, "На ISO"),
                                                Source::FirstLogin => {
                                                    (PINK, "После установки · Flathub")
                                                }
                                                Source::Archive => (DIM, "Нужна сеть · APT"),
                                            };
                                            ui.label(
                                                Text::new(tr(l, label))
                                                    .font(bold(13.))
                                                    .color(color),
                                            );
                                        }
                                    }
                                    ui.with_layout(
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    Text::new(tr(l, s(&app["blurb"])))
                                                        .font(normal(14.))
                                                        .color(DIM),
                                                )
                                                .wrap(),
                                            );
                                        },
                                    );
                                });
                                if clicked && enabled {
                                    select(&mut self.f.apps, id, !on);
                                }
                            }
                        });
                    }
                }
                software_estimate(
                    ui,
                    l,
                    &self.f,
                    self.f.disk_row(&self.inventory.disks),
                    self.uefi,
                );
                if self.f.offline
                    && !self.f.apps.is_empty()
                    && (!super::ubuntu() || self.f.requires_network(true))
                {
                    ui.colored_label(WARN, tr(l, "Понадобится интернет для загрузки пакетов."));
                }
            }
            7 => self.look(ui),
            8 => {
                let f = &mut self.f;
                ui.spacing_mut().item_spacing = egui::vec2(24., 7.);
                ui.columns(2, |c| {
                    account_input(
                        &mut c[0],
                        tr(l, "Как тебя зовут?"),
                        tr(l, "Например: Санёк"),
                        &mut f.fullname,
                        false,
                    );
                    account_input(
                        &mut c[1],
                        tr(l, "Имя пользователя"),
                        tr(l, "латиницей, например memrix"),
                        &mut f.username,
                        false,
                    );
                    let (hint, color) = if !f.username.is_empty()
                        && !account_name::available(&f.username)
                    {
                        ("Имя занято системой или недопустимо. Начни с маленькой латинской буквы или _. До 32 знаков.", WARN)
                    } else {
                        ("Маленькие латинские буквы, цифры, - и _", DIM)
                    };
                    c[1].label(Text::new(tr(l, hint)).font(normal(13.)).color(color));
                });
                ui.columns(2, |c| {
                    account_input(
                        &mut c[0],
                        tr(l, "Пароль"),
                        tr(l, "Придумай пароль"),
                        &mut f.password,
                        !self.show_passwords,
                    );
                    account_input(
                        &mut c[1],
                        tr(l, "Пароль ещё раз"),
                        tr(l, "Повтори пароль"),
                        &mut f.again,
                        !self.show_passwords,
                    );
                    c[0].add_space(21.);
                    let n = f.password.chars().count();
                    let minimum = min_password();
                    let w = c[0].available_width();
                    let (bar, _) =
                        c[0].allocate_exact_size(egui::vec2(w, 13.), egui::Sense::hover());
                    classic::panel(&c[0], bar, classic::SURFACE, SIDE, 7, false);
                    if n > 0 {
                        let mut fill = bar.shrink(2.);
                        fill.set_width(fill.width() * (n as f32 / 16.).min(1.));
                        c[0].painter()
                            .rect_filled(fill, 5, if n < minimum { WARN } else { AQUA });
                    }
                    if !f.again.is_empty() && f.again != f.password {
                        c[1].colored_label(WARN, tr(l, "Пароли не совпадают"));
                    }
                    if n > 0 && n < minimum {
                        c[0].colored_label(
                            WARN,
                            tr(l, "Пароль не короче {0} символов")
                                .replace("{0}", &minimum.to_string()),
                        );
                    }
                });
                ui.columns(2, |c| {
                    account_input(
                        &mut c[0],
                        tr(l, "Имя компьютера"),
                        "furros",
                        &mut f.host,
                        false,
                    );
                    c[0].label(
                        Text::new(tr(l, "Так компьютер будет виден в сети"))
                            .font(normal(13.))
                            .color(DIM),
                    );
                });
                ui.spacing_mut().item_spacing.y = 17.;
                ui.spacing_mut().icon_width = 24.;
                ui.add_space(7.);
                ui.checkbox(&mut self.show_passwords, tr(l, "Показать пароли"));
                if niri_needs_gpu(&f.desktop) {
                    f.auto = false;
                    ui.colored_label(WARN, tr(l, NIRI_GPU_WARNING));
                } else if f.desktop != "console" {
                    ui.checkbox(
                        &mut f.auto,
                        tr(l, "Входить автоматически, без пароля на экране входа"),
                    );
                }
                let mut same = !f.lock;
                if ui.checkbox(&mut same,tr(l,"Дать администратору (root) тот же пароль. Если выключить, root будет заблокирован, а всё делается через sudo")).changed() {f.lock = !same;}
            }
            9 => self.summary(ui),
            10 | 11 => self.report(ui),
            _ => {}
        }
    }

    fn disk(&mut self, ui: &mut egui::Ui) {
        self.live_controls(ui);
        let f = &mut self.f;
        let lang = f.lang.clone();
        let l = lang.as_str();
        ui.spacing_mut().item_spacing.y = 12.;
        let modes=[
            ("whole","Весь диск","FurrOS займёт выбранный диск целиком. Всё, что на нём было, удалится"),
            ("alongside","Рядом с Windows","FurrOS встанет в свободное место, Windows останется. При включении выбираешь систему"),
            ("manual","Свои разделы","Разметь диск сам и выбери, куда ставить. Подходит, если рядом уже стоит другой Linux")];
        if self.inventory.no_efi_vars {
            ui.colored_label(WARN, tr(l, EFI_VARIABLES));
        }
        if f.keep_windows {
            ui.label(Text::new(tr(l, "Рядом с Windows")).font(bold(19.)));
            ui.label(tr(l, "Установка запущена из Windows. FurrOS использует только нераспределённое место на этом диске."));
        } else {
            ui.horizontal_wrapped(|ui| {
                let gap = 9.;
                ui.spacing_mut().item_spacing.x = gap;
                let available = ui.available_width();
                let width = if available < 408. {
                    available
                } else {
                    ((available - gap * 2.) / 3.).floor()
                };
                for (id, title, _) in modes {
                    let active = f.mode == id;
                    if classic::button(
                        ui,
                        tr(l, title),
                        width,
                        if active { AQUA } else { CARD },
                        f.mode_allowed(id, self.uefi) && self.inventory.boot_allowed(id != "whole"),
                    ) && !active
                    {
                        f.mode = id.into();
                        f.reset_partitions();
                    }
                }
            });
            let (desc, color) = match modes.iter().find(|mode| mode.0 == f.mode) {
                Some(("whole", _, text)) => (*text, WARN),
                Some((_, _, text)) => (*text, DIM),
                None if !self.uefi => (
                    "Установка рядом с Windows работает только в режиме UEFI",
                    WARN,
                ),
                None => ("Выбери, как ставить FurrOS, и диск", DIM),
            };
            ui.add(egui::Label::new(Text::new(tr(l, desc)).font(normal(15.)).color(color)).wrap());
        }
        for d in &self.inventory.disks {
            let path = s(&d["path"]);
            let selected = f.disk == path;
            let response = egui::Frame::NONE
                .fill(if selected { CARD } else { classic::SURFACE })
                .inner_margin(egui::Margin::symmetric(16, 9))
                .corner_radius(16)
                .shadow(egui::Shadow {
                    offset: [4, 4],
                    blur: 0,
                    spread: 0,
                    color: SIDE,
                })
                .stroke(egui::Stroke::new(3_f32, if selected { PINK } else { SIDE }))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.style_mut().interaction.selectable_labels = false;
                    let x = ui.max_rect().right();
                    let top = ui.cursor().min.y;
                    ui.set_max_width((ui.available_width() - 135.).max(150.));
                    ui.spacing_mut().item_spacing.y = 4.;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(Text::new(s(&d["model"]).trim()).font(bold(17.)));
                        let bus = match s(&d["tran"]) {
                            "nvme" => "NVMe SSD".into(),
                            other => other.to_uppercase(),
                        };
                        ui.colored_label(
                            DIM,
                            if bus.is_empty() {
                                path.to_owned()
                            } else {
                                format!("{path} · {bus}")
                            },
                        );
                    });
                    if !large_enough(d) {
                        ui.colored_label(WARN, tr(l, DISK_TOO_SMALL));
                    }
                    if d["windows"] == true {
                        ui.colored_label(AQUA, tr(l, "Обнаружена загрузка Windows"));
                    } else if d["windows_layout"] == true {
                        ui.colored_label(WARN, tr(l, "Возможно, здесь установлена Windows"));
                    }
                    if d["furros_signatures"] == true {
                        ui.colored_label(WARN, tr(l, "Найдены метки FurrOS. Проверь существующую установку перед форматированием."));
                    }
                    let parts = rows(&d["parts"])
                        .iter()
                        .map(super::partition_map::summary)
                        .collect::<Vec<_>>()
                        .join(", ");
                    ui.add(
                        egui::Label::new(
                            Text::new(tr(l, "Сейчас на нём: {0}").replace(
                                "{0}",
                                if parts.is_empty() {
                                    tr(l, "пустой диск")
                                } else {
                                    &parts
                                },
                            ))
                            .color(DIM)
                            .font(normal(13.)),
                        )
                        .wrap(),
                    );
                    ui.painter().text(
                        egui::pos2(x, top + 24.),
                        egui::Align2::RIGHT_CENTER,
                        volume_size(&d["size"]),
                        bold(19.),
                        AQUA,
                    );
                })
                .response
                .interact(egui::Sense::click())
                .card_ripple(ui)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() && !selected {
                f.disk = path.into();
                f.reset_partitions();
            }
        }
        let Some(d) = f.disk_row(&self.inventory.disks) else {
            return;
        };
        if f.mode.is_empty() || !self.inventory.boot_allowed(f.mode != "whole") {
            return;
        }
        let parts = rows(&d["parts"]);
        f.suggest_esp(d);
        if f.mode == "alongside" && parts.iter().any(|p| p["ntfs_pending"] == true) {
            if self.inventory.analysis_failed {
                ui.colored_label(
                    WARN,
                    tr(l, "Проверка NTFS прервалась. Список дисков обновлён."),
                );
            }
            if self.scan.is_some() {
                ui.label(tr(l, "Проверяю NTFS. Это может занять несколько минут."));
            } else if ui
                .button(tr(l, "Проверить возможность сжатия NTFS"))
                .ripple(ui)
                .clicked()
            {
                f.reset_partitions();
                self.scan = Some(process::scan_disk(
                    ui.ctx().clone(),
                    self.dry,
                    Some(f.disk.clone()),
                ));
            }
        } else if let Some(reason) = f.space_hint(d) {
            ui.colored_label(WARN, tr(l, reason));
        }
        if f.mode != "whole" && !parts.iter().any(|p| f.eligible(p, "esp")) {
            let reason = if parts.iter().any(Form::is_esp) {
                "Раздел EFI смонтирован. Отмонтируй его и обнови список дисков."
            } else {
                "На этом диске нет подходящего раздела EFI. Выбери другой диск или режим установки."
            };
            ui.colored_label(BAD, tr(l, reason));
        } else if f.mode == "alongside" {
            ui.colored_label(
                DIM,
                tr(
                    l,
                    if f.esp.is_empty() {
                        "Выбери раздел EFI для меню загрузки. Установщик сохранит его содержимое."
                    } else {
                        "Раздел EFI будет использован без форматирования."
                    },
                ),
            );
        }
        ui.columns(2, |cols| {
            for (col, label, choices) in [
                (
                    0,
                    "Файловая система",
                    vec![
                        ("btrfs", "Btrfs (рекомендуем)", btrfs_hint(super::ubuntu())),
                        (
                            "ext4",
                            "ext4",
                            "Классика: просто и надёжно, но без снимков для отката",
                        ),
                    ],
                ),
                (
                    1,
                    "Подкачка (swap)",
                    vec![
                        (
                            "zram",
                            "zram (рекомендуем)",
                            "Сжатая подкачка в памяти: быстро и не тратит диск",
                        ),
                        (
                            "file",
                            "Файл подкачки 4 ГБ",
                            "Нужен, если хочешь спящий режим или у тебя мало памяти",
                        ),
                        ("none", "Нет", ""),
                    ],
                ),
            ] {
                let ui = &mut cols[col];
                ui.spacing_mut().item_spacing.y = 6.;
                ui.label(Text::new(tr(l, label)).font(bold(19.)));
                for (id, title, desc) in choices {
                    let selected = if col == 0 { f.fs == id } else { f.swap == id };
                    if radio(ui, selected, tr(l, title)) {
                        if col == 0 {
                            f.fs = id.into();
                            select(&mut f.apps, "snapshots", id == "btrfs" && !f.offline);
                        } else {
                            f.swap = id.into();
                        }
                    }
                    if !desc.is_empty() {
                        ui.label(Text::new(tr(l, desc)).font(normal(13.)).color(DIM));
                    }
                }
            }
        });
        ui.label(Text::new(tr(l, "Шифрование")).font(bold(19.)));
        if ui
            .add_enabled(self.uefi, egui::Checkbox::new(&mut f.encrypt, "LUKS2"))
            .changed()
        {
            f.pass.clear();
            f.repeat.clear();
            f.boot.clear();
            f.root.clear();
        }
        if f.encrypt {
            field(ui, tr(l, "Пароль LUKS"), &mut f.pass, true);
            field(ui, tr(l, "Повторить пароль"), &mut f.repeat, true);
            ui.colored_label(
                DIM,
                tr(
                    l,
                    "Пароль шифрования должен содержать не менее шести символов из раскладки США.",
                ),
            );
        }
        if f.mode != "whole" {
            for role in ["esp", "root", "boot"] {
                if role != "esp" && (f.mode != "manual" || (role == "boot" && !f.encrypt)) {
                    continue;
                }
                let label = match role {
                    "esp" => "EFI",
                    "root" => "/",
                    _ => "/boot",
                };
                ui.horizontal_wrapped(|ui| {
                    ui.strong(label);
                    if role == "boot" {
                        ui.label(format!("≥ {} GiB", boot_bytes() / GIB));
                    }
                    for p in parts.iter().filter(|p| !s(&p["path"]).is_empty()) {
                        if !f.eligible(p, role) {
                            continue;
                        }
                        let path = s(&p["path"]);
                        let value = match role {
                            "esp" => &mut f.esp,
                            "root" => &mut f.root,
                            _ => &mut f.boot,
                        };
                        ui.selectable_value(
                            value,
                            path.into(),
                            format!("{path}  {}  {}", s(&p["fstype"]), volume_size(&p["size"])),
                        )
                        .ripple(ui);
                    }
                });
            }
        }
        if f.mode == "alongside" {
            ui.label(format!(
                "{}   {}    /    min 20 GiB",
                tr(l, "Доступно"),
                volume_size(&d["free"])
            ));
            let free = d["free"].as_u64().unwrap_or(0);
            if free >= 20 * GIB {
                let max = free / GIB;
                let mut all = f.allocation_gib.is_none();
                if free > 20 * GIB
                    && ui
                        .checkbox(&mut all, tr(l, "Использовать всю свободную область"))
                        .changed()
                {
                    f.allocation_gib = (!all).then_some(max);
                }
                if let Some(size) = &mut f.allocation_gib {
                    ui.add(
                        egui::Slider::new(size, 20..=max)
                            .text("FurrOS")
                            .suffix(" GiB"),
                    );
                }
            } else if f.space_hint(d).is_none() {
                ui.label(tr(l, "Выбери раздел NTFS и размер для FurrOS. Для Windows останется запас не менее 10 ГиБ."));
                for part in parts {
                    let max = part["room"].as_u64().unwrap_or(0) / GIB;
                    if max < 20 {
                        continue;
                    }
                    let id = s(&part["path"]);
                    if ui
                        .selectable_value(
                            &mut f.ntfs,
                            id.into(),
                            format!("{id}   NTFS   {}", volume_size(&part["size"])),
                        )
                        .ripple(ui)
                        .changed()
                    {
                        f.give = 20;
                    }
                    if f.ntfs == id {
                        ui.add(
                            egui::Slider::new(&mut f.give, 20..=max)
                                .text(tr(l, "Уменьшить NTFS на"))
                                .suffix(" GiB"),
                        );
                    }
                }
            }
        }
        super::partition_map::show(ui, l, f, d, self.uefi);
        software_estimate(ui, l, f, Some(d), self.uefi);
        if let Some(layout) = f.layout_preview(d, self.uefi) {
            ui.separator();
            ui.colored_label(AQUA, layout);
        }
    }

    fn look(&mut self, ui: &mut egui::Ui) {
        let l = self.f.lang.clone();
        let can_video = !self.f.offline && rows(&cat()["video"]).contains(&json!(self.f.desktop));
        for group in ["wallpapers", "animated"] {
            let animated = group == "animated";
            if animated {
                ui.separator();
                title(ui, tr(&l, "Живые обои"));
                if let Some(d) = rows(&cat()["desktops"])
                    .iter()
                    .find(|d| d["id"] == self.f.desktop)
                {
                    ui.colored_label(
                        DIM,
                        tr(
                            &l,
                            if can_video {
                                "В {0} они будут двигаться прямо на рабочем столе. Звука нет."
                            } else {
                                "В {0} вместо видео используется статичный кадр."
                            },
                        )
                        .replace("{0}", s(&d["name"])),
                    );
                }
                if can_video && self.videos["videos"].is_object() {
                    ui.colored_label(DIM,tr(&l,"Выбранный ролик скачается из интернета во время установки. Это может занять немного времени."));
                }
            }
            if !animated {
                title(ui, tr(&l, "Обои FurrOS"));
            }
            ui.spacing_mut().item_spacing = egui::vec2(15., 12.);
            let n = if ui.available_width() > 720. { 4 } else { 3 };
            for row in rows(&cat()[group]).chunks(n) {
                ui.columns(n, |cols| {
                    for (ui, item) in cols.iter_mut().zip(row) {
                        let stem = s(&item[0]);
                        let file = if animated {
                            format!("{stem}.png")
                        } else {
                            stem.into()
                        };
                        if animated
                            && !self.dry
                            && !Path::new("/usr/share/backgrounds/furros/animated")
                                .join(&file)
                                .is_file()
                        {
                            continue;
                        }
                        let video = format!("{stem}.mp4");
                        let available = animated
                            && (self.dry
                                || self.videos["videos"][&video].is_object()
                                || Path::new("/usr/share/backgrounds/furros/animated")
                                    .join(&video)
                                    .is_file());
                        if choice_card(ui, self.f.wall == file, |ui| {
                            ui.spacing_mut().item_spacing.y = 6.;
                            ui.spacing_mut().interact_size.y = 19.;
                            let w = ui.available_width();
                            let (r, _) = ui.allocate_exact_size(
                                egui::vec2(w, w * 0.5625),
                                egui::Sense::hover(),
                            );
                            if ui.is_rect_visible(r) {
                                let name = format!("thumbs/{file}");
                                if self.load_pic(ui, &name) {
                                    self.fit_image(ui, &name, r);
                                } else {
                                    ui.painter().text(
                                        r.center(),
                                        egui::Align2::CENTER_CENTER,
                                        tr(&l, s(&item[1])),
                                        normal(14.),
                                        DIM,
                                    );
                                }
                            }
                            ui.horizontal_wrapped(|ui| {
                                if available {
                                    let (r, _) = ui.allocate_exact_size(
                                        egui::vec2(12., 14.),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().add(egui::Shape::convex_polygon(
                                        vec![r.left_top(), r.right_center(), r.left_bottom()],
                                        AQUA,
                                        egui::Stroke::NONE,
                                    ));
                                }
                                ui.label(Text::new(tr(&l, s(&item[1]))).font(bold(15.)));
                            });
                            if available && item[2] == true {
                                ui.colored_label(BAD, tr(&l, "Есть мигающие цвета"));
                            }
                        }) {
                            self.f.wall = file;
                            self.f.video = if available && can_video {
                                video
                            } else {
                                String::new()
                            };
                        }
                    }
                });
            }
        }
        title(ui, tr(&l, "Дополнительно"));
        ui.checkbox(
            &mut self.f.academy,
            tr(&l, "Открыть «Школу Лапы» при первом входе"),
        );
        ui.checkbox(
            &mut self.f.fastfetch,
            tr(
                &l,
                "Показывать логотип и сведения о системе (fastfetch) в терминале",
            ),
        );
    }
    fn summary(&mut self, ui: &mut egui::Ui) {
        if self.f.requires_network(super::ubuntu()) {
            self.check_connection(ui);
        }
        let f = &mut self.f;
        let l = f.lang.as_str();
        let target = f.target().to_owned();
        let disk = f.disk_row(&self.inventory.disks);
        software_estimate(ui, l, f, disk, self.uefi);
        let mode = match f.mode.as_str() {
            "manual" => "Свои разделы",
            "alongside" => "Рядом с Windows",
            _ => "Весь диск",
        };
        let size = disk.map(|d| volume_size(&d["size"])).unwrap_or_default();
        let model = disk.map(|d| s(&d["model"]).trim()).unwrap_or_default();
        let app_names = rows(&cat()["apps"])
            .iter()
            .filter(|a| f.apps.iter().any(|id| *id == a["id"]))
            .map(|a| tr(l, s(&a["name"])))
            .collect::<Vec<_>>()
            .join(", ");
        let desktop = rows(&cat()["desktops"])
            .iter()
            .find(|d| d["id"] == f.desktop)
            .map(|d| tr(l, s(&d["name"])))
            .unwrap_or_default();
        let wallpaper = rows(&cat()["wallpapers"])
            .iter()
            .chain(rows(&cat()["animated"]))
            .find(|w| w[0] == f.wall || s(&w[0]) == f.wall.trim_end_matches(".png"))
            .map(|w| tr(l, s(&w[1])))
            .unwrap_or(&f.wall);
        let locale = rows(&cat()["locales"])
            .iter()
            .find(|v| v[0] == f.locale)
            .map(|v| tr(l, s(&v[1])))
            .unwrap_or(&f.locale);
        let swap = match f.swap.as_str() {
            "file" => format!("{} MiB", f.swap_mb),
            "none" => tr(l, "Нет").to_owned(),
            _ => f.swap.clone(),
        };
        let swap = format!("{} — {}", tr(l, "Подкачка (swap)"), swap);
        let kernel_label = if super::ubuntu() {
            "Ядро"
        } else {
            "Ядро по умолчанию"
        };
        let mut jump = None;
        for (page, key, value) in [
            (
                3,
                "Язык и регион",
                tr(l, "{0}, {1}, раскладки: {2}")
                    .replace("{0}", locale)
                    .replace("{1}", &f.timezone)
                    .replace("{2}", &f.layouts.join(", ")),
            ),
            (
                4,
                "Диск",
                format!(
                    "{} · {} ({}) · {}{} · {}",
                    tr(l, mode),
                    f.disk,
                    size,
                    f.fs,
                    if f.encrypt { " + LUKS2" } else { "" },
                    swap
                ),
            ),
            (
                5,
                "Рабочий стол",
                if f.offline {
                    format!("{} · ISO", desktop)
                } else {
                    desktop.to_owned()
                },
            ),
            (
                6,
                kernel_label,
                if super::ubuntu() {
                    "linux-generic".to_owned()
                } else {
                    rows(&cat()["kernels"])
                        .iter()
                        .find(|row| row["id"] == f.kernel)
                        .map(|row| s(&row["name"]))
                        .unwrap_or(&f.kernel)
                        .to_owned()
                },
            ),
            (
                6,
                "Программы",
                if app_names.is_empty() {
                    tr(l, "ничего лишнего").to_owned()
                } else {
                    app_names
                },
            ),
            (
                4,
                "Загрузчик",
                if self.uefi {
                    if f.esp.is_empty() {
                        "UEFI".into()
                    } else {
                        format!("UEFI · {}", f.esp)
                    }
                } else {
                    "Legacy BIOS".into()
                },
            ),
            (7, "Обои", wallpaper.into()),
            (
                8,
                "Аккаунт",
                tr(l, "{0} ({1}) на компьютере «{2}»{3}")
                    .replace(
                        "{0}",
                        if f.fullname.is_empty() {
                            &f.username
                        } else {
                            &f.fullname
                        },
                    )
                    .replace("{1}", &f.username)
                    .replace("{2}", &f.host)
                    .replace(
                        "{3}",
                        if f.auto && f.desktop != "console" {
                            tr(l, ", автовход")
                        } else {
                            ""
                        },
                    ),
            ),
        ] {
            egui::Frame::NONE
                .fill(classic::SURFACE)
                .corner_radius(16)
                .inner_margin(egui::Margin::symmetric(14, 9))
                .stroke(egui::Stroke::new(3_f32, SIDE))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let width = ui.available_width();
                        ui.allocate_ui(egui::vec2((width * 0.23).min(150.), 32.), |ui| {
                            ui.set_min_width((width * 0.23).min(150.));
                            ui.label(Text::new(tr(l, key)).font(bold(15.)));
                        });
                        ui.allocate_ui(
                            egui::vec2((ui.available_width() - 118.).max(90.), 32.),
                            |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.add(egui::Label::new(value).wrap());
                            },
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    Text::new(tr(l, "Изменить")).font(bold(14.)).color(AQUA),
                                )
                                .frame(false),
                            )
                            .ripple(ui)
                            .clicked()
                        {
                            jump = Some((page, key == kernel_label));
                        }
                    });
                });
        }
        let allocation = disk.and_then(|d| f.free_allocation(d));
        let danger = Color::from_rgb(59, 20, 24);
        egui::Frame::NONE
            .fill(danger)
            .corner_radius(16)
            .inner_margin(14)
            .stroke(egui::Stroke::new(3_f32, Color::from_rgb(226, 58, 68)))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let confirm = match f.mode.as_str() {
                    "manual" => {
                        ui.colored_label(
                            BAD,
                            format!(
                                "{} · / {}  {} · EFI {}",
                                tr(l, "Свои разделы"),
                                f.root,
                                if f.encrypt {
                                    format!("/boot {}", f.boot)
                                } else {
                                    String::new()
                                },
                                f.esp
                            ),
                        );
                        if f.encrypt {
                            "Я подтверждаю форматирование корневого раздела и /boot"
                        } else {
                            "Я проверил(а) раздел и готов(а) его отформатировать"
                        }
                    }
                    "alongside" => {
                        ui.colored_label(
                            WARN,
                            format!(
                                "{} · {} {} · EFI {}",
                                tr(l, "Рядом с Windows"),
                                model,
                                target,
                                f.esp
                            ),
                        );
                        if let Some(d) = disk {
                            if let Some(amount) = allocation {
                                let left = d["free"].as_u64().unwrap_or_default() - amount;
                                ui.label(format!(
                                    "FurrOS · {} · {} · {}",
                                    disk_size(amount),
                                    tr(l, "Нераспределено"),
                                    disk_size(left)
                                ));
                            }
                        }
                        if !f.ntfs.is_empty()
                            && disk
                                .is_some_and(|d| d["free"].as_u64().unwrap_or_default() < 20 * GIB)
                        {
                            ui.colored_label(
                                WARN,
                                format!(
                                    "{} · {} {} GiB",
                                    f.ntfs,
                                    tr(l, "Уменьшить NTFS на"),
                                    f.give
                                ),
                            );
                        }
                        "Я сделал(а) копию важных файлов и готов(а) ставить рядом с Windows"
                    }
                    _ => {
                        ui.label(
                            Text::new(format!(
                                "{model} ({target}, {size}) · {}",
                                tr(l, "Все данные на диске будут удалены")
                            ))
                            .color(BAD)
                            .font(bold(17.)),
                        );
                        "Я понимаю, что все данные на этом диске будут удалены"
                    }
                };
                ui.checkbox(&mut f.confirmed, tr(l, confirm));
                account_input(
                    ui,
                    &tr(l, "Введи {0} для подтверждения").replace("{0}", &target),
                    &target,
                    &mut f.typed,
                    false,
                );
            });
        if let Some((page, focus_kernel)) = jump {
            self.back_to(page);
            self.focus_kernel = focus_kernel;
        }
    }
    fn report(&mut self, ui: &mut egui::Ui) {
        let lang = self.f.lang.clone();
        let l = lang.as_str();
        if self.page == 10 {
            let (r, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.), egui::Sense::hover());
            classic::panel(ui, r, classic::SURFACE, SIDE, 12, true);
            let percent = if self.progress.is_finite() {
                self.progress.clamp(0., 1.)
            } else {
                0.
            };
            let elapsed = self.started.elapsed().as_secs();
            let label = format!(
                "{:.0}%    {:02}:{:02}:{:02}",
                percent * 100.,
                elapsed / 3600,
                elapsed / 60 % 60,
                elapsed % 60
            );
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                &label,
                bold(15.),
                INK,
            );
            if percent > 0. {
                let mut fill = r.shrink(3.);
                fill.set_width(fill.width() * percent);
                ui.painter().rect_filled(fill, 9, AQUA);
                ui.painter()
                    .with_clip_rect(fill.intersect(ui.clip_rect()))
                    .text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        bold(15.),
                        SIDE,
                    );
            }
            ui.colored_label(
                DIM,
                feedback::status(l, self.stages.last().map(String::as_str), &self.status),
            );
            // Keep a pending decision and the log above the fold on small screens.
            if self.question.is_none() && !self.show_log {
                let slides: Vec<_> = rows(&cat()["slides"])
                    .iter()
                    .filter(|slide| {
                        let graphical = self.f.desktop != "console";
                        match s(&slide[0]) {
                            "snapshots" => {
                                self.f.fs == "btrfs" && self.f.apps.iter().any(|a| a == "snapshots")
                            }
                            "academy" => graphical && self.f.academy,
                            "wallpapers" => {
                                !self.f.offline
                                    && rows(&cat()["video"]).contains(&json!(self.f.desktop))
                            }
                            "keys" | "community" | "desktops" => graphical,
                            _ => true,
                        }
                    })
                    .collect();
                let idx = (self.started.elapsed().as_secs() / 9) as usize % slides.len();
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
                let slide = slides[idx];
                let width = ui.available_width();
                let compact = width < 730. || ui.ctx().screen_rect().height() < 710.;
                let left = (width * 0.37).max(231.).min(width * 0.48);
                let right = (width - left - ui.spacing().item_spacing.x).max(130.);
                let row_height = if compact { 23. } else { 32. };
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left);
                        card(ui, false, |ui| {
                            ui.spacing_mut().item_spacing.y = if compact { 3. } else { 5. };
                            ui.spacing_mut().interact_size.y = row_height;
                            for row in rows(&cat()["steps"]) {
                                if row[0] == "download"
                                    && ubuntu()
                                    && !self.f.requires_network(true)
                                    && !self.stages.iter().any(|id| id == "download")
                                {
                                    continue;
                                }
                                let active = self.stages.last().is_some_and(|x| *x == row[0]);
                                let done = !active && self.stages.iter().any(|x| *x == row[0]);
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(12., row_height),
                                        egui::Sense::hover(),
                                    );
                                    let col = if active {
                                        AQUA
                                    } else if done {
                                        Color::from_rgb(120, 230, 160)
                                    } else {
                                        DIM
                                    };
                                    ui.painter().circle_stroke(
                                        rect.center(),
                                        5.,
                                        egui::Stroke::new(1.6_f32, col),
                                    );
                                    if active || done {
                                        ui.painter().circle_filled(rect.center(), 3., col);
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            Text::new(tr(l, s(&row[1])))
                                                .font(normal(if compact { 13. } else { 15. }))
                                                .color(if active || done { col } else { INK }),
                                        )
                                        .wrap(),
                                    );
                                });
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        ui.set_width(right);
                        card(ui, false, |ui| {
                            ui.set_min_height(if compact { 280. } else { 402. });
                            self.picture(
                                ui,
                                &format!("slides/{}.png", s(&slide[0])),
                                ui.available_width(),
                            );
                            title(ui, tr(l, s(&slide[1])));
                            ui.colored_label(
                                DIM,
                                tr(l, s(&slide[2])).replace("<b>", "").replace("</b>", ""),
                            );
                            let (r, _) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 20.),
                                egui::Sense::hover(),
                            );
                            for i in 0..slides.len() {
                                ui.painter().circle_filled(
                                    r.center()
                                        + egui::vec2(
                                            (i as f32 - (slides.len() - 1) as f32 / 2.) * 14.,
                                            0.,
                                        ),
                                    4.,
                                    if i == idx {
                                        AQUA
                                    } else {
                                        Color::from_rgb(94, 70, 80)
                                    },
                                );
                            }
                        });
                    });
                });
            }
        } else if self.error.is_empty() {
            ui.columns(2,|c|{
                let ui=&mut c[0];
                if self.dry {ui.label(tr(l,"Проверочный режим"));}
                else{
                    let message = tr(l,"Ура! Система готова. Вытащи установочную флешку (или диск из виртуальной машины) и перезагрузись.<br><br>После входа тебя встретит Данёк, а потом я покажу, где тут что, в «Школе Лапы». <b>Гав!</b>");
                    let welcome = if self.f.academy && self.f.desktop != "console" {
                        message
                    } else {
                        message.split("<br><br>").next().unwrap_or(message)
                    };
                    ui.label(welcome.replace("<br>", "\n").replace("<b>", "").replace("</b>", ""));
                    if self.uefi && self.f.mode != "whole"{ui.label(tr(l,"Если после перезагрузки откроется Windows, войди в UEFI и поставь запись FurrOS или FurrBoot первой в порядке загрузки."));}
                }
                let w=c[1].available_width().min(330.);
                self.picture(&mut c[1],"mascot/mascot-small.png",w);
            });
        }
        if !self.error.is_empty() {
            if let Some(message) = feedback::advice(l, &self.error) {
                ui.colored_label(BAD, message);
                ui.collapsing(
                    tr(l, "Технические подробности"),
                    |ui| {
                        ui.label(&self.error);
                    },
                );
            } else {
                ui.colored_label(BAD, &self.error);
            }
            if self.job.is_none() && self.page == 11 {
                if self.scan.is_some() {
                    ui.label(tr(l, "Проверяю состояние дисков после ошибки."));
                } else if matches!(self.inventory.recovery.as_str(), "audited" | "verified") {
                    if ui
                        .button(tr(l, "Проверить состояние установки"))
                        .ripple(ui)
                        .clicked()
                    {
                        self.retry(ui.ctx());
                        return;
                    }
                } else if !self.inventory.recovery.is_empty() {
                    ui.colored_label(BAD, tr(l, recovery_message(&self.inventory.recovery)));
                    recovery::show_summary(
                        ui,
                        l,
                        &self.inventory,
                        self.uefi,
                        (!self.dry).then_some(&mut self.report),
                    );
                } else if ui
                    .button(tr(l, "Повторить с новой проверкой дисков"))
                    .ripple(ui)
                    .clicked()
                {
                    self.retry(ui.ctx());
                    return;
                }
            }
        }
        for w in &self.warnings {
            ui.colored_label(WARN, install_warning(l, w));
        }
        if self.page == 10
            && self
                .question
                .as_ref()
                .is_some_and(|q| q["action"] == "retry")
        {
            self.live_controls(ui);
        }
        if let Some(q) = &self.question {
            ui.strong(s(&q["title"]));
            let fallback = nouveau_choice(q);
            let positive = match s(&q["action"]) {
                _ if fallback.is_some() => "Продолжить с Nouveau",
                "retry" => "Повторить загрузку",
                "continue" => "Продолжить",
                _ => "Пропустить",
            };
            let detail = match fallback.or_else(|| package_choice(q)) {
                Some(notice) => notice,
                None => s(&q["detail"]),
            };
            ui.label(tr(l, detail));
            for (reply, label) in [(false, "Прервать установку"), (true, positive)]
            {
                if ui.button(tr(l, label)).ripple(ui).clicked() {
                    if let Some(job) = &self.job {
                        if job.reply.send(reply).is_ok() && reply && q["action"] == "retry" {
                            self.status = "Возобновляю загрузку…".into();
                        }
                    }
                    self.question = None;
                    break;
                }
            }
        }
        if classic::button(
            ui,
            tr(
                l,
                if self.show_log {
                    "Скрыть журнал"
                } else {
                    "Показать журнал"
                },
            ),
            186.,
            CARD,
            true,
        ) {
            self.show_log = !self.show_log;
        }
        if self.show_log {
            egui::ScrollArea::vertical()
                .id_salt("logs")
                .max_height(240.)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &self.log {
                        ui.monospace(line);
                    }
                });
        }
        if self.page == 11 {
            ui.horizontal(|ui| {
                if ui.button(tr(l, "Выйти")).ripple(ui).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if !self.dry
                    && self.error.is_empty()
                    && ui.button(tr(l, "Перезагрузить")).ripple(ui).clicked()
                {
                    let _ = std::process::Command::new("systemctl")
                        .arg("reboot")
                        .spawn();
                }
            });
        }
    }
}

fn software_estimate(ui: &mut egui::Ui, lang: &str, form: &Form, disk: Option<&Value>, uefi: bool) {
    let estimated = form.estimated_install_mib();
    ui.label(
        tr(lang, "Оценка занятого места: ≈ {0} GiB")
            .replace("{0}", &format!("{:.1}", estimated as f64 / 1024.)),
    );
    if let Some(capacity) = disk.and_then(|disk| form.estimated_root_bytes(disk, uefi)) {
        if capacity / (1 << 20) < estimated {
            ui.colored_label(BAD, tr(lang, "Для выбранных программ не хватает места. Выбери раздел побольше или убери часть программ."));
        }
        ui.colored_label(
            if capacity / (1 << 20) < estimated {
                WARN
            } else {
                DIM
            },
            tr(lang, "Раздел FurrOS: ≈ {0}").replace("{0}", &disk_size(capacity)),
        );
    }
    ui.colored_label(DIM, tr(lang, "Оценка включает систему, выбранные программы и файл подкачки. Размер зависит от версий пакетов."));
}

#[cfg(test)]
mod tests {
    use super::{network_check, zone_matches, Status};

    #[test]
    fn city_search_matches_local_names_and_iana_ids() {
        for (zone, query) in [
            ("Europe/Moscow", "моск"),
            ("Europe/Warsaw", "warszawa"),
            ("America/New_York", "nueva_york"),
            ("America/Los_Angeles", "los_ange"),
            ("Asia/Yekaterinburg", "екатеринбург"),
            ("Europe/Kyiv", "київ"),
            ("Asia/Tokyo", ""),
        ] {
            assert!(zone_matches(zone, query), "{query} should match {zone}");
        }
        assert!(!zone_matches("Europe/Berlin", "москва"));
    }

    #[test]
    fn edition_controls_network_warning() {
        assert!(matches!(network_check(true, false).0, Status::Warn));
        assert!(matches!(network_check(false, false).0, Status::Bad));
        for offline in [true, false] {
            assert!(matches!(network_check(offline, true).0, Status::Ok));
        }
    }
}
