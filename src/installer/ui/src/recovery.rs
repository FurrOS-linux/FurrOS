//! Only preferences survive a wizard crash. Storage selection and consent never do.
use super::*;
use std::fs;
mod export;
pub(super) mod journal;
pub use export::Export;
#[cfg(test)]
pub(crate) use export::SavedFile;
use installation_step::Step;

fn step_label(step: Step) -> &'static str {
    match step {
        Step::Layout => "Разметка проверена",
        Step::Mounted => "Разделы подключены",
        Step::Downloaded => "Загрузка пакетов завершена",
        Step::Base => "Основная система установлена",
        Step::Files => "Файлы FurrOS скопированы",
        Step::Configured => "Системные настройки применены",
        Step::Account => "Учётная запись создана",
        Step::Session => "Сеанс настроен",
        Step::Loader => "Загрузчик настроен",
        Step::Audited => "Установка проверена",
        Step::Released => "Разделы отключены",
    }
}

fn report_partitions(ui: &mut egui::Ui, lang: &str, inv: &Inventory) {
    if !inv.disks.iter().any(|d| d["furros_signatures"] == true) {
        return;
    }
    ui.collapsing(tr(lang,"Метки на разделах"), |ui|{
        ui.label(tr(lang,"Только для чтения. Подключать разделы для этой проверки не требуется."));
        for d in &inv.disks {
            for p in rows(&d["parts"]).iter().chain(rows(&d["read_only_parts"])).filter(|p|installation_step::labeled(p)) {
                let fs=s(&p["fstype"]);
                let kind=if fs.is_empty() {tr(lang,"Файловая система не определена")}else{fs};
                ui.label(format!("{} · {} · {}", s(&p["path"]),volume_size(&p["size"]),kind));
            }
        }
        ui.label(tr(lang,"Показаны данные последней проверки. По меткам нельзя определить, завершилась ли установка. Если была ошибка, сверь разделы и сохрани нужные файлы до форматирования."));
    });
}

// Keep this summary small enough to photograph on a low-resolution display.
// Only include fixed status codes and counts from the last read-only scan.
fn support_summary(inv: &Inventory, uefi: bool) -> String {
    let firmware = if !uefi {
        "BIOS"
    } else if inv.firmware_error {
        "UEFI?"
    } else if inv.ia32 {
        "UEFI-IA32"
    } else {
        "UEFI-x64"
    };
    let vars = if uefi && inv.ia32_runtime_error {
        " · efivars error"
    } else if uefi && inv.no_efi_vars {
        " · efivars unavailable"
    } else {
        ""
    };
    let phase = match inv.recovery.as_str() {
        "downloading" => "downloading",
        "interrupted" => "interrupted",
        "windows-resize" => "windows-resize",
        "verified" => "verified",
        "audited" => "audited",
        "" => "no-live-record",
        _ => "unknown",
    };
    let step = confirmed(inv).map_or("unknown", Step::code);
    let base = if ubuntu() { "Ubuntu" } else { "Arch" };
    let marked = inv
        .disks
        .iter()
        .filter(|d| d["furros_signatures"] == true)
        .count();
    format!(
        "FurrOS {} · {base}\n{firmware} · {} MiB{vars}\nphase={phase}\ncompleted={step}\ndrives={} · FurrOS={marked}\nscan={}",
        env!("CARGO_PKG_VERSION"),
        inv.ram,
        inv.disks.len(),
        inv.disk_status().0,
    )
}

fn confirmed(inv: &Inventory) -> Option<Step> {
    match (inv.recovery.as_str(), inv.last_completed) {
        ("verified", Some(Step::Released)) => Some(Step::Released),
        ("audited", Some(Step::Audited)) => Some(Step::Audited),
        ("downloading", Some(Step::Mounted)) => Some(Step::Mounted),
        ("interrupted", Some(step)) if !matches!(step, Step::Audited | Step::Released) => {
            Some(step)
        }
        _ => None,
    }
}

