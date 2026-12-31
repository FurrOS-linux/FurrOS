use super::*;
use crate::boot::guide::escape;
use serde_json::json;
use std::sync::OnceLock;
struct View {
    lang: &'static str,
    text: &'static Value,
    details: &'static Value,
    labels: &'static Value,
    colors: &'static Value,
}

impl View {
    fn new(lang: &str) -> Self {
        static DATA: OnceLock<Value> = OnceLock::new();
        let data = DATA.get_or_init(|| {
            serde_json::from_str(include_str!("report.json")).expect("compatibility translations")
        });
        let lang = match lang {
            "ru" => "ru",
            "de" => "de",
            "es" => "es",
            "pl" => "pl",
            _ => "en",
        };
        Self {
            lang,
            text: &data["text"][lang],
            details: &data["details"][lang],
            labels: &data["labels"][lang],
            colors: &data["colors"],
        }
    }
    fn t(&self, k: &str) -> &'static str {
        self.text[k].as_str().expect("compatibility text")
    }
    fn count(&self, n: u64) -> String {
        let (size, unit) = if n >= GIB { (GIB, "gib") } else { (MIB, "mib") };
        let number = format!("{:.2}", n as f64 / size as f64);
        let mut value = number
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned();
        if self.lang != "en" {
            value = value.replace('.', ",");
        }
        format!("{} {}", value, self.t(unit))
    }
    fn label(&self, key: &str, a: String, b: String) -> String {
        self.t(key).replacen("{}", &a, 1).replacen("{}", &b, 1)
    }
    fn values(&self, c: &Check) -> String {
        match (c.actual, c.required) {
            (Some(a), Some(b)) if matches!(c.key, "disk" | "esp") => {
                self.label("quantity", a.to_string(), b.to_string())
            }
            (Some(a), Some(b)) => self.label("available", self.count(a), self.count(b)),
            (Some(a), None) => self.label("reported", self.count(a), String::new()),
            (None, Some(b)) => self.label("limit", self.count(b), String::new()),
            _ => String::new(),
        }
    }
    fn html(&self, report: &Report) -> String {
        let mut buf = format!("<h3>{}</h3>", self.t("boot_conditions"));
        for c in &report.checks {
            if c.key == "unallocated" {
                buf += &format!(
                    "<h3>{}</h3><p>{}</p>",
                    self.t("alongside"),
                    self.t("plan_later")
                );
                if let Some(size) = c.actual {
                    buf += &format!(
                        "<p>{}</p>",
                        self.label("reported", self.count(size), String::new())
                    );
                }
                continue;
            }
            let state = c.state.key();
            let title = escape(self.labels[c.key].as_str().unwrap());
            let color = self.colors[state].as_str().unwrap();
            let reason = self.details[c.reason]
                .as_str()
                .or_else(|| self.details[format!("{}.{state}", c.key)].as_str())
                .unwrap_or_default();
            let values = self.values(c);
            let detail = [reason, values.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            buf += &format!(
                r#"<p><b>{title}</b> · <span style="color:{color}">{}</span>"#,
                escape(self.t(state))
            );
            if !detail.is_empty() {
                buf += &format!("<br>{}", escape(&detail));
            }
            buf += "</p>";
        }
        buf += &format!("<h3>{}</h3>", self.t("power"));
        for (key, value) in [
            ("hibernation", report.hibernation),
            ("fast_startup", report.fast_startup),
        ] {
            let flag = match value {
                None => "unknown",
                Some(true) => "enabled",
                Some(false) => "disabled",
            };
            buf += &format!("<p><b>{}</b> · {}</p>", self.t(key), self.t(flag));
        }
        buf += &format!(
            "<p>{}</p><h3>{}</h3>",
            self.t("full_shutdown"),
            self.t("disk_layout")
        );
        if let Some(id) = report.windows_disk {
            buf += &format!(
                "<p>{}</p>",
                self.label("disk_number", id.to_string(), String::new())
            );
        }
        if report.windows_partitions.is_empty() {
            buf += &format!("<p>{}</p>", self.t("missing_layout"));
        } else {
            buf += r#"<table cellspacing="6"><tr>"#;
            for k in ["partition", "role", "capacity", "offset"] {
                buf += &format!("<th>{}</th>", self.t(k));
            }
            buf += "</tr>";
            for p in &report.windows_partitions {
                buf += &format!(
                    "<tr><td>#{} {}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    p.number,
                    escape(&p.drive),
                    self.t(p.role),
                    self.count(p.size),
                    self.count(p.offset)
                );
            }
            buf += "</table>";
        }
        buf
    }
}
pub fn strings(lang: &str) -> &'static Value {
    View::new(lang).text
}
pub fn render(report: &Report, lang: &str) -> Value {
    let ui = View::new(lang);
    let status = report.boot_state();
    let code = match status {
        Pass => "supported",
        Fail => "blocked",
        Unknown => "unfinished",
    };
    let mut boundary = ui.t("experiment").to_string();
    if !report.denied.is_empty() && !report.compatible() {
        boundary += &format!("\n\n{}", ui.t("access_denied"));
    } else if report.elevated == Some(false) {
        boundary += &format!("\n\n{}", ui.t("standard_user"));
    }
    json!({"event":"conditions","body":ui.html(report),"summary":ui.t(code),
        "status":status,"color":ui.colors[status.key()],"boundary":boundary})
}

/// Keep all the evidence, but lead with the failing checks on small screens.
/// Space for the final partition still belongs in its own section.
pub fn dialog(mut report: Report, lang: &str) -> Value {
    report
        .checks
        .sort_by_key(|check| match (check.key, check.state) {
            ("unallocated", _) => 3,
            (_, Fail) => 0,
            (_, Unknown) => 1,
            (_, Pass) => 2,
        });
    render(&report, lang)
}
