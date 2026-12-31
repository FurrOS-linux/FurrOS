//! Local, opt-in SSH wizard. Installed on Arch at the exact path in the
//! auth_admin PolicyKit action. Never edit or enable a preconfigured server.
use fs2::FileExt;
use furros_academy::ssh_request::{parse_request, Request, MAX_INPUT};
use std::ffi::CStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SERVICE: &str = "sshd.service";
const PUBKEY: &str = "/etc/ssh/furros-authorized-key.pub";
const CONFIG: &str = "/etc/ssh/sshd_config.d/10-furros-wizard.conf";
type Result<T> = std::result::Result<T, &'static str>;

fn valid_name(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_lowercase() || b == b'_' || i > 0 && (b.is_ascii_digit() || b == b'-')
        })
}

fn caller() -> Result<String> {
    if unsafe { libc::geteuid() } != 0
        || ["/run/archiso", "/usr/share/furros/ubuntu-live"]
            .iter()
            .any(|p| Path::new(p).try_exists().unwrap_or(true))
    {
        return Err("local");
    }
    let uid = std::env::var("PKEXEC_UID")
        .ok()
        .and_then(|s| s.parse::<libc::uid_t>().ok())
        .filter(|uid| (1000..60000).contains(uid))
        .ok_or("local")?;
    let mut entry = std::mem::MaybeUninit::uninit();
    let mut buf = vec![0u8; 65536];
    let mut ptr = std::ptr::null_mut();
    // getpwuid_r returns a pointer into entry with strings in the caller's
    // buffer. Copy the account name while both are alive.
    let name = unsafe {
        if libc::getpwuid_r(
            uid,
            entry.as_mut_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            &mut ptr,
        ) != 0
            || ptr.is_null()
            || (*ptr).pw_name.is_null()
            || (*ptr).pw_uid != uid
        {
            return Err("local");
        }
        CStr::from_ptr((*ptr).pw_name)
            .to_str()
            .map_err(|_| "local")?
            .to_owned()
    };
    valid_name(&name).then_some(name).ok_or("local")
}

fn lock(dir: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("furros-ssh-setup.lock"))
        .map_err(|_| "system")?;
    FileExt::try_lock_exclusive(&file).map_err(|e| {
        if e.kind() == io::ErrorKind::WouldBlock {
            "busy"
        } else {
            "system"
        }
    })?;
    Ok(file)
}

