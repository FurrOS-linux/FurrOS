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

// Reuse the validated layouts so GNOME and XKB always agree on variant positions.
fn input_method(p: &Value, bases: &[&str], variants: &[&str], files: &mut Value) -> Result<Value> {
    let mut actions = json!({"create":{},"append":{},"command":[]});
    if p["engine"].is_null() || p["desktop"] == "console" {
        return Ok(actions);
    }
    let engine = p["engine"].as_str().ok_or("invalid input method")?;
    if engine.is_empty()
        || !engine
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err("invalid input method");
    }
    let desktop = p["desktop"].as_str().ok_or("missing desktop")?;
    if desktop == "gnome" {
        let mut sources: Vec<_> = bases
            .iter()
            .zip(variants)
            .map(|(base, var)| {
                let sep = if var.is_empty() { "" } else { "+" };
                format!("('xkb', '{base}{sep}{var}')")
            })
            .collect();
        sources.push(format!("('ibus', '{engine}')"));
        actions["create"]["/etc/dconf/profile/user"] = json!("user-db:user\nsystem-db:local\n");
        files["/etc/dconf/db/local.d/20-furros-input-sources"] = json!(format!(
            "[org/gnome/desktop/input-sources]\nsources=[{}]\n",
            sources.join(", ")
        ));
        return Ok(actions);
    }
    let mut env = String::from("XMODIFIERS=@im=fcitx\n");
    if desktop == "kde" {
        actions["command"] = json!([
            "kwriteconfig6",
            "--file",
            "/etc/xdg/kwinrc",
            "--group",
            "Wayland",
            "--key",
            "InputMethod",
            "/usr/share/applications/org.fcitx.Fcitx5.desktop"
        ]);
    } else if p["x11"].as_bool().ok_or("missing session type")? {
        env.push_str("GTK_IM_MODULE=fcitx\nQT_IM_MODULE=fcitx\nSDL_IM_MODULE=fcitx\n");
    } else {
        env.push_str("QT_IM_MODULE=fcitx\nQT_IM_MODULES=wayland;fcitx\n");
    }
    actions["append"]["etc/environment"] = json!(env);
    let autostart = match desktop {
        "sway" => Some((
            "etc/skel/.config/furros/keyboard-sway.conf",
            concat!(
                "\n",
                "# input method (FurrOS installer)\n",
                "exec fcitx5 -d --replace\n",
            ),
        )),
        "hyprland" => Some((
            "etc/skel/.config/furros/keyboard-hypr.lua",
            concat!(
                "\n",
                "-- input method (FurrOS installer)\n",
                "hl.on(\"hyprland.start\", function() hl.exec_cmd(\"fcitx5 -d --replace\") end)\n",
            ),
        )),
        "niri" => Some((
            "etc/skel/.config/niri/config.kdl",
            concat!(
                "\n",
                "# input method (FurrOS installer)\n",
                "spawn-at-startup \"fcitx5\" \"-d\" \"--replace\"\n",
            ),
        )),
        "i3" => Some((
            "etc/skel/.config/i3/config",
            concat!(
                "\n",
                "# input method (FurrOS installer)\n",
                "exec --no-startup-id fcitx5 -d --replace\n",
            ),
        )),
        "bspwm" => Some((
            "etc/skel/.config/bspwm/bspwmrc",
            concat!(
                "\n",
                "# input method (FurrOS installer)\n",
                "fcitx5 -d --replace &\n",
            ),
        )),
        "awesome" => Some((
            "etc/skel/.config/awesome/rc.lua",
            concat!(
                "\n",
                "-- input method (FurrOS installer)\n",
                "awful.spawn.once(\"fcitx5 -d --replace\")\n",
            ),
        )),
        "qtile" => Some((
            "etc/skel/.config/qtile/config.py",
            concat!(
                "\n",
                "# input method (FurrOS installer)\n",
                "@hook.subscribe.startup_once\n",
                "def furros_input_method():\n",
                "    subprocess.Popen(\"fcitx5 -d --replace\", shell=True)\n",
            ),
        )),
        _ => None,
    };
    if let Some((path, line)) = autostart {
        actions["append"][path] = json!(line);
    }
    Ok(actions)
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
    if loc.len() > 64
        || !loc.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !loc
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.@-".contains(&c))
    {
        return Err("invalid locale");
    }
    // Keep the Control Center languages available after an offline installation.
    let mut locales = vec![
        loc,
        "de_DE.UTF-8",
        "en_US.UTF-8",
        "es_ES.UTF-8",
        "pl_PL.UTF-8",
        "ru_RU.UTF-8",
    ];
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
    let input = input_method(p, &bases, &variants, &mut files)?;
    Ok(json!({"files":files,"generate":gen,"niri":sed,"input":input}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_empty_variant_slots() {
        let mut p = json!({"locale":"en_US.UTF-8","layouts":["us","ru(phonetic)","pl"],"desktop":"deepin","toggle":"grp:win_space_toggle"});
        let r = settings(&p).unwrap();
        assert_eq!(
            r["generate"],
            "de_DE.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\nes_ES.UTF-8 UTF-8\npl_PL.UTF-8 UTF-8\nru_RU.UTF-8 UTF-8\n"
        );
        assert_eq!(r["files"]["/etc/locale.conf"], "LANG=en_US.UTF-8\n");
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

    #[test]
    fn glibc_locale_names_without_encoding_suffix() {
        let mut p = json!({"locale":"sr_RS@latin","layouts":["rs(latin)"],"desktop":"xfce","toggle":"grp:alt_shift_toggle"});
        assert!(settings(&p).unwrap()["generate"]
            .as_str()
            .unwrap()
            .contains("sr_RS@latin UTF-8\n"));
        p["locale"] = json!("vi_VN");
        assert!(settings(&p).is_ok());
        p["locale"] = json!("--prefix");
        assert!(settings(&p).is_err());
    }

    #[test]
    fn gnome_input_sources() {
        let mut p = json!({"locale":"ja_JP.UTF-8","layouts":["us","ru(phonetic)","jp"],"desktop":"gnome","engine":"anthy","toggle":"grp:alt_shift_toggle"});
        let v = settings(&p).unwrap();
        assert_eq!(v["files"]["/etc/dconf/db/local.d/20-furros-input-sources"],"[org/gnome/desktop/input-sources]\nsources=[('xkb', 'us'), ('xkb', 'ru+phonetic'), ('xkb', 'jp'), ('ibus', 'anthy')]\n");
        assert_eq!(v["input"]["append"], json!({}));
        p["engine"] = json!("bad'\n");
        assert!(settings(&p).is_err());
    }
    #[test]
    fn session_input_methods() {
        let mut p = json!({"locale":"ko_KR.UTF-8","layouts":["us"],"desktop":"console","engine":"hangul","toggle":"grp:alt_shift_toggle","x11":false});
        assert_eq!(settings(&p).unwrap()["input"]["append"], json!({}));
        p["desktop"] = json!("kde");
        let v = settings(&p).unwrap();
        assert_eq!(v["input"]["command"][0], "kwriteconfig6");
        assert_eq!(
            v["input"]["append"]["etc/environment"],
            "XMODIFIERS=@im=fcitx\n"
        );
        for de in [
            "sway", "hyprland", "i3", "bspwm", "awesome", "qtile", "niri",
        ] {
            p["desktop"] = json!(de);
            let x11 = matches!(de, "i3" | "bspwm" | "awesome" | "qtile");
            p["x11"] = json!(x11);
            let v = settings(&p).unwrap();
            let append = v["input"]["append"].as_object().unwrap();
            assert_eq!(append.len(), 2);
            let env = append["etc/environment"].as_str().unwrap();
            assert_eq!(env.contains("GTK_IM_MODULE"), x11);
            assert_eq!(env.contains("wayland;fcitx"), !x11);
        }
    }
}