/// During a normal scan, diagnostics are optional. A recovery in progress
/// keeps its last confirmed step and export actions visible in show_summary.
pub fn preflight_support(
    ui: &mut egui::Ui,
    lang: &str,
    inv: &Inventory,
    uefi: bool,
    export: &mut Export,
) {
    egui::CollapsingHeader::new(tr(lang, "Сводка для поддержки"))
        .id_salt("preflight-support")
        .show(ui, |ui| {
            let summary = support_summary(inv, uefi);
            ui.monospace(&summary);
            export.show(ui, lang, &summary, false, None);
            report_partitions(ui, lang, inv);
        });
}

pub fn show_summary(
    ui: &mut egui::Ui,
    lang: &str,
    inv: &Inventory,
    uefi: bool,
    export: Option<&mut Export>,
) {
    if let Some(step) = confirmed(inv) {
        ui.strong(tr(lang, "Последний подтверждённый этап"));
        ui.label(tr(lang, step_label(step)));
    }
    report_partitions(ui, lang, inv);
    if !inv.recovery.is_empty() {
        ui.label(tr(lang, "После перезапуска Live сведения об этом этапе исчезнут. Сфотографируй сводку или сохрани её за пределами Live."));
    }
    let summary = support_summary(inv, uefi);
    if let Some(export) = export {
        export.show(ui,lang,&summary,false,None);
    }
    ui.collapsing(tr(lang, "Сводка для поддержки"), |ui| {
        ui.monospace(&summary);
    });
}

#[test]
fn disk_scan_summary_uses_status_codes_without_raw_diagnostics() {
    let mut inv = Inventory::default();
    assert!(support_summary(&inv, true).ends_with("scan=none"));
    inv.live_media = true;
    assert!(support_summary(&inv, true).ends_with("scan=live-only"));
    inv.read_only = true;
    assert!(support_summary(&inv, true).ends_with("scan=read-only"));
    inv.disks.push(json!({"size": 19 * GIB}));
    assert!(support_summary(&inv, true).ends_with("scan=too-small"));
    inv.disks.push(json!({"size": 20 * GIB}));
    assert!(support_summary(&inv, true).ends_with("scan=ready"));
    for (error, code) in [
        ("personal info · Live medium unavailable", "missing-source"),
        ("personal info · lsblk failed", "scan-error"),
    ] {
        inv.error = error.to_owned();
        let summary = support_summary(&inv, true);
        assert!(summary.ends_with(&format!("scan={code}")));
        assert!(!summary.contains("personal info"));
    }
}

#[test]
fn summary_handles_lost_and_unknown_phases_without_copying_disk_details() {
    let mut inv = Inventory {
        ram: 1939,
        ia32: true,
        disks: vec![
            json!({"model":"sample-A"}),
            json!({
                "model":"sample-B", "label":"test-volume", "furros_signatures":true
            }),
        ],
        ..Default::default()
    };
    for (phase, expected) in [
        ("", "no-live-record"),
        ("downloading", "downloading"),
        ("windows-resize", "windows-resize"),
        ("interrupted", "interrupted"),
        ("other-phase", "unknown"),
    ] {
        inv.recovery = phase.into();
        let text = support_summary(&inv, true);
        assert!(text.contains("UEFI-IA32 · 1939 MiB"));
        assert!(text.contains(&format!("phase={expected}\n")));
        assert!(text.contains("drives=2 · FurrOS=1"));
        assert!(!["sample-", "test-volume", "other-phase"]
            .iter()
            .any(|s| text.contains(s)));
    }
    inv.ia32_runtime_error = true;
    assert!(support_summary(&inv, true).contains("efivars error"));
    assert!(!inv.boot_allowed(false));
    assert!(!inv.boot_allowed(true));
    inv.ia32_runtime_error = false;
    inv.no_efi_vars = true;
    assert!(support_summary(&inv, true).contains("efivars unavailable"));
    assert!(support_summary(&inv, false).contains("BIOS"));
    assert!(!support_summary(&inv, false).contains("efivars"));
}

