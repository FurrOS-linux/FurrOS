//! Only preferences survive a wizard crash. Storage selection and consent never do.
use super::*;
use std::fs;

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
    use std::io::Write;
    let file = path().ok_or(std::io::ErrorKind::NotFound)?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    out.write_all(preferences(f, version).to_string().as_bytes())?;
    out.sync_all()?;
    drop(out);
    fs::rename(temp, file)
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
        if self.job.is_some()
            || self.scan.is_some()
            || self.page != 11
            || self.error.is_empty()
            || !matches!(self.inventory.recovery.as_str(), "" | "verified" | "audited")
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
        f.confirmed = true;
        f.accepted = true;
        let mut data = preferences(&f, "45");
        assert!(!data.to_string().contains("sensitive"));
        assert!(!data.to_string().contains("/dev/"));
        let restored = restore(&data, "45", true, true).unwrap();
        assert_eq!(restored.mode, "alongside");
        assert!(restored.keep_windows && restored.disk.is_empty());
        assert!(!restored.confirmed && !restored.accepted);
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
        w.f.confirmed = true;
        w.f.typed = "/dev/vda".into();
        w.f.disk = w.f.typed.clone();
        for phase in ["interrupted", "downloading", "windows-resize"] {
            w.inventory.recovery = phase.into();
            w.retry(&ctx);
            assert_eq!(w.page, 11);
        }
        w.inventory.recovery.clear();
        w.retry(&ctx);
        assert_eq!(w.page, 2);
        assert!(w.scan.is_some() && w.f.disk.is_empty() && w.f.typed.is_empty() && !w.f.confirmed);
    }
}
