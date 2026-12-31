use super::*;
#[path = "../../rust/space.rs"]
mod space;
#[path = "../../rust/ubuntu_apps.rs"]
pub mod ubuntu_apps;
pub const GIB: u64 = 1 << 30;
pub fn large_enough(disk: &Value) -> bool {
    disk["size"].as_u64().unwrap_or_default() >= 20 * GIB
}
pub const DISK_TOO_SMALL: &str = "Диск меньше 20 ГиБ. Выбери другой диск.";
pub fn boot_bytes() -> u64 {
    space::boot_bytes(super::ubuntu())
}
pub const ESP: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
pub const MSR: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
pub fn disk_size(bytes: u64) -> String {
    const MIB: u64 = 1 << 20;
    if bytes >= GIB {
        format!("{:.1} GiB", bytes as f64 / GIB as f64)
    } else if bytes.is_multiple_of(MIB) {
        format!("{} MiB", bytes / MIB)
    } else if bytes < MIB {
        "<1 MiB".into()
    } else {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    }
}
pub fn volume_size(v: &Value) -> String {
    disk_size(v.as_u64().unwrap_or_default())
}
pub fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
pub fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn min_password() -> usize {
    cat()["min_password"]
        .as_u64()
        .expect("password policy missing") as usize
}
pub fn select(list: &mut Vec<String>, id: &str, yes: bool) {
    list.retain(|i| i != id);
    if yes {
        list.push(id.into());
    }
}
// A device path can be reused. Keep consent local to the exact inventory and
// partitioning choices displayed to the user. Never persist it in preferences.
struct DiskConfirmation {
    disk: Value,
    choices: Value,
}

