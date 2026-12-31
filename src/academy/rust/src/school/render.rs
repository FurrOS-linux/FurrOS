use super::{array, file_url, txt, Action, Course, Student, LEVELS};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fmt::Write;
use std::path::{Path, PathBuf};

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

fn image(path: &Path, width: u32) -> String {
    if !path.is_file() {
        return String::new();
    }
    let url = file_url(&path.canonicalize().unwrap_or_else(|_| path.into()));
    format!("<img src=\"{}\" width=\"{width}\" />", escape(&url))
}

// Use the same deterministic order as web/app.js so that switching readers
// during a lesson does not move the answer the student was reading.
fn choices(id: &str, question: usize, count: usize) -> Vec<usize> {
    let mut seed = format!("{id}{question}")
        .encode_utf16()
        .fold(0u32, |n, ch| n.wrapping_mul(31).wrapping_add(ch as u32));
    let mut order: Vec<_> = (0..count).collect();
    for k in (1..count).rev() {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        order.swap(k, seed as usize % (k + 1));
    }
    order
}

fn table(headers: Vec<String>, rows: impl IntoIterator<Item = Vec<String>>) -> String {
    let mut out = String::from("<table width=\"100%\" cellspacing=\"3\" cellpadding=\"6\"><tr>");
    for h in headers {
        write!(out, "<th>{h}</th>").unwrap();
    }
    out.push_str("</tr>");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            write!(out, "<td>{cell}</td>").unwrap();
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
    out
}

pub(super) struct Page<'a> {
    c: &'a Course,
    s: &'a Student,
    actions: RefCell<&'a mut Vec<Action>>,
}

impl<'a> Page<'a> {
    pub fn new(c: &'a Course, s: &'a Student, actions: &'a mut Vec<Action>) -> Self {
        Self {
            c,
            s,
            actions: RefCell::new(actions),
        }
    }
    fn t(&self, key: &str) -> String {
        self.c.t(key)
    }
    fn level_name(&self, id: &str) -> String {
        self.t(&format!("lvl_{id}"))
    }
    fn level_index(&self) -> usize {
        LEVELS
            .iter()
            .position(|&id| id == self.s.level)
            .unwrap_or_default()
    }
    fn done(&self, chapter: &Value) -> bool {
        self.s.data["done"][txt(&chapter["id"])] == true
    }
    fn completed(&self, level: &str) -> usize {
        self.c
            .chapters(level)
            .iter()
            .filter(|ch| self.done(ch))
            .count()
    }
    fn chapter_name(&self, ch: &Value) -> String {
        let prefix = if self.done(ch) { "✓ " } else { "" };
        format!("{prefix}{}", txt(&ch["title"]))
    }
    fn register(&self, action: Action) -> usize {
        let mut actions = self.actions.borrow_mut();
        actions.push(action);
        actions.len() - 1
    }
    fn link(&self, label: &str, action: Action) -> String {
        let index = self.register(action);
        format!("<a href=\"action:{index}\">{}</a>", escape(label))
    }
    fn open(&self, label: &str, page: &str) -> String {
        self.link(label, Action::Open(page.into()))
    }
    fn tree(&self) -> Vec<Value> {
        let mut items = vec![json!({"page":"home","text":self.t("home")})];
        for level in LEVELS {
            let children = self
                .c
                .chapters(level)
                .iter()
                .map(|ch| {
                    json!({
                        "page":ch["id"],"text":ch["title"],"done":self.done(ch)
                    })
                })
                .collect::<Vec<_>>();
            items.push(json!({"page":format!("level-{level}"),"text":self.level_name(level),"children":children,"open":level==self.s.level}));
        }
        items.push(json!({"page":"keys","text":self.t("keysTitle")}));
        items.push(json!({"page":"diploma","text":self.t("diplomaBtn")}));
        items
    }
    fn teacher(&self, level: &str, mood: &str) -> PathBuf {
        match level {
            "pixie" => self.c.assets.join("pixie/pixie-lying-small.png"),
            "danyok" => self
                .c
                .web
                .join(if matches!(mood, "hoodie" | "timer" | "lying") {
                    "img/danyok-sketch.png"
                } else {
                    "img/danyok.png"
                }),
            _ => self.c.assets.join(format!("lapa/lapa-{mood}-small.png")),
        }
    }

