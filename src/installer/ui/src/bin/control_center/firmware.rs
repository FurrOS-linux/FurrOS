use std::{fs, io, path::Path};

const EFI: &str = "/sys/firmware/efi/efivars";
const LOADER_GUID: &str = "4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";
const THEME_VAR: &str = "FurrBootTheme-9868b1f9-c27c-4bbd-926e-76ef5b5ada1a";
pub(super) const ENTRIES: &[(&str, &str, &str)] = &[
    ("default-reset", "Загрузчик FurrBoot", ""),
    ("default-furros", "FurrOS", "furros.conf"),
    ("default-windows", "Windows", "auto-windows"),
];
pub(super) const TIMEOUTS: &[(&str, &str, &str)] = &[
    ("timeout-reset", "Конфигурация FurrBoot", ""),
    ("timeout-5", "5 с", "5"),
    ("timeout-10", "10 с", "10"),
    ("timeout-20", "20 с", "20"),
    ("timeout-30", "30 с", "30"),
    ("timeout-60", "60 с", "60"),
];
pub(super) const THEMES: &[(&str, &str, &str)] = &[
    ("theme-comic", "Комикс", "comic"),
    ("theme-neon", "Неон", "neon"),
    ("theme-pastel", "Пастель", "pastel"),
    ("theme-night", "Ночь", "night"),
    ("theme-forest", "Лес", "forest"),
    ("theme-mono", "Монохром", "mono"),
];

fn decode(bytes: &[u8]) -> Option<String> {
    if !(5..=65536).contains(&bytes.len()) || bytes.len() % 2 != 0 {
        return None;
    }
    let words: Vec<_> = bytes[4..]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    Some(
        String::from_utf16(&words)
            .ok()?
            .trim_end_matches('\0')
            .to_owned(),
    )
}

pub(super) fn loader_var(name: &str) -> String {
    use std::io::Read;
    let mut buffer = Vec::new();
    if fs::File::open(Path::new(EFI).join(format!("{name}-{LOADER_GUID}")))
        .and_then(|file| file.take(65537).read_to_end(&mut buffer))
        .is_err()
    {
        return String::new();
    }
    decode(&buffer).unwrap_or_default()
}

pub(super) fn action(id: &str) -> Option<Vec<&'static str>> {
    for (choices, command) in [
        (ENTRIES, "set-default"),
        (TIMEOUTS, "set-timeout"),
        (THEMES, ""),
    ] {
        if let Some((_, _, value)) = choices.iter().find(|row| row.0 == id) {
            return Some(if command.is_empty() {
                vec!["/usr/bin/sudo", "/usr/bin/furrboot-theme", value]
            } else {
                vec!["/usr/bin/sudo", "/usr/bin/bootctl", command, value]
            });
        }
    }
    match id {
        "repair" => Some(vec!["/usr/bin/sudo", "/usr/bin/furrboot-install"]),
        "repair-check" => Some(vec![
            "/usr/bin/sudo",
            "/usr/bin/furrboot-install",
            "--dry-run",
        ]),
        _ => None,
    }
}

fn compatible_efi(width: Option<&str>) -> bool {
    width.is_some_and(|s| s.trim() == "64")
}

pub(super) fn supports_furrboot() -> bool {
    compatible_efi(
        fs::read_to_string("/sys/firmware/efi/fw_platform_size")
            .ok()
            .as_deref(),
    )
}

pub(super) fn check(id: &str) -> io::Result<()> {
    let unavailable = || {
        io::Error::other(super::tr(
            "Действие недоступно для текущей системы или меню загрузки",
        ))
    };
    if (action(id).is_some()
        || id == "sprite"
        || (matches!(id, "boot" | "boot-check") && Path::new("/sys/firmware/efi").is_dir()))
        && !supports_furrboot()
    {
        return Err(unavailable());
    }
    if id.starts_with("default-") || id.starts_with("timeout-") {
        let entries = loader_var("LoaderEntries");
        if !loader_var("LoaderInfo").starts_with("FurrBoot ") || entries.is_empty() {
            return Err(unavailable());
        }
        if let Some((_, _, value)) = ENTRIES.iter().find(|row| row.0 == id) {
            if !value.is_empty() && !entries.split('\0').any(|entry| entry == *value) {
                return Err(unavailable());
            }
        }
    }
    if (id.starts_with("theme-") || matches!(id, "repair" | "repair-check" | "sprite"))
        && !Path::new(EFI).is_dir()
    {
        return Err(unavailable());
    }
    if id == "sprite" && !loader_var("LoaderInfo").starts_with("FurrBoot ") {
        return Err(unavailable());
    }
    if matches!(id, "repair" | "repair-check")
        && !Path::new("/usr/lib/furrboot/furrboot.efi").is_file()
    {
        return Err(unavailable());
    }
    Ok(())
}

