use serde_json::Value;

#[test]
fn installer_terms_match_the_installed_document() {
    let catalog: Value = serde_json::from_str(include_str!("../resources/catalog.json")).unwrap();
    let document = include_str!("../../../../profile/airootfs/usr/share/furros/TERMS.md")
        .replace("\r\n", "\n");
    let sections: Vec<_> = document.split("\n\n---\n\n").collect();
    assert_eq!(sections.len(), 4);
    for (lang, section) in ["ru", "en", "pl", "es"].into_iter().zip(sections) {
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
        for lang in ["en", "pl", "es"] {
            assert!(
                catalog["strings"][label][lang]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()),
                "{lang} {label}"
            );
        }
    }
}
