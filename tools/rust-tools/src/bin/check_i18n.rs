//! Audit embedded installer translations and placeholder consistency.
use anyhow::{bail, Context, Result};
use furros_build_tools::checkout;
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};
struct Audit<'a> {
    strings: &'a serde_json::Map<String, Value>,
    languages: BTreeSet<String>,
    seen: BTreeSet<String>,
    missing: BTreeMap<String, (String, Vec<String>)>,
    cyr: Regex,
}
impl Audit<'_> {
    fn need(&mut self, s: &str, where_: &str) {
        if !self.cyr.is_match(s) {
            return;
        };
        self.seen.insert(s.into());
        let lacks: Vec<_> = self
            .languages
            .iter()
            .filter(|l| {
                self.strings
                    .get(s)
                    .and_then(|v| v.get(l.as_str()))
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
            })
            .cloned()
            .collect();
        if !lacks.is_empty() {
            self.missing
                .entry(s.into())
                .or_insert((where_.into(), lacks));
        }
    }
    fn walk(&mut self, v: &Value, where_: &str) {
        match v {
            Value::Object(o) => {
                for x in o.values() {
                    self.walk(x, where_)
                }
            }
            Value::Array(a) => {
                for x in a {
                    self.walk(x, where_)
                }
            }
            Value::String(s) => self.need(s, where_),
            _ => (),
        }
    }
}
fn main() -> Result<()> {
    let ui = checkout().join("src/installer/ui");
    let resources: Value = serde_json::from_slice(&fs::read(ui.join("resources/catalog.json"))?)?;
    let mut strings = resources["strings"]
        .as_object()
        .context("strings missing")?
        .clone();
    let notices: Value = serde_json::from_slice(&fs::read(ui.join("resources/notices.json"))?)?;
    strings.extend(notices.as_object().context("notices not object")?.clone());
    let all: BTreeSet<_> = resources["languages"]
        .as_object()
        .context("languages missing")?
        .keys()
        .cloned()
        .collect();
    let terms: BTreeSet<_> = resources["terms"]
        .as_object()
        .context("terms missing")?
        .keys()
        .cloned()
        .collect();
    if terms != all {
        bail!("The installer needs terms for every UI language")
    };
    let mut audit = Audit {
        strings: &strings,
        languages: all.into_iter().filter(|l| l != "ru").collect(),
        seen: BTreeSet::new(),
        missing: BTreeMap::new(),
        cyr: Regex::new("[А-Яа-яЁё]")?,
    };
    let placeholder = Regex::new(r"\{\d+(?::[^}]+)?\}")?;
    let holes = |x: &str| {
        let mut v = placeholder
            .find_iter(x)
            .map(|m| m.as_str().to_owned())
            .collect::<Vec<_>>();
        v.sort();
        v
    };
    for (word, row) in &strings {
        audit.need(word, "catalog");
        for (lang, value) in row.as_object().context("translation row not object")? {
            if holes(word) != holes(value.as_str().context("translation not text")?) {
                audit
                    .missing
                    .entry(word.clone())
                    .or_insert(("placeholders".into(), vec![lang.clone()]));
            }
        }
    }
    let literal = Regex::new(r#""(?:[^"\\\n]|\\.)*""#)?;
    let mut paths = fs::read_dir(ui.join("src"))?.collect::<std::io::Result<Vec<_>>>()?;
    paths.sort_by_key(|x| x.file_name());
    for p in paths {
        if p.path().extension().is_none_or(|x| x != "rs") {
            continue;
        };
        let source = fs::read_to_string(p.path())?;
        let source = source.split("#[cfg(test)]\nmod ").next().unwrap();
        for m in literal.find_iter(source) {
            if audit.cyr.is_match(m.as_str()) {
                let s: String = serde_json::from_str(m.as_str())?;
                audit.need(
                    &s,
                    &format!(
                        "{}:{}",
                        p.file_name().to_string_lossy(),
                        source[..m.start()].bytes().filter(|x| *x == b'\n').count() + 1
                    ),
                )
            }
        }
    }
    for key in [
        "titles", "pages", "slides", "steps", "mood", "subtitle", "tip", "desktops", "apps",
        "kernels",
    ] {
        audit.walk(&resources[key], key)
    }
    for a in resources["keyboards"]
        .as_array()
        .context("keyboards missing")?
    {
        if let Some(s) = a[2].as_str() {
            audit.need(
                s,
                &format!("catalog.json keyboards {}", a[0].as_str().unwrap_or("")),
            )
        }
    }
    let mut missing = audit.missing.iter().collect::<Vec<_>>();
    missing.sort_by_key(|(_, v)| &v.0);
    for (s, (loc, lacks)) in missing {
        println!(
            "MISSING {}  {}  {:?}",
            lacks.join(","),
            loc,
            s.chars().take(90).collect::<String>()
        )
    }
    println!(
        "I18N CHECK: {} Russian strings checked, {} untranslated",
        audit.seen.len(),
        audit.missing.len()
    );
    if !audit.missing.is_empty() {
        std::process::exit(1)
    }
    Ok(())
}