fn theme() -> String {
    let raw = fs::read(Path::new(EFI).join(THEME_VAR)).unwrap_or_default();
    let value = raw
        .get(4..)
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .unwrap_or("comic")
        .trim_end_matches('\0');
    THEMES
        .iter()
        .find(|row| row.2 == value)
        .map_or("", |row| row.1)
        .into()
}

/// Read EFI variables on opening the page or returning from the terminal.
/// The privileged request independently re-checks them at execution time.
#[derive(Default)]
pub(super) struct Settings {
    pub loader: Option<super::background::Loader>,
    pub entries: String,
    pub default: String,
    pub timeout: String,
    pub configured_seconds: Option<u32>,
    pub theme: String,
    pub efi: bool,
}
fn timeout_from_config(text: &str) -> u32 {
    text.lines()
        .filter_map(|line| line.trim().split_once(char::is_whitespace))
        .filter(|(key, _)| *key == "timeout")
        .map(|(_, v)| v.trim().parse().unwrap_or(10))
        .next_back()
        .unwrap_or(10)
}
impl Settings {
    pub fn timer_label(&self) -> String {
        match self.configured_seconds {
            Some(0) => super::tr("По умолчанию (без отсчёта)").into(),
            Some(n) => {
                let label = match (n % 100, n % 10) {
                    (11..=14, _) => "По умолчанию ({} секунд)",
                    (_, 1) => "По умолчанию ({} секунда)",
                    (_, 2..=4) => "По умолчанию ({} секунды)",
                    _ => "По умолчанию ({} секунд)",
                };
                super::tr(label).replace("{}", &n.to_string())
            }
            None => super::tr("По умолчанию").into(),
        }
    }

    pub fn load() -> Self {
        if !Path::new(EFI).is_dir() || !supports_furrboot() {
            return Self::default();
        }
        let mut data = Self {
            efi: true,
            theme: theme(),
            ..Self::default()
        };
        if loader_var("LoaderInfo").starts_with("FurrBoot ") {
            data.loader = super::background::loader_dir().ok();
            data.configured_seconds = data
                .loader
                .as_ref()
                .and_then(|loader| fs::read_to_string(loader.dir.join("furrboot.conf")).ok())
                .map(|s| timeout_from_config(&s));
            data.entries = loader_var("LoaderEntries");
            data.default = loader_var("LoaderEntryDefault");
            data.timeout = loader_var("LoaderConfigTimeout");
        }
        data
    }

    pub fn selected(&self) -> (usize, usize, usize) {
        let entry = ENTRIES
            .iter()
            .position(|row| {
                row.2 == self.default && self.entries.split('\0').any(|item| item == row.2)
            })
            .unwrap_or(0);
        let timeout = TIMEOUTS
            .iter()
            .position(|row| row.2 == self.timeout)
            .unwrap_or(0);
        let theme = THEMES
            .iter()
            .position(|row| row.1 == self.theme)
            .unwrap_or(0);
        (entry, timeout, theme)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_x64_efi_accepts_the_furrboot_image() {
        assert!(compatible_efi(Some("64\n")));
        for width in [Some("32\n"), Some("64 32"), Some(""), None] {
            assert!(!compatible_efi(width));
        }
    }

    #[test]
    fn timer_reads_real_configuration() {
        assert_eq!(timeout_from_config("# timeout 4\ntimeout 18"), 18);
        assert_eq!(timeout_from_config("timeout 0"), 0);
        assert_eq!(timeout_from_config(""), 10);
    }
    #[test]
    fn select_effective_settings_and_exclude_missing_loaders() {
        let mut data = Settings {
            loader: None,
            entries: "furros.conf\0auto-windows".into(),
            default: "auto-windows".into(),
            timeout: "20".into(),
            configured_seconds: Some(10),
            theme: THEMES[4].1.into(),
            efi: true,
        };
        assert_eq!(data.selected(), (2, 3, 4));
        data.entries = "furros.conf".into();
        data.timeout = "unsupported".into();
        assert_eq!(data.selected(), (0, 0, 4));
    }
    #[test]
    fn decodes_firmware_payload_only() {
        let mut bytes = vec![7, 0, 0, 0];
        bytes.extend("one\0two\0".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&bytes).as_deref(), Some("one\0two"));
        bytes.push(0);
        assert!(decode(&bytes).is_none());
        assert!(decode(&[7, 0, 0, 0, 0, 0xd8]).is_none());
    }
}