#[test]
fn report_requires_matching_progress_and_preserves_languages() {
    let mut inv = Inventory {
        recovery: "interrupted".to_owned(),
        ..Default::default()
    };
    for (phase, step) in [
        ("interrupted", Step::Layout),
        ("interrupted", Step::Base),
        ("interrupted", Step::Loader),
        ("downloading", Step::Mounted),
        ("audited", Step::Audited),
        ("verified", Step::Released),
    ] {
        inv.last_completed = Some(step);
        inv.recovery = phase.into();
        let text = support_summary(&inv, true);
        assert!(text.contains(&format!("completed={}\n", step.code())));
        for l in ["en", "es", "pl", "de"] {
            assert_ne!(tr(l, step_label(step)), step_label(step));
        }
    }
    inv.last_completed = Some(Step::Released);
    for phase in ["", "interrupted", "downloading", "windows-resize", "other"] {
        inv.recovery = phase.into();
        assert!(support_summary(&inv, false).contains("completed=unknown"));
    }
}

fn path() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    dir.is_absolute()
        .then(|| dir.join("furros-install-preferences.json"))
}
fn preferences(f: &Form, version: &str) -> Value {
    json!({"build":version,"ubuntu":ubuntu(),"offline":f.offline,"desktop":f.desktop,
        "apps":f.apps,"language":f.lang,"academy":f.academy,"fastfetch":f.fastfetch,
        "filesystem":f.fs,"encrypt":f.encrypt})
}
pub fn save(f: &Form, version: &str) -> std::io::Result<()> {
    let file = path().ok_or(std::io::ErrorKind::NotFound)?;
    replace(&file, preferences(f, version).to_string().as_bytes())
}
fn replace(file: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    let result = out.write_all(contents).and_then(|_| out.sync_all());
    drop(out);
    let result = result.and_then(|_| fs::rename(&temp, file));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
// The graphics fallback reads this code between runs. Keep it separate
// from recovery so a language choice alone cannot offer a restore.
fn language_path() -> Option<PathBuf> {
    Some(path()?.with_file_name("furros-live-language"))
}
fn read_language(file: &Path) -> Option<&'static str> {
    let meta = fs::symlink_metadata(file).ok()?;
    if !meta.is_file() || meta.len() > 3 {
        return None;
    }
    let text = fs::read_to_string(file).ok()?;
    messages::SUPPORTED
        .into_iter()
        .find(|lang| *lang == text.trim_end_matches('\n'))
}
pub fn live_language() -> &'static str {
    language_path()
        .as_deref()
        .and_then(read_language)
        .unwrap_or_else(|| messages::session("ru"))
}
pub fn remember_language(lang: &str, dry: bool) {
    if dry || !messages::SUPPORTED.contains(&lang) {
        return;
    }
    if let Some(file) = language_path() {
        let _ = replace(&file, format!("{lang}\n").as_bytes());
    }
}

