#![cfg(target_os = "linux")]

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn rejected_plan_reports_one_error_without_echoing_credentials() {
    for mode in ["--interactive", "--install"] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_furros-installer-backend"))
            .args([mode, "--dry-run"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let sample = "secret-must-not-appear";
        writeln!(child.stdin.take().unwrap(), "{{\"password\":\"{sample}\"}}").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(!output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.lines().filter(|l| l.starts_with("@@E ")).count(), 1);
        assert!(!text.contains("@@S disk"));
        assert!(!text.contains(sample));
        assert!(!String::from_utf8_lossy(&output.stderr).contains(sample));
    }
}
