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
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("center-catalog.json");
    fs::write(out, json!({"apps": apps, "desktops": desktops}).to_string())
        .expect("write Control Center catalog");
}
