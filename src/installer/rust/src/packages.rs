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
    if let Some(kernel @ ("linux-zen" | "linux-lts")) = p["kernel"].as_str() {
        let index = list
            .iter()
            .position(|v| *v == "linux")
            .ok_or("missing stock kernel")?;
        list.insert(index + 1, kernel);
    }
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
