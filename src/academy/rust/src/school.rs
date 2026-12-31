//! Shared navigation, commands and learning progress for the two Qt readers.
use crate::{atomic_json, data_root, json_object, view::Controller};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, ErrorKind},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use url::Url;

#[cfg(test)]
mod lessons;
mod render;
use render::Page;

const LEVELS: [&str; 3] = ["lapa", "pixie", "danyok"];
const LANGS: [&str; 5] = ["ru", "en", "pl", "es", "de"];

fn desktop(current: &str, settings: &str) -> String {
    let name = current.to_ascii_lowercase();
    for (id, names) in [
        ("kde", &["kde", "plasma"][..]),
        ("gnome", &["gnome"]),
        ("cosmic", &["cosmic"]),
        ("cinnamon", &["cinnamon"]),
        ("xfce", &["xfce"]),
        ("mate", &["mate"]),
        ("budgie", &["budgie"]),
        ("lxqt", &["lxqt"]),
        ("deepin", &["deepin", "dde"]),
        ("hyprland", &["hyprland"]),
        ("niri", &["niri"]),
        ("sway", &["sway"]),
        ("i3", &["i3"]),
        ("bspwm", &["bspwm"]),
        ("awesome", &["awesome"]),
        ("qtile", &["qtile"]),
    ] {
        if names.iter().any(|key| name.contains(key)) {
            return id.into();
        }
    }
    settings
        .lines()
        .find_map(|s| s.strip_prefix("DESKTOP="))
        .unwrap_or("kde")
        .trim()
        .into()
}

// A hybrid laptop can report Intel as its boot VGA while Chromium still
// tries the GeForce. Check all PCI display functions, including 3D controllers.
fn has_310m(root: &Path) -> bool {
    let Ok(devices) = fs::read_dir(root.join("sys/bus/pci/devices")) else {
        return false;
    };
    devices.flatten().any(|item| {
        let field = |key| fs::read_to_string(item.path().join(key)).unwrap_or_default();
        field("class").trim().starts_with("0x03")
            && field("vendor").trim() == "0x10de"
            && matches!(field("device").trim(), "0x0a70" | "0x0a72" | "0x0a75")
    })
}

fn renderer_flags(root: &Path, mut flags: std::ffi::OsString) -> Option<std::ffi::OsString> {
    if !has_310m(root)
        || flags
            .to_string_lossy()
            .split_ascii_whitespace()
            .any(|arg| arg == "--disable-gpu")
    {
        return None;
    }
    if !flags.is_empty() {
        flags.push(" ");
    }
    flags.push("--disable-gpu");
    Some(flags)
}

pub fn use_reader(root: &Path) -> bool {
    if root.join("run/archiso").is_dir() || root.join("usr/share/furros/ubuntu-live").is_file() {
        return true;
    }
    if fs::read_to_string(root.join("proc/cmdline"))
        .unwrap_or_default()
        .split_ascii_whitespace()
        .any(|word| matches!(word, "nomodeset" | "furros.live=safe"))
    {
        return true;
    }
    [
        ("kernel/apparmor_restrict_unprivileged_userns", "1"),
        ("kernel/unprivileged_userns_clone", "0"),
        ("user/max_user_namespaces", "0"),
    ]
    .iter()
    .any(|(setting, restricted)| {
        match fs::read_to_string(root.join("proc/sys").join(setting)) {
            Ok(s) => s.trim() == *restricted,
            Err(e) => e.kind() != ErrorKind::NotFound,
        }
    })
}

pub fn web_reader() -> Option<Command> {
    let root = Path::new("/");
    let p = env::current_exe().ok()?.with_file_name("furros-web-reader");
    if unsafe { libc::geteuid() } == 0 || use_reader(root) || !p.is_file() {
        return None;
    }
    // Only the school helper inherits this override. Leave the user's other
    // Qt applications and browser alone.
    let mut command = Command::new(p);
    let key = "QTWEBENGINE_CHROMIUM_FLAGS";
    if let Some(flags) = renderer_flags(root, env::var_os(key).unwrap_or_default()) {
        command.env(key, flags);
    }
    Some(command)
}

fn terminal_script(cmd: &str) -> String {
    // The sample is a single literal argument to read. Nothing runs until Enter.
    let quoted = cmd.replace('\'', "'\\''");
    format!("printf '\\e[38;2;255;140;190m🐾 Лапа вставила команду. Нажми Enter, чтобы выполнить, или Ctrl+C, чтобы отменить.\\e[0m\\n'; read -e -i '{quoted}' -p '$ ' c && eval \"$c\"; exec bash")
}

