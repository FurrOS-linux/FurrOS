use super::*;

const CTL: &str = "/usr/bin/localectl";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    ReadOnly,
    Installed,
    ArchLive,
}

fn select_mode(base: Base, archiso: bool, ubuntu_live: bool, snapshot: bool) -> Mode {
    match (base, archiso, ubuntu_live, snapshot) {
        (Base::Arch, true, false, false) => Mode::ArchLive,
        (Base::Arch | Base::Ubuntu, false, false, false) => Mode::Installed,
        _ => Mode::ReadOnly,
    }
}

fn mode() -> Mode {
    select_mode(
        base(),
        Path::new("/run/archiso").exists(),
        Path::new("/usr/share/furros/ubuntu-live").exists(),
        volatile_root(),
    )
}

#[derive(Default)]
pub(super) struct Languages {
    mode: Mode,
    current: String,
    choices: Vec<String>,
    selected: String,
}

fn configured(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("LANG="))
        .map(|s| s.trim().trim_matches(['"', '\'']).to_owned())
        .filter(|s| !s.is_empty())
}

fn current() -> String {
    configured(&read("/etc/locale.conf"))
        .or_else(|| configured(&read("/etc/default/locale")))
        .unwrap_or_default()
}

fn choices(list: &str) -> Vec<String> {
    let mut names: Vec<_> = list
        .lines()
        .map(str::trim)
        .filter(|s| {
            s.ends_with(".UTF-8")
                && *s != "C.UTF-8"
                && s.starts_with(|c: char| c.is_ascii_alphabetic())
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    names
}

const TRANSLATIONS: [(&str, &str); 5] = [
    ("de_DE.UTF-8", "Deutsch"),
    ("en_US.UTF-8", "English (US)"),
    ("es_ES.UTF-8", "Español"),
    ("pl_PL.UTF-8", "Polski"),
    ("ru_RU.UTF-8", "Русский"),
];

fn language_name(locale: &str) -> &str {
    TRANSLATIONS
        .iter()
        .find_map(|&(id, name)| (id == locale).then_some(name))
        .unwrap_or(locale)
}

fn live_choices(installed: &str) -> Vec<String> {
    choices(installed)
        .into_iter()
        .filter(|locale| TRANSLATIONS.iter().any(|&(id, _)| id == locale.as_str()))
        .collect()
}

fn available(installed: &str, supported: &str) -> Vec<String> {
    let mut names = choices(installed);
    for (locale, _) in TRANSLATIONS {
        if supported.lines().any(|line| {
            let mut fields = line.split_whitespace();
            fields.next() == Some(locale) && fields.next() == Some("UTF-8")
        }) {
            names.push(locale.to_owned());
        }
    }
    names.sort();
    names.dedup();
    names
}

fn selectable(scope: Mode) -> Vec<String> {
    match scope {
        Mode::ReadOnly => return Vec::new(),
        Mode::ArchLive => {
            // Live images ship these translations. Never generate extra locales in RAM.
            return live_choices(&output(CTL, &["list-locales"]));
        }
        Mode::Installed => {}
    }
    // On upgraded Arch installs systemd-localed can generate a missing UTF-8
    // locale on demand, after the normal desktop authorization prompt.
    let supported = if [
        "/etc/arch-release",
        "/usr/bin/locale-gen",
        "/etc/locale.gen",
    ]
    .iter()
    .all(|path| Path::new(path).is_file())
    {
        read("/usr/share/i18n/SUPPORTED")
    } else {
        String::new()
    };
    available(&output(CTL, &["list-locales"]), &supported)
}

impl Languages {
    pub fn load() -> Self {
        let current = current();
        let mode = mode();
        let choices = selectable(mode);
        Self {
            mode,
            selected: current.clone(),
            current,
            choices,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, panel: &mut transaction::Panel) {
        card(ui, |ui| {
            design::title(ui, tr("Язык системы"), 19.);
            ui.label(if self.current.is_empty() {
                tr("Недоступно")
            } else {
                &self.current
            });
            if self.mode == Mode::ReadOnly {
                ui.label(tr("В этом режиме смена языка недоступна."));
                return;
            }
            if self.choices.is_empty() {
                ui.label(tr("Нет доступных языков UTF-8."));
                return;
            }
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("system-locale")
                    .width(165.)
                    .height(310.)
                    .selected_text(language_name(&self.selected))
                    .show_ui(ui, |ui| {
                        for locale in &self.choices {
                            ui.selectable_value(
                                &mut self.selected,
                                locale.clone(),
                                language_name(locale),
                            )
                            .on_hover_text(locale);
                        }
                    });
                let can_apply = !panel.busy()
                    && self.current != self.selected
                    && self.choices.contains(&self.selected);
                if ui
                    .add_enabled(can_apply, design::button(tr("Применить изменения"), AQUA))
                    .clicked()
                {
                    panel.language(self.selected.clone());
                    ui.ctx().request_repaint();
                }
            });
            ui.label(if self.mode == Mode::ArchLive {
                tr("Это язык Live до перезагрузки. Сохрани работу, выйди из сеанса и войди снова. Во время установки не выходи.")
            } else {
                tr("Для смены языка нужны права администратора. После применения выйди из сеанса и войди снова.")
            });
        });
    }
}

fn set_command(scope: Mode, locale: &str, allowed: &[String]) -> io::Result<Command> {
    if scope == Mode::ReadOnly {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if !allowed.iter().any(|name| name == locale) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut command = if scope == Mode::ArchLive {
        // Only the Arch ISO has a locked live account with noninteractive sudo.
        let mut sudo = Command::new("/usr/bin/sudo");
        sudo.args(["-n", "--", CTL, "--no-ask-password"]);
        sudo
    } else {
        // An installed system always uses the desktop Polkit agent.
        Command::new(CTL)
    };
    command.args(["set-locale", &format!("LANG={locale}")]);
    Ok(command)
}

pub(super) fn apply(locale: &str) -> io::Result<()> {
    let scope = mode();
    let result = set_command(scope, locale, &selectable(scope))?
        .stdin(std::process::Stdio::null())
        .output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!(
            "{} · {}",
            result.status,
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    if current() != locale
        || !choices(&output(CTL, &["list-locales"]))
            .iter()
            .any(|name| name == locale)
    {
        return Err(io::Error::other(tr("Смена языка не подтверждена.")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_arch_live_can_change_the_temporary_language() {
        assert_eq!(
            live_choices("ja_JP.UTF-8\nen_US.UTF-8\nru_RU.UTF-8\n"),
            ["en_US.UTF-8", "ru_RU.UTF-8"]
        );
        for base in [Base::Arch, Base::Ubuntu, Base::Unknown] {
            for archiso in [false, true] {
                assert_eq!(select_mode(base, archiso, true, false), Mode::ReadOnly);
                assert_eq!(select_mode(base, archiso, false, true), Mode::ReadOnly);
            }
        }
        assert_eq!(select_mode(Base::Arch, true, false, false), Mode::ArchLive);
        assert_eq!(
            select_mode(Base::Ubuntu, true, false, false),
            Mode::ReadOnly
        );
        assert_eq!(
            select_mode(Base::Unknown, false, false, false),
            Mode::ReadOnly
        );
        for base in [Base::Arch, Base::Ubuntu] {
            assert_eq!(select_mode(base, false, false, false), Mode::Installed);
        }
    }

    #[test]
    fn commands_are_limited_to_localed_and_available_locales() {
        let locale = "en_US.UTF-8";
        let names = [locale.to_owned()];
        assert!(set_command(Mode::ReadOnly, locale, &names).is_err());
        assert!(set_command(Mode::ArchLive, "pl_PL.UTF-8", &names).is_err());
        assert!(set_command(Mode::Installed, "--help", &names).is_err());
        let installed = set_command(Mode::Installed, locale, &names).unwrap();
        assert_eq!(installed.get_program(), CTL);
        assert_eq!(
            installed.get_args().collect::<Vec<_>>(),
            ["set-locale", "LANG=en_US.UTF-8"]
        );
        let live = set_command(Mode::ArchLive, locale, &names).unwrap();
        assert_eq!(live.get_program(), "/usr/bin/sudo");
        assert_eq!(
            live.get_args().collect::<Vec<_>>(),
            [
                "-n",
                "--",
                CTL,
                "--no-ask-password",
                "set-locale",
                "LANG=en_US.UTF-8"
            ]
        );
    }

    #[test]
    fn supported_languages_on_an_upgraded_install() {
        let single = "en_US.UTF-8\n";
        let supported = "de_DE.UTF-8 UTF-8\nru_RU.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\nfr_FR.UTF-8 UTF-8\npl_PL.UTF-8 OTHER\n";
        assert_eq!(
            available(single, supported),
            ["de_DE.UTF-8", "en_US.UTF-8", "ru_RU.UTF-8"]
        );
        assert_eq!(available(single, ""), ["en_US.UTF-8"]);
        assert_eq!(available("ja_JP.UTF-8\n", ""), ["ja_JP.UTF-8"]);
    }

    #[test]
    fn language_choices_show_native_names_and_preserve_unknown_locales() {
        for (locale, label) in [
            ("de_DE.UTF-8", "Deutsch"),
            ("en_US.UTF-8", "English (US)"),
            ("es_ES.UTF-8", "Español"),
            ("pl_PL.UTF-8", "Polski"),
            ("ru_RU.UTF-8", "Русский"),
            ("en_GB.UTF-8", "en_GB.UTF-8"),
        ] {
            assert_eq!(language_name(locale), label);
        }
    }

    #[test]
    fn installed_languages_only() {
        assert_eq!(
            choices("C.UTF-8\nru_RU.UTF-8\nen_US.UTF-8\nru_RU.UTF-8\n--help.UTF-8\nx y.UTF-8\n"),
            ["en_US.UTF-8", "ru_RU.UTF-8"]
        );
        assert!(choices("").is_empty());
        assert_eq!(
            configured("#LANG=en\nLANG=\"ru_RU.UTF-8\"\n").as_deref(),
            Some("ru_RU.UTF-8")
        );
        assert_eq!(configured("LANGUAGE=en"), None);
    }
}