    fn hero(&self, title: &str, intro: &str, level: &str, mood: &str) -> String {
        format!("<table width=\"100%\" cellspacing=\"0\"><tr><td><h1>{title}</h1><p>{intro}</p></td><td width=\"145\" align=\"right\">{}</td></tr></table>",
            image(&self.teacher(level,mood),130))
    }

    fn next_destination(&self, levels: &[&str]) -> (String, String) {
        for id in levels {
            if let Some(ch) = self.c.chapters(id).iter().find(|c| !self.done(c)) {
                let started = self.s.data["done"]
                    .as_object()
                    .is_some_and(|o| !o.is_empty());
                return (
                    self.t(if started { "continue" } else { "start" }) + " →",
                    txt(&ch["id"]).to_owned(),
                );
            }
        }
        (self.t("diplomaBtn"), "diploma".to_owned())
    }

    fn home(&self) -> Value {
        let mut order = vec![self.s.level.as_str()];
        order.extend(LEVELS.into_iter().filter(|&id| id != self.s.level));
        let (next, page) = self.next_destination(&order);
        let mut cards = Vec::new();
        for (key, target) in [
            ("update", "furros-update"),
            ("drivers", "furros-drivers"),
            ("snapshots", "btrfs-assistant-launcher"),
            ("firewall", "sudo ufw status verbose"),
            ("discord", "https://discord.gg/ZA3GuBYKwG"),
            ("telegram", "https://t.me/FurrOS_Linux"),
        ] {
            let url = target.starts_with("https://");
            let action = if url {
                Action::External(target.into())
            } else {
                Action::Terminal(target.into())
            };
            cards.push(json!({
                "key":key, "title":self.t(&format!("q_{key}")),
                "description":self.t(&format!("q_{key}_d")),
                "command":if url { "" } else { target },
                "index":self.register(action)
            }));
        }
        json!({
            "title":self.t("homeTitle"), "intro":self.t("homeIntro"),
            "next":next, "nextAction":self.register(Action::Open(page)),
            "keys":self.t("keysTitle"), "keysAction":self.register(Action::Open("keys".into())),
            "quickTitle":self.t("quickTitle"), "quick":cards,
            "levelsTitle":self.t("levelsTitle"), "levelsIntro":self.t("levelsIntro"),
            "reset":self.t("reset"), "resetAction":self.register(Action::Reset)
        })
    }

    fn teachers(&self) -> Vec<Value> {
        LEVELS.iter().map(|id| {
            let total = self.c.chapters(id).len();
            let done = self.completed(id);
            json!({
                "title":self.level_name(id), "description":self.t(&format!("lvlIntro_{id}")),
                "page":format!("level-{id}"), "active":*id == self.s.level,
                "image":self.teacher(id, "wave"), "done":done, "total":total,
                "progress":self.t("progress").replace("{0}", &done.to_string()).replace("{1}", &total.to_string())
            })
        }).collect()
    }

    fn level(&self) -> String {
        let level = &self.s.level;
        let chapters = self.c.chapters(level);
        let mut out = self.hero(
            &self.t(&format!("lvlHello_{level}")),
            &self.t(&format!("lvlText_{level}")),
            level,
            "wave",
        );
        if let Some(i) = self.level_index().checked_sub(1) {
            let previous = LEVELS[i];
            if self.completed(previous) < self.c.chapters(previous).len() {
                write!(
                    out,
                    "<p>💡 {}</p>",
                    self.t("lvlFirst")
                        .replace("{0}", &self.level_name(previous))
                )
                .unwrap();
            }
        }
        let (title, page) = self.next_destination(&[level]);
        write!(
            out,
            "{}<h2>{}</h2>",
            self.open(&title, &page),
            self.t("badges")
        )
        .unwrap();
        out += &chapters
            .iter()
            .map(|ch| {
                let color = if self.done(ch) { "#78e6a0" } else { "#c8aab4" };
                format!("<span style=\"color:{color}\">{}</span>", txt(&ch["badge"]))
            })
            .collect::<Vec<_>>()
            .join(" · ");
        write!(out, "<h2>{}</h2>", self.t("chaptersTitle")).unwrap();
        for chapter in chapters {
            write!(
                out,
                "<p><b>{}</b><br>{}</p>",
                self.open(&self.chapter_name(chapter), txt(&chapter["id"])),
                txt(&chapter["intro"])
            )
            .unwrap();
        }
        out
    }

