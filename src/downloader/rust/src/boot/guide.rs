use super::Computer;
use serde_json::{json, Value};
use std::sync::OnceLock;

fn resources() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("guide.json")).expect("boot guide"))
}

pub fn strings(lang: &str) -> &'static Value {
    let s = &resources()["strings"];
    s.get(lang).unwrap_or(&s["en"])
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

/// Manuals come exclusively from the built-in set, never from firmware fields.
pub fn instructions(lang: &str, pc: &Computer) -> Value {
    let labels = strings(lang);
    let t = |k: &str| escape(labels[k].as_str().expect("boot translation"));
    let data = resources();
    let bitlocker = data["bitlocker"].as_str().unwrap();
    let oem = &data["oem"][&pc.family];
    let keys = oem[0].as_str().unwrap_or_default();
    let secure_menu = oem[1].as_str().unwrap_or_default();
    let mut links = vec![bitlocker];
    let sources = oem[2]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .enumerate()
        .map(|(i, url)| {
            links.push(url);
            format!(
                r#"<a href="{}">{} {}</a>"#,
                escape(url),
                t("official"),
                i + 1
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let name = [pc.manufacturer.as_str(), pc.model.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let mode = match pc.mode.as_str() {
        "uefi" => "uefi",
        "legacy" => "legacy",
        _ => "unknown",
    };
    let head = |k: &str| format!("<h3>{}</h3>", t(k));
    let msg = |k: &str| format!("<p>{}</p>", t(k));
    let mut text = head("preparation");
    text += &format!(
        r#"<p>{} <a href="{}">{}</a></p>"#,
        t("prepare"),
        escape(bitlocker),
        t("microsoft")
    );
    if !name.is_empty() {
        text += &format!("<p><b>{}</b><br>{}</p>", t("model"), escape(&name));
    }
    if pc.model.is_empty() {
        text += &msg("manual_model");
    }
    text += &msg(mode);
    if mode != "legacy" {
        text += &head("dual_heading");
        text += &msg("dual");
    }
    text += &head("keys");
    if keys.is_empty() {
        text += &msg("generic_keys");
    } else {
        text += &msg("manufacturer_hint");
        text += &format!("<p><b>{}</b></p><p>{sources}</p>", escape(keys));
    }
    if mode != "legacy" {
        text += "<h3>Secure Boot</h3>";
        text += &msg(match pc.secure_boot {
            Some(true) => "secure_on",
            Some(false) => "secure_off",
            None => "secure_unknown",
        });
        if pc.secure_boot != Some(false) {
            if !secure_menu.is_empty() {
                text += &format!("<p><b>{}</b></p>", escape(secure_menu));
            }
            text += &msg("secure_generic");
            text += &msg("security_effect");
        }
    }
    text += &head("usb_heading");
    text += &msg("usb_start");
    let usb = if mode == "legacy" {
        "usb_legacy"
    } else {
        "usb_uefi"
    };
    text += &format!("<p>{} {}</p>", t(usb), t("usb_missing"));
    json!({"event":"guide","body":text,"links":links,"mode":mode})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boot::computer_from_oem;
    #[test]
    fn all_five_guides_cover_firmware_states_and_manufacturer_help() {
        for lang in ["ru", "en", "pl", "es", "de"] {
            let words = strings(lang).as_object().unwrap();
            assert_eq!(words.len(), 48);
            assert!(words
                .values()
                .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty())));
            for family in resources()["oem"]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .chain(["generic"])
            {
                for (mode, boot) in [
                    ("uefi", Some(true)),
                    ("uefi", Some(false)),
                    ("uefi", None),
                    ("legacy", None),
                    ("unknown", None),
                ] {
                    let pc = Computer {
                        family: family.into(),
                        mode: mode.into(),
                        secure_boot: boot,
                        ..Default::default()
                    };
                    let view = instructions(lang, &pc);
                    let body = view["body"].as_str().unwrap();
                    let links = view["links"].as_array().unwrap();
                    assert!(links
                        .iter()
                        .all(|s| s.as_str().unwrap().starts_with("https://")));
                    assert_eq!(links.len(), body.matches("href=").count());
                    assert_eq!(links.len() == 1, family == "generic");
                    assert_eq!(body.contains("<h3>Secure Boot</h3>"), mode != "legacy");
                    assert_eq!(
                        body.contains(&escape(words["security_effect"].as_str().unwrap())),
                        mode != "legacy" && boot != Some(false)
                    );
                }
            }
        }
    }
    #[test]
    fn board_fallback_and_untrusted_name_are_plain_text() {
        let pc = computer_from_oem(
            &json!({"manufacturer":"Default string","board_maker":"Lenovo","board_model":"ThinkPad <i>\"&'"}),
            "uefi",
            None,
        );
        let view = instructions("ja", &pc);
        assert!(view["body"]
            .as_str()
            .unwrap()
            .contains("Lenovo · ThinkPad &lt;i&gt;&quot;&amp;&#x27;"));
        assert_eq!(view["links"].as_array().unwrap().len(), 3);
        assert_eq!(strings("ja"), strings("en"));
    }
}
