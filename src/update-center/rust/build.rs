#[path = "../../native_stamp.rs"]
mod native_stamp;

fn main() {
    native_stamp::source_id();
    if std::env::var_os("CARGO_FEATURE_QT").is_some() {
        let qt = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe("Qt6Widgets")
            .expect("install qt6-base for the standalone update dialog");
        cc::Build::new()
            .cpp(true)
            .std("c++17")
            .includes(qt.include_paths)
            .file("qt/update.cpp")
            .compile("update_view");
        pkg_config::probe_library("Qt6Widgets").unwrap();
    }
}
