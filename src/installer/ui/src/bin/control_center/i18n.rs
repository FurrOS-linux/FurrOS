//! Follow the installed session's message locale, including regional variants.
use serde_json::Value;
use std::{env, sync::LazyLock};

const SUPPORTED: [&str; 5] = ["ru", "en", "de", "pl", "es"];
static WORDS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../resources/center.json"))
        .expect("control center translations")
});
static LANGUAGE: LazyLock<&'static str> = LazyLock::new(|| {
    let values =
        ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].map(|k| env::var(k).unwrap_or_default());
    let saved = super::read("/etc/furros/settings.conf");
    let fallback = saved
        .lines()
        .find_map(|s| s.strip_prefix("UI_LANG="))
        .unwrap_or("")
        .trim_matches(['\'', '"']);
    language(
        values
            .iter()
            .map(String::as_str)
            .filter(|v| !matches!(*v, "C.UTF-8" | "C.utf8"))
            .chain([fallback]),
    )
});
fn language<'a>(locales: impl Iterator<Item = &'a str>) -> &'static str {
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

fn translate<'a>(lang: &str, word: &'a str) -> &'a str {
    if lang == "ru" {
        word
    } else {
        WORDS[word][lang].as_str().unwrap_or(word)
    }
}
pub(super) fn tr(word: &str) -> &str {
    translate(*LANGUAGE, word)
}

pub(super) fn locale() -> &'static str {
    *LANGUAGE
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_follows_the_desktop() {
        for (locale, want) in [
            ("de_AT.UTF-8", "de"),
            ("es-MX", "es"),
            ("xx:pl_PL@foo", "pl"),
            ("ru_RU", "ru"),
            ("C.UTF-8", "en"),
            ("en_GB", "en"),
        ] {
            assert_eq!(language([locale, "ru"].into_iter()), want);
        }
        assert_eq!(language(["", "fr", "pl"].into_iter()), "pl");
        assert_eq!(translate("es", "FurrBoot"), "FurrBoot");
        assert_eq!(translate("de", "Восстановление"), "Wiederherstellung");
    }
    #[test]
    fn both_dialogs_and_command_line_prompts_are_translated() {
        let words = WORDS.as_object().unwrap();
        for (ru, row) in words {
            for lang in &SUPPORTED[1..] {
                assert!(
                    row[lang].as_str().is_some_and(|s| !s.trim().is_empty()),
                    "{lang}: {ru}"
                );
                for token in ["[y/N]", "%command%", "furros-update"] {
                    assert_eq!(
                        ru.contains(token),
                        translate(lang, ru).contains(token),
                        "{lang}: {ru}"
                    );
                }
            }
        }
        for file in [
            include_str!("../furros-control-center.rs"),
            include_str!("catalog.rs"),
            include_str!("updates.rs"),
            include_str!("reports.rs"),
            include_str!("firmware.rs"),
            include_str!("personal.rs"),
            include_str!("design.rs"),
            include_str!("transaction.rs"),
            include_str!("background.rs"),
            include_str!("pets.rs"),
            include_str!("picker.rs"),
            include_str!("pets/wayland.rs"),
        ] {
            for literal in file.split('"').skip(1).step_by(2) {
                if literal.chars().any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё')) {
                    assert!(
                        words.contains_key(literal),
                        "Missing control center translation: {literal}"
                    );
                }
            }
        }
    }
}
