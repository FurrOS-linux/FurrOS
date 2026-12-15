use super::{json, strings, Result, Value};

fn keymap(code: &str) -> Option<&str> {
    Some(match code {
        "latam" => "la-latin1",
        "pl" => "pl2",
        "de" => "de-latin1",
        "fr" => "fr-latin1",
        "pt" => "pt-latin1",
        "br" => "br-abnt2",
        "gb" => "uk",
        "tr" => "trq",
        "sk" => "sk-qwertz",
        "se" => "sv-latin1",
        "be" => "be-latin1",
        "ch" => "sg",
        "ca" => "cf",
        "hr" => "croat",
        "si" => "slovene",
        "ee" => "et",
        "it" | "cz" | "hu" | "ro" | "fi" | "no" | "dk" | "nl" | "lt" | "lv" | "es" => code,
        _ => return None,
    })
}

pub fn settings(p: &Value) -> Result<Value> {
    let codes = strings(&p["layouts"])?;
    if codes.is_empty() {
        return Err("no keyboard layout");
    }
    let mut bases = Vec::new();
    let mut variants = Vec::new();
    let mut qtile = Vec::new();
    let mut deepin = String::new();
    for code in codes {
        let (base, var) = match code.split_once('(') {
            Some((b, v)) => (b, v.strip_suffix(')').ok_or("invalid variant")?),
            None => (code, ""),
        };
        if base.is_empty()
            || !base.bytes().all(|b| b.is_ascii_lowercase())
            || !var
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err("invalid keyboard");
        }
        bases.push(base);
        variants.push(var);
        qtile.push(format!("{base} {var}").trim_end().to_owned());
        deepin.push_str(&format!("{base};{var}\n"));
    }
    let kb = bases.join(",");
    let var = variants.join(",");
    let has_var = variants.iter().any(|v| !v.is_empty());
    let toggle = p["toggle"].as_str().ok_or("missing toggle")?;
    if !toggle.starts_with("grp:")
        || !toggle
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b":_".contains(&b))
    {
        return Err("invalid toggle");
    }
    let map = bases.iter().find_map(|s| keymap(s)).unwrap_or("us");
    let cyr = bases.iter().any(|s| {
        matches!(
            *s,
            "ru" | "ua" | "by" | "kz" | "bg" | "mk" | "rs" | "kg" | "tj" | "mn"
        )
    });
    let font = if cyr { "cyr-sun16" } else { "lat2-16" };
    let xvar = if has_var {
        format!("    Option \"XkbVariant\" \"{var}\"\n")
    } else {
        String::new()
    };
    let kvar = if has_var {
        format!("VariantList={var}\n")
    } else {
        String::new()
    };
    let svar = if has_var {
        format!("    xkb_variant \"{var}\"\n")
    } else {
        String::new()
    };
    let loc = p["locale"].as_str().ok_or("missing locale")?;
    let mut locales = vec![loc, "en_US.UTF-8"];
    locales.sort_unstable();
    locales.dedup();
    let gen: String = locales.iter().map(|l| format!("{l} UTF-8\n")).collect();
    let mut files = json!({
        "/etc/locale.conf":format!("LANG={loc}\n"),
        "/etc/vconsole.conf":format!("KEYMAP={map}\nFONT={font}\n"),
        "/etc/X11/xorg.conf.d/00-keyboard.conf":format!("Section \"InputClass\"\n    Identifier \"system-keyboard\"\n    MatchIsKeyboard \"on\"\n    Option \"XkbLayout\" \"{kb}\"\n{xvar}    Option \"XkbOptions\" \"{toggle}\"\nEndSection\n"),
        "/etc/xdg/kxkbrc":format!("[Layout]\nLayoutList={kb}\n{kvar}Options={toggle}\nResetOldOptions=true\nUse=true\n"),
        "/etc/furros/keyboard.conf":format!("LAYOUTS={kb}\nVARIANTS={var}\nTOGGLE={toggle}\n"),
        "/etc/skel/.config/furros/keyboard-hypr.lua":format!("hl.config({{ input = {{ kb_layout = \"{kb}\", kb_variant = \"{var}\", kb_options = \"{toggle}\" }} }})\n"),
        "/etc/skel/.config/furros/keyboard-sway.conf":format!("input type:keyboard {{\n    xkb_layout \"{kb}\"\n{svar}    xkb_options \"{toggle}\"\n}}\n"),
        "/etc/profile.d/furros-keyboard.sh":format!("export FURROS_LAYOUTS=\"{}\"\nexport FURROS_KBS=\"{}\"\n",bases.join(" "),qtile.join(","))
    });
    if p["desktop"] == "deepin" && toggle == "grp:win_space_toggle" && bases.len() > 1 {
        files["/etc/skel/.config/furros/deepin-layouts"] = json!(deepin);
    }
    let extra = if has_var {
        format!("\\n\\1variant \"{var}\"")
    } else {
        String::new()
    };
    let sed = format!(
        r#"s/^\( *\)layout "us,ru"/\1layout "{kb}"{extra}/; s/^\( *\)options "grp:alt_shift_toggle"/\1options "{toggle}"/"#
    );
    Ok(json!({"files":files,"generate":gen,"niri":sed}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_empty_variant_slots() {
        let mut p = json!({"locale":"en_US.UTF-8","layouts":["us","ru(phonetic)","pl"],"desktop":"deepin","toggle":"grp:win_space_toggle"});
        let r = settings(&p).unwrap();
        assert_eq!(r["generate"], "en_US.UTF-8 UTF-8\n");
        assert_eq!(
            r["files"]["/etc/vconsole.conf"],
            "KEYMAP=pl2\nFONT=cyr-sun16\n"
        );
        assert_eq!(
            r["files"]["/etc/skel/.config/furros/deepin-layouts"],
            "us;\nru;phonetic\npl;\n"
        );
        assert!(r["files"]["/etc/xdg/kxkbrc"]
            .as_str()
            .unwrap()
            .contains("VariantList=,phonetic,\n"));
        p["layouts"] = json!(["us", "ru"]);
        assert!(!settings(&p).unwrap()["files"]["/etc/xdg/kxkbrc"]
            .as_str()
            .unwrap()
            .contains("VariantList"));
    }
}
