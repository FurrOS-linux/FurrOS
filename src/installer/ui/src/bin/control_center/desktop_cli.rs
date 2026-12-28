//! Install the same session and user profile as the Desktops page, without a display.
use super::*;
use std::io::{IsTerminal, Write};

const DISPLAY: &str = "/etc/systemd/system/display-manager.service";
const SYSTEMCTL: &str = "/usr/bin/systemctl";

pub(super) fn select(args: &[String]) -> Option<&[String]> {
    if args.get(1).is_some_and(|s| s == "--install-desktop") {
        return Some(&args[2..]);
    }
    let exe = Path::new(args.first()?).file_name()?;
    (exe == "furros-de").then(|| &args[1..])
}

enum Request<'a> {
    List,
    Plan(&'a str),
    Install(&'a str),
}

fn parse<'a>(args: &[&'a str]) -> io::Result<Request<'a>> {
    match args {
        [] | ["--help" | "-h" | "--list"] => Ok(Request::List),
        ["--plan", id] => Ok(Request::Plan(id)),
        [id] if !id.starts_with('-') => Ok(Request::Install(id)),
        _ => Err(io::Error::other("furros-de --list | --plan ID | ID")),
    }
}

fn lookup(base: Base, id: &str) -> io::Result<(usize, &'static catalog::Item)> {
    let (apps, desktops) = catalog::items();
    desktops
        .iter()
        .enumerate()
        .find(|(i, item)| item.id == id && install(base, i + apps.len()).is_some())
        .map(|(i, item)| (i + apps.len(), item))
        .ok_or_else(|| {
            io::Error::other(tr(
                "Нет такого окружения для этой системы. Проверь furros-de --list.",
            ))
        })
}

fn manager(base: Base, id: &str, configured: bool) -> Option<&'static str> {
    if base != Base::Arch || configured {
        return None;
    }
    match personal::profile(id)?["dm"].as_str()? {
        name @ ("sddm" | "gdm" | "cosmic-greeter") => Some(name),
        _ => None,
    }
}

fn configured() -> io::Result<bool> {
    match fs::symlink_metadata(DISPLAY) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn confirm(message: &str) -> io::Result<bool> {
    print!("{message} [y/N] ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(matches!(
        line.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn run_checked(args: &[&str]) -> io::Result<()> {
    let status = Command::new(args[0]).args(&args[1..]).status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "{} · {status}",
            tr("Команда завершилась с ошибкой")
        )));
    }
    Ok(())
}

