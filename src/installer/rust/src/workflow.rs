//! The supervisor advances only after the previous stage has completed. Package
//! questions share the input channel, never the command line or a plan file.
use super::Result;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

const STAGES: [&str; 16] = [
    "capture_installation_devices",
    "prepare",
    "check_package_plan",
    "prefetch_base_packages",
    "release_previous_installation",
    "partition",
    "install_packages",
    "copy_furros_files",
    "nvidia_legacy_driver",
    "broadcom_driver",
    "configure",
    "users",
    "desktop_setup",
    "extras",
    "bootloader",
    "finish",
];
fn dispatch(
    lines: impl BufRead,
    mut worker: impl Write,
    mut input: impl BufRead,
    mut report: impl Write,
    interactive: bool,
) -> Result<()> {
    let mut stages = STAGES.iter();
    let mut done = false;
    for line in lines.lines() {
        let line = line.map_err(|_| "worker connection lost")?;
        if let Some(stage) = line.strip_prefix("@@READY ") {
            if stages.next().copied() != Some(stage) {
                return Err("unexpected installer stage");
            }
            writeln!(worker, "run {stage}").map_err(|_| "worker stopped")?;
        } else if line == "@@COMPLETE" {
            if stages.len() != 0 || done {
                return Err("incomplete installation");
            }
            done = true;
        } else {
            // Closing the GUI must not interrupt a filesystem operation.
            let shown = writeln!(report, "{line}")
                .and_then(|_| report.flush())
                .is_ok();
            if line.starts_with("@@C ") {
                let mut answer = String::new();
                let skip = interactive
                    && shown
                    && input.by_ref().take(32).read_line(&mut answer).is_ok()
                    && answer.trim() == "skip";
                writeln!(worker, "{}", if skip { "skip" } else { "abort" })
                    .map_err(|_| "worker stopped")?;
            }
        }
    }
    if done {
        Ok(())
    } else {
        Err("installer stopped before completion")
    }
}

pub fn start(interactive: bool, dry: bool) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Err("Linux required");
    }
    let mut input = io::stdin().lock();
    let mut request = Vec::new();
    const LIMIT: u64 = 1024 * 1024;
    if interactive {
        input
            .by_ref()
            .take(LIMIT + 1)
            .read_until(b'\n', &mut request)
            .map_err(|_| "missing installation plan")?;
    } else {
        input
            .by_ref()
            .take(LIMIT + 1)
            .read_to_end(&mut request)
            .map_err(|_| "missing installation plan")?;
    }
    if request.is_empty() || request.len() > LIMIT as usize {
        return Err("invalid installation request");
    }
    let plan: serde_json::Value =
        serde_json::from_slice(&request).map_err(|_| "invalid installation request")?;
    if !plan.is_object() {
        return Err("expected installation plan");
    }
    let mut cmd = Command::new("/usr/bin/python3");
    cmd.args([
        "-I",
        "-u",
        "/usr/lib/furros/installer/backend.py",
        "--worker",
    ]);
    if interactive {
        cmd.arg("--interactive");
    }
    if dry {
        cmd.arg("--dry-run");
    }
    let mut worker = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "cannot start installer worker")?;
    let mut channel = worker.stdin.take().ok_or("missing worker input")?;
    let written = writeln!(channel, "{plan}");
    drop(plan);
    request.fill(0);
    let status = if written.is_ok() {
        let events = BufReader::new(worker.stdout.take().ok_or("missing worker output")?);
        dispatch(events, channel, input, io::stdout().lock(), interactive)
    } else {
        drop(channel);
        Err("cannot send installation plan")
    };
    let exit = worker
        .wait()
        .map_err(|_| "cannot wait for installer worker")?;
    if !exit.success() {
        return Err("installation failed");
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_stage_jumps_and_premature_success() {
        for raw in [
            "@@READY partition\n",
            "@@COMPLETE\n",
            "@@READY capture_installation_devices\n",
        ] {
            assert!(dispatch(raw.as_bytes(), Vec::new(), io::empty(), io::sink(), false).is_err());
        }
    }
    #[test]
    fn choices_are_separate_from_stages() {
        let mut raw = String::from("@@C {}\n");
        for name in STAGES {
            raw += &format!("@@READY {name}\n");
        }
        raw += "@@COMPLETE\n";
        let mut replies = Vec::new();
        dispatch(
            raw.as_bytes(),
            &mut replies,
            &b"skip\n"[..],
            io::sink(),
            true,
        )
        .unwrap();
        let data = String::from_utf8(replies).unwrap();
        assert!(data.starts_with("skip\nrun capture_installation_devices\n"));
        assert!(data.ends_with("run finish\n"));
    }
}