    fn keys_table(&self, id: &str) -> String {
        let keys = self.c.keys.get(id).unwrap_or(&self.c.keys["kde"]);
        let desc = &self.c.content["keydesc"];
        table(
            vec![self.t("keyCombo"), self.t("keyAction")],
            array(&keys["keys"]).iter().map(|row| {
                let key = txt(&row[1]);
                vec![
                    escape(txt(&row[0])),
                    escape(desc[key].as_str().unwrap_or(key)),
                ]
            }),
        )
    }

    fn keys(&self) -> String {
        let mut out = self.hero(&self.t("keysTitle"), &self.t("keysIntro"), "lapa", "timer");
        if let Some(current) = self.c.keys.get(&self.s.desktop) {
            write!(
                out,
                "<h2>{} · {}</h2>{}",
                self.t("yourDesktop"),
                txt(&current["name"]),
                self.keys_table(&self.s.desktop)
            )
            .unwrap();
        }
        write!(
            out,
            "<h2>{}</h2>{}<h2>{}</h2>",
            self.t("everywhere"),
            self.keys_table("common"),
            self.t("otherDesktops")
        )
        .unwrap();
        if let Some(desktops) = self.c.keys.as_object() {
            out += &desktops
                .iter()
                .filter(|(k, _)| *k != "common")
                .map(|(key, value)| self.link(txt(&value["name"]), Action::Keys(key.clone())))
                .collect::<Vec<_>>()
                .join(" · ");
        }
        out += &self.keys_table(&self.s.keyboard);
        out
    }

    fn block(&self, b: &Value) -> String {
        for (key, tag, mark) in [
            ("p", "p", ""),
            ("h", "h3", ""),
            ("warn", "blockquote", "⚠ "),
            ("tip", "blockquote", "💡 "),
        ] {
            if let Some(text) = b[key].as_str() {
                return format!("<{tag}>{mark}{text}</{tag}>");
            }
        }
        for tag in ["ul", "ol"] {
            if let Some(items) = b[tag].as_array() {
                let rows = items
                    .iter()
                    .map(|item| format!("<li>{}</li>", txt(item)))
                    .collect::<String>();
                return format!("<{tag}>{rows}</{tag}>");
            }
        }
        if let Some(text) = b["lapa"].as_str().or_else(|| b["say"].as_str()) {
            let level = if b["lapa"].is_string() {
                "lapa"
            } else {
                &self.s.level
            };
            let who = if level == "lapa" {
                self.t("lapaSays")
            } else {
                self.t(&format!("says_{level}"))
            };
            let portrait = image(
                &self.teacher(level, b["mood"].as_str().unwrap_or("hoodie")),
                56,
            );
            return format!("<table width=\"100%\"><tr><td width=\"66\">{portrait}</td><td><b>{who}</b><br>{text}</td></tr></table>");
        }
        if let Some(cmd) = b["cmd"].as_str() {
            let copy = self.link(&self.t("copy"), Action::Copy(cmd.into()));
            let terminal = if b["noRun"] == true {
                String::new()
            } else {
                format!(
                    " · {}",
                    self.link(&self.t("tryTerm"), Action::Terminal(cmd.into()))
                )
            };
            return format!(
                "<pre>{}</pre><p>{copy}{terminal}</p><p class=\"dim\">{}</p>",
                escape(cmd),
                txt(&b["note"])
            );
        }
        if let Some(t) = b.get("table") {
            let fields = |r: &Value| {
                array(r)
                    .iter()
                    .map(|v| match v.as_str() {
                        Some(s) => s.to_owned(),
                        None => v.to_string(),
                    })
                    .collect::<Vec<_>>()
            };
            return table(fields(&t["head"]), array(&t["rows"]).iter().map(fields));
        }
        if b.get("keys").is_some_and(|x| !x.is_null() && x != false) {
            return self.keys_table(&self.s.desktop);
        }
        if let Some(exercise) = b.get("terminal") {
            return format!(
                "<p>{}</p>",
                self.link(
                    txt(&self.c.content["term"]["title"]),
                    Action::Practice(exercise.clone())
                )
            );
        }
        if let Some(path) = b["img"].as_str() {
            return format!(
                "<p>{}<br>{}</p>",
                image(&self.c.assets.join(path), 560),
                txt(&b["cap"])
            );
        }
        String::new()
    }

