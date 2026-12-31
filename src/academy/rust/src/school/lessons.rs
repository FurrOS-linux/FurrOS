//! Exercise the real lesson content exported by tools/test_academy.js.
use super::*;

fn follow(school: &mut School, match_action: impl Fn(&Action) -> bool) -> Value {
    let index = school
        .actions
        .iter()
        .position(match_action)
        .expect("missing link");
    school.event("action", json!({"index":index}))
}

fn visit(school: &mut School, page: &str) -> Value {
    let reply = school.event("page", json!({"page":page}));
    assert_eq!(reply["current"], page);
    if page == "home" {
        let home = &reply["home"];
        assert!(!txt(&home["title"]).is_empty());
        assert_eq!(array(&home["quick"]).len(), 6);
        for card in array(&home["quick"]) {
            let i = card["index"].as_u64().unwrap() as usize;
            assert!(matches!(school.actions[i], Action::External(_) | Action::Terminal(_)));
            assert!(!txt(&card["title"]).is_empty());
        }
        assert_eq!(array(&reply["teachers"]).len(), LEVELS.len());
    } else {
        assert!(!txt(&reply["html"]).is_empty());
    }
    reply
}

#[test]
#[ignore = "set FURROS_LESSON_FIXTURE to the output of node tools/test_academy.js --course-json"]
fn complete_every_lesson() {
    let path = env::var_os("FURROS_LESSON_FIXTURE").expect("lesson fixture");
    let courses: Vec<Value> = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(courses.len(), 2);
    for f in courses {
        for lang in LANGS {
            assert_eq!(
                crate::lapa_labels()[lang]["school"],
                f["content"][lang]["ui"]["school"]
            );
            let tmp = tempfile::tempdir().unwrap();
            let mut s = School::from_args(&[]).unwrap();
            s.file = tmp.path().join("progress.json");
            s.student.data = record(&Value::Null);
            s.student.current = "home".into();
            let course = json!({"lang":lang,"keys":f["keys"],"content":f["content"][lang]});
            assert_eq!(s.event("load", course.clone())["current"], "home");
            assert_eq!(s.event("action", json!({"index":u64::MAX})), json!({}));
            visit(&mut s, "keys");
            let mut keys = 0;
            for k in f["keys"]
                .as_object()
                .unwrap()
                .keys()
                .filter(|k| *k != "common")
            {
                let page = follow(&mut s, |a| matches!(a,Action::Keys(name) if name==k));
                assert_eq!(page["current"], "keys");
                assert_eq!(s.student.keyboard, *k);
                keys += 1;
            }
            assert!(keys > 0);
            let mut chapters = 0;
            let mut attempts = 0;
            let mut exercises = 0;
            for level in LEVELS {
                visit(&mut s, &format!("level-{level}"));
                let list = s.course.chapters(level).to_vec();
                assert!(!list.is_empty());
                if level == "lapa" {
                    let ids: Vec<_> = list.iter().map(|ch| txt(&ch["id"])).collect();
                    assert_eq!(ids, crate::achievements::LAPA_LESSONS);
                }
                for ch in list {
                    let id = txt(&ch["id"]);
                    let page = visit(&mut s, id);
                    assert_eq!(s.student.level, level);
                    if matches!(id, "rescue" | "d-rescue") {
                        let html = txt(&page["html"]);
                        for word in [
                            "lsblk -f",
                            "/etc/fstab",
                            "UUID",
                            "Btrfs",
                            "ext4",
                            "/boot/efi",
                        ] {
                            assert!(html.contains(word), "{lang} {id} {word}");
                        }
                        assert!(!html.contains("/dev/nvme0n1"));
                        assert!(s
                            .actions
                            .iter()
                            .any(|a| matches!(a,Action::Copy(c) if c=="lsblk -f")));
                        assert!(!s
                            .actions
                            .iter()
                            .any(|a| matches!(a,Action::Terminal(c) if c=="lsblk -f")));
                    }
                    for a in s.actions.clone() {
                        match a {
                            Action::Practice(key) => {
                                let p = s.activate(Action::Practice(key.clone()));
                                assert_eq!(p["exercise"], key);
                                assert_eq!(p["language"], lang);
                                exercises += 1;
                            }
                            Action::Copy(cmd) => {
                                assert_eq!(s.activate(Action::Copy(cmd.clone()))["clipboard"], cmd)
                            }
                            _ => {}
                        }
                    }
                    let quiz = array(&ch["quiz"]);
                    if quiz.is_empty() {
                        follow(&mut s, |a| matches!(a, Action::Next(_)));
                    }
                    for (n, item) in quiz.iter().enumerate() {
                        let ok = item["ok"].as_u64().unwrap() as usize;
                        let count = array(&item["a"]).len();
                        assert!(count >= 2 && ok < count);
                        let answer = |s: &mut School, pick| {
                            follow(s, |a| matches!(a,Action::Answers(i,v) if *i==n && *v==pick))
                        };
                        let retry = answer(&mut s, (ok + 1) % count);
                        assert!(txt(&retry["html"]).contains("✕"));
                        assert_ne!(s.student.data["done"][id], true);
                        let completed = answer(&mut s, ok);
                        assert!(!txt(&completed["html"]).contains("✕"));
                        assert_eq!(s.student.data["quiz"][id][n.to_string()], true);
                        attempts += 1;
                    }
                    assert_eq!(s.student.data["done"][id], true, "{lang} {id}");
                    chapters += 1;
                }
            }
            visit(&mut s, "diploma");
            assert!(attempts > 0 && exercises >= 2);
            let before = Value::Object(json_object(&s.file));
            assert_eq!(before, s.student.data);
            assert_eq!(before["done"].as_object().unwrap().len(), chapters);
            s.event("load", course);
            assert_eq!(s.student.data, before);
            visit(&mut s, "home");
            let first = follow(&mut s, |a| matches!(a, Action::Reset));
            assert_eq!(first["ms"], 3000);
            assert_eq!(s.student.data["done"], before["done"]);
            follow(&mut s, |a| matches!(a, Action::Reset));
            assert!(json_object(&s.file)["resetAt"].is_u64());
            assert_eq!(json_object(&s.file)["quiz"], json!({}));
            assert_eq!(json_object(&s.file)["done"], json!({}));
            eprintln!("{lang} apt={} {chapters} chapters {attempts} questions {keys} desktops {exercises} exercises",f["apt"]);
        }
    }
}
