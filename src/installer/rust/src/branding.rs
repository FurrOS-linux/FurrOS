//! Install the signed distribution packages into the new system and seed
//! desktop settings before creating the first user.
use crate::{
    bootstrap::{capture, verify, Scratch},
    defaults, json, keep_windows, postinstall,
    preflight::CATALOG,
    repository, signed,
    transaction::ROOT,
    Result, Value,
};
use std::{fs, io::Write, path::Path};

fn chroot(args: &[&str]) -> Result<String> {
    capture("/usr/bin/arch-chroot", &[&[ROOT][..], args].concat())
}
pub fn install_archives(repo: &Path, names: &[&str], overwrite: bool) -> Result<()> {
    let root = Path::new(ROOT);
    let staging = Scratch::new(&root.join("var/tmp"))?;
    let inside = staging
        .0
        .strip_prefix(root)
        .map_err(|_| "invalid package workspace")?;
    let inside = format!("/{}", inside.to_str().ok_or("invalid package workspace")?);
    let conf = fs::read_to_string(root.join("etc/pacman.conf"))
        .map_err(|_| "missing pacman configuration")?;
    let strict = repository::local_signatures(&json!(conf))?;
    fs::write(
        staging.0.join("pacman.conf"),
        strict.as_str().ok_or("missing signature policy")?,
    )
    .map_err(|_| "cannot set signature policy")?;
    let config = format!("{inside}/pacman.conf");
    let mut args = vec![
        "pacman",
        "-U",
        "--config",
        &config,
        "--noconfirm",
        "--needed",
    ];
    if overwrite {
        args.extend([
            "--overwrite",
            "/etc/skel/*",
            "--overwrite",
            "/etc/xdg/*",
            "--overwrite",
            "/etc/dconf/*",
        ])
    }
    let mut archives = vec![];
    for name in names {
        let file = signed::archive(repo, name)?;
        let filename = file
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("invalid archive name")?;
        for component in [filename.to_owned(), format!("{filename}.sig")] {
            fs::copy(repo.join(&component), staging.0.join(&component))
                .map_err(|_| "cannot stage signed package")?;
        }
        archives.push(format!("{inside}/{filename}"))
    }
    args.extend(archives.iter().map(String::as_str));
    chroot(&args)?;
    verify(&json!(names), &json!({}))
}
fn install_repository(dkms: bool) -> Result<()> {
    let repo = Path::new(signed::REPO);
    let trust = signed::Trust::new()?;
    trust.verify(&repo.join("furros.db"))?;
    let root = Path::new(ROOT);
    let tmp = Scratch::new(&root.join("var/tmp"))?;
    let cert = tmp.0.join("furros.gpg");
    fs::copy(repo.join("furros.gpg"), &cert).map_err(|_| "cannot copy release certificate")?;
    let key = cert
        .strip_prefix(root)
        .map_err(|_| "invalid certificate path")?;
    chroot(&["pacman-key", "--add", &format!("/{}", key.display())])?;
    chroot(&["pacman-key", "--lsign-key", trust.fingerprint()?])?;
    install_archives(
        repo,
        &signed::names(keep_windows::detect()?.is_none(), dkms)?,
        true,
    )
}
fn localize(root: &Path, lang: &str) -> Result<()> {
    let index = match lang {
        "ru" => return Ok(()),
        "pl" => 1,
        "es" => 2,
        "de" => 3,
        _ => 0,
    };
    for (name, src, translations) in [
        (
            "hypr/hyprlock.conf",
            "Привет, $USER 🐾",
            [
                "Hi, $USER 🐾",
                "Cześć, $USER 🐾",
                "Hola, $USER 🐾",
                "Hallo, $USER 🐾",
            ],
        ),
        (
            "hypr/hyprlock.conf",
            "Пароль…",
            ["Password…", "Hasło…", "Contraseña…", "Passwort…"],
        ),
        (
            "wofi/config",
            "Найти приложение…",
            [
                "Find an app…",
                "Znajdź aplikację…",
                "Buscar aplicación…",
                "App suchen…",
            ],
        ),
    ] {
        let path = format!("etc/skel/.config/{name}");
        if !root.join(&path).is_file() {
            continue;
        }
        let current =
            fs::read_to_string(root.join(&path)).map_err(|_| "unreadable desktop template")?;
        defaults::write_file(
            root,
            &path,
            current.replace(src, translations[index]).as_bytes(),
            None,
        )
        .map_err(|_| "cannot translate desktop template")?;
    }
    Ok(())
}
const BG: &str = "/usr/share/backgrounds/furros";
fn wallpaper(p: &Value) -> String {
    let name = p["wallpaper"].as_str().unwrap_or("furros-default.png");
    let animated = p["wallpaper_video"].as_str().is_some_and(|s| !s.is_empty())
        || CATALOG["animated"].as_array().is_some_and(|a| {
            a.iter().any(|r| {
                r[0].as_str()
                    .is_some_and(|stem| name == format!("{stem}.png"))
            })
        });
    if animated {
        format!("{BG}/animated/{name}")
    } else {
        format!("{BG}/{name}")
    }
}
fn settings(p: &Value, video: &str) -> Result<String> {
    let de = postinstall::desktop(p)?["id"]
        .as_str()
        .ok_or("missing desktop")?;
    let academy = u8::from(p["academy"] != false);
    let fetch = u8::from(p["fastfetch"] != false);
    let lang = p["ui_lang"].as_str().unwrap_or("ru");
    let kernel = p["kernel"].as_str().unwrap_or("linux");
    Ok(format!("DESKTOP={de}\nWALLPAPER={BG}/current.png\nWALLPAPER_VIDEO={video}\nACADEMY_ON_FIRST_LOGIN={academy}\nFASTFETCH={fetch}\nUI_LANG={lang}\nKERNEL={kernel}\n"))
}
fn terminal(original: &str) -> String {
    original.replacen("if [[ -z \u{24}{FURROS_NO_FETCH-}","if ! command grep -Fqx FASTFETCH=0 /etc/furros/settings.conf 2>/dev/null &&\n        [[ -z \u{24}{FURROS_NO_FETCH-}",1)
}
pub fn apply(p: &Value, devices: &Value, dkms: bool, report: &mut impl Write) -> Result<()> {
    #[cfg(target_os = "linux")]
    crate::transaction::check_mount(devices)?;
    #[cfg(not(target_os = "linux"))]
    let _ = devices;
    if !cfg!(target_os = "linux") {
        return Err("Linux required");
    }
    let lang = p["ui_lang"].as_str().unwrap_or("ru");
    let _ = writeln!(
        report,
        "@@S branding\n@@P 70.0 {}",
        if lang == "en" {
            "Installing FurrOS themes and applications"
        } else {
            "Переношу оформление FurrOS"
        }
    );
    if !crate::ubuntu::active() {
        install_repository(dkms)?;
    }
    let root = Path::new(ROOT);
    let de = postinstall::desktop(p)?["id"]
        .as_str()
        .ok_or("invalid desktop")?;
    let mut still = wallpaper(p);
    if !root.join(&still[1..]).is_file() {
        still = format!("{BG}/furros-default.png")
    }
    capture(
        "/usr/bin/ln",
        &["-sfn", &still, &format!("{ROOT}{BG}/current.png")],
    )?;
    defaults::write_file(
        root,
        "etc/furros/settings.conf",
        settings(p, &crate::wallpaper::video(p, report))?.as_bytes(),
        None,
    )
    .map_err(|_| "cannot write FurrOS settings")?;
    let shell = "etc/furros/bashrc";
    if root.join(shell).is_file() {
        let text = fs::read_to_string(root.join(shell)).map_err(|_| "invalid shell settings")?;
        let modified = terminal(&text);
        if text != modified {
            defaults::write_file(root, shell, modified.as_bytes(), None)
                .map_err(|_| "cannot configure Fastfetch")?;
        }
    }
    let template = format!("/usr/share/furros/skel/{de}");
    // Ubuntu's target helper already copied and customized the selected
    // template. Recopying the Live version resets keyboard and startup rules.
    if !crate::ubuntu::active() && Path::new(&template).is_dir() {
        for dest in ["etc/skel", "usr/share/furros/skel/hyprland"] {
            if dest != "etc/skel" && de != "hyprland" {
                continue;
            }
            let dst = root.join(dest);
            fs::create_dir_all(&dst).map_err(|_| "cannot create desktop template directory")?;
            capture(
                "/usr/bin/cp",
                &[
                    "-RL",
                    "--preserve=mode,timestamps",
                    &format!("{template}/."),
                    dst.to_str().unwrap(),
                ],
            )?;
        }
    }
    localize(root, lang)?;
    if !crate::ubuntu::active() {
        chroot(&["/usr/local/bin/furros-brand"])?;
        // Production repositories own these files since 4.6. A compatibility
        // image may intentionally use an older signed repository for QA.
        for (path, mode) in [
            ("usr/local/bin/furros-control-center", 0o755),
            ("usr/share/pixmaps/furros-control-center.png", 0o644),
            (
                "usr/share/applications/furros-control-center.desktop",
                0o644,
            ),
            ("usr/lib/furros/update-center/center", 0o755),
            ("usr/lib/furros/update-center/furros-update-dialog", 0o755),
            ("usr/share/applications/furros-update-center.desktop", 0o644),
            ("etc/pacman.d/hooks/05-furros-snapshot.hook", 0o644),
            ("usr/lib/furros/snapshot-before-upgrade", 0o755),
        ] {
            if root.join(path).is_file() {
                continue;
            }
            if path.starts_with("usr/lib/furros/update-center/")
                && root
                    .join("usr/lib/furros/update-center/center.py")
                    .is_file()
                && !root.join("usr/lib/furros/update-center/center").is_file()
            {
                continue;
            }
            let contents =
                fs::read(Path::new("/").join(path)).map_err(|_| "missing update center asset")?;
            defaults::write_file(root, path, &contents, Some(mode))
                .map_err(|_| "cannot install update center")?;
        }
    }
    let _ = fs::copy(
        root.join(format!("usr/share/furros/fastfetch/config.{lang}.jsonc")),
        root.join("etc/xdg/fastfetch/config.jsonc"),
    );
    Ok(())
}
#[test]
fn settings_and_shell_are_repeatable() {
    let p = json!({"desktop":"xfce","fastfetch":false,"academy":false,"wallpaper":"ice.png","wallpaper_video":"ice.mp4"});
    assert_eq!(wallpaper(&p), format!("{BG}/animated/ice.png"));
    let text = settings(&p, "").unwrap();
    assert!(text.contains("WALLPAPER_VIDEO=\nACADEMY_ON_FIRST_LOGIN=0\nFASTFETCH=0\n"));
    let edited = terminal("if [[ -z \u{24}{FURROS_NO_FETCH-} ]]");
    assert!(edited.contains("FASTFETCH=0"));
    assert_eq!(terminal(&edited), edited);
}
