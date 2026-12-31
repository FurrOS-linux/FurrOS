//! Resolve the message locale on login. An explicit session setting wins over
//! UI_LANG saved at installation, including when the session uses the C locale.
use std::path::Path;

pub const SUPPORTED: [&str; 5] = ["ru", "en", "de", "pl", "es"];

pub fn supported(value: &str) -> Option<&'static str> {
    for locale in value.split(':') {
        let code = locale
            .split(['_', '-', '.', '@'])
            .next()
            .unwrap_or_default();
        if let Some(&known) = SUPPORTED
            .iter()
            .find(|lang| lang.eq_ignore_ascii_case(code))
        {
            return Some(known);
        }
        if code.eq_ignore_ascii_case("c") || code.eq_ignore_ascii_case("posix") {
            return Some("en");
        }
    }
    None
}

fn resolve(
    get: impl Fn(&str) -> Option<String>,
    load: impl FnOnce() -> Option<String>,
) -> &'static str {
    for key in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(lang) = get(key).as_deref().and_then(supported) {
            return lang;
        }
    }
    load()
        .as_deref()
        .and_then(|contents| {
            contents
                .lines()
                .find_map(|line| line.strip_prefix("UI_LANG="))
        })
        .and_then(|value| supported(value.trim().trim_matches(['\'', '"'])))
        .unwrap_or("en")
}

pub fn ui_lang(settings: &Path) -> &'static str {
    resolve(
        |name| std::env::var(name).ok(),
        || std::fs::read_to_string(settings).ok(),
    )
}

pub fn desktop() -> &'static str {
    ui_lang(Path::new("/etc/furros/settings.conf"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_wins_without_reading_the_file() {
        let vars = [
            ("LANG", "en_US.UTF-8"),
            ("LC_MESSAGES", "es_ES.utf8"),
            ("LC_ALL", "pl_PL.UTF-8"),
            ("LANGUAGE", "it:DE-at:en"),
        ];
        for (i, expected) in ["en", "es", "pl", "de"].iter().enumerate() {
            assert_eq!(
                resolve(
                    |k| vars[..=i]
                        .iter()
                        .find(|(key, _)| *key == k)
                        .map(|p| p.1.to_owned()),
                    || panic!("unexpected settings read")
                ),
                *expected
            );
        }
    }

    #[test]
    fn explicit_c_locale_and_chained_names() {
        for name in ["C", "POSIX", "C.UTF-8", "posix", "fr:c.UTF-8:ru"] {
            assert_eq!(supported(name), Some("en"));
        }
        assert_eq!(supported("fr_FR:pl_PL@foo:ru"), Some("pl"));
        assert_eq!(supported("unknown:"), None);
    }

    #[test]
    fn installer_fallback_and_missing_settings() {
        for (input, expected) in [
            ("UI_LANG=\"ru\"\n", "ru"),
            ("UI_LANG=de", "de"),
            ("UI_LANG= 'es-MX' ", "es"),
            ("UI_LANG=bogus", "en"),
            ("DESKTOP=xfce", "en"),
        ] {
            assert_eq!(resolve(|_| None, || Some(input.into())), expected);
        }
        assert_eq!(resolve(|_| None, || None), "en");
    }
}
