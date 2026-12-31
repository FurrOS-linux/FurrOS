use super::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::io::Cursor;
use std::path::PathBuf;

const VERSION: &str = "1.2.1";
const NEXT: &str = "1.10.0";
const IMAGE: &[u8] = b"update fixture";
const BEFORE: &[u8] = b"old fixture";

fn image(version: &str, combined: bool) -> Metadata {
    let [a, b, c] = version_number(version).unwrap();
    Metadata {
        publisher: "a".repeat(64),
        subject: "Demo publisher".into(),
        product: "FurrOS".into(),
        name: asset_name(version, combined),
        version: version.into(),
        file_version: version.into(),
        file_parts: [a, b, c, 0],
        product_parts: [a, b, c, 0],
    }
}
fn entry(version: &str, combined: bool) -> serde_json::Value {
    let name = asset_name(version, combined);
    let prefix = namespace(combined);
    json!({"tag_name":format!("{prefix}/v{version}"),"draft":false,"prerelease":false,
        "assets":[{"state":"uploaded","size":IMAGE.len(),"name":name,
        "browser_download_url":format!("https://github.com/{REPO}/releases/download/{prefix}%2Fv{version}/{name}"),
        "digest":format!("sha256:{:x}",Sha256::digest(IMAGE))}]})
}

