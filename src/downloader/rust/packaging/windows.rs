use std::{env, fs, path::PathBuf, process::Command};

pub fn resources() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for path in [
        "../VERSION",
        "../VERSION.combined",
        "../../../VERSION",
        "packaging/windows.rs",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=WINDRES");
    let combined = env::var_os("CARGO_FEATURE_BUNDLED").is_some()
        || env::var_os("CARGO_FEATURE_LOCAL_OFFLINE").is_some();
    let demo = env::var_os("CARGO_FEATURE_DEMO_ONLY").is_some();
    let version = if combined || demo {
        include_str!("../../VERSION.combined")
    } else {
        include_str!("../../VERSION")
    }
    .trim();
    let parts = version
        .split('.')
        .map(|s| s.parse::<u16>().expect("Invalid version component"))
        .collect::<Vec<_>>();
    assert_eq!(parts.len(), 3);
    assert_eq!(version, format!("{}.{}.{}", parts[0], parts[1], parts[2]));
    let numbers = format!("{},{},{},0", parts[0], parts[1], parts[2]);
    let series = match include_str!("../../../../VERSION").trim() {
        "1.0-beta5" => "beta5",
        v => v.strip_prefix("1.0-beta.").expect("Missing OS version"),
    };
    assert!(series
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)));
    let name = if demo {
        format!("FurrOS-Downloader-{series}-Demo")
    } else if combined {
        format!("FurrOS-Downloader-{series}-{version}")
    } else {
        format!("FurrOS-Downloader-{version}")
    };
    let flags = if demo || combined && (series == "beta5" || series.contains("-rc")) {
        2
    } else {
        0
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    // Windows supports a PNG frame inside an ICO directory. Keep the original
    // image byte-for-byte, with no external image conversion tools.
    let png = include_bytes!("../../assets/paw.png");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    assert_eq!(&png[16..20], &png[20..24]);
    assert!((1..=256).contains(&width));
    let mut icon = vec![
        0,
        0,
        1,
        0,
        1,
        0,
        width as u8,
        width as u8,
        0,
        0,
        1,
        0,
        32,
        0,
    ];
    icon.extend_from_slice(&(png.len() as u32).to_le_bytes());
    icon.extend_from_slice(&22u32.to_le_bytes());
    icon.extend_from_slice(png);
    fs::write(out.join("paw.ico"), icon).unwrap();
    let script = format!(
        r#"1 ICON "paw.ico"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEFLAGSMASK 0x3fL
FILEFLAGS {flags}
FILEOS 0x40004L
FILETYPE 1
FILESUBTYPE 0
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "CompanyName", "FurrOS"
   VALUE "FileDescription", "FurrOS Downloader"
   VALUE "FileVersion", "{version}"
   VALUE "InternalName", "{name}"
   VALUE "OriginalFilename", "{name}.exe"
   VALUE "ProductName", "FurrOS"
   VALUE "ProductVersion", "{version}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
    );
    fs::write(out.join("windows.rc"), script).unwrap();
    let (obj, mut compiler) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let mut cmd = Command::new("rc.exe");
        cmd.args(["/nologo", "/fo", "windows.res", "windows.rc"]);
        ("windows.res", cmd)
    } else {
        let mut cmd = Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()));
        cmd.args(["-i", "windows.rc", "-O", "coff", "-o", "windows.o"]);
        ("windows.o", cmd)
    };
    assert!(compiler
        .current_dir(&out)
        .status()
        .expect("Windows resource compiler required")
        .success());
    println!(
        "cargo:rustc-link-arg-bin=furros-downloader-qt={}",
        out.join(obj).display()
    );
    if env::var_os("CARGO_FEATURE_PORTABLE_KIT").is_some() {
        println!(
            "cargo:rustc-link-arg-bin=furros-offline-kit={}",
            out.join(obj).display()
        );
    }
}
