#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn unpack_and_start() -> anyhow::Result<i32> {
    use anyhow::{ensure, Context};
    use std::{env, fs, io::Write, path::PathBuf, process::Command};

    let exe = env::current_exe()?;
    let media = exe.parent().context("Cannot locate the ISO directory")?;
    let mut args = env::args_os().skip(1);
    let mut options = vec![];
    while let Some(arg) = args.next() {
        if arg == "--check-iso" {
            let path = PathBuf::from(args.next().context("Missing ISO filename")?);
            options.push(arg);
            options.push(env::current_dir()?.join(path).into_os_string());
        } else if arg == "--lang" {
            options.push(arg);
            options.push(args.next().context("Missing language")?);
        } else {
            ensure!(arg == "--no-intro", "Unsupported option");
            options.push(arg);
        }
    }

    let tmp = tempfile::Builder::new().prefix("FurrOS-").tempdir()?;
    let dir = tmp.path();
    fs::create_dir(dir.join("platforms"))?;
    macro_rules! unpack {
        ($($name:literal),+ $(,)?) => {$({
            let contents = include_bytes!(concat!(env!("FURROS_QT_BUNDLE"), "/", $name));
            fs::File::create_new(dir.join($name))?.write_all(contents)?;
        })+}
    }
    unpack!(
        "FurrOS-Downloader.exe",
        "Qt6Core.dll",
        "Qt6Gui.dll",
        "Qt6Network.dll",
        "Qt6Svg.dll",
        "Qt6Widgets.dll",
        "libgcc_s_seh-1.dll",
        "libstdc++-6.dll",
        "libwinpthread-1.dll",
        "qt.conf",
        "platforms/qwindows.dll",
        "platforms/qoffscreen.dll",
        "LICENSE",
        "LICENSE-ART.md",
    );
    let status = Command::new(dir.join("FurrOS-Downloader.exe"))
        .current_dir(dir)
        .env("FURROS_MEDIA_DIR", media)
        .env("QT_PLUGIN_PATH", dir)
        .env("QT_QPA_PLATFORM_PLUGIN_PATH", dir.join("platforms"))
        .args(options)
        .status()?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    match unpack_and_start() {
        Ok(0) => std::process::ExitCode::SUCCESS,
        Ok(_) => std::process::ExitCode::FAILURE,
        Err(error) => {
            let title: Vec<_> = "FurrOS Downloader\0".encode_utf16().collect();
            let message: Vec<_> = format!("{error:#}\0").encode_utf16().collect();
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    title.as_ptr(),
                    MB_ICONERROR | MB_OK,
                );
            }
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("The portable installer is for Windows")
}
