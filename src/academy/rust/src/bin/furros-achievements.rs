use furros_academy::achievements::{self, Store};
use serde_json::json;
fn main() {
    furros_academy::show_version!();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let store = Store::default();
    let value = match args.as_slice() {
        [a] if a == "check" => store.check().map(|v| json!(v)),
        [a] if a == "load" => Ok(json!(store.load())),
        [a] if a == "list" => {
            Ok(serde_json::from_str(achievements::CATALOG_JSON).expect("catalog"))
        }
        [a, lang] if a == "rows" => {
            let _ = store.check();
            let got = store.load();
            let catalog: Vec<serde_json::Value> =
                serde_json::from_str(achievements::CATALOG_JSON).expect("catalog");
            let rows: Vec<_> = catalog
                .iter()
                .map(|r| {
                    let id = r[0].as_str().expect("id");
                    let (_, name, how) = achievements::text(id, lang, store.apt());
                    json!([got.contains_key(id), id, name, how])
                })
                .collect();
            Ok(json!(rows))
        }
        [a, id] if a == "unlock" => store.unlock(id).map(|v| json!(v)),
        [a, id, lang] if a == "text" => Ok(json!(achievements::text(id, lang, store.apt()))),
        _ => {
            eprintln!(
                "usage: furros-achievements check|load|list|rows LANG|unlock ID|text ID LANG"
            );
            std::process::exit(2)
        }
    };
    match value {
        Ok(v) => println!("{v}"),
        Err(e) => {
            eprintln!("furros-achievements: {e}");
            std::process::exit(1)
        }
    }
}
