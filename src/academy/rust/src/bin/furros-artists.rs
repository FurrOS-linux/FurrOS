//! The installed viewer and the small Live reader share the local credits page.
use furros_academy::{
    school::use_reader,
    view::{self, Callbacks, Controller},
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

extern "C" {
    fn show_credits(send: Callbacks) -> i32;
}

struct Credits {
    file: PathBuf,
    text: String,
    locale: &'static str,
    simple: bool,
}

// The data-i markers and translation arrays are part of artists.html, also
// shipped standalone on Windows. The Live reader only needs its static body.
fn localize(text: &str, lang: &str) -> Option<(String, String)> {
    let source = text.split_once("</header>")?.1.split_once("</main>")?.0;
    let translations: Vec<String> = if lang == "ru" {
        vec![]
    } else {
        let marker = format!("{lang}:");
        let line = text.lines().find_map(|s| s.trim().strip_prefix(&marker))?;
        serde_json::from_str(line.trim_end_matches(',')).ok()?
    };
    let mut parts = source.split(" data-i=\"");
    let brand = text.split_once("<header>")?.1.split_once("<select")?.0;
    let mut document = format!("<p>{brand}</p>{}", parts.next()?);
    let mut title = None;
    for part in parts {
        let (key, tail) = part.split_once("\">")?;
        let i: usize = key.parse().ok()?;
        let (original, rest) = tail.split_once('<')?;
        let translated = if lang == "ru" {
            original.to_string()
        } else {
            translations
                .get(i)?
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        if i == 0 {
            title = Some(translated.clone());
        }
        document.push_str(&format!(">{translated}<{rest}"));
    }
    let body = document
        .replace("<img ", "<img width=\"88\" ")
        .replace("</span><span>", "</span> · <span>")
        .replace("</a><span>", "</a> · <span>")
        .replace("<article>", "<p>")
        .replace("</article>", "</p>")
        .replace("</strong>", "</strong><br>");
    Some((title?, body))
}

impl Controller for Credits {
    fn event(&mut self, kind: &str, data: Value) -> Value {
        if kind == "open" {
            return json!({"file":self.file,"lang":self.locale,"simple":self.simple});
        }
        let lang = data["lang"]
            .as_str()
            .and_then(furros_locale::supported)
            .unwrap_or(self.locale);
        match localize(&self.text, lang).or_else(|| localize(&self.text, "ru")) {
            Some((title, body)) => json!({"title":title,"body":body}),
            None => Value::Null,
        }
    }
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    let mut locale = furros_locale::desktop();
    let mut simple = unsafe { libc::geteuid() } == 0 || use_reader(Path::new("/"));
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--qt" => simple = true,
            "--help" | "-h" => {
                println!("Usage: furros-artists [ru|en|pl|es|de] [--qt]");
                return Ok(0);
            }
            lang => locale = furros_locale::supported(lang).unwrap_or("en"),
        }
    }
    let base = std::env::current_exe()?;
    let file = base
        .ancestors()
        .nth(3)
        .unwrap_or(Path::new("/usr"))
        .join("share/furros/artists.html");
    let text = std::fs::read_to_string(&file)?;
    Ok(view::run(
        Credits {
            file,
            text,
            locale,
            simple,
        },
        show_credits,
    ))
}

fn main() {
    furros_academy::show_version!();
    match run() {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("furros-artists: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credits_in_five_languages() {
        let html = include_str!("../../../../../profile/airootfs/usr/share/furros/artists.html");
        let mut titles = std::collections::BTreeSet::new();
        for lang in furros_locale::SUPPORTED {
            let (title, body) = localize(html, lang).unwrap();
            assert!(titles.insert(title.clone()));
            assert!(body.contains(&title));
            for word in [
                "Dentola",
                "Chromeble2S",
                "LapaLilPup",
                "crispytyph",
                "Oniixide",
                "dmca@furros.ru",
            ] {
                assert!(body.contains(word));
            }
            assert!(!body.contains("data-i="));
            assert!(!body.contains("<script"));
            assert_eq!(body.matches("href=").count(), html.matches("href=").count());
        }
        assert!(localize("<main>", "en").is_none());
    }
}
