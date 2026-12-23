//! Create the installation account on the verified root. Credentials enter only
//! through stdin and the password-setting command is never allowed to log output.
use super::{
    configure::{fields, flag},
    json, system, Result, Value,
};

fn templates(desktop: &str) -> Result<&'static [&'static str]> {
    Ok(match desktop {
        "hyprland" => &["hypr/hyprland.lua", "waybar/config.jsonc"],
        "niri" => &["niri/config.kdl", "waybar/config.jsonc"],
        "sway" => &["sway/config", "waybar/config.jsonc"],
        "i3" => &["i3/config"],
        "bspwm" => &["bspwm/bspwmrc", "sxhkd/sxhkdrc", "polybar/config.ini"],
        "awesome" => &[
            "awesome/furros-theme.lua",
            "awesome/furros-keys.lua",
            "awesome/rc.lua",
        ],
        "qtile" => &["qtile/config.py"],
        "kde" | "gnome" | "cosmic" | "cinnamon" | "xfce" | "mate" | "budgie" | "lxqt"
        | "deepin" | "console" => &[],
        _ => return Err("unsupported desktop for account setup"),
    })
}

pub(super) fn password(value: &Value) -> Result<&str> {
    let password = value.as_str().ok_or("missing account password")?;
    let minimum = super::preflight::CATALOG["min_password"]
        .as_u64()
        .ok_or("password policy missing")? as usize;
    if password.chars().count() < minimum || password.contains(['\0', '\n', '\r']) {
        return Err("invalid account password");
    }
    Ok(password)
}

pub fn create(p: &Value) -> Result<Value> {
    fields(
        p,
        &[
            "username",
            "fullname",
            "lock_root",
            "password",
            "desktop",
            "target",
            "dry_run",
        ],
    )?;
    let account = system::account(p)?;
    let templates = templates(p["desktop"].as_str().ok_or("missing desktop")?)?;
    let credential = password(&p["password"])?;
    if !flag(p, "dry_run")? {
        #[cfg(target_os = "linux")]
        linux::create(p, &account, templates, credential)?;
        #[cfg(not(target_os = "linux"))]
        return Err("Linux required");
    }
    let _ = credential;
    Ok(json!({"root_locked": account["lock"], "templates": templates}))
}

#[cfg(any(target_os = "linux", test))]
fn account_names(account: &Value, credential: &str) -> Result<Vec<u8>> {
    let mut payload = Vec::new();
    for user in super::strings(&account["passwords"])? {
        payload.extend_from_slice(user.as_bytes());
        payload.push(b':');
        payload.extend_from_slice(credential.as_bytes());
        payload.push(b'\n');
    }
    Ok(payload)
}

#[cfg(any(target_os = "linux", test))]
fn account_row<'a>(database: &'a str, user: &str) -> Option<&'a str> {
    let mut rows = database.lines().filter_map(|line| {
        let (name, rest) = line.split_once(':')?;
        (name == user).then_some(rest)
    });
    let row = rows.next()?;
    rows.next().is_none().then_some(row)
}

#[cfg(any(target_os = "linux", test))]
fn verify_account(database: &str, user: &str) -> bool {
    let Some(row) = account_row(database, user) else {
        return false;
    };
    let fields = row.split(':').collect::<Vec<_>>();
    fields.len() == 6
        && fields[1].parse::<u32>().is_ok_and(|n| n > 0)
        && fields[2].parse::<u32>().is_ok_and(|n| n > 0)
        && fields[4] == format!("/home/{user}")
        && fields[5] == "/bin/bash"
}

