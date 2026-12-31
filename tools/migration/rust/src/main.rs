//! Development and QA entry point for the Rust migration core.
//! This is not the installed root migration launcher.
use furros_migration::repository::{verify_target, LocalRepo};
use furros_migration::*;
use std::fs;
use std::path::Path;

fn usage() {
    println!(
        "FurrOS · Rust migration verification (development)\n\
    route 46|47 OS_RELEASE [--interrupted] [--complete] [--early-native] [--retry]\n\
    verify-offline REPOSITORY KEYRING PACMAN_INVENTORY\n\
    Only local files are read; this program does not install or activate anything."
    );
}
fn read_text(s: &str) -> Result<String> {
    let path = Path::new(s);
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() >= 4 * 1024 * 1024 {
        return Err("Expected bounded regular fixture file".into());
    }
    fs::read_to_string(path).map_err(|e| e.to_string())
}
fn run(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("-h" | "--help") | None => {
            usage();
            Ok(())
        }
        Some("route") if args.len() >= 3 => {
            let flags = &args[3..];
            if flags.iter().any(|f| {
                !matches!(
                    f.as_str(),
                    "--interrupted" | "--complete" | "--early-native" | "--retry"
                )
            }) {
                return Err("Unknown route flag".into());
            }
            let has = |flag: &str| flags.iter().any(|s| s == flag);
            let text = read_text(&args[2])?;
            let route = match args[1].as_str() {
                "46" => stage_46(
                    &text,
                    has("--interrupted"),
                    has("--complete"),
                    has("--retry"),
                )?,
                "47" => stage_47(
                    &text,
                    has("--interrupted"),
                    has("--complete"),
                    has("--early-native"),
                )?,
                _ => return Err("Expected 46 or 47".into()),
            };
            println!("{}", route.as_str());
            Ok(())
        }
        Some("verify-offline") if args.len() == 4 => {
            let folder = fs::canonicalize(&args[1]).map_err(|e| e.to_string())?;
            let key = Path::new(&args[2]);
            let key_meta = fs::symlink_metadata(key).map_err(|e| e.to_string())?;
            if !key_meta.is_file() {
                return Err("Expected ordinary keyring file".into());
            }
            let pkgs = local_packages(&read_text(&args[3])?);
            let mut repo = LocalRepo {
                folder: &folder,
                key,
            };
            let verified = verify_target(&mut repo, &pkgs)?;
            println!(
                "Подтверждена подпись 4.7 · {} {}",
                folder.display(),
                verified.database_digest
            );
            Ok(())
        }
        _ => Err("Unknown command; use --help".into()),
    }
}
fn main() {
    if let Err(e) = run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("Проверка остановлена. {e}");
        std::process::exit(1);
    }
}
