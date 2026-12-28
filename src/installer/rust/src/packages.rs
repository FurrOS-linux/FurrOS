use super::{json, strings, Result, Value};
use std::collections::HashSet;

fn extend_bundle<'a>(
    list: &mut Vec<&'a str>,
    bundle: &'a Value,
    p: &Value,
    desktop: &str,
) -> Result<()> {
    let packages = strings(bundle)?;
    list.extend(
        packages
            .iter()
            .copied()
            .filter(|v| !v.starts_with("firefox-i18n-")),
    );
    if packages.contains(&"firefox") {
        match p["ui_lang"].as_str().unwrap_or("ru") {
            "ru" => list.push("firefox-i18n-ru"),
            "es" => list.push("firefox-i18n-es-es"),
            "pl" => list.push("firefox-i18n-pl"),
            "de" => list.push("firefox-i18n-de"),
            _ => (),
        }
    }
    if packages.contains(&"flatpak") {
        match desktop {
            "kde" => list.push("discover"),
            "gnome" => list.push("gnome-software"),
            _ => (),
        }
    }
    Ok(())
}

pub fn bundle(input: &Value) -> Result<Value> {
    let mut list = Vec::new();
    extend_bundle(
        &mut list,
        &input["packages"],
        input,
        input["desktop"].as_str().ok_or("missing desktop")?,
    )?;
    Ok(json!(list))
}

pub fn resolve(input: &Value) -> Result<Value> {
    let p = &input["plan"];
    let desktop = p["desktop"].as_str().ok_or("missing desktop")?;
    let mut list = strings(&input["base"])?;
    list.extend(strings(&input["desktop_packages"])?);
    let index = list
        .iter()
        .position(|v| *v == crate::kernels::ARCH[0])
        .ok_or("missing stock kernel")?;
    list.splice(
        index + 1..index + 1,
        crate::kernels::ARCH[1..].iter().copied(),
    );
    list.extend(strings(&input["x11"])?);
    for bundle in input["bundles"].as_array().ok_or("invalid bundles")? {
        extend_bundle(&mut list, bundle, p, desktop)?;
    }
    list.extend(strings(&input["gpu"])?);
    if p["offline"] == true {
        list.retain(|v| !matches!(*v, "fwupd" | "vim"));
        list.push("firefox");
    }
    if input["video"] == true {
        if desktop == "kde" {
            list.extend(["qt6-multimedia", "qt6-multimedia-ffmpeg"])
        } else {
            list.push("mpv")
        }
    }
    let im = &input["input_method"];
    if desktop != "console" && !im.is_null() {
        list.extend(strings(&im["fonts"])?);
        if desktop == "gnome" {
            list.extend([
                "ibus",
                im["ibus"][0].as_str().ok_or("missing ibus package")?,
            ]);
        } else {
            list.extend(["fcitx5", "fcitx5-configtool", "fcitx5-gtk", "fcitx5-qt"]);
            list.extend(strings(&im["fcitx5"])?);
        }
    }
    if p["encrypt"] == true {
        list.push("cryptsetup")
    }
    if input["bios"] == true {
        list.push("limine")
    }
    let mut seen = HashSet::new();
    list.retain(|item| seen.insert(*item));
    Ok(json!(list))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_order() {
        let input = json!({"plan":{"desktop":"kde","kernel":"linux-lts","ui_lang":"es"},
        "base":["linux","base"],"desktop_packages":["base"],"x11":[],"gpu":["mesa"],
        "bundles":[["firefox","firefox-i18n-ru","flatpak"]],"bios":true});
        assert_eq!(
            resolve(&input).unwrap(),
            json!([
                "linux",
                "linux-zen",
                "linux-lts",
                "base",
                "firefox",
                "flatpak",
                "firefox-i18n-es-es",
                "discover",
                "mesa",
                "limine"
            ])
        );
    }
}

/// Resolve selected bundles using the compiled installer data, not caller-provided package definitions.
pub fn selected(input: &Value) -> Result<Value> {
    use super::{postinstall, preflight::CATALOG};
    let p = &input["plan"];
    let de = postinstall::desktop(p)?;
    let locale = p["locale"].as_str().unwrap_or_default();
    let method = CATALOG["system_languages"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r[0] == locale))
        .and_then(|r| r[3].as_str())
        .map(|key| &CATALOG["inputs"][key]);
    let wanted = strings(&input["bundles"])?;
    let choices = CATALOG["apps"]
        .as_array()
        .ok_or("missing application catalog")?;
    let bundles = wanted
        .iter()
        .map(|name| {
            choices
                .iter()
                .find(|row| row["id"] == *name)
                .map(|r| &r["packages"])
                .ok_or("unknown application")
        })
        .collect::<Result<Vec<_>>>()?;
    let video = CATALOG["video"]
        .as_array()
        .is_some_and(|ids| ids.contains(&de["id"]));
    let gpu = if p["offline"] == true {
        &CATALOG["graphics"]
    } else {
        &input["gpu"]
    };
    resolve(
        &json!({"plan":p,"base":CATALOG["base"],"desktop_packages":de["packages"],
        "x11":if de["x11"]==true{CATALOG["x11"].clone()}else{json!([])},
        "bundles":bundles,"gpu":gpu,"bios":input["bios"],"video":video,"input_method":method}),
    )
}

#[cfg(test)]
mod selected_tests {
    use super::*;
    #[test]
    fn every_default_has_the_same_arch_packages() {
        for offline in [true, false] {
            for kernel in crate::kernels::ALL {
                let v = selected(&json!({"plan":{"desktop":"xfce","offline":offline,"kernel":kernel},"bundles":[],"gpu":[]})).unwrap();
                let pkgs = strings(&v).unwrap();
                for k in crate::kernels::ARCH {
                    assert_eq!(pkgs.iter().filter(|&&id| id == k).count(), 1);
                }
                assert!(!pkgs.contains(&crate::kernels::CACHY));
            }
        }
    }

    #[test]
    fn offline_installs_international_fonts_and_ignores_foreign_gpu() {
        let args = json!({"plan":{"desktop":"xfce","offline":true,"locale":"ja_JP.UTF-8"},"bundles":[],"bios":true,"gpu":["bogus-driver"]});
        let list = selected(&args).unwrap();
        let names = strings(&list).unwrap();
        for name in [
            "firefox",
            "linux",
            "limine",
            "fcitx5",
            "mesa",
            "xorg-server",
        ] {
            assert!(names.contains(&name), "{name}")
        }
        assert!(!names.contains(&"bogus-driver"));
    }
    #[test]
    fn catalog_only() {
        assert!(selected(
            &json!({"plan":{"desktop":"xfce"},"bundles":["unlisted"],"bios":false,"gpu":[]})
        )
        .is_err())
    }
}
