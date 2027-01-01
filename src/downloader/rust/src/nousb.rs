//! Windows USB-free boot checks. A missing measurement must not be interpreted
//! as a valid zero or as permission to change the partition layout.
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

mod disk;
#[cfg(test)]
mod tests;
pub mod view;

pub const MIB: u64 = 1 << 20;
pub const GIB: u64 = 1 << 30;
pub const MIN_RAM: u64 = 8 * GIB;
pub const RAM_RESERVE: u64 = 256 * MIB;
pub const MIN_ESP_FREE: u64 = 16 * MIB;
pub const MIN_UNALLOCATED: u64 = 24 * GIB;
pub const STAGING_MARGIN: u64 = GIB;
pub const EFI_GUID: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";

#[derive(Serialize, Clone, Copy, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Pass,
    Fail,
    Unknown,
}
impl State {
    pub fn key(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Unknown => "unknown",
        }
    }
}
use State::*;

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Check {
    pub key: &'static str,
    pub state: State,
    pub reason: &'static str,
    pub actual: Option<u64>,
    pub required: Option<u64>,
}
impl Check {
    fn new(key: &'static str, state: State, reason: &'static str) -> Self {
        Self {
            key,
            state,
            reason,
            actual: None,
            required: None,
        }
    }
    fn flag(key: &'static str, flag: Option<bool>, reason: &'static str) -> Self {
        let state = match flag {
            Some(true) => Pass,
            Some(false) => Fail,
            None => Unknown,
        };
        Self::new(key, state, reason)
    }
    fn minimum(
        key: &'static str,
        actual: Option<u64>,
        required: Option<u64>,
        reason: &'static str,
    ) -> Self {
        let mut c = Self::flag(key, actual.zip(required).map(|(a, r)| a >= r), reason);
        c.actual = actual;
        c.required = required;
        c
    }
    fn exactly_one(key: &'static str, count: usize, reason: &'static str) -> Self {
        Self {
            actual: Some(count as u64),
            required: Some(1),
            ..Self::flag(key, Some(count == 1), reason)
        }
    }
}

#[derive(Serialize, Debug, Eq, PartialEq)]
pub struct Partition {
    pub number: u64,
    pub drive: String,
    pub role: &'static str,
    pub offset: u64,
    pub size: u64,
}
#[derive(Serialize, Debug, Eq, PartialEq)]
pub struct Report {
    pub checks: Vec<Check>,
    pub elevated: Option<bool>,
    pub denied: Vec<String>,
    pub windows_disk: Option<u64>,
    pub windows_partitions: Vec<Partition>,
    pub hibernation: Option<bool>,
    pub fast_startup: Option<bool>,
}
impl Report {
    pub fn compatible(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(|c| c.state == Pass)
    }
    /// Live can start before free space for the final installation is reserved.
    pub fn boot_state(&self) -> State {
        let mut result = None;
        for check in self.checks.iter().filter(|c| c.key != "unallocated") {
            match check.state {
                Fail => return Fail,
                Unknown => result = Some(Unknown),
                Pass => {
                    result.get_or_insert(Pass);
                }
            }
        }
        result.unwrap_or(Unknown)
    }
    pub fn check(&self, key: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.key == key)
    }
}

fn positive(v: &Value) -> Option<u64> {
    v.as_u64().filter(|&n| n > 0)
}
fn fold(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_lowercase()
}
fn memory(s: &Value, iso_size: Option<u64>) -> Check {
    let installed = positive(&s["installed_memory"]).or_else(|| {
        let modules = s["memory_modules"].as_array()?;
        if modules.is_empty() {
            return None;
        }
        modules
            .iter()
            .try_fold(0u64, |sum, n| sum.checked_add(positive(n)?))
    });
    let visible = positive(&s["visible_memory"]);
    // Archiso's copytoram tmpfs is limited to 75% of usable RAM. The ISO
    // bounds the compressed root and provides headroom for the kernel.
    // DIMM capacity alone can miss memory reserved for integrated graphics.
    if installed.is_none_or(|bytes| bytes >= MIN_RAM) {
        let required = iso_size.and_then(|n| n.checked_mul(4)).map(|n| n.div_ceil(3));
        if let (Some(usable), Some(min)) = (visible.or(installed), required) {
            if usable < min {
                return Check::minimum("memory", Some(usable), Some(min), "memory_live");
            }
        }
    }
    if installed.is_none() {
        if let Some(visible) = visible {
            let mut c = Check::minimum(
                "memory",
                Some(visible),
                Some(MIN_RAM - RAM_RESERVE),
                "memory_reserved",
            );
            if c.state == Fail {
                c.state = Unknown;
            }
            return c;
        }
    }
    Check::minimum("memory", installed, Some(MIN_RAM), "")
}