pub(super) fn run(args: &[String]) -> io::Result<()> {
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    let request = parse(&words)?;
    let base = base();
    let id = match request {
        Request::List => {
            println!("furros-de --list | furros-de --plan xfce | furros-de xfce");
            let (apps, desktops) = catalog::items();
            for (i, item) in desktops.iter().enumerate() {
                if install(base, i + apps.len()).is_some() {
                    println!("{:12} {}", item.id, item.name);
                }
            }
            return Ok(());
        }
        Request::Plan(id) | Request::Install(id) => id,
    };
    let (index, item) = lookup(base, id)?;
    let mut command = install(base, index).ok_or(io::ErrorKind::InvalidInput)?;
    let before = personal::greeter();
    let proposed = manager(base, id, configured()?);
    println!("{} · {}", item.name, command.join(" "));
    if let Some((_, source)) = item.archive().filter(|_| base == Base::Ubuntu) {
        println!("{source}");
    }
    if let Some(dm) = proposed {
        println!("{} · {dm}", tr("Экран входа по желанию"));
    }
    if matches!(request, Request::Plan(_)) {
        return Ok(());
    }
    if volatile_root() {
        return Err(io::Error::other(tr(
            "Временный снимок. Сохрани файлы отдельно и выбери обычный пункт FurrOS в меню загрузки.",
        )));
    }
    if live()
        || !io::stdin().is_terminal()
        || !io::stdout().is_terminal()
        || !catalog::local_query(&["/usr/bin/id", "-u"])
            .is_some_and(|uid| uid.trim().parse::<u32>().is_ok_and(|n| n > 0))
    {
        return Err(io::Error::other(tr(
            "Запусти furros-de из терминала установленной системы от обычного пользователя.",
        )));
    }

    transaction::check_desktop(base, id)?;
    let enable = match proposed {
        Some(dm)
            if confirm(
                &tr("Установить {} и включить графический вход со следующей загрузки?")
                    .replace("{}", dm),
            )? =>
        {
            command.push(dm);
            Some(dm)
        }
        _ => None,
    };
    if base == Base::Arch {
        let hooks = transaction::pacman_hooks()?;
        command.splice(4..4, hooks.into_iter().chain(["--"]));
    }
    if !confirm(tr(
        "Установить окружение и добавить недостающие файлы профиля?",
    ))? {
        return Ok(());
    }
    run_checked(&command)?;
    if before != personal::greeter() {
        return Err(io::Error::other(tr(
            "Изменился менеджер входа. Проверь настройки перед выходом.",
        )));
    }
    let result = personal::prepare(id, base)?;
    if let Some(dm) = enable {
        // Never start or restart a service under an existing login.
        if configured()? {
            return Err(io::Error::other(tr(
                "Изменился менеджер входа. Проверь настройки перед выходом.",
            )));
        }
        run_checked(&["/usr/bin/sudo", SYSTEMCTL, "enable", dm])?;
        run_checked(&[
            "/usr/bin/sudo",
            SYSTEMCTL,
            "set-default",
            "graphical.target",
        ])?;
    }
    println!("{result}");
    if base == Base::Arch && !configured()? {
        println!(
            "{}",
            tr("Экран входа не включён. Проверь furros-session-report login.")
        );
    } else if base == Base::Arch
        && enable.is_none()
        && output(SYSTEMCTL, &["get-default"]) != "graphical.target"
    {
        println!(
            "{}",
            tr("Система загружается в консоль. Проверь furros-session-report login.")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_desktop_commands_route_to_console() {
        for (args, expected) in [
            (vec!["/usr/local/bin/furros-de", "xfce"], Some(vec!["xfce"])),
            (
                vec![
                    "furros-control-center",
                    "--install-desktop",
                    "--plan",
                    "xfce",
                ],
                Some(vec!["--plan", "xfce"]),
            ),
            (vec!["furros-de"], Some(vec![])),
            (vec!["furros-control-center", "--section", "desktops"], None),
            (vec![], None),
        ] {
            let args = args.into_iter().map(String::from).collect::<Vec<_>>();
            assert_eq!(
                select(&args).map(|a| a.iter().map(String::as_str).collect::<Vec<_>>()),
                expected
            );
        }
    }

    #[test]
    fn no_extra_arguments_app_targets_or_non_catalog_names() {
        for words in [
            vec!["xfce", "--noconfirm"],
            vec!["--plan"],
            vec!["--force"],
            vec!["xfce", "kde"],
        ] {
            assert!(parse(&words).is_err());
        }
        for id in [
            "",
            "console",
            "xfce4",
            "xfce;reboot",
            "--config",
            "firefox",
            "../xfce",
        ] {
            assert!(lookup(Base::Arch, id).is_err());
        }
        assert!(lookup(Base::Unknown, "xfce").is_err());
        assert!(matches!(
            parse(&["--plan", "xfce"]).unwrap(),
            Request::Plan("xfce")
        ));
        assert!(matches!(
            parse(&["xfce"]).unwrap(),
            Request::Install("xfce")
        ));
    }

    #[test]
    fn shared_profiles_and_optional_login() {
        let (index, item) = lookup(Base::Arch, "xfce").unwrap();
        let args = install(Base::Arch, index).unwrap();
        assert_eq!(item.id, "xfce");
        for name in ["xfce4", "xfce4-goodies", "xorg-server", "xorg-xinit"] {
            assert!(args.contains(&name));
        }
        for name in ["-Syu", "--noconfirm", "sddm"] {
            assert!(!args.contains(&name));
        }
        assert_eq!(manager(Base::Arch, "xfce", false), Some("sddm"));
        assert_eq!(manager(Base::Arch, "kde", true), None);
        assert_eq!(manager(Base::Arch, "cosmic", false), Some("cosmic-greeter"));
        assert_eq!(manager(Base::Arch, "gnome", false), Some("gdm"));
        assert_eq!(manager(Base::Ubuntu, "xfce", false), None);
        let (i, _) = lookup(Base::Ubuntu, "xfce").unwrap();
        assert!(install(Base::Ubuntu, i)
            .unwrap()
            .ends_with(&["xfce4", "xfce4-terminal"]));
    }
}