fn terminal(cmd: &str) -> bool {
    let dirs = env::var_os("PATH").unwrap_or_default();
    for (term, flag) in [
        ("konsole", "-e"),
        ("kitty", ""),
        ("alacritty", "-e"),
        ("foot", ""),
        ("gnome-console", "--"),
        ("kgx", "--"),
        ("gnome-terminal", "--"),
        ("xfce4-terminal", "-x"),
        ("mate-terminal", "-x"),
        ("qterminal", "-e"),
        ("deepin-terminal", "-e"),
        ("terminology", "-e"),
        ("cosmic-term", "-e"),
        ("xterm", "-e"),
    ] {
        if let Some(path) = env::split_paths(&dirs).map(|p| p.join(term)).find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        }) {
            let mut child = Command::new(path);
            if !flag.is_empty() {
                child.arg(flag);
            }
            if let Ok(mut child) = child
                .args(["bash", "-c", &terminal_script(cmd)])
                .stdin(Stdio::null())
                .spawn()
            {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return true;
            }
            return false;
        }
    }
    false
}

fn file_url(path: &Path) -> String {
    Url::from_file_path(path)
        .map(String::from)
        .unwrap_or_default()
}

#[derive(Clone)]
enum Action {
    Open(String),
    Next(String),
    Answers(usize, usize),
    Keys(String),
    Reset,
    Copy(String),
    Terminal(String),
    External(String),
    Practice(Value),
}

struct Student {
    lang: String,
    level: String,
    current: String,
    desktop: String,
    keyboard: String,
    data: Value,
    wrong: HashSet<(String, usize)>,
    reset: Option<Instant>,
}

struct Course {
    content: Value,
    keys: Value,
    assets: PathBuf,
    web: PathBuf,
}

impl Course {
    fn chapters(&self, level: &str) -> &[Value] {
        let v = if level == "lapa" {
            &self.content
        } else {
            &self.content["levels"][level]
        };
        array(&v["chapters"])
    }

    fn chapter(&self, student: &Student) -> Option<&Value> {
        self.chapters(&student.level)
            .iter()
            .find(|c| c["id"] == student.current)
    }

    fn t(&self, key: &str) -> String {
        self.content["ui"][key].as_str().unwrap_or(key).into()
    }
}

fn txt(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or_default()
}
fn record(v: &Value) -> Value {
    let mut result = if v.is_object() { v.clone() } else { json!({}) };
    for k in ["done", "quiz"] {
        if !result[k].is_object() {
            result[k] = json!({});
        }
    }
    result
}

pub struct School {
    course: Course,
    student: Student,
    file: PathBuf,
    launch: Value,
    actions: Vec<Action>,
}

impl School {
    pub fn from_args(args: &[String]) -> io::Result<Self> {
        let flag = |name: &str| args.iter().any(|s| s == name);
        let mode = if flag("--keys") {
            "keys"
        } else if flag("--welcome") {
            "welcome"
        } else {
            ""
        };
        let screenshot = match args.iter().position(|v| v == "--screenshot") {
            Some(i) => args
                .get(i + 1)
                .ok_or_else(|| {
                    io::Error::new(ErrorKind::InvalidInput, "--screenshot requires a path")
                })?
                .as_str(),
            None => "",
        };
        let web = env::current_exe()?.with_file_name("web");
        let assets = env::var_os("FURROS_ROOT")
            .map_or_else(|| PathBuf::from("/"), PathBuf::from)
            .join("usr/share/furros");
        let assets = std::path::absolute(assets)?;
        let desktop = desktop(
            &env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            &fs::read_to_string("/etc/furros/settings.conf").unwrap_or_default(),
        );
        let locale = furros_locale::desktop();
        let data = data_root();
        let file = data.join("furros/school.json");
        let saved = Value::Object(json_object(&file));
        let progress = record(&saved);
        let lang = progress["lang"]
            .as_str()
            .filter(|l| LANGS.contains(l))
            .unwrap_or(locale)
            .to_owned();
        let level = progress["level"]
            .as_str()
            .filter(|l| LEVELS.contains(l))
            .unwrap_or("lapa")
            .to_owned();
        let current = match mode {
            "keys" => "keys",
            "welcome" => "home",
            _ => progress["last"].as_str().unwrap_or("home"),
        }
        .to_owned();
        let mut url = Url::from_file_path(web.join("index.html"))
            .map_err(|_| io::Error::new(ErrorKind::InvalidInput, "lesson path"))?;
        url.query_pairs_mut()
            .append_pair("lang", locale)
            .append_pair("de", &desktop)
            .append_pair("assets", &file_url(&assets));
        if !mode.is_empty() {
            url.query_pairs_mut().append_pair("mode", mode);
        }
        let title = crate::lapa_labels()[&lang]["school"].clone();
        let launch = json!({"web":web,"title":title,"assets":assets,"url":url.as_str(),"lang":lang,"saved":saved,"storage":data.join("furros-academy"),"screenshot":screenshot});
        Ok(Self {
            launch,
            file,
            course: Course {
                web,
                assets,
                content: Value::Null,
                keys: Value::Null,
            },
            student: Student {
                lang,
                level,
                current,
                keyboard: desktop.clone(),
                desktop,
                data: progress,
                reset: None,
                wrong: HashSet::new(),
            },
            actions: Vec::new(),
        })
    }