fn encryption(v: &Value) -> Check {
    let conversion = fold(&v["conversion"]);
    let protection = fold(&v["protection"]);
    let percent = v["percent"].as_u64();
    let state = if matches!(
        conversion.as_str(),
        "fullyencrypted"
            | "encryptioninprogress"
            | "decryptioninprogress"
            | "encryptionpaused"
            | "decryptionpaused"
            | "1"
            | "2"
            | "3"
            | "4"
            | "5"
    ) || matches!(protection.as_str(), "on" | "1")
        || matches!(percent, Some(1..=100))
    {
        Fail
    } else if matches!(conversion.as_str(), "fullydecrypted" | "0")
        && matches!(protection.as_str(), "off" | "0")
        && matches!(fold(&v["method"]).as_str(), "none" | "0")
        && percent == Some(0)
    {
        Pass
    } else {
        Unknown
    };
    Check::new("encryption", state, "")
}

pub fn assess(s: &Value, iso_size: Option<u64>) -> Report {
    let mode = fold(&s["firmware"]);
    let firmware = Check::flag(
        "firmware",
        match mode.as_str() {
            "uefi" => Some(true),
            "legacy" => Some(false),
            _ => None,
        },
        "",
    );
    let secure = Check::flag(
        "secure_boot",
        if mode == "uefi" {
            s["secure_boot"].as_bool().map(|b| !b)
        } else {
            None
        },
        "",
    );
    let (disk, one) = disk::present(s);
    let gpt = disk::style(disk);
    let parts = if gpt.state == Pass {
        disk.and_then(|d| disk::partitions(s, d))
    } else {
        None
    };
    let (esp, capacity) = disk::esp(parts.as_deref(), &s["esp_volume"]);
    let (ntfs, dirty, encrypted, free) = disk::volume(s, parts.as_deref());
    let needed = iso_size
        .filter(|&n| n > 0)
        .and_then(|n| n.checked_add(STAGING_MARGIN));
    let staging = Check::minimum(
        "windows_free",
        free,
        needed,
        if needed.is_none() { "image_size" } else { "" },
    );
    let extent = parts
        .as_deref()
        .zip(disk)
        .and_then(|(p, d)| disk::extent(p, d));
    let gap = Check::minimum("unallocated", extent, Some(MIN_UNALLOCATED), "");
    let (windows_disk, windows_partitions) = disk::layout(s);
    let denied = s["denied"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|f| {
            matches!(
                *f,
                "disk" | "partitions" | "esp_free" | "windows_volume" | "encryption"
            )
        })
        .map(String::from)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Report {
        checks: vec![
            firmware,
            secure,
            memory(s, iso_size),
            one,
            gpt,
            esp,
            capacity,
            ntfs,
            dirty,
            encrypted,
            staging,
            gap,
        ],
        elevated: s["elevated"].as_bool(),
        denied,
        windows_disk,
        windows_partitions,
        hibernation: s["hibernation"].as_bool(),
        fast_startup: s["fast_startup"].as_bool(),
    }
}

#[cfg(windows)]
pub fn inventory() -> Value {
    use serde_json::json;
    use windows_sys::Win32::{
        System::SystemInformation::{
            GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX,
        },
        UI::Shell::IsUserAnAdmin,
    };
    let (mode, secure) = crate::boot::firmware();
    let mut kb = 0;
    let installed = if unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) } != 0 && kb != 0 {
        kb.checked_mul(1024)
    } else {
        None
    };
    let elevated = unsafe { IsUserAnAdmin() } != 0;
    let mut v = crate::windows::query(include_str!("nousb/inventory.ps1"), 15, 4 * 1024 * 1024)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    v["firmware"] = json!(mode);
    v["secure_boot"] = json!(secure);
    v["installed_memory"] = json!(installed);
    let mut ram: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    ram.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut ram) } != 0 && ram.ullTotalPhys != 0 {
        v["visible_memory"] = json!(ram.ullTotalPhys);
    }
    v["elevated"] = json!(elevated);
    v
}
#[cfg(not(windows))]
pub fn inventory() -> Value {
    Value::Null
}
