//! Explicit integration check for tools/check-packages.sh. Operates against a
//! private pacman database, without installing packages or touching target disks.
use super::{checked, ARGS};
use crate::{bootstrap::capture, json, packages, preflight::CATALOG, strings, transaction, Value};

fn targets(desktop: &str, lang: &str, apps: &[&str]) -> Value {
    let list = packages::selected(&json!({
        "plan":{"desktop":desktop, "ui_lang":lang, "kernel":"linux", "filesystem":"btrfs",
                "wallpaper_video":"anim-kiss-me.mp4", "encrypt":true},
        "bundles":apps, "gpu":["mesa"], "bios":true
    }))
    .unwrap();
    transaction::package_args(&json!({"config":"/tmp/pacman-local.conf","packages":list})).unwrap();
    list
}

fn apps() -> Vec<&'static str> {
    CATALOG["apps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .filter(|id| *id != "browser-none")
        .collect()
}

#[test]
fn profiles_include_the_desktop_and_localized_apps() {
    let all = apps();
    for (desktop, expected, excluded) in [
        ("kde", "plasma-desktop", "deepin-kwin"),
        ("deepin", "deepin-kwin", "kwin"),
    ] {
        for lang in ["ru", "en", "pl", "es", "de"] {
            let list = targets(desktop, lang, &all);
            let names = strings(&list).unwrap();
            assert!(!names.contains(&excluded));
            assert!(names.contains(&expected));
            assert!(
                names.contains(&"cryptsetup")
                    && names.contains(&"linux-lts")
                    && names.contains(&"firefox")
                    && names.contains(&"snapper")
                    && names.contains(&"base-devel")
            );
            assert_eq!(names.contains(&"firefox-i18n-ru"), lang == "ru");
            assert_eq!(names.contains(&"firefox-i18n-pl"), lang == "pl");
        }
    }
}

#[test]
#[ignore = "provide a private sync database with tools/check-packages.sh"]
fn resolve_profiles() {
    let config = std::env::var("FURROS_CHECK_CONFIG").expect("missing package configuration");
    let db = std::env::var("FURROS_CHECK_DB").expect("missing package database");
    let run = |names: &[&str]| {
        let args = [
            &["--config", config.as_str(), "--dbpath", db.as_str()][..],
            &ARGS,
            names,
        ]
        .concat();
        let data = capture("/usr/bin/pacman", &args)?;
        checked(&data)
    };
    let apps = apps();
    let mut failures = 0;
    let mut count = 0;
    for row in CATALOG["desktops"].as_array().unwrap() {
        let desktop = row["id"].as_str().unwrap();
        for lang in ["ru", "en", "pl", "es", "de"] {
            for (selection, ids) in [("base", &[][..]), ("apps", apps.as_slice())] {
                let targets = targets(desktop, lang, ids);
                let mut names = strings(&targets).unwrap();
                // Signed FurrOS packages have their own repository checks.
                names.retain(|name| !name.starts_with("furros-"));
                count += 1;
                match run(&names) {
                    Ok(plan) => println!(
                        "PASS {desktop} ({lang}, {selection}): {} targets, {} packages",
                        names.len(),
                        plan.lines().count()
                    ),
                    Err(error) => {
                        eprintln!("FAIL {desktop} ({lang}, {selection}): {error}");
                        failures += 1;
                    }
                }
            }
        }
    }
    println!("PACKAGE CHECK DONE: {failures} failed, {count} checked");
    assert!(count > 0);
    assert_eq!(failures, 0);
}
