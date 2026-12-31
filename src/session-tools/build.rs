#[path = "../native_stamp.rs"]
mod native_stamp;

fn main() {
    native_stamp::source_id();
    if std::env::var_os("CARGO_FEATURE_QT").is_none() {
        return;
    }
    let qt = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("Qt6Widgets")
        .expect("install qt6-base for the session dialogs");
    let mut build = cc::Build::new();
    build.cpp(true).std("c++17").includes(qt.include_paths);
    for path in ["qt/dde.cpp", "qt/report.cpp"] {
        println!("cargo:rerun-if-changed={path}");
        build.file(path);
    }
    build.compile("session_views");
    pkg_config::probe_library("Qt6Widgets").unwrap();
}