trait Commands {
    fn run(&mut self, args: &[&str]) -> Result<String>;
}
struct Local;
impl Commands for Local {
    fn run(&mut self, args: &[&str]) -> Result<String> {
        fn execute(args: &[&str]) -> io::Result<Option<String>> {
            let mut output = tempfile::tempfile_in("/run")?;
            let mut child = Command::new(Path::new("/usr/bin").join(args[0]))
                .args(&args[1..])
                .env_clear()
                .env("PATH", "/usr/bin")
                .env("LC_ALL", "C")
                .env("LANG", "C")
                .stdin(Stdio::null())
                .stdout(output.try_clone()?)
                .stderr(Stdio::null())
                .spawn()?;
            let start = Instant::now();
            let status = loop {
                if let Some(s) = child.try_wait()? {
                    break s;
                }
                if start.elapsed() >= Duration::from_secs(60) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(io::Error::from(io::ErrorKind::TimedOut));
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            if !status.success() {
                return Ok(None);
            }
            output.rewind()?;
            let mut bytes = Vec::new();
            output.take(1_048_577).read_to_end(&mut bytes)?;
            if bytes.len() > 1_048_576 {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
        }
        execute(args)
            .map_err(|_| "system")?
            .ok_or(if args.starts_with(&["ssh-keygen", "-l"]) {
                "key"
            } else {
                "system"
            })
    }
}

fn preflight(root: &Path, commands: &mut impl Commands) -> Result<()> {
    for tool in ["sshd", "ssh-keygen", "ufw"] {
        if !root.join("usr/bin").join(tool).is_file() {
            return Err("packages");
        }
    }
    let state = commands.run(&[
        "systemctl",
        "show",
        "--all",
        "-p",
        "UnitFileState",
        "-p",
        "ActiveState",
        "-p",
        "DropInPaths",
        "-p",
        "FragmentPath",
        SERVICE,
    ])?;
    if ![
        "UnitFileState=disabled",
        "DropInPaths=",
        "FragmentPath=/usr/lib/systemd/system/sshd.service",
    ]
    .iter()
    .all(|need| state.lines().any(|line| line == *need))
        || !state
            .lines()
            .any(|l| matches!(l, "ActiveState=inactive" | "ActiveState=failed"))
        || !commands
            .run(&["ss", "-Hltn", "sport = :22"])?
            .trim()
            .is_empty()
    {
        return Err("configured");
    }
    let ssh = root.join("etc/ssh");
    let fragments = ssh.join("sshd_config.d");
    if ssh.is_symlink() || fragments.is_symlink() || !fragments.is_dir() {
        return Err("configured");
    }
    for path in [PUBKEY, CONFIG] {
        let p = root.join(&path[1..]);
        if p.is_symlink() || p.try_exists().unwrap_or(true) {
            return Err("configured");
        }
    }
    let mut files = vec![ssh.join("sshd_config")];
    for entry in fs::read_dir(fragments).map_err(|_| "system")? {
        let p = entry.map_err(|_| "system")?.path();
        if p.file_name()
            .unwrap_or_default()
            .as_encoded_bytes()
            .ends_with(b".conf")
        {
            if p.file_name() != Some("99-archlinux.conf".as_ref()) {
                return Err("configured");
            }
            files.push(p);
        }
    }
    for p in files {
        let factory = root
            .join("usr/share/factory/etc/ssh")
            .join(p.strip_prefix(&ssh).map_err(|_| "configured")?);
        if p.is_symlink()
            || !p.is_file()
            || !factory.is_file()
            || factory.is_symlink()
            || fs::read(p).map_err(|_| "system")? != fs::read(factory).map_err(|_| "system")?
        {
            return Err("configured");
        }
    }
    let ufw = commands.run(&["ufw", "status", "verbose"])?;
    if !ufw.lines().any(|line| line == "Status: active")
        || !ufw.lines().any(|l| {
            l.starts_with("Default: deny (incoming)") || l.starts_with("Default: reject (incoming)")
        })
    {
        return Err("firewall");
    }
    Ok(())
}

fn options(user: &str, network: &str) -> Vec<(&'static str, String)> {
    vec![
        ("Port", "22".into()),
        (
            "AddressFamily",
            if network.contains(':') {
                "inet6"
            } else {
                "inet"
            }
            .into(),
        ),
        ("PermitRootLogin", "no".into()),
        ("PasswordAuthentication", "no".into()),
        ("KbdInteractiveAuthentication", "no".into()),
        ("PubkeyAuthentication", "yes".into()),
        ("AuthenticationMethods", "publickey".into()),
        ("AllowUsers", format!("{user}@{network}")),
        ("AuthorizedKeysFile", PUBKEY.into()),
        ("AuthorizedKeysCommand", "none".into()),
        ("StrictModes", "yes".into()),
    ]
}

fn write_new(path: PathBuf, data: &str, created: &mut Vec<PathBuf>) -> Result<()> {
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o644)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .map_err(|_| "system")?;
    created.push(path);
    f.write_all(data.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|_| "system")
}

fn configure(
    root: &Path,
    commands: &mut impl Commands,
    user: &str,
    request: Request,
) -> Result<()> {
    preflight(root, commands)?;
    let fields = options(user, &request.network);
    let config = fields
        .iter()
        .map(|(k, v)| format!("{k} {v}\n"))
        .collect::<String>();
    let mut created = Vec::new();
    let mut started = false;
    let result = (|| {
        write_new(root.join(&PUBKEY[1..]), &request.key, &mut created)?;
        commands.run(&["ssh-keygen", "-l", "-f", PUBKEY])?;
        write_new(root.join(&CONFIG[1..]), &config, &mut created)?;
        commands.run(&["ssh-keygen", "-A"])?;
        commands.run(&["sshd", "-t"])?;
        let effective = commands.run(&["sshd", "-T"])?;
        for (k, v) in fields {
            let prefix = format!("{} ", k.to_ascii_lowercase());
            let mut values = effective
                .lines()
                .filter_map(|line| line.strip_prefix(&prefix));
            if values.next() != Some(v.as_str()) || values.next().is_some() {
                return Err("configured");
            }
        }
        started = true;
        commands.run(&["systemctl", "enable", "--now", SERVICE])?;
        commands.run(&["systemctl", "is-active", "--quiet", SERVICE])?;
        // Never open a firewall rule until the restricted service is running.
        commands.run(&[
            "ufw",
            "allow",
            "in",
            "from",
            &request.network,
            "to",
            "any",
            "port",
            "22",
            "proto",
            "tcp",
        ])?;
        Ok(())
    })();
    if result.is_err() {
        if started {
            commands
                .run(&["systemctl", "disable", "--now", SERVICE])
                .map_err(|_| "rollback")?;
        }
        for file in created.iter().rev() {
            if let Err(e) = fs::remove_file(file) {
                if e.kind() != io::ErrorKind::NotFound {
                    return Err("rollback");
                }
            }
        }
    }
    result
}

fn setup() -> Result<()> {
    unsafe {
        libc::umask(0o022);
    }
    let user = caller()?;
    let mut raw = Vec::new();
    io::stdin()
        .lock()
        .take((MAX_INPUT + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| "system")?;
    let request = parse_request(&raw)?;
    let _lock = lock(Path::new("/run"))?;
    configure(Path::new("/"), &mut Local, &user, request)
}

fn main() {
    furros_academy::show_version!();
    if let Err(kind) = setup() {
        println!("{kind}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    const USER: &str = "fixture";
    const STATE:&str="ActiveState=inactive\nUnitFileState=disabled\nDropInPaths=\nFragmentPath=/usr/lib/systemd/system/sshd.service\n";
    const FW: &str = "Status: active\nDefault: deny (incoming), allow (outgoing)\n";
    const SCOPE: &str = "192.168.10.0/24";

    struct Mock {
        history: Vec<String>,
        failures: Vec<usize>,
        state: &'static str,
        listener: &'static str,
        firewall: &'static str,
        effective: String,
    }
    impl Commands for Mock {
        fn run(&mut self, args: &[&str]) -> Result<String> {
            self.history.push(args.join(" "));
            if self.failures.contains(&self.history.len()) {
                return Err(if args.starts_with(&["ssh-keygen", "-l"]) {
                    "key"
                } else {
                    "system"
                });
            }
            Ok(match &args[..2] {
                ["systemctl", "show"] => self.state,
                ["ss", "-Hltn"] => self.listener,
                ["ufw", "status"] => self.firewall,
                ["sshd", "-T"] => &self.effective,
                _ => "",
            }
            .to_string())
        }
    }
    fn fake(scope: &str) -> (TempDir, Mock) {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        for path in ["etc/ssh", "usr/share/factory/etc/ssh"] {
            let folder = base.join(path);
            fs::create_dir_all(folder.join("sshd_config.d")).unwrap();
            fs::write(folder.join("sshd_config"), "fixture").unwrap();
            fs::write(folder.join("sshd_config.d/99-archlinux.conf"), "vendor").unwrap();
        }
        let bin = base.join("usr/bin");
        fs::create_dir_all(&bin).unwrap();
        for name in ["sshd", "ssh-keygen", "ufw"] {
            fs::write(bin.join(name), []).unwrap();
        }
        let effective = options(USER, scope)
            .iter()
            .map(|(k, v)| format!("{} {v}\n", k.to_ascii_lowercase()))
            .collect();
        (
            dir,
            Mock {
                history: vec![],
                failures: vec![],
                state: STATE,
                listener: "",
                firewall: FW,
                effective,
            },
        )
    }
    fn apply(d: &TempDir, m: &mut Mock, scope: &str) -> Result<()> {
        configure(
            d.path(),
            m,
            USER,
            Request {
                key: "fixture\n".into(),
                network: scope.into(),
            },
        )
    }
    #[test]
    fn scope_and_confirmation_are_preserved() {
        for (addr, af) in [(SCOPE, "inet"), ("fd12:3456::/64", "inet6")] {
            let (d, mut m) = fake(addr);
            apply(&d, &mut m, addr).unwrap();
            let body = fs::read_to_string(d.path().join(&CONFIG[1..])).unwrap();
            for mandatory in [
                "PermitRootLogin no",
                "PasswordAuthentication no",
                "KbdInteractiveAuthentication no",
                "StrictModes yes",
                "AuthenticationMethods publickey",
                &format!("AddressFamily {af}"),
                &format!("AllowUsers {USER}@{addr}"),
            ] {
                assert!(body.lines().any(|line| line == mandatory));
            }
            assert_eq!(m.history[7], "systemctl enable --now sshd.service");
            assert_eq!(m.history[8], "systemctl is-active --quiet sshd.service");
            assert_eq!(
                m.history[9],
                format!("ufw allow in from {addr} to any port 22 proto tcp")
            );
            assert_eq!(apply(&d, &mut m, addr), Err("configured"));
            assert_eq!(
                fs::read_to_string(d.path().join(&CONFIG[1..])).unwrap(),
                body
            );
        }
    }
    #[test]
    fn respects_local_state_and_firewall() {
        for (case, error) in [
            "packages",
            "configured",
            "configured",
            "configured",
            "configured",
            "firewall",
            "firewall",
            "configured",
            "configured",
        ]
        .iter()
        .enumerate()
        {
            let (d, mut m) = fake(SCOPE);
            match case {
                0 => fs::remove_file(d.path().join("usr/bin/ufw")).unwrap(),
                1 => m.state = "ActiveState=active",
                2 => m.listener = "occupied",
                3 => fs::write(d.path().join("etc/ssh/sshd_config"), "local").unwrap(),
                4 => {
                    fs::write(d.path().join("etc/ssh/sshd_config.d/custom.conf"), "custom").unwrap()
                }
                5 => m.firewall = "Status: inactive\n",
                6 => m.firewall = "Status: active\nDefault: allow (incoming)\n",
                7 => m.effective.push_str("permitrootlogin no\n"),
                _ => m.effective.clear(),
            }
            assert_eq!(apply(&d, &mut m, SCOPE), Err(*error));
            assert!(!m
                .history
                .iter()
                .any(|s| s.starts_with("systemctl enable") || s.starts_with("ufw allow")));
            assert!(!d.path().join(&CONFIG[1..]).exists() && !d.path().join(&PUBKEY[1..]).exists());
        }
    }
    #[test]
    fn steps_roll_back_only_what_the_wizard_created() {
        for stage in 1..=10 {
            let (d, mut m) = fake(SCOPE);
            m.failures = vec![stage];
            assert_eq!(
                apply(&d, &mut m, SCOPE),
                Err(if stage == 4 { "key" } else { "system" })
            );
            assert_eq!(
                m.history
                    .last()
                    .unwrap()
                    .starts_with("systemctl disable --now "),
                stage >= 8
            );
            for name in [CONFIG, PUBKEY] {
                assert!(!d.path().join(&name[1..]).exists());
            }
            assert_eq!(
                &fs::read(d.path().join("etc/ssh/sshd_config")).unwrap(),
                b"fixture"
            );
        }
        let (d, mut m) = fake(SCOPE);
        m.failures = vec![9, 10];
        assert_eq!(apply(&d, &mut m, SCOPE), Err("rollback"));
        // Keep the restrictive drop-in if the simulated stop didn't succeed.
        assert!(d.path().join(&CONFIG[1..]).is_file());
    }
    #[test]
    fn one_local_request_at_a_time() {
        let d = tempfile::tempdir().unwrap();
        let f = lock(d.path()).unwrap();
        assert_eq!(lock(d.path()).unwrap_err(), "busy");
        drop(f);
        assert!(lock(d.path()).is_ok());
        assert!(valid_name("alex-0"));
        for name in [
            "",
            "1alex",
            "user name",
            "alice@localhost",
            "User",
            "toolongtoolongtoolongtoolongtoolong",
        ] {
            assert!(!valid_name(name));
        }
    }
}
