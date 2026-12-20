use serde_json::Value;

#[test]
fn installer_terms_match_the_installed_document() {
    let catalog: Value = serde_json::from_str(include_str!("../resources/catalog.json")).unwrap();
    let document = include_str!("../../../../profile/airootfs/usr/share/furros/TERMS.md")
        .replace("\r\n", "\n");
    let sections: Vec<_> = document.split("\n\n---\n\n").collect();
    let languages = ["ru", "en", "pl", "es", "de"];
    assert_eq!(sections.len(), languages.len());
    assert_eq!(
        catalog["languages"].as_object().unwrap().len(),
        languages.len()
    );
    for (lang, section) in languages.into_iter().zip(sections) {
        let text = section.strip_prefix("# ").unwrap().replace('`', "");
        let ui = catalog["terms"][lang].as_str().unwrap();
        assert!(!ui.trim().is_empty());
        assert_eq!(
            text.split_whitespace().collect::<Vec<_>>(),
            ui.split_whitespace().collect::<Vec<_>>(),
            "{lang}"
        );
    }
}

#[test]
fn native_controls_have_all_translations() {
    let catalog: Value = serde_json::from_str(include_str!("../resources/catalog.json")).unwrap();
    for label in [
        "Подключить Wi-Fi",
        "Открыть GParted",
        "Обновить список дисков",
        "Закрой утилиту, чтобы повторить проверку.",
    ] {
        for lang in ["en", "pl", "es", "de"] {
            assert!(
                catalog["strings"][label][lang]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()),
                "{lang} {label}"
            );
        }
    }
}

#[test]
fn all_locales_cover_the_catalog_and_recovery_notices() {
    let catalog: Value = serde_json::from_str(include_str!("../resources/catalog.json")).unwrap();
    let notices: Value = serde_json::from_str(include_str!("../resources/notices.json")).unwrap();
    for table in [&catalog["strings"], &notices] {
        for (original, row) in table.as_object().unwrap() {
            for lang in catalog["languages"].as_object().unwrap().keys() {
                if lang != "ru" {
                    assert!(
                        row[lang].as_str().is_some_and(|s| !s.trim().is_empty()),
                        "{lang} {original}"
                    );
                }
            }
        }
    }
}
