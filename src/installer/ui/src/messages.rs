//! Message language for the installer and Control Center.
use std::env;

pub const SUPPORTED: [&str; 5] = ["ru", "en", "de", "pl", "es"];

pub fn session(fallback: &str) -> &'static str {
    let values =
        ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].map(|k| env::var(k).unwrap_or_default());
    language(values.iter().map(String::as_str).chain([fallback]))
}

pub fn language<'a>(locales: impl Iterator<Item = &'a str>) -> &'static str {
    for list in locales {
        for locale in list.split(':') {
            let code = locale
                .split(['_', '-', '.', '@'])
                .next()
                .unwrap_or_default();
            if let Some(&lang) = SUPPORTED
                .iter()
                .find(|lang| lang.eq_ignore_ascii_case(code))
            {
                return lang;
            }
            if matches!(code, "C" | "POSIX") {
                return "en";
            }
        }
    }
    "en"
}
