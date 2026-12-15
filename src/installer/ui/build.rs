use std::{env, path::PathBuf, process::Command};

fn main() {
    for f in [
        "export.py",
        "../catalog.py",
        "../terms.py",
        "../i18n.py",
        "../../../VERSION",
        "../../../profile/airootfs/usr/share/fonts/furros/Nunito.ttf",
    ] {
        println!("cargo:rerun-if-changed={f}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("catalog.json");
    let python = if cfg!(windows) { "python" } else { "python3" };
    assert!(Command::new(python)
        .args(["-B", "export.py"])
        .arg(out)
        .status()
        .expect("Python required to export installer catalog")
        .success());
}