#[derive(Default)]
pub struct Form {
    pub lang: String,
    pub locale: String,
    pub timezone: String,
    pub layouts: Vec<String>,
    pub toggle: String,
    pub accepted: bool,
    pub offline: bool,
    pub desktop: String,
    pub desktop_chosen: bool,
    pub kernel: String,
    pub apps: Vec<String>,
    pub mode: String,
    pub keep_windows: bool,
    pub disk: String,
    pub boot: String,
    pub root: String,
    pub esp: String,
    pub ntfs: String,
    pub give: u64,
    pub allocation_gib: Option<u64>,
    pub fs: String,
    pub swap: String,
    pub swap_mb: u64,
    pub encrypt: bool,
    pub pass: String,
    pub repeat: String,
    pub wall: String,
    pub video: String,
    pub academy: bool,
    pub fastfetch: bool,
    pub username: String,
    pub fullname: String,
    pub host: String,
    pub password: String,
    pub again: String,
    pub auto: bool,
    pub lock: bool,
    confirmation: Option<DiskConfirmation>,
    pub typed: String,
}
#[test]
fn desktop_suggestion_follows_memory_and_keeps_manual_choices() {
    for (ram, expected) in [(0, "kde"), (1536, "xfce"), (4095, "xfce"), (4096, "kde")] {
        let mut f = Form::new("ru", false);
        f.suggest_light_desktop(ram);
        assert_eq!(f.desktop, expected);
        f.desktop = "kde".into();
        f.desktop_chosen = true;
        f.suggest_light_desktop(2048);
        assert_eq!(f.desktop, "kde");
        f.edition(true);
        assert_eq!(f.desktop, "xfce");
        f.edition(false);
        f.suggest_light_desktop(2048);
        assert_eq!(f.desktop, "xfce");
    }
}
impl Form {
    pub fn new(lang: &str, offline: bool) -> Self {
        let mut f = Self {
            toggle: "grp:alt_shift_toggle".into(),
            kernel: "linux".into(),
            fs: "btrfs".into(),
            swap: "zram".into(),
            swap_mb: 4096,
            wall: "furros-yuki.png".into(),
            host: "furros".into(),
            lock: true,
            academy: true,
            fastfetch: true,
            give: 20,
            allocation_gib: None,
            ..Self::default()
        };
        f.language(lang);
        f.edition(offline);
        f
    }
    pub fn language(&mut self, lang: &str) {
        self.lang = lang.to_owned();
        let data = &cat()["languages"][lang];
        self.locale = s(&data[0]).into();
        self.layouts = rows(&data[2]).iter().map(|v| s(v).to_owned()).collect();
        self.timezone = s(&data[3]).into();
        self.accepted = false;
    }
    pub fn prefer_xfce(&self, ram_mib: u64) -> bool {
        (1..4096).contains(&ram_mib) || (self.offline && !super::ubuntu())
    }
    pub fn suggest_light_desktop(&mut self, ram_mib: u64) {
        // A hardware rescan must not undo the user's choice or restored settings.
        if self.prefer_xfce(ram_mib) && !self.desktop_chosen && self.desktop == "kde" {
            self.desktop = "xfce".into();
            self.video.clear();
        }
    }
    pub fn edition(&mut self, offline: bool) {
        self.desktop_chosen = false;
        self.offline = offline;
        self.desktop = if offline { "xfce" } else { "kde" }.into();
        if !rows(&cat()["kernels"])
            .iter()
            .any(|row| row["id"] == self.kernel)
        {
            self.kernel = "linux".into();
        }
        self.video.clear();
        self.apps = rows(&cat()["apps"])
            .iter()
            .filter(|v| {
                !offline && v["default"] == true && (v["id"] != "snapshots" || self.fs == "btrfs")
            })
            .map(|v| s(&v["id"]).to_owned())
            .collect();
    }
    /// Arch resolves optional bundles against its local cache and offers to
    /// skip missing ones. Casper downloads extra debs before partitioning.
    /// Flatpak-only selections are queued for the first online session.
    pub fn requires_network(&self, ubuntu: bool) -> bool {
        !self.offline || (ubuntu && self.apps.iter().any(|id| Self::needs_download(id)))
    }
    pub fn needs_download(id: &str) -> bool {
        ubuntu_apps::selection(id).is_none_or(|(origin, _)| origin == ubuntu_apps::Source::Archive)
    }
    pub fn clear_disk(&mut self) {
        self.disk.clear();
        self.mode = if self.keep_windows { "alongside" } else { "" }.into();
        self.reset_partitions();
    }
    pub fn reset_partitions(&mut self) {
        self.root.clear();
        self.boot.clear();
        self.esp.clear();
        self.ntfs.clear();
        self.clear_confirmation();
        self.give = 20;
        self.allocation_gib = None;
    }
    pub fn disk_row<'a>(&self, disks: &'a [Value]) -> Option<&'a Value> {
        disks.iter().find(|d| d["path"] == self.disk)
    }
    /// Only reuse a unique, unmounted EFI filesystem on the disk that the
    /// user already chose. Never infer a partition to shrink or format.
    pub fn suggest_esp(&mut self, disk: &Value) {
        if self.mode != "alongside"
            || !self.esp.is_empty()
            || disk["path"] != self.disk
            || disk["gpt"] != true
        {
            return;
        }
        let mut candidates = rows(&disk["parts"])
            .iter()
            .filter(|part| Self::is_esp(part));
        let Some(first) = candidates.next() else {
            return;
        };
        if candidates.next().is_none() && self.eligible(first, "esp") {
            self.esp = s(&first["path"]).to_owned();
        }
    }

    pub fn space_hint(&self, disk: &Value) -> Option<&'static str> {
        if self.mode != "alongside" {
            return None;
        }
        if disk["gpt"] != true {
            return Some("Для установки рядом с Windows нужен диск с разметкой GPT.");
        }
        if disk["gap_unavailable"] == true {
            return Some("Не удалось прочитать свободные области диска. Обнови список дисков.");
        }
        if disk["free"].as_u64().unwrap_or_default() >= 20 * GIB {
            return None;
        }
        if self.keep_windows {
            return Some("Освободи не менее 20 ГиБ нераспределённого места через управление дисками Windows и запусти установку снова.");
        }
        let parts = rows(&disk["parts"]);
        if parts
            .iter()
            .any(|part| part["room"].as_u64().unwrap_or_default() >= 20 * GIB)
        {
            return None;
        }
        if parts
            .iter()
            .any(|part| s(&part["fstype"]).eq_ignore_ascii_case("bitlocker"))
        {
            return Some("Установщик не сжимает разделы BitLocker. Освободи не менее 20 ГиБ через «Управление дисками» в Windows.");
        }
        if parts
            .iter()
            .any(|part| part["ntfs_alignment_unavailable"] == true)
        {
            return Some("Границы NTFS не позволяют безопасно выделить выбранный объём. Освободи место через «Управление дисками» в Windows.");
        }
        if parts.iter().any(|part| {
            part["fstype"] == "ntfs"
                && part["size"].as_u64().unwrap_or(0) >= 30 * GIB
                && part["room"].is_null()
        }) {
            return Some("Безопасное сжатие NTFS не подтверждено. Проверь диск в Windows, полностью выключи компьютер и повтори проверку.");
        }
        Some("Нужна непрерывная свободная область от 20 ГиБ. Сейчас подходящего места нет.")
    }
    pub fn target(&self) -> &str {
        if self.mode == "manual" {
            &self.root
        } else {
            &self.disk
        }
    }
    fn disk_choices(&self, uefi: bool) -> Value {
        json!({
            "uefi": uefi, "mode": self.mode, "keep_windows": self.keep_windows,
            "root": self.root, "esp": self.esp, "boot": self.boot,
            "ntfs": self.ntfs, "shrink_gib": self.give, "free_gib": self.allocation_gib,
            "filesystem": self.fs, "encrypt": self.encrypt,
        })
    }

    pub fn clear_confirmation(&mut self) {
        self.confirmation = None;
        self.typed.clear();
    }

    pub fn confirm_disk(&mut self, disks: &[Value], uefi: bool) {
        self.confirmation = self.disk_row(disks).map(|d| DiskConfirmation {
            disk: d.clone(),
            choices: self.disk_choices(uefi),
        });
    }

    pub fn disk_confirmed(&self, disks: &[Value], uefi: bool) -> bool {
        self.confirmation.as_ref().is_some_and(|c| {
            self.disk_row(disks) == Some(&c.disk) && self.disk_choices(uefi) == c.choices
        })
    }

    pub fn invalidate_stale_confirmation(&mut self, disks: &[Value], uefi: bool) {
        if self.confirmation.is_some() && !self.disk_confirmed(disks, uefi) {
            self.clear_confirmation();
        }
    }

    pub fn is_esp(part: &Value) -> bool {
        s(&part["parttype"]).eq_ignore_ascii_case(ESP)
            && s(&part["fstype"]).eq_ignore_ascii_case("vfat")
    }
    pub fn eligible(&self, part: &Value, role: &str) -> bool {
        let ty = s(&part["parttype"]).to_lowercase();
        let fs = s(&part["fstype"]).to_lowercase();
        let size = part["size"].as_u64().unwrap_or(0);
        if !part["mountpoint"].is_null() {
            return false;
        }
        if role == "esp" {
            return Self::is_esp(part);
        }
        if matches!(
            ty.as_str(),
            ESP | MSR | "de94bba4-06d1-4d40-a16a-bfd50179d6ac" | "0x27"
        ) || matches!(fs.as_str(), "ntfs" | "ntfs3" | "bitlocker")
            || size
                < if role == "boot" {
                    boot_bytes()
                } else {
                    20 * GIB
                }
        {
            return false;
        }
        if !self.encrypt {
            return role == "root";
        }
        rows(&cat()["linux_parts"]).iter().any(|id| id == &ty)
            && (matches!(fs.as_str(), "" | "ext2" | "ext3" | "ext4")
                || (role == "root"
                    && matches!(fs.as_str(), "btrfs" | "f2fs" | "xfs" | "crypto_luks")))
    }
    pub fn mode_allowed(&self, mode: &str, uefi: bool) -> bool {
        if self.keep_windows {
            return uefi && mode == "alongside";
        }
        mode == "whole" || (uefi && matches!(mode, "alongside" | "manual"))
    }
    pub fn estimated_install_mib(&self) -> u64 {
        space::estimate_mib(
            cat(),
            super::ubuntu(),
            &self.desktop,
            &self.apps.iter().map(String::as_str).collect::<Vec<_>>(),
            self.fs == "btrfs",
            if self.swap == "file" { self.swap_mb } else { 0 },
        )
    }

    pub fn fits_root(&self, disk: &Value, uefi: bool) -> bool {
        self.estimated_root_bytes(disk, uefi)
            .is_some_and(|capacity| space::fits(capacity, self.estimated_install_mib(), 0))
    }

    pub fn estimated_root_bytes(&self, disk: &Value, uefi: bool) -> Option<u64> {
        match self.mode.as_str() {
            "whole" => space::whole_root_bytes(disk["size"].as_u64()?, super::ubuntu(), uefi),
            "manual" => rows(&disk["parts"])
                .iter()
                .find(|part| part["path"] == self.root && self.eligible(part, "root"))?["size"]
                .as_u64(),
            "alongside" => {
                let amount = if disk["free"].as_u64().unwrap_or(0) >= 20 * GIB {
                    self.free_allocation(disk)?
                } else {
                    if self.keep_windows || self.give < 20 {
                        return None;
                    }
                    let source = rows(&disk["parts"]).iter().find(|part| {
                        part["path"] == self.ntfs
                            && part["fstype"] == "ntfs"
                            && part["room"].as_u64().unwrap_or(0) / GIB >= self.give
                    })?;
                    let bytes = self.give.checked_mul(GIB)?;
                    source["size"].as_u64()?.checked_sub(bytes)?;
                    bytes
                };
                amount.checked_sub(if self.fs == "btrfs" && !self.encrypt {
                    0
                } else {
                    boot_bytes()
                })
            }
            _ => None,
        }
    }

    pub fn free_allocation(&self, d: &Value) -> Option<u64> {
        let free = d["free"].as_u64()?;
        let size = match self.allocation_gib {
            Some(gib) => gib.checked_mul(GIB)?,
            None => free,
        };
        (size >= 20 * GIB && size <= free && size % (1 << 20) == 0).then_some(size)
    }

    pub fn layout_preview(&self, d: &Value, uefi: bool) -> Option<String> {
        let fs = if self.encrypt {
            format!("LUKS2 · {}", self.fs)
        } else {
            self.fs.clone()
        };
        match self.mode.as_str() {
            "whole" => {
                let bios = if uefi { "" } else { "BIOS boot 1 MiB   ·   " };
                Some(format!(
                    "{bios}EFI {} GiB (FAT32)   ·   / {fs}",
                    boot_bytes() / GIB
                ))
            }
            "alongside" if uefi && !self.esp.is_empty() => {
                let free = d["free"].as_u64()?;
                let (size, ntfs) = if free >= 20 * GIB {
                    (self.free_allocation(d)?, String::new())
                } else {
                    let bytes = self.give.checked_mul(GIB)?;
                    let row = rows(&d["parts"])
                        .iter()
                        .find(|r| r["path"] == self.ntfs && r["fstype"] == "ntfs")?;
                    if self.keep_windows || bytes < 20 * GIB || row["room"].as_u64()? < bytes {
                        return None;
                    }
                    let remaining = row["size"].as_u64()?.checked_sub(bytes)?;
                    (
                        bytes,
                        format!(
                            "{} NTFS · {} {}   ·   ",
                            self.ntfs,
                            tr(&self.lang, "Уменьшить до"),
                            disk_size(remaining)
                        ),
                    )
                };
                let (boot, root) = if self.fs == "btrfs" && !self.encrypt {
                    (String::new(), size)
                } else {
                    let bytes = boot_bytes();
                    (
                        format!("/boot {} GiB   ·   ", bytes / GIB),
                        size.checked_sub(bytes)?,
                    )
                };
                Some(format!(
                    "{ntfs}EFI {}   ·   {boot}/ {fs} ≈ {}",
                    self.esp,
                    disk_size(root)
                ))
            }
            _ => None,
        }
    }
    pub fn disk_valid(&self, disks: &[Value], uefi: bool) -> bool {
        if !self.mode_allowed(&self.mode, uefi) || (self.keep_windows && !self.ntfs.is_empty()) {
            return false;
        }
        if self.encrypt
            && (self.pass != self.repeat
                || self.pass.len() < 6
                || !self.pass.bytes().all(|c| (32..=126).contains(&c)))
        {
            return false;
        }
        let Some(d) = self.disk_row(disks) else {
            return false;
        };
        let parts = rows(&d["parts"]);
        let chosen = |path: &str, role: &str| {
            parts
                .iter()
                .any(|part| part["path"] == path && self.eligible(part, role))
        };
        if self.mode == "whole" {
            return large_enough(d);
        }
        if !uefi || !chosen(&self.esp, "esp") {
            return false;
        }
        match self.mode.as_str() {
            "manual" => {
                chosen(&self.root, "root")
                    && (!self.encrypt || (self.root != self.boot && chosen(&self.boot, "boot")))
            }
            "alongside" => {
                d["gpt"] == true
                    && d["gap_unavailable"] != true
                    && if d["free"].as_u64().unwrap_or(0) >= 20 * GIB {
                        self.free_allocation(d).is_some()
                    } else {
                        !self.keep_windows
                            && parts.iter().any(|part| {
                                part["path"] == self.ntfs
                                    && part["fstype"] == "ntfs"
                                    && self.give >= 20
                                    && part["room"].as_u64().unwrap_or(0) / GIB >= self.give
                            })
                    }
            }
            _ => false,
        }
    }
    pub fn account_valid(&self) -> bool {
        account_name::available(&self.username)
            && !self.fullname.contains(':')
            && !self.fullname.chars().any(char::is_control)
            && !self.host.is_empty()
            && self.host.len() <= 63
            && self
                .host
                .bytes()
                .enumerate()
                .all(|(i, b)| b.is_ascii_alphanumeric() || (i > 0 && b == b'-'))
            && self.password == self.again
            && self.password.chars().count() >= min_password()
            && !self.password.contains(['\n', '\r', '\0'])
    }
    pub fn plan(&self, disks: &[Value], uefi: bool) -> Option<Value> {
        if !self.accepted
            || !self.disk_confirmed(disks, uefi)
            || self.typed != self.target()
            || !self.account_valid()
            || !self.disk_valid(disks, uefi)
            || self.layouts.is_empty()
        {
            return None;
        }
        let d = self.disk_row(disks)?;
        if !self.fits_root(d, uefi) {
            return None;
        }
        let mut plan = json!({"mode":self.mode,"disk":self.disk,"ui_lang":self.lang,"locale":self.locale,"timezone":self.timezone,"layouts":self.layouts,"layout_toggle":self.toggle,
            "offline":self.offline,"desktop":self.desktop,"kernel":self.kernel,"apps":[],"live_apps":[],
            "filesystem":self.fs,"encrypt":self.encrypt,"swap":self.swap,"swap_size_mb":self.swap_mb,
            "academy":self.academy,"fastfetch":self.fastfetch,"wallpaper":self.wall,"wallpaper_video":self.video,"username":self.username,"hostname":self.host,"password":self.password,
            "fullname":if self.fullname.is_empty(){&self.username}else{&self.fullname},"autologin":self.auto && self.desktop!="console","lock_root":self.lock});
        plan[if self.offline { "live_apps" } else { "apps" }] = json!(self.apps);
        if self.encrypt {
            plan["encrypt_password"] = json!(self.pass);
        }
        let mut targets = Vec::new();
        if self.mode != "manual" {
            targets.push(d);
        }
        if self.mode != "whole" {
            let part = |p: &str| rows(&d["parts"]).iter().find(|x| x["path"] == p);
            targets.push(part(&self.esp)?);
            plan["esp"] = json!(self.esp);
            if self.mode == "manual" {
                targets.push(part(&self.root)?);
                plan["root_part"] = json!(self.root);
                if self.encrypt {
                    targets.push(part(&self.boot)?);
                    plan["boot_part"] = json!(self.boot);
                    plan["manual_luks_format"] = json!([self.root, self.boot]);
                }
            } else if d["free"].as_u64().unwrap_or(0) < 20 * GIB {
                targets.push(part(&self.ntfs)?);
                plan["shrink"] = json!({"part":self.ntfs,"bytes":self.give.checked_mul(GIB)?});
            } else {
                plan["allocation_bytes"] = json!(self.free_allocation(d)?);
                if d["gap"].is_object() {
                    plan["confirmed_gap"] = d["gap"].clone();
                }
            }
        }
        let mut devices = json!({});
        for row in targets {
            devices[s(&row["path"])] = json!([d["seq"], row["partuuid"], row["size"]]);
        }
        plan["confirmed_devices"] = devices;
        Some(plan)
    }
}
pub fn demo() -> Vec<Value> {
    vec![
        json!({"path":"/dev/vda","model":"VBOX HARDDISK","tran":"sata","seq":"1","size":256*GIB,"windows":true,"gpt":true,"free":0,"parts":[
        {"path":"/dev/vda1","start":2048,"size":GIB,"fstype":"vfat","parttype":ESP},
        {"path":"/dev/vda2","start":GIB/512 + 2048,"size":120*GIB,"fstype":"ntfs","room":60*GIB},
        {"path":"/dev/vda3","start":121*GIB/512 + 2048,"size":100*GIB,"fstype":"ext4","parttype":"83"},
        {"path":"/dev/vda4","start":221*GIB/512 + 2048,"size":2*GIB,"fstype":"ext4","parttype":"83"}]}),
        json!({"path":"/dev/nvme0n1","model":"Samsung SSD 980","tran":"nvme","seq":"2","size":512*GIB,"gpt":false,"free":512*GIB,"parts":[]}),
        json!({"path":"/dev/sdb","model":"Crucial MX500","tran":"sata","seq":"3","size":512*GIB,"gpt":true,"free":35*GIB,"gap":{"unit":512,"range":[477*GIB/512,512*GIB/512-1]},"parts":[
            {"path":"/dev/sdb1","start":2048,"size":GIB,"fstype":"vfat","parttype":ESP},
            {"path":"/dev/sdb2","start":GIB/512 + 2048,"size":300*GIB,"fstype":"ext4","label":"arch"},
            {"path":"/dev/sdb3","start":301*GIB/512 + 2048,"size":175*GIB,"fstype":"ext4"}]}),
    ]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_partitions_and_leftover_space_keep_their_size() {
        for (bytes, expected) in [
            (0, "0 MiB"),
            (512 << 10, "<1 MiB"),
            (1536 << 10, "1.5 MiB"),
            (16 << 20, "16 MiB"),
            (260 << 20, "260 MiB"),
            (512 << 20, "512 MiB"),
            (GIB, "1.0 GiB"),
            (2 * GIB, "2.0 GiB"),
            (72 * GIB, "72.0 GiB"),
        ] {
            assert_eq!(volume_size(&json!(bytes)), expected);
        }
    }

    fn ready() -> Form {
        let mut f = Form::new("ru", true);
        f.disk = "/dev/vda".into();
        f.mode = "whole".into();
        f.username = "tester".into();
        f.password = "test-pass".into();
        f.again = f.password.clone();
        f.accepted = true;
        f.confirm_disk(&demo(), true);
        f.typed = f.disk.clone();
        f
    }
    #[test]
    fn existing_system_group_blocks_confirmation() {
        let mut f = ready();
        f.username = "audio".into();
        assert!(!f.account_valid());
        f.username = "audio-47".into();
        assert!(f.account_valid());
    }

    #[test]
    fn account_password_requires_four_matching_characters() {
        let mut f = ready();
        for (password, valid) in [
            ("123", false),
            ("кот", false),
            ("1234", true),
            ("котя", true),
        ] {
            f.password = password.into();
            f.again = f.password.clone();
            assert_eq!(f.account_valid(), valid);
        }
        f.again = "1234".into();
        assert!(!f.account_valid());
    }

    #[test]
    fn arch_plan_sends_selected_default_in_both_editions() {
        let kernels = ["linux", "linux-zen", "linux-lts", "linux-cachyos"];
        let catalog = rows(&cat()["kernels"]);
        assert_eq!(
            catalog.iter().map(|row| s(&row["id"])).collect::<Vec<_>>(),
            kernels
        );
        let mut f = ready();
        let disks = demo();
        for offline in [true, false] {
            f.edition(offline);
            for id in kernels {
                f.kernel = id.into();
                let plan = f.plan(&disks, true).unwrap();
                assert_eq!(plan["kernel"], id);
                assert_eq!(plan["offline"], offline);
            }
        }
    }

    #[test]
    fn arch_edition_keeps_the_selected_default() {
        let mut f = ready();
        for row in rows(&cat()["kernels"]) {
            let id = s(&row["id"]);
            f.kernel = id.into();
            for offline in [true, false] {
                f.edition(offline);
                assert_eq!(f.kernel, id);
            }
        }
        f.kernel = "unavailable".into();
        f.edition(true);
        assert_eq!(f.kernel, "linux");
    }

    #[test]
    fn estimate_tracks_selected_options_and_counts_each_bundle_once() {
        let mut f = ready();
        f.desktop = "console".into();
        f.apps.clear();
        f.swap = "none".into();
        let base = f.estimated_install_mib();
        f.desktop = "kde".into();
        assert!(f.estimated_install_mib() > base);
        f.apps = vec!["office".into(), "office".into()];
        let apps = f.estimated_install_mib();
        f.apps.pop();
        assert_eq!(f.estimated_install_mib(), apps);
        f.swap = "file".into();
        assert_eq!(f.estimated_install_mib(), apps + 4096);
    }

    #[test]
    fn estimate_excludes_overlapping_build_tools_and_unavailable_snapshots() {
        let mut f = ready();
        f.fs = "ext4".into();
        f.apps = vec!["dev".into()];
        let development = f.estimated_install_mib();
        f.apps.extend(["aur".into(), "snapshots".into()]);
        assert_eq!(f.estimated_install_mib(), development);
        f.fs = "btrfs".into();
        assert!(f.estimated_install_mib() > development);
    }

    #[test]
    fn appearance_settings_reach_the_worker() {
        let mut f = ready();
        assert_eq!(f.plan(&demo(), true).unwrap()["academy"], true);
        f.academy = false;
        f.fastfetch = false;
        let p = f.plan(&demo(), true).unwrap();
        assert_eq!(p["academy"], false);
        assert_eq!(p["fastfetch"], false);
    }
    #[test]
    fn oversized_install_cannot_be_confirmed() {
        let mut f = ready();
        f.swap = "file".into();
        f.swap_mb = 256 * 1024;
        f.confirm_disk(&demo(), true);
        assert!(f.plan(&demo(), true).is_none());
    }
    #[test]
    fn exact_confirmation() {
        let mut f = ready();
        assert!(f.plan(&demo(), true).is_some());
        f.typed = "/dev/vdb".into();
        assert!(f.plan(&demo(), true).is_none());
        f.typed = f.disk.clone();
        f.accepted = false;
        assert!(f.plan(&demo(), true).is_none());
    }
    #[test]
    fn consent_never_follows_a_reused_device_path_or_edited_layout() {
        let mut f = ready();
        let mut disks = demo();
        f.mode = "manual".into();
        f.root = "/dev/vda3".into();
        f.esp = "/dev/vda1".into();
        f.typed = f.root.clone();
        assert!(f.plan(&disks, true).is_none());
        f.confirm_disk(&disks, true);
        assert!(f.plan(&disks, true).is_some());
        for field in ["seq", "partuuid", "size", "start", "esp", "mounted"] {
            let mut changed = disks.clone();
            let d = &mut changed[0];
            match field {
                "seq" => d["seq"] = json!("2"),
                "partuuid" => d["parts"][2]["partuuid"] = json!("recreated"),
                "size" => d["parts"][2]["size"] = json!(99 * GIB),
                "start" => d["parts"][2]["start"] = json!(121 * GIB / 512 + 4096),
                "esp" => d["parts"][0]["partuuid"] = json!("substituted"),
                _ => d["parts"][2]["mountpoint"] = json!("/media/test"),
            }
            assert!(!f.disk_confirmed(&changed, true), "{field}");
            assert!(f.plan(&changed, true).is_none(), "{field}");
        }
        disks.swap(0, 1);
        assert!(f.disk_confirmed(&disks, true));
        assert!(!f.disk_confirmed(&disks, false));
        f.fs = "ext4".into();
        assert!(f.plan(&disks, true).is_none());
        f.invalidate_stale_confirmation(&disks, true);
        f.fs = "btrfs".into();
        assert!(f.typed.is_empty() && !f.disk_confirmed(&disks, true));
    }

    #[test]
    fn changed_free_extent_requires_a_new_confirmation() {
        let mut f = ready();
        let mut disks = demo();
        f.disk = "/dev/sdb".into();
        f.mode = "alongside".into();
        f.esp = "/dev/sdb1".into();
        f.typed = f.disk.clone();
        f.confirm_disk(&disks, true);
        assert!(f.plan(&disks, true).is_some());
        disks[2]["gap"]["range"][0] = json!(477 * GIB / 512 + 2048);
        assert!(f.plan(&disks, true).is_none());
        f.invalidate_stale_confirmation(&disks, true);
        assert!(f.typed.is_empty());
    }

    #[test]
    fn partition_preview_tracks_current_limits() {
        let mut f = ready();
        let mut disks = demo();
        assert!(f
            .layout_preview(&disks[0], false)
            .unwrap()
            .contains("BIOS boot 1 MiB   ·   EFI 2 GiB"));
        assert_eq!(
            f.estimated_root_bytes(&disks[0], true),
            Some(254 * GIB - (2 << 20))
        );
        f.mode = "alongside".into();
        f.esp = "/dev/vda1".into();
        f.ntfs = "/dev/vda2".into();
        f.give = 40;
        f.fs = "ext4".into();
        let layout = f.layout_preview(&disks[0], true).unwrap();
        assert!(
            layout.contains("NTFS · Уменьшить до 80.0 GiB")
                && layout.contains("/boot 2 GiB")
                && layout.contains("38.0 GiB")
        );
        assert_eq!(f.estimated_root_bytes(&disks[0], true), Some(38 * GIB));
        disks[0]["parts"][1]["room"] = json!(25 * GIB);
        assert!(f.layout_preview(&disks[0], true).is_none());
        f.confirm_disk(&disks, true);
        assert!(f.plan(&disks, true).is_none());
        f.give = 25;
        assert!(f.plan(&disks, true).is_none());
        f.confirm_disk(&disks, true);
        assert_eq!(f.plan(&disks, true).unwrap()["shrink"]["bytes"], 25 * GIB);
        disks[0]["free"] = json!(40 * GIB);
        assert!(!f.layout_preview(&disks[0], true).unwrap().contains("NTFS"));
        assert!(f.plan(&disks, true).is_none());
        f.confirm_disk(&disks, true);
        assert!(f.plan(&disks, true).unwrap().get("shrink").is_none());
    }
    #[test]
    fn manual_boot_minimum_does_not_apply_to_a_shared_esp() {
        let mut f = ready();
        f.mode = "manual".into();
        f.encrypt = true;
        let mut d = demo();
        let parts = &mut d[0]["parts"];
        assert!(f.eligible(&parts[0], "esp"));
        assert!(f.eligible(&parts[3], "boot"));
        parts[3]["size"] = json!(2 * GIB - 1);
        assert!(!f.eligible(&parts[3], "boot"));
    }

    #[test]
    fn ubuntu_offline_defers_flatpaks_but_requires_apt_for_native_extras() {
        let mut f = ready();
        f.edition(true);
        assert!(!f.requires_network(true));
        f.apps = vec![
            "chat".into(),
            "flatpak".into(),
            "snapshots".into(),
            "bluetooth".into(),
            "a11y".into(),
        ];
        assert!(!f.requires_network(true));
        f.apps.push("office".into());
        assert!(f.requires_network(true));
        assert!(!f.requires_network(false));
        f.apps.retain(|a| !Form::needs_download(a));
        assert_eq!(
            f.apps,
            ["chat", "flatpak", "snapshots", "bluetooth", "a11y"]
        );
        f.edition(false);
        assert!(f.requires_network(true) && f.requires_network(false));
    }
    #[test]
    fn edition_change_clears_optional_apps() {
        let mut f = ready();
        f.fs = "ext4".into();
        f.confirm_disk(&demo(), true);
        for offline in [false, true, false] {
            f.edition(offline);
            for name in ["bypass-zapret2", "bypass-tgwsproxy"] {
                assert!(!f.apps.iter().any(|a| a == name));
                f.apps.push(name.into());
            }
            assert!(!f.apps.iter().any(|a| a == "snapshots"));
            let p = f.plan(&demo(), true).unwrap();
            assert_eq!(p[if offline { "apps" } else { "live_apps" }], json!([]));
            if offline {
                assert_eq!(
                    p["live_apps"],
                    json!(["bypass-zapret2", "bypass-tgwsproxy"])
                );
            }
        }
    }
    #[test]
    fn dual_boot() {
        let mut f = ready();
        f.mode = "alongside".into();
        f.esp = "/dev/vda1".into();
        f.ntfs = "/dev/vda2".into();
        f.give = 30;
        f.confirm_disk(&demo(), true);
        assert!(f.plan(&demo(), false).is_none());
        let p = f.plan(&demo(), true).unwrap();
        assert_eq!(p["shrink"]["bytes"], 30 * GIB);
        assert_eq!(p["confirmed_devices"].as_object().unwrap().len(), 3);
        f.give = 61;
        f.confirm_disk(&demo(), true);
        assert!(f.plan(&demo(), true).is_none());
    }
    #[test]
    fn manual_targets_exclude_windows_and_mounted_efi() {
        let f = ready();
        let d = demo().remove(0);
        let mut esp = d["parts"][0].clone();
        let mut root = d["parts"][2].clone();
        assert!(f.eligible(&esp, "esp"));
        esp["mountpoint"] = json!("/mnt/efi");
        assert!(!f.eligible(&esp, "esp"));
        assert!(f.eligible(&root, "root"));
        root["mountpoint"] = json!("/run/media/test");
        assert!(!f.eligible(&root, "root"));
        root["mountpoint"] = Value::Null;
        for fs in ["ntfs", "ntfs3", "BitLocker"] {
            root["fstype"] = json!(fs);
            assert!(!f.eligible(&root, "root"));
        }
        root["fstype"] = Value::Null;
        root["parttype"] = json!("de94bba4-06d1-4d40-a16a-bfd50179d6ac");
        assert!(!f.eligible(&root, "root"));
    }
    #[test]
    fn suggests_only_an_unambiguous_shared_esp_and_never_chooses_ntfs() {
        let mut f = ready();
        f.mode = "alongside".into();
        let mut d = demo().remove(0);
        f.disk = s(&d["path"]).into();
        f.reset_partitions();
        let esp = d["parts"][0].clone();
        d["parts"].as_array_mut().unwrap().push(esp);
        f.suggest_esp(&d);
        assert!(f.esp.is_empty());
        d["parts"].as_array_mut().unwrap().pop();
        d["parts"][0]["mountpoint"] = json!("/mnt");
        f.suggest_esp(&d);
        assert!(f.esp.is_empty());
        d["parts"][0]["mountpoint"] = Value::Null;
        f.suggest_esp(&d);
        assert_eq!(f.esp, "/dev/vda1");
        assert!(f.ntfs.is_empty());
        assert_eq!(f.space_hint(&d), None);
        d["parts"][1]["room"] = Value::Null;
        assert!(f.space_hint(&d).unwrap().contains("NTFS"));
        d["parts"][1]["ntfs_alignment_unavailable"] = json!(true);
        assert!(f.space_hint(&d).unwrap().contains("Границы NTFS"));
        d["parts"][1]["ntfs_alignment_unavailable"] = Value::Null;
        d["parts"][1]["fstype"] = json!("BitLocker");
        assert!(f.space_hint(&d).unwrap().contains("BitLocker"));
        d["free"] = json!(30 * GIB);
        assert!(f.space_hint(&d).is_none());
        d["gap_unavailable"] = json!(true);
        assert!(f.space_hint(&d).is_some());
        d["gpt"] = json!(false);
        assert!(f.space_hint(&d).unwrap().contains("GPT"));
    }
    #[test]
    fn keep_windows_disallows_shrink_and_other_modes() {
        let mut f = ready();
        f.keep_windows = true;
        assert!(!f.mode_allowed("manual", true));
        f.confirm_disk(&demo(), true);
        assert!(f.plan(&demo(), true).is_none());
        f.mode = "alongside".into();
        f.esp = "/dev/vda1".into();
        f.ntfs = "/dev/vda2".into();
        f.confirm_disk(&demo(), true);
        assert!(f.plan(&demo(), true).is_none());
        f.ntfs.clear();
        f.confirm_disk(&demo(), true);
        assert!(f.plan(&demo(), true).is_none());
        let mut disks = demo();
        disks[0]["free"] = json!(30 * GIB);
        f.confirm_disk(&disks, true);
        let plan = f.plan(&disks, true).unwrap();
        assert_eq!(plan["mode"], "alongside");
        assert!(plan.get("shrink").is_none());
        assert_eq!(plan["allocation_bytes"], 30 * GIB);
        disks[0]["gap"] = json!({"unit":512,"range":[2048,62916607],"bytes":30*GIB});
        f.allocation_gib = Some(24);
        assert!(f.plan(&disks, true).is_none());
        f.confirm_disk(&disks, true);
        let partial = f.plan(&disks, true).unwrap();
        assert_eq!(partial["allocation_bytes"], 24 * GIB);
        assert_eq!(partial["confirmed_gap"], disks[0]["gap"]);
        assert!(f.layout_preview(&disks[0], true).is_some());
        for invalid in [19, 31, u64::MAX] {
            f.allocation_gib = Some(invalid);
            f.confirm_disk(&disks, true);
            assert!(f.plan(&disks, true).is_none());
            assert!(f.layout_preview(&disks[0], true).is_none());
        }
        f.clear_disk();
        assert!(f.allocation_gib.is_none());
        assert_eq!(f.mode, "alongside");
    }
    #[test]
    fn encrypted_manual() {
        let mut f = ready();
        f.mode = "manual".into();
        f.root = "/dev/vda3".into();
        f.typed = f.root.clone();
        f.esp = "/dev/vda1".into();
        f.encrypt = true;
        f.pass = "test-key".into();
        f.repeat = f.pass.clone();
        f.confirm_disk(&demo(), true);
        assert!(f.plan(&demo(), true).is_none());
        f.boot = "/dev/vda4".into();
        f.confirm_disk(&demo(), true);
        let p = f.plan(&demo(), true).unwrap();
        assert_eq!(p["manual_luks_format"], json!([f.root, f.boot]));
        f.encrypt = false;
        assert!(f.plan(&demo(), true).is_none());
        f.confirm_disk(&demo(), true);
        let p = f.plan(&demo(), true).unwrap();
        assert!(p.get("encrypt_password").is_none());
        assert!(p.get("boot_part").is_none());
    }
}
