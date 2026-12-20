//! Single Rust entry point. Plans and optional prompts share stdin. Never
//! pass account or encryption secrets through argv, environment or a file.
use super::Result;
use std::io::{self, BufRead, Read, Write};

#[cfg(target_os = "linux")]
pub(crate) fn lock() -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(0o400000)
        .open("/run/furros-install.lock")
        .map_err(|_| "cannot open installation lock")?;
    file.try_lock()
        .map_err(|_| "another installation is active")?;
    Ok(file)
}
pub fn start(interactive: bool, dry: bool) -> Result<()> {
    // The graphical frontend reads stdout. Report failures during validation,
    // device checks and lock acquisition through the same protocol as install errors.
    run(interactive, dry).inspect_err(|e| {
        let _ = writeln!(io::stdout().lock(), "@@E {e}");
    })
}

fn run(interactive: bool, dry: bool) -> Result<()> {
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
    let mut plan: serde_json::Value =
        serde_json::from_slice(&request).map_err(|_| "invalid installation request")?;
    if !plan.is_object() {
        return Err("expected installation plan");
    }
    let checked = super::preflight::normalize(&mut plan, dry)?;
    let targets = super::identity::Targets::capture(&plan, &checked, dry)?;
    let mut session = super::session::Session::new(&plan, targets, dry);
    request.fill(0);
    let mut out = io::stdout().lock();
    let _ = writeln!(
        out,
        "Native FurrOS {} installation{}",
        if plan["offline"] == true {
            "offline"
        } else {
            "Lite"
        },
        if dry { " · dry run" } else { "" }
    );
    drop(plan);
    if dry {
        session.preview(&mut out)
    } else {
        #[cfg(target_os = "linux")]
        let _guard = lock()?;
        super::recovery::require_clear()?;
        session.native_install(
            &mut out,
            &mut super::extras::Questions {
                interactive,
                input: &mut input,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::{json, session::Session};
    #[test]
    fn simulated_install_never_exposes_secrets() {
        for offline in [true, false] {
            for mode in ["whole", "alongside", "manual"] {
                let p = json!({"mode":mode,"disk":"/dev/vda","esp":"/dev/vda1","root_part":"/dev/vda3","username":"tester","password":"testing-only","desktop":"xfce","offline":offline,"filesystem":"btrfs","layouts":["us"]});
                crate::preflight::check(&p, true).unwrap();
                let mut out = vec![];
                Session::new(&p, Default::default(), true)
                    .preview(&mut out)
                    .unwrap();
                let log = String::from_utf8(out).unwrap();
                assert!(log.contains("@@S boot") && log.contains("@@P 100.0"));
                assert!(!log.contains("testing-only"));
            }
        }
    }
}
