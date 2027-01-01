#[path = "packaging/live_kit.rs"]
mod live_kit;
#[path = "packaging/windows.rs"]
mod windows;
use std::process::Command;
use std::{env, fs, path::PathBuf};

fn config(flag: &str, package: &str) -> String {
    let out = Command::new("pkg-config")
        .args([flag, package])
        .output()
        .expect("pkg-config");
    assert!(out.status.success(), "Missing {package}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn qt() {
    windows::resources();
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let libs = ["Qt6Widgets", "Qt6Gui", "Qt6Core"];
    let mut build = cc::Build::new();
    if env::var("PROFILE").as_deref() == Ok("debug") {
        build.define("FURROS_UI_TEST", None);
    }
    build
        .cpp(true)
        .std("c++17")
        .file("qt/main.cpp")
        .flag_if_supported("-Wno-unused-parameter");
    println!("cargo:rerun-if-env-changed=QT_ROOT");
    println!("cargo:rerun-if-changed=qt");
    println!("cargo:rerun-if-changed=../assets");
    let sdk = env::var_os("QT_ROOT").map(PathBuf::from);
    let rcc = if windows {
        let sdk = sdk
            .as_deref()
            .expect("Set QT_ROOT to the Qt 6 installation");
        let include = sdk.join("include");
        build.include(&include);
        for module in libs {
            build.include(include.join(module.replace("Qt6", "Qt")));
        }
        println!(
            "cargo:rustc-link-search=native={}",
            sdk.join("lib").display()
        );
        sdk.join("bin/rcc.exe")
    } else {
        for include in config("--cflags-only-I", "Qt6Widgets")
            .split_whitespace()
            .filter_map(|s| s.strip_prefix("-I"))
        {
            build.include(include);
        }
        for lib in config("--libs-only-L", "Qt6Widgets")
            .split_whitespace()
            .filter_map(|s| s.strip_prefix("-L"))
        {
            println!("cargo:rustc-link-search=native={lib}");
        }
        PathBuf::from(config("--variable=libexecdir", "Qt6Core")).join("rcc")
    };
    let generated = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("assets.cpp");
    let status = Command::new(rcc)
        .args([
            "--no-compress",
            "--name",
            "downloader",
            "qt/resources.qrc",
            "-o",
        ])
        .arg(&generated)
        .status()
        .expect("Run Qt rcc");
    assert!(status.success(), "Could not embed downloader artwork");
    build.file(generated).compile("downloader_qt");
    for lib in libs {
        println!("cargo:rustc-link-lib={lib}");
    }
}

fn live() {
    use sha2::{Digest, Sha256};
    println!("cargo:rerun-if-env-changed=FURROS_DL_EFI");
    let source =
        PathBuf::from(env::var_os("FURROS_DL_EFI").expect(
            "A Windows Live build requires the verified arch.efi template in FURROS_DL_EFI",
        ));
    println!("cargo:rerun-if-changed={}", source.display());
    let bytes = fs::read(source).expect("Cannot read arch.efi");
    let hash = format!("{:x}", Sha256::digest(&bytes));
    assert_eq!(
        hash,
        include_str!("src/live/template.sha256").trim(),
        "Unreviewed Arch Live template"
    );
    println!("cargo:rerun-if-changed=packaging/live_kit.rs");
    println!("cargo:rerun-if-changed=src/live/template.sha256");
    println!("cargo:rerun-if-changed=src/live/kit.sha256");
    let bytes = if env::var_os("CARGO_FEATURE_BETA_PAIR").is_some() {
        live_kit::isolate(bytes)
    } else {
        bytes
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("arch.efi");
    fs::write(out, bytes).expect("Cannot embed arch.efi");
}
fn main() {
    if env::var_os("CARGO_FEATURE_WINDOWS_LIVE").is_some() {
        live();
    }
    if env::var_os("CARGO_FEATURE_QT").is_some() {
        qt()
    }
    println!("cargo:rerun-if-env-changed=FURROS_DL_MANIFEST");
    println!("cargo:rerun-if-changed=../../../VERSION");
    if env::var_os("CARGO_FEATURE_BUNDLED").is_some() {
        let version = fs::read_to_string("../../../VERSION").expect("Read VERSION");
        let source = env::var_os("FURROS_DL_MANIFEST")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(format!("../../../tools/images-{}.json", version.trim()))
            });
        println!("cargo:rerun-if-changed={}", source.display());
        let target = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("images.json");
        fs::copy(source, target)
            .expect("A packaged downloader requires the reviewed image manifest for this version");
    }
}
