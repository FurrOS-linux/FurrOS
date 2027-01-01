#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use clap::Parser;
use furros_downloader::REPO;
use serde_json::json;
use std::ffi::{c_char, c_void, CStr, CString};

#[derive(Debug, Parser)]
#[command(version, about = "FurrOS Downloader")]
struct Args {
    #[arg(long,default_value=REPO)]
    repo: String,
    #[arg(long)]
    tag: Option<String>,
    #[arg(long)]
    sha256: Option<String>,
    #[arg(long)]
    demo: bool,
    #[arg(long)]
    no_intro: bool,
    #[cfg(any(feature = "local-offline", feature = "beta-pair"))]
    #[arg(long)]
    check_iso: Option<std::path::PathBuf>,
    #[arg(long,value_parser=["ru","en","pl","es","de"])]
    lang: Option<String>,
    #[cfg(any(debug_assertions, feature = "demo-only"))]
    #[arg(long, hide = true)]
    snapshot: Option<String>,
    #[cfg(debug_assertions)]
    #[arg(long, hide = true)]
    qa: Option<String>,
}

#[path = "qt/controller.rs"]
mod controller;
use controller::Controller;

type Request = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type Free = unsafe extern "C" fn(*mut c_char);
extern "C" {
    fn downloader_ui(
        options: *const c_char,
        context: *mut c_void,
        send: Request,
        release: Free,
    ) -> i32;
}

// Qt invokes both callbacks synchronously on the GUI thread. The event loop
// returns before the controller is dropped. No string borrows its buffer.
unsafe extern "C" fn request(context: *mut c_void, data: *const c_char) -> *mut c_char {
    if context.is_null() || data.is_null() {
        return std::ptr::null_mut();
    }
    let result = (&mut *context.cast::<Controller>()).request(CStr::from_ptr(data).to_bytes());
    CString::new(result.to_string()).map_or(std::ptr::null_mut(), CString::into_raw)
}
unsafe extern "C" fn release(data: *mut c_char) {
    if !data.is_null() {
        drop(CString::from_raw(data));
    }
}
fn main() -> anyhow::Result<()> {
    #[cfg(all(windows, not(feature = "demo-only")))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--repair-furrboot")) {
        let args = std::env::args_os().collect::<Vec<_>>();
        anyhow::ensure!(args.len() == 3, "Invalid repair request");
        std::process::exit(furros_downloader::repair::run_worker(
            args[2].to_str().unwrap_or_default(),
        ));
    }
    #[cfg(all(windows, feature = "windows-live", not(feature = "demo-only")))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--live-worker")) {
        let args = std::env::args_os().collect::<Vec<_>>();
        anyhow::ensure!(args.len() == 3, "Invalid Live request");
        std::process::exit(furros_downloader::live::run_worker(
            args[2].to_str().unwrap_or_default(),
        ));
    }
    #[cfg(all(windows, not(feature = "demo-only")))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--usb-worker")) {
        let args = std::env::args_os().collect::<Vec<_>>();
        anyhow::ensure!(args.len() == 3, "Invalid USB request");
        return furros_downloader::winusb::run_worker(args[2].to_str().unwrap_or_default());
    }
    let a = Args::parse();
    #[cfg(any(feature = "local-offline", feature = "beta-pair"))]
    if let Some(path) = &a.check_iso {
        use furros_downloader::{local_image, Http, Transfer};
        let build = local_image::for_size(path.metadata()?.len())?;
        let http = Http::new(None)?;
        let hash = http.expected_hash(&build, None)?;
        let stop = std::sync::atomic::AtomicBool::new(false);
        Transfer { http: &http, stop: &stop }.verify(&build, path, &hash, |_| {})?;
        return Ok(());
    }
    let media_dir = if cfg!(feature = "local-offline") && !a.demo {
        std::env::var_os("FURROS_MEDIA_DIR").map(std::path::PathBuf::from)
            .or_else(|| std::env::current_exe().ok()?.parent().map(std::path::Path::to_path_buf))
    } else {
        None
    };
    #[cfg(feature = "demo-only")]
    let a = Args { demo: true, ..a };
    #[cfg(any(debug_assertions, feature = "demo-only"))]
    let snapshot = a.snapshot.as_deref();
    #[cfg(not(any(debug_assertions, feature = "demo-only")))]
    let snapshot = None::<&str>;
    #[cfg(debug_assertions)]
    let qa = a.qa.as_deref();
    #[cfg(not(debug_assertions))]
    let qa = None::<&str>;
    anyhow::ensure!(
        (snapshot.is_none() && qa.is_none()) || a.demo
            || (snapshot.is_none() && cfg!(all(debug_assertions, feature = "local-offline"))),
        "Snapshots require --demo"
    );
    let version = include_str!("../../../../VERSION")
        .trim()
        .trim_start_matches("1.0-beta.");
    let channel = if cfg!(feature = "demo-only") {
        "demo_build"
    } else if cfg!(any(feature = "bundled", feature = "local-offline")) {
        if version == "1.0-beta5" || version.contains("-rc") {
            "preview"
        } else {
            "stable"
        }
    } else {
        ""
    };
    let controls = ["ru", "en", "es", "pl", "de"]
        .into_iter()
        .map(|lang| {
            (
                lang.to_string(),
                furros_downloader::nousb::view::strings(lang).clone(),
            )
        })
        .collect::<serde_json::Map<String, serde_json::Value>>();
    let options=CString::new(json!({"full_kit":cfg!(feature = "beta-pair"),"live_capable":cfg!(all(windows, feature = "windows-live")) && !a.demo && a.sha256.is_none(),"media_dir":media_dir,"updates":controller::updates::enabled(&a),"preflight":controls,"windows":cfg!(windows),"usb":cfg!(any(windows,target_os="linux")),"app":env!("CARGO_PKG_VERSION"),"repo":a.repo,"version":version,"channel":channel,"lang":a.lang,"demo":a.demo,"no_intro":a.no_intro,"snapshot":snapshot,"qa":qa}).to_string())?;
    let mut controller = Controller::new(a, furros_downloader::Http::new(None)?);
    let code = unsafe {
        downloader_ui(
            options.as_ptr(),
            std::ptr::addr_of_mut!(controller).cast(),
            request,
            release,
        )
    };
    drop(controller);
    if code != 0 {
        std::process::exit(code)
    }
    Ok(())
}
