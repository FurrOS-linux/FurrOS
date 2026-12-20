use std::{fs, io, path::Path};

const EFI: &str = "/sys/firmware/efi/efivars";
const LOADER_GUID: &str = "4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";
const THEME_VAR: &str = "FurrBootTheme-9868b1f9-c27c-4bbd-926e-76ef5b5ada1a";
pub(super) const ENTRIES: &[(&str, &str, &str)] = &[
    ("default-reset", "Конфигурация FurrBoot", ""),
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
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect();
    Some(
        String::from_utf16(&words)
            .ok()?
            .trim_end_matches('\0')
            .to_owned(),
    )
}

fn loader_var(name: &str) -> String {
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

pub(super) fn check(id: &str) -> io::Result<()> {
    let unavailable = || {
        io::Error::other(super::tr(
            "Действие недоступно для текущей системы или меню загрузки",
        ))
    };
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
    if (id.starts_with("theme-") || matches!(id, "repair" | "repair-check"))
        && !Path::new(EFI).is_dir()
    {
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
    pub entries: String,
    pub default: String,
    pub timeout: String,
    pub theme: String,
    pub efi: bool,
}
impl Settings {
    pub fn load() -> Self {
        if !Path::new(EFI).is_dir() {
            return Self::default();
        }
        let mut data = Self {
            efi: true,
            theme: theme(),
            ..Self::default()
        };
        if loader_var("LoaderInfo").starts_with("FurrBoot ") {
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
    fn select_effective_settings_and_exclude_missing_loaders() {
        let mut data = Settings {
            entries: "furros.conf\0auto-windows".into(),
            default: "auto-windows".into(),
            timeout: "20".into(),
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
