use regex::Regex;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};
fn repair(input: &str) -> String {
    let bad = Regex::new(r#"(?s)[ \t]*<keybind\b[^>]*\bkey="undefined"[^>]*>.*?</keybind>\s*\n?"#)
        .unwrap();
    let empty = Regex::new(
        r#"(?s)[ \t]*<keybind\b[^>]*>\s*<action name="" command="" />\s*</keybind>\s*\n?"#,
    )
    .unwrap();
    empty
        .replace_all(&bad.replace_all(input, ""), "")
        .into_owned()
}
fn main() {
    furros_session_tools::show_version!();
    let arg = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            furros_session_tools::home().join(".config/budgie-desktop/labwc/rc.xml")
        });
    let path = if let Ok(p) = arg.strip_prefix("~") {
        furros_session_tools::home().join(p)
    } else {
        arg
    };
    let Ok(input) = fs::read_to_string(&path) else {
        return;
    };
    let output = repair(&input);
    if output != input && fs::write(&path, output).is_ok() {
        let _ = Command::new("labwc")
            .arg("--reconfigure")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_valid_shortcuts() {
        let input = r#"<keyboard>
  <keybind key="undefined"><action name="Close" /></keybind>
  <keybind key="A"><action name="" command="" /></keybind>
  <keybind key="B"><action name="Close" /></keybind>
</keyboard>"#;
        let output = repair(input);
        assert!(output.contains("key=\"B\""));
        assert!(!output.contains("undefined"));
        assert!(!output.contains("key=\"A\""));
        assert_eq!(repair(&output), output);
    }
}