struct Fixture {
    root: tempfile::TempDir,
    exe: PathBuf,
    signed: Option<Metadata>,
    new: Option<Metadata>,
    pages: Vec<Vec<u8>>,
    data: Vec<u8>,
    calls: RefCell<Vec<&'static str>>,
    launch_ok: bool,
    race: Cell<bool>,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let exe = root.path().join(asset_name(VERSION, true));
        std::fs::write(&exe, BEFORE).unwrap();
        Self {
            root,
            exe,
            signed: Some(image(VERSION, true)),
            new: Some(image(NEXT, true)),
            pages: vec![serde_json::to_vec(&vec![entry(NEXT, true)]).unwrap()],
            data: IMAGE.to_vec(),
            calls: RefCell::default(),
            launch_ok: true,
            race: Cell::new(false),
        }
    }
    fn check(&self) -> Result<Option<Update>> {
        lookup(self, &self.exe, policy(), &AtomicBool::new(false))
    }
    fn target(&self) -> PathBuf {
        self.root.path().join(asset_name(NEXT, true))
    }
    fn record(&self, s: &'static str) {
        self.calls.borrow_mut().push(s);
    }
    fn publish(&self, consent: bool) -> Result<()> {
        let update = select(
            &[serde_json::from_value(entry(NEXT, true)).unwrap()],
            VERSION,
            true,
        )?
        .unwrap();
        let result = publish(self, &self.exe, policy(), &update, consent);
        assert_eq!(std::fs::read(&self.exe)?, BEFORE);
        assert!(self.root.path().read_dir()?.all(|f| {
            let p = f.unwrap().path();
            p == self.exe || p == self.target()
        }));
        result
    }
}
fn policy() -> Policy<'static> {
    Policy {
        combined: true,
        publisher: Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    }
}
impl Desktop for Fixture {
    fn inspect(&self, p: &Path) -> Result<Metadata> {
        if p == self.exe {
            self.record("old");
            self.signed.clone()
        } else {
            self.record("new");
            if self.race.replace(false) {
                std::fs::write(self.target(), b"other")?;
            }
            self.new.clone()
        }
        .context("Unsigned")
    }
    fn page(&self, i: usize) -> Result<Box<dyn Read>> {
        self.record("list");
        Ok(Box::new(Cursor::new(
            self.pages.get(i - 1).context("No more pages")?.clone(),
        )))
    }
    fn fetch(&self, _: &Update) -> Result<Box<dyn Read>> {
        self.record("get");
        Ok(Box::new(Cursor::new(self.data.clone())))
    }
    fn launch(&self, path: &Path) -> Result<()> {
        self.record("launch");
        assert_eq!(std::fs::read(path)?, IMAGE);
        ensure!(self.launch_ok, "Simulated failure");
        Ok(())
    }
}
#[test]
fn signed_identifiers_and_fixed_version_must_match() {
    let m = image(NEXT, true);
    policy().verify(&m).unwrap();
    for invalid in [
        Metadata {
            publisher: "b".repeat(64),
            ..m.clone()
        },
        Metadata {
            subject: "Test Certificate".into(),
            ..m.clone()
        },
        Metadata {
            file_parts: [1; 4],
            ..m.clone()
        },
        Metadata {
            product_parts: [0; 4],
            ..m.clone()
        },
        Metadata {
            product: "Other".into(),
            ..m.clone()
        },
        Metadata {
            file_version: "1".into(),
            ..m.clone()
        },
        Metadata {
            name: asset_name(NEXT, false),
            ..m.clone()
        },
    ] {
        assert!(policy().verify(&invalid).is_err());
    }
    assert!(Policy {
        combined: true,
        publisher: None
    }
    .verify(&m)
    .is_err());
    let plain = Policy {
        combined: false,
        publisher: None,
    };
    plain.verify(&image(VERSION, false)).unwrap();
    assert!(plain.verify(&m).is_err());
}
#[test]
fn selects_only_complete_stable_results_across_pages() {
    let mut f = Fixture::new();
    let mut draft = entry("1.11.0", true);
    draft["draft"] = true.into();
    let mut beta = entry("1.11.1", true);
    beta["prerelease"] = true.into();
    let mut partial = entry("1.11.2", true);
    partial.as_object_mut().unwrap().remove("draft");
    let mut v = vec![
        draft,
        beta,
        partial,
        entry(NEXT, false),
        entry("1.3.0", true),
    ];
    v.resize(100, json!({"tag_name":"older"}));
    f.pages.insert(0, serde_json::to_vec(&v).unwrap());
    assert_eq!(f.check().unwrap().unwrap().version, NEXT);
    assert_eq!(*f.calls.borrow(), ["old", "list", "list"]);
    v[3] = entry(NEXT, true);
    f.pages[0] = serde_json::to_vec(&v).unwrap();
    assert!(f.check().is_err());
    f.pages[0] = vec![b' '; PAGE as usize + 1];
    assert!(f.check().is_err());
    f.pages = vec![serde_json::to_vec(&vec![json!({}); 100]).unwrap(); MAX_PAGES];
    assert!(f.check().is_err());
    f.pages = vec![b"[]".to_vec()];
    assert!(f.check().unwrap().is_none());
}
#[test]
fn consent_and_valid_installed_copy_precede_download() {
    let mut f = Fixture::new();
    assert!(f.publish(false).is_err());
    assert!(f.calls.borrow().is_empty());
    assert!(lookup(&f, &f.exe, policy(), &AtomicBool::new(true)).is_err());
    f.signed = None;
    assert!(f.check().is_err());
    assert!(f.publish(true).is_err());
    assert_eq!(*f.calls.borrow(), ["old", "old"]);
}
#[test]
fn rejects_broken_transfer_before_inspecting_candidate() {
    for data in [vec![], vec![3; IMAGE.len()], vec![3; IMAGE.len() + 1]] {
        let mut f = Fixture::new();
        f.data = data;
        assert!(f.publish(true).is_err());
        assert_eq!(*f.calls.borrow(), ["old", "get"]);
        assert!(!f.target().exists());
    }
}
#[test]
fn rejects_wrong_version_or_signature_before_publication() {
    for value in [
        None,
        Some(image(VERSION, true)),
        Some(Metadata {
            publisher: "c".repeat(64),
            ..image(NEXT, true)
        }),
    ] {
        let mut f = Fixture::new();
        f.new = value;
        assert!(f.publish(true).is_err());
        assert_eq!(*f.calls.borrow(), ["old", "get", "new"]);
        assert!(!f.target().exists());
    }
}
#[test]
fn validates_on_disk_even_if_another_process_published_first() {
    let f = Fixture::new();
    std::fs::write(f.target(), IMAGE).unwrap();
    f.publish(true).unwrap();
    assert_eq!(*f.calls.borrow(), ["old", "new", "launch"]);
    let f = Fixture::new();
    std::fs::write(f.target(), BEFORE).unwrap();
    assert!(f.publish(true).is_err());
    assert_eq!(*f.calls.borrow(), ["old"]);
    let f = Fixture::new();
    f.race.set(true);
    assert!(f.publish(true).is_err());
    assert_eq!(std::fs::read(f.target()).unwrap(), b"other");
    assert!(!f.calls.borrow().contains(&"launch"));
}
#[test]
fn second_check_and_launch_failure_preserve_previous_copy() {
    for success in [true, false] {
        let mut f = Fixture::new();
        f.launch_ok = success;
        assert_eq!(f.publish(true).is_ok(), success);
        assert_eq!(*f.calls.borrow(), ["old", "get", "new", "new", "launch"]);
    }
}