    pub fn browser(&self) -> i32 {
        if Command::new("xdg-open")
            .arg(txt(&self.launch["url"]))
            .status()
            .is_ok_and(|r| r.success())
        {
            0
        } else {
            1
        }
    }

    fn save(&self, progress: &Value) -> bool {
        if let Err(e) = atomic_json(&self.file, progress) {
            eprintln!("furros-academy: could not save progress: {e}");
            return false;
        }
        true
    }

    fn render(&mut self, scroll: bool, message: String) -> Value {
        let s = &mut self.student;
        let page = &s.current;
        if let Some(level) = page.strip_prefix("level-").filter(|l| LEVELS.contains(l)) {
            s.level = level.to_owned();
        } else if !matches!(page.as_str(), "keys" | "diploma" | "home") {
            if let Some(level) = LEVELS
                .iter()
                .find(|level| self.course.chapters(level).iter().any(|c| c["id"] == *page))
            {
                s.level = level.to_string();
            } else {
                s.current = "home".into();
            }
        }
        s.data["last"] = json!(s.current);
        s.data["level"] = json!(s.level);
        s.data["lang"] = json!(s.lang);
        self.actions.clear();
        let reply = Page::new(&self.course, s, &mut self.actions).render(scroll, message);
        self.save(&self.student.data);
        reply
    }

    fn done(&mut self) -> String {
        let Some(chapter) = self.course.chapter(&self.student) else {
            return String::new();
        };
        let id = self.student.current.as_str();
        if self.student.data["done"][id].as_bool() == Some(true) {
            return String::new();
        }
        self.student.data["done"][id] = json!(true);
        self.course
            .t("chapterDone")
            .replace("{0}", txt(&chapter["badge"]))
    }

    fn activate(&mut self, action: Action) -> Value {
        let mut scroll = false;
        let mut notice = String::new();
        match action {
            Action::Open(page) => self.student.current = page,
            Action::Next(page) => {
                if self
                    .course
                    .chapter(&self.student)
                    .is_some_and(|c| array(&c["quiz"]).is_empty())
                {
                    notice = self.done();
                }
                self.student.current = page;
            }
            Action::Answers(q, choice) => {
                let Some(chapter) = self.course.chapter(&self.student) else {
                    return json!({});
                };
                let questions = array(&chapter["quiz"]);
                let key = self.student.current.clone();
                if questions
                    .get(q)
                    .is_some_and(|item| item["ok"].as_u64() == Some(choice as u64))
                {
                    let answered = &mut self.student.data["quiz"][&key];
                    if !answered.is_object() {
                        *answered = json!({});
                    }
                    answered[q.to_string()] = json!(true);
                    self.student.wrong.remove(&(key, q));
                    if (0..questions.len()).all(|i| answered[i.to_string()] == true) {
                        notice = self.done();
                    }
                } else {
                    self.student.wrong.insert((key, q));
                }
                scroll = true;
            }
            Action::Keys(desktop) => {
                self.student.keyboard = desktop;
                self.student.current = "keys".into();
                scroll = true;
            }
            Action::Reset => {
                let now = Instant::now();
                if self
                    .student
                    .reset
                    .take()
                    .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(3))
                {
                    self.student.reset = Some(now);
                    return json!({"notice":self.course.t("resetConfirm"),"ms":3000});
                }
                self.student.data = record(&Value::Null);
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default();
                self.student.data["resetAt"] = json!(now.as_millis() as u64);
                self.student.level = "lapa".into();
                self.student.current = "home".into();
                self.student.wrong.clear();
            }
            Action::Copy(command) => {
                return json!({"clipboard":command,"notice":self.course.t("copied"),"ms":2000})
            }
            Action::Terminal(cmd) => {
                if terminal(&cmd) {
                    return json!({"notice":self.course.t("opened"),"ms":2000});
                }
                return self.activate(Action::Copy(cmd));
            }
            Action::External(url) => return json!({"external":url}),
            Action::Practice(exercise) => {
                return json!({"exercise":exercise,"language":self.student.lang,"text":self.course.content["term"]})
            }
        }
        self.render(scroll, notice)
    }
}