    fn lesson(&self, ch: &Value) -> String {
        let id = txt(&ch["id"]);
        let chapters = self.c.chapters(&self.s.level);
        let index = chapters
            .iter()
            .position(|v| v["id"] == id)
            .unwrap_or_default();
        let mut out = self.hero(
            txt(&ch["title"]),
            txt(&ch["intro"]),
            &self.s.level,
            ch["mood"].as_str().unwrap_or("wave"),
        );
        for lesson in array(&ch["lessons"]) {
            write!(out, "<h2>{}</h2>", txt(&lesson["title"])).unwrap();
            for block in array(&lesson["blocks"]) {
                out += &self.block(block);
            }
        }
        let quiz = array(&ch["quiz"]);
        if !quiz.is_empty() {
            write!(
                out,
                "<h2>{}</h2><p>{}</p>",
                self.t("quiz"),
                self.t("quizIntro")
            )
            .unwrap();
            let answered = &self.s.data["quiz"][id];
            for (i, q) in quiz.iter().enumerate() {
                write!(out, "<p><b>{}. {}</b></p>", i + 1, txt(&q["q"])).unwrap();
                let solved = answered[i.to_string()] == true;
                let answers = array(&q["a"]);
                for choice in choices(id, i, answers.len()) {
                    let label = txt(&answers[choice]);
                    let prefix = if solved && q["ok"].as_u64() == Some(choice as u64) {
                        "✓ "
                    } else {
                        ""
                    };
                    write!(
                        out,
                        "<p>{}</p>",
                        self.link(&format!("{prefix}{label}"), Action::Answers(i, choice))
                    )
                    .unwrap();
                }
                if solved {
                    write!(out, "<p style=\"color:#78e6a0\">✓ {}</p>", txt(&q["why"])).unwrap();
                }
                if self.s.wrong.contains(&(id.to_owned(), i)) {
                    write!(out, "<p style=\"color:#ff8088\">✕ {}</p>", self.t("wrong")).unwrap();
                }
            }
        }
        let prev = if index > 0 {
            txt(&chapters[index - 1]["id"]).into()
        } else {
            format!("level-{}", self.s.level)
        };
        let next = chapters
            .get(index + 1)
            .map(|v| txt(&v["id"]))
            .unwrap_or("diploma");
        write!(
            out,
            "<p>{} · {}</p>",
            self.open(&format!("← {}", self.t("prev")), &prev),
            self.link(&format!("{} →", self.t("next")), Action::Next(next.into()))
        )
        .unwrap();
        out
    }

    fn diploma(&self) -> String {
        let level = &self.s.level;
        let chapters = self.c.chapters(level);
        let remaining = chapters.len() - self.completed(level);
        let back = self.open(
            &format!("← {}", self.level_name(level)),
            &format!("level-{level}"),
        );
        if remaining != 0 {
            return self.hero(
                &self.t("notYetTitle"),
                &self.t("notYetText").replace("{0}", &remaining.to_string()),
                level,
                "wave",
            ) + &back;
        }
        let suffix = if level == "lapa" {
            String::new()
        } else {
            format!("_{level}")
        };
        let mut out = self.hero(
            &self.t(&format!("diplomaTitle{suffix}")),
            &self.t(&format!("diplomaText{suffix}")),
            level,
            "wave",
        );
        out += "<ul>";
        for chapter in chapters {
            write!(out, "<li>{}</li>", txt(&chapter["badge"])).unwrap();
        }
        out += "</ul>";
        out += &back;
        if let Some(next) = LEVELS.get(self.level_index() + 1) {
            write!(
                out,
                " · {}",
                self.open(
                    &self.t("nextLevel").replace("{0}", &self.level_name(next)),
                    &format!("level-{next}")
                )
            )
            .unwrap();
        }
        out
    }

    pub fn render(&self, scroll: bool, notice: String) -> Value {
        let teachers = self.teachers();
        let active = &teachers[self.level_index()];
        let mut result = json!({
            "title":self.t("school"), "subtitle":self.t("sub"), "chapters":self.t("chaptersTitle"),
            "language":self.t("language"), "current":self.s.current, "progress":active["progress"],
            "teachers":teachers, "tree":self.tree(), "scroll":scroll, "notice":notice, "ms":4000
        });
        let body = match self.s.current.as_str() {
            "keys" => Some(self.keys()),
            "diploma" => Some(self.diploma()),
            name if name.starts_with("level-") => Some(self.level()),
            _ => self.c.chapter(self.s).map(|ch| self.lesson(ch)),
        };
        if let Some(html) = body {
            result["html"] = Value::String(html);
        } else {
            result["home"] = self.home();
        }
        result
    }
}
