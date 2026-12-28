use serde_json::{json, Value};
use std::{env, fs, path::PathBuf};

fn main() {
    // Both programs use the same source. Only package choices belong in the
    // signed Control Center binary. Installer copy and artwork change separately.
    let source = "resources/catalog.json";
    println!("cargo:rerun-if-changed={source}");
    let catalog: Value = serde_json::from_slice(&fs::read(source).expect("catalog.json"))
        .expect("invalid installer catalog");
    let apps: Vec<_> = catalog["apps"]
        .as_array()
        .expect("application groups")
        .iter()
        .filter(|entry| entry.get("aur").is_none())
        .map(|entry| json!({"packages": entry["packages"].as_array().expect("app packages")}))
        .collect();
    let desktops: Vec<_> = catalog["desktops"]
        .as_array()
        .expect("desktop environments")
        .iter()
        .map(|entry| {
            json!({
                "id": entry["id"].as_str().expect("desktop id"),
                "name": entry["name"].as_str().expect("desktop name"),
                "packages": entry["packages"].as_array().expect("desktop packages"),
            })
        })
        .collect();
    let mut translations = serde_json::Map::new();
    for d in catalog["desktops"].as_array().unwrap() {
        for k in ["blurb", "level", "tag", "name"] {
            if let Some(key) = d[k].as_str() {
                translations.insert(key.to_owned(), catalog["strings"][key].clone());
            }
        }
    }
    let profiles = catalog["desktops"].as_array().unwrap().iter().map(|d|
        json!({"id":d["id"],"dm":d["dm"], "session":d["session"],"x11":d["x11"],"blurb":d["blurb"],"level":d["level"],"ram":d["ram"],"tag":d["tag"]})
    ).collect::<Vec<_>>();
    let data = json!({"profiles":profiles,"templates":catalog["tiling_configs"],"translations":translations,"tiling":catalog["tiling"],"video":catalog["video"],"animated":catalog["animated"],"x11":catalog["x11"],"wallpapers":catalog["wallpapers"]});
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("personal.json"),
        data.to_string(),
    )
    .unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("center-catalog.json");
    fs::write(out, json!({"apps": apps, "desktops": desktops}).to_string())
        .expect("write Control Center catalog");
}