#[cfg(any(target_os = "linux", test))]
fn verify_password(database: &str, user: &str, locked: bool) -> bool {
    account_row(database, user)
        .and_then(|row| row.split(':').next())
        .is_some_and(|field| {
            let disabled = field.starts_with(['!', '*']);
            !field.is_empty() && locked == disabled
        })
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::{
        configure::linux::{check_path, read},
        defaults::write_file,
        transaction::{check_mount, ROOT},
    };
    use std::{
        fs,
        io::{self, Write},
        os::unix::fs::PermissionsExt,
        path::Path,
        process::{Command, Stdio},
    };

    fn fixed_command(program: &str, args: &[&str]) -> Command {
        let mut cmd = Command::new(if crate::ubuntu::active() {
            "/usr/bin/chroot"
        } else {
            "/usr/bin/arch-chroot"
        });
        cmd.args([ROOT, program])
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin")
            .env("LANG", "C.UTF-8")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd
    }

    fn perform(program: &str, args: &[&str], error: &'static str) -> Result<()> {
        let status = fixed_command(program, args).status().map_err(|_| error)?;
        if status.success() {
            Ok(())
        } else {
            Err(error)
        }
    }

    fn set_passwords(account: &Value, credential: &str) -> Result<()> {
        let mut payload = account_names(account, credential)?;
        let result = (|| {
            let error = "cannot set installed account passwords";
            let mut child = fixed_command(
                if crate::ubuntu::active() {
                    "/usr/sbin/chpasswd"
                } else {
                    "/usr/bin/chpasswd"
                },
                &[],
            )
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|_| error)?;
            let sent = child
                .stdin
                .take()
                .ok_or(error)
                .and_then(|mut pipe| pipe.write_all(&payload).map_err(|_| error));
            let status = child.wait().map_err(|_| error)?;
            if !status.success() {
                return Err(error);
            }
            sent
        })();
        payload.fill(0);
        result
    }

    fn check_template(user: &str, file: &str) -> Result<()> {
        let path = format!("home/{user}/.config/{file}");
        check_path(&path).map_err(|_| "unsafe installed desktop configuration")?;
        let meta = fs::symlink_metadata(Path::new(ROOT).join(&path))
            .map_err(|_| "missing installed desktop configuration")?;
        if !meta.is_file()
            || meta.len() == 0
            || (file == "bspwm/bspwmrc" && meta.permissions().mode() & 0o111 == 0)
        {
            eprintln!("Invalid installed desktop configuration: {file}");
            return Err("invalid installed desktop configuration");
        }
        Ok(())
    }

    fn icons(p: &Value, account: &Value) -> Result<()> {
        let avatar = account["avatar"]
            .as_str()
            .and_then(|path| path.strip_prefix('/'))
            .ok_or("missing avatar source")?;
        check_path(avatar).map_err(|_| "unsafe avatar source")?;
        let root = Path::new(ROOT);
        let image = match fs::read(root.join(avatar)) {
            Ok(image) => image,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err("cannot read installed avatar"),
        };
        let user = p["username"].as_str().ok_or("missing username")?;
        let icon = format!("home/{user}/.face.icon");
        // Ubuntu's skel links .face.icon to the regular .face file.
        // Never follow an arbitrary link from the target filesystem.
        let home = if crate::ubuntu::active()
            && fs::read_link(root.join(&icon)).is_ok_and(|link| link == Path::new(".face"))
        {
            format!("home/{user}/.face")
        } else {
            icon
        };
        let account_icon = format!("var/lib/AccountsService/icons/{user}");
        let sddm = format!("usr/share/sddm/faces/{user}.face.icon");
        for path in [&account_icon, &home, &sddm] {
            check_mount(p)?;
            if write_file(root, path, &image, Some(0o644)).is_err()
                || (path == &home
                    && perform(
                        "/usr/bin/chown",
                        &[
                            "--no-dereference",
                            "--",
                            &format!("{user}:{user}"),
                            &format!("/{home}"),
                        ],
                        "cannot set home avatar ownership",
                    )
                    .is_err())
            {
                eprintln!("Could not install an optional user avatar");
            }
        }
        let profile = super::super::strings(&account["profile"])?;
        let profile = match profile.as_slice() {
            [path, content] => (
                path.strip_prefix('/')
                    .ok_or("invalid avatar profile path")?,
                content,
            ),
            _ => return Err("missing avatar account profile"),
        };
        write_file(root, profile.0, profile.1.as_bytes(), Some(0o644))
            .map_err(|_| "cannot write the avatar account profile")
    }

    pub(super) fn create(
        p: &Value,
        account: &Value,
        templates: &[&str],
        credential: &str,
    ) -> Result<()> {
        check_mount(p)?;
        let user = p["username"].as_str().ok_or("missing username")?;
        for file in ["etc/passwd", "etc/shadow", "etc/group", "etc/gshadow"] {
            check_path(file).map_err(|_| "unsafe installed account database")?;
        }
        let args = super::super::strings(&account["create"])?;
        perform(
            if crate::ubuntu::active() {
                "/usr/sbin/useradd"
            } else {
                "/usr/bin/useradd"
            },
            &args[1..],
            "cannot create the installation account",
        )?;
        if !read("etc/passwd")?.is_some_and(|content| verify_account(&content, user)) {
            return Err("installation account has an unexpected home or shell");
        }
        for file in templates {
            check_template(user, file)?;
        }
        check_mount(p)?;
        set_passwords(account, credential)?;
        let locked = account["lock"] == true;
        if locked {
            perform(
                "/usr/bin/passwd",
                &["-l", "root"],
                "cannot lock the root account",
            )?;
        }
        if !read("etc/shadow")?.is_some_and(|content| {
            verify_password(&content, user, false) && verify_password(&content, "root", locked)
        }) {
            return Err("cannot verify the installed account password state");
        }
        icons(p, account)?;
        check_mount(p)?;
        let rules = account["sudoers"]
            .as_str()
            .ok_or("missing administrator permissions")?;
        write_file(
            Path::new(ROOT),
            "etc/sudoers.d/10-furros",
            rules.as_bytes(),
            Some(0o440),
        )
        .map_err(|_| "cannot write installed sudo permissions")?;
        if perform(
            "/usr/bin/sudo",
            &["-u", user, "--", "/usr/bin/xdg-user-dirs-update"],
            "cannot create standard user directories",
        )
        .is_err()
        {
            eprintln!("Could not create standard user directories");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Value {
        json!({"username":"alex","fullname":"Алекс","password":"fixture:password",
               "desktop":"awesome","lock_root":true,"dry_run":true})
    }

    #[test]
    fn response_keeps_credentials_out_and_rejects_program_fields() {
        let p = request();
        let reply = create(&p).unwrap().to_string();
        assert!(!reply.contains("fixture"));
        assert!(!reply.contains("Алекс"));
        assert!(reply.contains("awesome/rc.lua"));
        let mut p = p;
        p["command"] = json!(["chpasswd", "--root", "/"]);
        assert!(create(&p).is_err());
    }

    #[test]
    fn username_and_account_password_are_validated() {
        let mut p = request();
        p["password"] = json!("1234");
        assert!(create(&p).is_ok());
        for (field, invalid) in [
            ("password", json!("123")),
            ("password", json!("кот")),
            ("password", json!("a-password\nroot:value")),
            ("password", json!("a-password\rroot:value")),
            ("password", json!("a-password\0suffix")),
            ("fullname", json!("line\nbreak")),
            ("username", json!("root")),
            ("username", json!("../../root")),
            ("desktop", json!("unknown")),
        ] {
            let mut p = request();
            p[field] = invalid;
            assert!(create(&p).is_err(), "{field}");
        }
    }

    #[test]
    fn separate_password_policy_matches_root_lock() {
        for locked in [true, false] {
            let mut p = request();
            p["lock_root"] = json!(locked);
            let account = system::account(&p).unwrap();
            let input = account_names(&account, password(&p["password"]).unwrap()).unwrap();
            let expected = if locked {
                "alex:fixture:password\n"
            } else {
                "alex:fixture:password\nroot:fixture:password\n"
            };
            assert_eq!(input, expected.as_bytes());
        }
    }

    #[test]
    fn installed_account_must_use_expected_home_shell_and_password_state() {
        let row = "alex:x:1000:1000:Alex:/home/alex:/bin/bash\n";
        assert!(verify_account(row, "alex"));
        assert!(!verify_account(&row.replace("/home/alex", "/root"), "alex"));
        assert!(!verify_account(&row.replace("1000", "0"), "alex"));
        assert!(!verify_account(&format!("{row}{row}"), "alex"));
        assert!(verify_password(
            "alex:$synthetic$example:1::::::",
            "alex",
            false
        ));
        assert!(verify_password("root:!!:1::::::", "root", true));
        assert!(!verify_password("alex::1::::::", "alex", false));
        assert!(!verify_password(
            "root:$synthetic$example:1::::::",
            "root",
            true
        ));
    }
}
