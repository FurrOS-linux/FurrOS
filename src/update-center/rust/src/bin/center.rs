use furros_update_tools::desktop::*;
use furros_update_tools::{err, root, Result};
use std::{
    fs,
    io::{self, IsTerminal, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawFd,
        process::{CommandExt, ExitStatusExt},
    },
    path::Path,
    process::Command,
};
fn keep(status: i32) -> i32 {
    print!("{} ", tr("result").replace("{}", &status.to_string()));
    let _ = io::stdout().flush();
    let _ = io::stdin().read_line(&mut String::new());
    status
}
fn status(status: std::process::ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(1))
}
fn terminal_update() -> i32 {
    if !io::stdin().is_terminal() {
        return 2;
    }
    let state = probe().unwrap_or("unknown");
    if !["arch", "ubuntu"].contains(&state) {
        println!("{}", tr(state));
        return keep(1);
    }
    let work = (|| -> Result<i32> {
        let d = std::env::var("XDG_RUNTIME_DIR")?;
        let p = Path::new(&d);
        if !p.is_absolute() || p.metadata()?.uid() != unsafe { libc::geteuid() } {
            return Err(err("unsafe runtime directory"));
        }
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(p.join("furros-update-center.lock"))?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            println!("{}", tr("active"));
            return Ok(1);
        }
        let s = status(Command::new(UPDATER).status()?);
        println!("{}", tr(if s == 0 { "finished" } else { "failed" }));
        Ok(s)
    })();
    keep(work.unwrap_or_else(|_| {
        println!("{}", tr("unknown"));
        1
    }))
}
fn snapshots() -> i32 {
    if root() || !io::stdin().is_terminal() {
        return 2;
    }
    keep(
        Command::new("/usr/bin/sudo")
            .args([SNAPPER, "-c", "root", "list"])
            .status()
            .map(status)
            .unwrap_or_else(|_| {
                println!("{}", tr("snapshot_error"));
                1
            }),
    )
}
fn dialog(args: &[String]) -> i32 {
    let path = std::env::current_exe().map(|p| p.with_file_name("furros-update-dialog"));
    let error = match path {
        Ok(p) => Command::new(p).args(args).exec(),
        Err(e) => e,
    };
    eprintln!("{}: {error}", tr("open_failed"));
    1
}

fn main() {
    furros_update_tools::show_version!();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let code = match args.as_slice() {
        [a] if a == "--terminal" => terminal_update(),
        [a] if a == "--snapshots" => snapshots(),
        [] => {
            // A partial desktop package upgrade can temporarily leave the main
            // executable unavailable. Keep the standalone dialog usable then.
            let _ = Command::new(NATIVE).args(["--section", "updates"]).exec();
            dialog(&args)
        }
        _ => dialog(&args),
    };
    std::process::exit(code)
}
