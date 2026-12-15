//! Installer planner, Linux probes and package transaction runner.
#![forbid(unsafe_code)]
use serde_json::{json, Value};
use std::io::{self, Read};

mod alongside;
mod boot;
mod cache;
mod configure;
mod defaults;
mod desktop;
mod disk;
mod furrboot;
mod inventory;
mod keep_windows;
mod locale;
mod manifest;
mod packages;
mod partition;
mod plan;
mod probe;
mod repository;
mod storage;
mod system;
mod transaction;
mod users;
mod workflow;

type Result<T> = std::result::Result<T, &'static str>;

fn strings(value: &Value) -> Result<Vec<&str>> {
    value
        .as_array()
        .ok_or("expected a list")?
        .iter()
        .map(|s| s.as_str().ok_or("expected a string"))
        .collect()
}

fn run(mode: &str, data: &Value) -> Result<Value> {
    match mode {
        "--scan" => inventory::scan(),
        "--keep-windows" => Ok(keep_windows::detect()?.unwrap_or(Value::Null)),
        "--repo-key" => repository::key(data),
        "--repo-certificate" => repository::certificate(data),
        "--repo-signature" => repository::signature(data),
        "--dependencies" => repository::dependencies(data),
        "--local-signatures" => repository::local_signatures(data),
        "--bundle" => packages::bundle(data),
        "--install-base" => transaction::install(data),
        "--verify-target" => transaction::verify(data),
        "--check-cache" => cache::check(data),
        "--missing" => cache::missing(data),
        "--mirrors" => cache::mirrors(data),
        "--configure-system" => defaults::configure(data),
        "--build-initramfs" => configure::initramfs(data),
        "--install-furrboot" => furrboot::install(data),
        "--locale" => locale::settings(data),
        "--alongside" => alongside::layout(data),
        "--device-info" => probe::info(data),
        "--free-space" => probe::free(data),
        "--desktop" => desktop::setup(data),
        "--whole" => storage::whole(data),
        "--partition-whole" => partition::apply(data),
        "--prepare-mountpoint" => storage::prepare_mountpoint(),
        "--filesystems" => storage::filesystems(data),
        "--account" => system::account(data),
        "--create-users" => users::create(data),
        "--fstab" => system::fstab(data),
        "--swap" => system::swap(data),
        "--hooks" => system::hooks(data),
        "--boot" => boot::config(data),
        "--validate-plan" => plan::validate(data),
        "--packages" => packages::resolve(data),
        "--largest-gap" => disk::largest_gap(data),
        "--manifest" => manifest::checksums(data),
        "--download-size" => manifest::download_size(data),
        "--shrink" => disk::shrink(data),
        _ => Err("unknown installer operation"),
    }
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode == "--version" {
        println!(
            "furros-installer-backend {} protocol=1",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    if matches!(mode.as_str(), "--interactive" | "--install") {
        let args: Vec<_> = std::env::args().skip(2).collect();
        if args.iter().any(|a| a != "--dry-run") {
            eprintln!("invalid installation option");
            std::process::exit(2)
        }
        if let Err(e) = workflow::start(mode == "--interactive", !args.is_empty()) {
            eprintln!("{e}");
            std::process::exit(2)
        }
        return;
    }
    const MAX: u64 = 1024 * 1024;
    let mut raw = Vec::new();
    let result = io::stdin()
        .lock()
        .take(MAX + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "cannot read input")
        .and_then(|n| {
            if n > MAX as usize {
                return Err("request too large");
            }
            let data = serde_json::from_slice(&raw).map_err(|_| "invalid JSON");
            raw.fill(0);
            run(&mode, &data?)
        });
    match result {
        Ok(value) => println!("{value}"),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_unknown_commands() {
        assert!(run("--unknown", &json!({})).is_err());
    }
}
