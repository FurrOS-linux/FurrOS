//! Firmware detection and manufacturer-specific boot help.
use serde_json::Value;
#[derive(Default, Debug, Eq, PartialEq)]
pub struct Computer {
    pub manufacturer: String,
    pub model: String,
    pub family: String,
    pub mode: String,
    pub secure_boot: Option<bool>,
}
pub fn clean_oem(v: &Value) -> String {
    let s=v.as_str().unwrap_or("").chars().filter(|c|!c.is_control() && !matches!(*c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(96).collect::<String>();
    if matches!(
        s.to_lowercase().as_str(),
        "" | "none"
            | "n/a"
            | "not applicable"
            | "to be filled by o.e.m."
            | "default string"
            | "system manufacturer"
            | "system product name"
            | "system version"
            | "oem"
            | "standard"
    ) {
        String::new()
    } else {
        s
    }
}
pub fn computer_from_oem(data: &Value, mode: &str, secure_boot: Option<bool>) -> Computer {
    let mut manufacturer = clean_oem(&data["manufacturer"]);
    let mut model = clean_oem(&data["model"]);
    let board = clean_oem(&data["board_maker"]);
    if manufacturer.is_empty() && !board.is_empty() {
        manufacturer = board;
        model = clean_oem(&data["board_model"]);
    }
    let maker = manufacturer.to_lowercase();
    let starts = |patterns: &[&str]| patterns.iter().any(|p| maker.starts_with(p));
    let family = if starts(&["dell", "alienware"]) {
        "dell"
    } else if matches!(
        maker.as_str(),
        "hp" | "hp inc." | "hewlett-packard" | "hewlett packard" | "compaq"
    ) {
        "hp"
    } else if starts(&["lenovo"]) {
        let models = [
            model.to_lowercase(),
            clean_oem(&data["family"]).to_lowercase(),
        ];
        if models.iter().any(|s| {
            ["thinkpad", "thinkcentre", "thinkstation"]
                .iter()
                .any(|p| s.starts_with(p))
        }) {
            "lenovo_think"
        } else if models.iter().any(|s| s.starts_with("ideapad")) {
            "lenovo_idea"
        } else {
            "lenovo"
        }
    } else if starts(&["asus"]) {
        "asus"
    } else if starts(&["acer"]) {
        "acer"
    } else if maker == "msi" || starts(&["micro-star", "micro star"]) {
        "msi"
    } else if starts(&["gigabyte"]) {
        "gigabyte"
    } else {
        "generic"
    };
    Computer {
        manufacturer,
        model,
        family: family.to_owned(),
        mode: mode.to_owned(),
        secure_boot,
    }
}

pub mod guide;
pub mod power;

#[cfg(windows)]
pub(crate) fn firmware() -> (&'static str, Option<bool>) {
    use crate::windows::wide;
    use windows_sys::Win32::System::{
        Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD},
        SystemInformation::{FirmwareTypeBios, FirmwareTypeUefi, GetFirmwareType},
    };
    let mut ty = 0;
    let mode = if unsafe { GetFirmwareType(&mut ty) } == 0 {
        "unknown"
    } else if ty == FirmwareTypeBios {
        "legacy"
    } else if ty == FirmwareTypeUefi {
        "uefi"
    } else {
        "unknown"
    };
    let secure = if mode == "uefi" {
        let mut num = 0u32;
        let mut size = 4;
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                wide(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State").as_ptr(),
                wide("UEFISecureBootEnabled").as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut num as *mut u32).cast(),
                &mut size,
            )
        };
        (rc == 0 && size == 4 && num <= 1).then_some(num == 1)
    } else {
        None
    };
    (mode, secure)
}
#[cfg(windows)]
pub fn detect() -> Computer {
    let (mode, secure) = firmware();
    let fields = crate::windows::query(include_str!("boot/pc.ps1"), 8, 65536)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_default();
    computer_from_oem(&fields, mode, secure)
}
#[cfg(not(windows))]
pub fn detect() -> Computer {
    computer_from_oem(&Value::Null, "unknown", None)
}
