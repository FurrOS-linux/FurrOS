use crate::{atomic_json, json_object};
use fs2::FileExt;
use serde_json::{json, Map, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const LAPA_LESSONS: &[&str] = &[
    "hello", "desktop", "files", "terminal", "sudo", "packages", "updates", "devices", "games",
    "look", "tiling", "security", "rescue", "final",
];
pub const LAPA_CHAPTERS: usize = LAPA_LESSONS.len();
pub const CATALOG_JSON: &str = include_str!("achievements.json");
pub type State = Map<String, Value>;

pub fn text(aid: &str, lang: &str, apt: bool) -> (String, String, String) {
    let catalog: Vec<(String, String, Map<String, Value>)> =
        serde_json::from_str(CATALOG_JSON).expect("built-in catalog");
    for (id, icon, translations) in catalog {
        if id != aid {
            continue;
        }
        let t = translations
            .get(lang)
            .or_else(|| translations.get("en"))
            .expect("English label");
        let title = t[0].as_str().unwrap_or(aid).to_owned();
        let mut how = t[1].as_str().unwrap_or("").to_owned();
        if apt && aid == "install" {
            how = match lang {
                "ru" => "Установи программу через APT",
                "pl" => "Zainstaluj program za pomocą APT",
                "es" => "Instala un programa con APT",
                "de" => "Installiere ein Programm mit APT",
                _ => "Install an application with APT",
            }
            .to_owned();
        }
        return (icon, title, how);
    }
    ("🐾".into(), aid.into(), String::new())
}

pub fn pacman_counts(log: &str) -> (i64, i64) {
    pacman_stream(log.as_bytes())
}

fn pacman_stream(mut log: impl io::BufRead) -> (i64, i64) {
    let mut counts = (0, 0);
    let mut bytes = Vec::new();
    while let Ok(1..) = read_line(&mut bytes, &mut log) {
        let line = String::from_utf8_lossy(&bytes);
        let Some((_, tail)) = line.split_once("[PACMAN] Running '") else {
            continue;
        };
        let Some((cmd, _)) = tail.rsplit_once('\'') else {
            continue;
        };
        let words: Vec<_> = cmd.split_whitespace().collect();
        let Some((index, op)) = words.iter().enumerate().skip(1).find(|(_, w)| {
            w.strip_prefix("-S")
                .is_some_and(|s| s.chars().all(|c| c.is_ascii_alphabetic()))
        }) else {
            continue;
        };
        if op.contains('u') {
            counts.0 += 1;
        } else if !words.contains(&"--asdeps")
            && words[index + 1..].iter().any(|w| !w.starts_with('-'))
        {
            counts.1 += 1;
        }
    }
    counts
}

pub fn apt_marks(log: &str, uid: u32) -> (i64, i64) {
    apt_stream(log.as_bytes(), uid)
}

fn apt_stream(mut log: impl io::BufRead, uid: u32) -> (i64, i64) {
    let mut marks = (0, 0);
    let mut transaction = std::collections::BTreeMap::new();
    let uid_suffix = format!("({uid})");
    let mut bytes = Vec::new();
    while let Ok(1..) = read_line(&mut bytes, &mut log) {
        let line = String::from_utf8_lossy(&bytes);
        let Some((field, value)) = line.split_once(": ") else {
            continue;
        };
        let value = value.trim();
        match field {
            "Start-Date" => transaction.clear(),
            "Commandline" | "Requested-By" | "Error" | "Install" | "Upgrade" => {
                transaction.insert(field.to_owned(), value.to_owned());
            }
            "End-Date" => {
                let record = std::mem::take(&mut transaction);
                if record.contains_key("Error")
                    || !record
                        .get("Requested-By")
                        .is_some_and(|s| s.ends_with(&uid_suffix))
                {
                    continue;
                }
                let stamp: String = value
                    .chars()
                    .filter(|c| !matches!(c, '-' | ':' | ' '))
                    .collect();
                if stamp.len() != 14 || !stamp.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                let Ok(stamp) = stamp.parse::<i64>() else {
                    continue;
                };
                let args: Vec<_> = record
                    .get("Commandline")
                    .map(String::as_str)
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect();
                if !args
                    .first()
                    .and_then(|s| Path::new(s).file_name()?.to_str())
                    .is_some_and(|s| matches!(s, "apt" | "apt-get"))
                {
                    continue;
                }
                if args.contains(&"install") && record.contains_key("Install") {
                    marks.1 = marks.1.max(stamp);
                } else if record.contains_key("Upgrade")
                    && args
                        .iter()
                        .any(|s| matches!(*s, "upgrade" | "full-upgrade" | "dist-upgrade"))
                {
                    marks.0 = marks.0.max(stamp);
                }
            }
            _ => (),
        }
    }
    marks
}

fn read_line(bytes: &mut Vec<u8>, reader: &mut impl io::BufRead) -> io::Result<usize> {
    bytes.clear();
    reader.read_until(b'\n', bytes)
}

fn history_len(home: &Path) -> i64 {
    [
        ".bash_history",
        ".zsh_history",
        ".local/share/fish/fish_history",
    ]
    .iter()
    .map(|name| {
        let Ok(file) = fs::File::open(home.join(name)) else {
            return 0;
        };
        let mut reader = io::BufReader::new(file);
        let mut bytes = Vec::new();
        let mut count = 0;
        while let Ok(1..) = read_line(&mut bytes, &mut reader) {
            count += if name.ends_with("fish_history") {
                String::from_utf8_lossy(&bytes).matches("- cmd:").count() as i64
            } else {
                1
            };
        }
        count
    })
    .sum()
}

pub fn school_done(path: &Path) -> usize {
    json_object(path)
        .get("done")
        .and_then(Value::as_object)
        .map(|done| {
            LAPA_LESSONS
                .iter()
                .filter(|id| done.get(**id).is_some_and(truth))
                .count()
        })
        .unwrap_or_default()
}

fn truth(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

pub struct Inputs {
    pub apt: bool,
    pub up: i64,
    pub inst: i64,
    pub hist: i64,
    pub done: usize,
    pub now: i64,
    pub hour: i32,
}

fn has_baseline(d: &State) -> bool {
    d.get("_base").and_then(Value::as_object).is_some_and(|b| {
        ["up", "inst", "hist"]
            .iter()
            .all(|k| b.get(*k).and_then(Value::as_i64).is_some())
    })
}

/// Update the in-memory state, retaining previous achievement timestamps.
pub fn assess(d: &mut State, x: &Inputs) -> (Vec<&'static str>, bool) {
    let reset = !has_baseline(d);
    if reset {
        d.insert(
            "_base".into(),
            json!({"up":x.up,"inst":x.inst,"hist":x.hist,"since":x.now}),
        );
    }
    let base = d.get_mut("_base").unwrap().as_object_mut().unwrap();
    let new_apt = x.apt && !base.get("apt").is_some_and(truth);
    if new_apt {
        base.insert("apt".into(), json!(true));
        base.insert("up".into(), json!(x.up));
        base.insert("inst".into(), json!(x.inst));
    }
    let baseline = |key: &str, fallback| base.get(key).and_then(Value::as_i64).unwrap_or(fallback);
    let rules = [
        ("hello", true),
        ("update", x.up > baseline("up", x.up)),
        ("install", x.inst > baseline("inst", x.inst)),
        (
            "terminal",
            x.hist >= baseline("hist", x.hist).saturating_add(100),
        ),
        ("school1", x.done >= 1),
        ("school_half", x.done >= LAPA_CHAPTERS / 2),
        ("school_all", x.done >= LAPA_CHAPTERS),
        ("night", (3..5).contains(&x.hour)),
        (
            "week",
            x.now.saturating_sub(baseline("since", x.now)) >= 7 * 86400,
        ),
    ];
    let mut new = Vec::new();
    for (id, cond) in rules {
        if cond && !d.contains_key(id) {
            d.insert(id.into(), json!(x.now));
            new.push(id);
        }
    }
    let changed = reset || new_apt || !new.is_empty();
    (new, changed)
}

pub struct Store {
    pub data: PathBuf,
    pub home: PathBuf,
    pub root: PathBuf,
}
impl Default for Store {
    fn default() -> Self {
        Self {
            data: crate::data_root().join("furros"),
            home: crate::home(),
            root: PathBuf::from("/"),
        }
    }
}
impl Store {
    pub fn apt(&self) -> bool {
        self.root.join("etc/debian_version").is_file()
    }
    pub fn load(&self) -> State {
        json_object(&self.data.join("achievements.json"))
    }
    fn locked<T>(
        &self,
        action: impl FnOnce(State) -> io::Result<(State, T, bool)>,
    ) -> io::Result<T> {
        fs::create_dir_all(&self.data)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.data.join(".achievements.lock"))?;
        lock.lock_exclusive()?;
        let (d, result, changed) = action(self.load())?;
        if changed {
            atomic_json(&self.data.join("achievements.json"), &Value::Object(d))?;
        }
        Ok(result)
    }
    pub fn unlock(&self, aid: &str) -> io::Result<bool> {
        if aid == "_base" || aid.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid achievement id",
            ));
        }
        self.locked(|mut d| {
            let new = !d.contains_key(aid);
            if new {
                d.insert(aid.into(), json!(now()));
            }
            Ok((d, new, new))
        })
    }
    pub fn check(&self) -> io::Result<Vec<&'static str>> {
        let apt = self.apt();
        self.locked(|mut d| {
            // Once the badges are unlocked, avoid reading potentially large logs
            // every five minutes and every time the user opens Control Center.
            let reset = !has_baseline(&d);
            let (up, inst) = if !reset && d.contains_key("update") && d.contains_key("install") {
                (
                    d["_base"]["up"].as_i64().unwrap(),
                    d["_base"]["inst"].as_i64().unwrap(),
                )
            } else if apt {
                fs::File::open(self.root.join("var/log/apt/history.log"))
                    .map(|file| apt_stream(io::BufReader::new(file), unsafe { libc::getuid() }))
                    .unwrap_or_default()
            } else {
                fs::File::open(self.root.join("var/log/pacman.log"))
                    .map(|file| pacman_stream(io::BufReader::new(file)))
                    .unwrap_or_default()
            };
            let t = now();
            let x = Inputs {
                apt,
                up,
                inst,
                hist: if reset || !d.contains_key("terminal") {
                    history_len(&self.home)
                } else {
                    0
                },
                done: if ["school1", "school_half", "school_all"]
                    .iter()
                    .any(|id| !d.contains_key(*id))
                {
                    school_done(&self.data.join("school.json"))
                } else {
                    0
                },
                now: t,
                hour: local_hour(t),
            };
            let (new, changed) = assess(&mut d, &x);
            Ok((d, new, changed))
        })
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn local_hour(t: i64) -> i32 {
    let t = t as libc::time_t;
    let mut output = std::mem::MaybeUninit::<libc::tm>::uninit();
    let result = unsafe { libc::localtime_r(&t, output.as_mut_ptr()) };
    if result.is_null() {
        -1
    } else {
        unsafe { output.assume_init() }.tm_hour
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pacman_counts_actions() {
        assert_eq!(pacman_counts("[PACMAN] Running 'pacman -Syu'\n[PACMAN] Running 'pacman -S gimp'\n[PACMAN] Running 'pacman -S --asdeps x'"),(1,1));
    }
    #[test]
    fn apt_ignores_failed_and_other_transactions() {
        let log="Start-Date: 2026-03-02 09:00:00\nCommandline: apt-get full-upgrade\nRequested-By: me (1000)\nUpgrade: foo\nEnd-Date: 2026-03-02 09:01:00\nStart-Date: 2026-03-03 09:00:00\nCommandline: apt install foo\nRequested-By: other (1001)\nInstall: foo\nEnd-Date: 2026-03-03 09:01:00\nStart-Date: 2026-03-04 09:00:00\nCommandline: apt install foo\nRequested-By: me (1000)\nInstall: foo\nError: failure\nEnd-Date: 2026-03-04 09:01:00";
        assert_eq!(apt_marks(log, 1000), (20260302090100, 0));
    }
    #[test]
    fn apt_switch_keeps_baseline() {
        let mut d = json!({"_base":{"since":42,"hist":12,"up":0,"inst":0},"school1":47})
            .as_object()
            .unwrap()
            .clone();
        let mut x = Inputs {
            apt: true,
            up: 0,
            inst: 20260201090100,
            hist: 25,
            done: 1,
            now: 43,
            hour: 2,
        };
        assert!(!assess(&mut d, &x).0.contains(&"install"));
        assert_eq!(d["_base"]["since"], 42);
        assert_eq!(d["_base"]["hist"], 12);
        assert_eq!(d["school1"], 47);
        x.inst = 20260301090100;
        assert!(assess(&mut d, &x).0.contains(&"install"));
        assert!(!assess(&mut d, &x).0.contains(&"install"));
    }
    #[test]
    fn only_lapa_chapters_count_and_earned_badges_survive() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().to_path_buf();
        let store = Store {
            root: data.clone(),
            home: data.clone(),
            data,
        };
        let school = store.data.join("school.json");
        let mut done: State = (0..14)
            .map(|i| (format!("extra-{i}"), json!(true)))
            .collect();
        for n in 0..=LAPA_CHAPTERS {
            if n > 0 {
                done.insert(LAPA_LESSONS[n - 1].into(), json!(true));
            }
            atomic_json(&school, &json!({"done":done})).unwrap();
            assert_eq!(school_done(&school), n);
            store.check().unwrap();
            let ledger = store.load();
            assert_eq!(ledger.contains_key("school1"), n >= 1);
            assert_eq!(ledger.contains_key("school_half"), n >= 7);
            assert_eq!(ledger.contains_key("school_all"), n >= 14);
        }
        let earned = store.load()["school_all"].clone();
        atomic_json(&school, &json!({"done":{}})).unwrap();
        store.check().unwrap();
        assert_eq!(store.load()["school_all"], earned);
    }

    #[test]
    fn concurrent_unlock_writes_each_id_once() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store {
            root: tmp.path().into(),
            home: tmp.path().into(),
            data: tmp.path().into(),
        };
        let successes = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..18)
                .map(|i| {
                    let store = &store;
                    scope.spawn(move || store.unlock(&format!("lesson-{}", i % 3)).unwrap())
                })
                .collect();
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .filter(|v| *v)
                .count()
        });
        assert_eq!(successes, 3);
        assert_eq!(store.load().len(), 3);
    }

    #[test]
    fn localized() {
        for lang in ["ru", "en", "es", "pl", "de"] {
            assert!(text("install", lang, true).2.contains("APT"));
        }
    }
}
