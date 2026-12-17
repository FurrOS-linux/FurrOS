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

pub(super) fn check(id: &str) -> io::Result<()> {
    let unavailable =
        || io::Error::other("Действие недоступно для текущей системы или меню загрузки");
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

pub(super) fn theme() -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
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