impl Controller for School {
    fn event(&mut self, kind: &str, input: Value) -> Value {
        match kind {
            "boot" => self.launch.clone(),
            "web-terminal" => json!({"success":terminal(txt(&input["command"]))}),
            "web-save" => {
                let state = serde_json::from_str::<Value>(txt(&input["json"])).unwrap_or_default();
                json!({"success":state.is_object() && self.save(&state)})
            }
            "load" => {
                let lang = txt(&input["lang"]);
                if !LANGS.contains(&lang)
                    || !input["content"]["ui"].is_object()
                    || !input["keys"].is_object()
                {
                    return json!({"error":"Missing lesson data"});
                }
                self.student.lang = lang.to_owned();
                self.student.wrong.clear();
                self.course.content = input["content"].clone();
                self.course.keys = input["keys"].clone();
                if self.course.keys.get(&self.student.keyboard).is_none() {
                    self.student.keyboard = "kde".into();
                }
                self.render(false, String::new())
            }
            "page" => self.activate(Action::Open(txt(&input["page"]).into())),
            "action" => {
                let selected = input["index"]
                    .as_u64()
                    .and_then(|i| self.actions.get(i as usize))
                    .cloned();
                selected
                    .map(|a| self.activate(a))
                    .unwrap_or_else(|| json!({}))
            }
            _ => json!({}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_aliases_and_fallback() {
        assert_eq!(desktop("PLASMA:KDE", ""), "kde");
        assert_eq!(desktop("DDE", ""), "deepin");
        assert_eq!(desktop("", "DESKTOP=awesome\nUSER=user"), "awesome");
        assert_eq!(desktop("unknown", ""), "kde");
    }
    #[test]
    fn explicit_safe_boot_uses_widgets_and_low_ram_alone_keeps_the_full_layout() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("proc")).unwrap();
        fs::write(root.join("proc/meminfo"), "MemTotal: 3881276 kB\n").unwrap();
        for (command, native) in [
            ("quiet splash", false),
            ("quiet nomodeset root=test", true),
            ("furros.live=safe", true),
            ("debug=nomodeset furros.live=safety", false),
        ] {
            fs::write(root.join("proc/cmdline"), command).unwrap();
            assert_eq!(use_reader(root), native, "{command}");
        }
    }

    #[test]
    fn hybrid_310m_keeps_the_full_layout_with_software_rendering() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let add = |name: &str, class: &str, vendor: &str, device: &str| {
            let at = root.join("sys/bus/pci/devices").join(name);
            fs::create_dir_all(&at).unwrap();
            for (file, value) in [("class", class), ("vendor", vendor), ("device", device)] {
                fs::write(at.join(file), format!("{value}\n")).unwrap();
            }
        };
        add("0000:00:02.0", "0x030000", "0x8086", "0x0046");
        add("0000:01:00.1", "0x040300", "0x10de", "0x0a70");
        add("0000:00:03.0", "0x030000", "0x8086", "0x0a72");
        assert_eq!(renderer_flags(root, "".into()), None);
        for id in ["0x0a70", "0x0a72", "0x0a75"] {
            for class in ["0x030000", "0x030200"] {
                add("0000:01:00.0", class, "0x10de", id);
                assert!(!use_reader(root));
                assert_eq!(
                    renderer_flags(root, "".into()),
                    Some("--disable-gpu".into()),
                    "{class} {id}"
                );
                assert_eq!(
                    renderer_flags(root, "--disable-gpu-compositing".into()),
                    Some("--disable-gpu-compositing --disable-gpu".into())
                );
                assert_eq!(renderer_flags(root, "--disable-gpu --foo".into()), None);
            }
        }
        add("0000:01:00.0", "0x030000", "0x10de", "0x1c81");
        assert_eq!(renderer_flags(root, "".into()), None);
    }

    #[test]
    fn live_and_restricted_sessions_use_the_low_memory_reader() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(!use_reader(root));
        for (path, value) in [
            ("kernel/apparmor_restrict_unprivileged_userns", "1\n"),
            ("kernel/unprivileged_userns_clone", "0\n"),
            ("user/max_user_namespaces", "0\n"),
        ] {
            let target = root.join("proc/sys").join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(&target, value).unwrap();
            assert!(use_reader(root));
            fs::remove_file(target).unwrap();
        }
        fs::create_dir_all(root.join("run/archiso")).unwrap();
        assert!(use_reader(root));
    }
    #[test]
    fn non_object_progress_is_repaired() {
        for value in [Value::Null, json!(4), json!({"done":[],"quiz":true})] {
            assert_eq!(record(&value), json!({"done":{},"quiz":{}}));
        }
    }
    #[test]
    fn command_waits_for_explicit_confirmation() {
        let cmd = terminal_script("echo 'hello' && echo copy");
        assert!(cmd.contains("read -e -i 'echo '\\''hello'\\'' && echo copy' -p '$ ' c &&"));
    }
}
