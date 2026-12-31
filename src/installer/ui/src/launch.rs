use std::{
    io::{self, IsTerminal},
    path::Path,
    process::Command,
};

const DONE: &str = "/run/furros-resize-complete";
const TERMINAL_MODE: &str = "--live-resize-terminal";

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Start,
    Resize,
    Recover,
}

fn action(cmd: &str, completed: bool) -> Action {
    if completed
        || !cmd
            .split_ascii_whitespace()
            .any(|w| w.starts_with("furros_resize_gib="))
    {
        Action::Start
    } else if cmd
        .split_ascii_whitespace()
        .any(|w| w == "furros.live=safe")
    {
        Action::Recover
    } else {
        Action::Resize
    }
}

// Runs as the Live user. Only the backend requests privileges and validates
// the device identity, size, interactive confirmation and installation lock.
fn terminal(recovery: bool, lang: &str) {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return;
    }
    loop {
        if Path::new(DONE).exists() {
            return;
        }
        let _ = Command::new("/usr/bin/sudo")
            .args([
                "-n",
                "/usr/bin/systemd-inhibit",
                "--what=sleep:shutdown",
                "--why=FurrOS NTFS",
                "/usr/lib/furros/installer/furros-installer-backend",
                "--live-resize",
            ])
            .status();
        if Path::new(DONE).exists() || !recovery {
            return;
        }
        println!(
            "{}",
            super::tr(
                lang,
                "Установка остановлена. 1 — повторить, 2 — перезагрузить, 3 — открыть терминал."
            )
        );
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            return;
        }
        match line.trim() {
            "1" => continue,
            "2" => {
                let _ = Command::new("/usr/bin/systemctl").arg("reboot").status();
            }
            "3" => {
                let _ = Command::new("/bin/bash").status();
            }
            _ => {}
        }
        return;
    }
}

pub(super) fn ready(args: &[String], lang: &str) -> bool {
    let Ok(cmd) = std::fs::read_to_string("/proc/cmdline") else {
        return false;
    };
    let mode = action(&cmd, Path::new(DONE).exists());
    if args.iter().any(|a| a == TERMINAL_MODE) {
        if mode != Action::Start {
            terminal(mode == Action::Recover, lang);
        }
        std::process::exit(if Path::new(DONE).exists() { 0 } else { 1 });
    }
    if !["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|s| !s.is_empty()))
    {
        eprintln!(
            "{}",
            super::tr(
                lang,
                "Для установки нужен рабочий стол. В консоли выполни furros-live-report. Перезагрузись и выбери другой режим графики."
            )
        );
        return false;
    }
    if mode == Action::Start {
        return true;
    }
    let _ = Command::new("/usr/bin/xfce4-terminal")
        .args([
            "--disable-server",
            "--title=FurrOS · NTFS",
            "--execute",
            "/usr/local/bin/furros-installer",
            TERMINAL_MODE,
            "--lang",
            lang,
        ])
        .status();
    Path::new(DONE).exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_boot_option_can_request_resize() {
        for cmd in [
            "",
            "furros.live=safe",
            "other_furros_resize_gib=30",
            "furros_resize_gib",
        ] {
            assert_eq!(action(cmd, false), Action::Start);
        }
        assert_eq!(action("quiet furros_resize_gib=42", false), Action::Resize);
        assert_eq!(
            action("furros_resize_gib=42 furros.live=safe", false),
            Action::Recover
        );
        assert_eq!(
            action("furros_resize_gib=42 furros.live=safe", true),
            Action::Start
        );
        assert_eq!(action("furros_resize_gib=invalid", false), Action::Resize);
    }
}
