#[path = "../../native_stamp.rs"]
mod native_stamp;
use std::{env, path::PathBuf, process::Command};

fn bridge(file: &str, libs: &[&str], meta_objects: bool) {
    let source = format!("qt/{file}.cpp");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut compiler = cc::Build::new();
    compiler.cpp(true).std("c++17").include(&out).file(&source);
    let mut moc = Command::new(
        PathBuf::from(pkg_config::get_variable("Qt6Core", "libexecdir").unwrap()).join("moc"),
    );
    for name in libs {
        let qt = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe(name)
            .unwrap_or_else(|e| panic!("need {name} for {file}: {e}"));
        for inc in qt.include_paths {
            moc.arg("-I").arg(&inc);
            compiler.include(inc);
        }
    }
    if meta_objects {
        let status = moc
            .arg(&source)
            .arg("-o")
            .arg(out.join(format!("{file}.moc")))
            .status()
            .expect("run Qt moc");
        assert!(status.success(), "Qt moc failed on {source}");
    }
    compiler.compile(&format!("academy_{file}"));
    for name in libs {
        pkg_config::probe_library(name).unwrap();
    }
}

fn main() {
    native_stamp::source_id();
    if env::var_os("CARGO_FEATURE_QT").is_some() {
        bridge("welcome", &["Qt6Widgets", "x11"], false);
        bridge("lapa", &["Qt6Widgets"], false);
        bridge("reader", &["Qt6Widgets", "Qt6Qml"], true);
    }
    if env::var_os("CARGO_FEATURE_WEB").is_some() {
        bridge("artists", &["Qt6WebEngineWidgets"], false);
        bridge("web", &["Qt6WebEngineWidgets", "Qt6WebChannel"], true);
    }
}