#[test]
fn live_language_is_separate_and_only_accepts_supported_codes() {
    let dir = std::env::temp_dir().join(format!("furros-language-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("furros-live-language");
    assert_eq!(read_language(&file), None);
    for code in messages::SUPPORTED {
        replace(&file, format!("{code}\n").as_bytes()).unwrap();
        assert_eq!(read_language(&file), Some(code));
    }
    for value in ["en\nde", "xx", "es!", "en_GB", "", "  pl", "DE"] {
        replace(&file, value.as_bytes()).unwrap();
        assert_eq!(read_language(&file), None);
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}
pub fn clear() {
    if let Some(file) = path() {
        let _ = fs::remove_file(file);
    }
}
fn restore(data: &Value, version: &str, available: bool, protected: bool) -> Option<Form> {
    let offline = data["offline"].as_bool()?;
    let lang = data["language"].as_str()?;
    let de = data["desktop"].as_str()?;
    let fs = data["filesystem"].as_str()?;
    if data["build"] != version
        || data["ubuntu"] != ubuntu()
        || (offline && !available)
        || !cat()["languages"][lang].is_array()
        || !rows(&cat()["desktops"]).iter().any(|d| d["id"] == de)
        || !matches!(fs, "ext4" | "btrfs" | "xfs" | "f2fs")
    {
        return None;
    }
    let mut f = Form::new(lang, offline);
    f.desktop = de.into();
    f.desktop_chosen = true;
    f.fs = fs.into();
    f.keep_windows = protected;
    f.clear_disk();
    f.encrypt = data["encrypt"].as_bool()?;
    f.academy = data["academy"].as_bool()?;
    f.fastfetch = data["fastfetch"].as_bool()?;
    f.apps.clear();
    for app in data["apps"].as_array()? {
        let id = app.as_str()?;
        if !rows(&cat()["apps"]).iter().any(|a| a["id"] == id) || f.apps.iter().any(|v| v == id) {
            return None;
        }
        f.apps.push(id.into());
    }
    Some(f)
}
pub fn load(version: &str, available: bool, protected: bool) -> Option<Form> {
    let file = path()?;
    let meta = file.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 16384 {
        return None;
    }
    let data: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    restore(&data, version, available, protected)
}
impl Wizard {
    pub fn retry(&mut self, ctx: &egui::Context) {
        if self.report.busy() || self.job.is_some()
            || self.scan.is_some()
            || self.page != 11
            || self.error.is_empty()
            || !matches!(
                self.inventory.recovery.as_str(),
                "" | "verified" | "audited"
            )
        {
            return;
        }
        self.f.clear_disk();
        self.f.password.clear();
        self.f.again.clear();
        self.f.pass.clear();
        self.f.repeat.clear();
        self.error.clear();
        self.status.clear();
        self.warnings.clear();
        self.stages.clear();
        self.question = None;
        self.log.clear();
        self.report = Export::default();
        self.show_log = false;
        self.progress = 0.;
        self.inventory = Inventory::default();
        self.scan = Some(process::scan(ctx.clone(), self.dry));
        self.back_to(2);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_only_preferences_and_preserves_windows_protection() {
        let mut f = Form::new("ru", false);
        f.password = "sensitive".into();
        f.pass = "sensitive".into();
        f.disk = "/dev/vda".into();
        f.ntfs = "/dev/vda3".into();
        f.confirm_disk(&demo(), true);
        f.accepted = true;
        let mut data = preferences(&f, "45");
        assert!(!data.to_string().contains("sensitive"));
        assert!(!data.to_string().contains("/dev/"));
        let restored = restore(&data, "45", true, true).unwrap();
        assert_eq!(restored.mode, "alongside");
        assert!(restored.keep_windows && restored.disk.is_empty());
        assert!(!restored.disk_confirmed(&demo(), true) && !restored.accepted);
        assert!(restore(&data, "46", true, false).is_none());
        data["apps"] = json!(["unknown"]);
        assert!(restore(&data, "45", true, false).is_none());
    }
    #[test]
    fn retry_forces_rescan_and_new_consent() {
        let ctx = egui::Context::default();
        let mut w = Wizard::new(&ctx, true, "ru");
        w.scan = None;
        w.page = 11;
        w.error = "failed".into();
        w.f.disk = "/dev/vda".into();
        w.f.confirm_disk(&demo(), true);
        for phase in ["interrupted", "downloading", "windows-resize"] {
            w.inventory.recovery = phase.into();
            w.retry(&ctx);
            assert_eq!(w.page, 11);
        }
        w.inventory.recovery.clear();
        w.retry(&ctx);
        assert_eq!(w.page, 2);
        assert!(w.scan.is_some() && w.f.disk.is_empty());
        assert!(!w.f.disk_confirmed(&demo(), true));
    }
}
