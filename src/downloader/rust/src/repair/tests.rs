use super::*;
use std::cell::{Cell, RefCell};

const FIRST: &str = "{11111111-2222-3333-4444-555555555555}";
const OTHER: &str = "{11111111-2222-3333-4444-aaaaaaaaaaaa}";
const DISK: &str = r"\Device\HarddiskVolume12";

struct Model {
    probe: Vec<Result<Snapshot, Status>>,
    files: Vec<Result<Vec<u8>, Status>>,
    yes: bool,
    result: Result<(), Status>,
    asked: Cell<usize>,
    reads: Cell<usize>,
    probes: Cell<usize>,
    writes: RefCell<Vec<String>>,
}
fn boot() -> Snapshot {
    Snapshot {
        plain: Some(true),
        order: vec![
            WINDOWS.to_ascii_uppercase(),
            OTHER.to_string(),
            FIRST.to_string(),
        ],
        found: vec![Entry {
            id: FIRST.to_string(),
            volume: Some(DISK.to_string()),
        }],
    }
}
impl Model {
    fn new() -> Self {
        let mut after = boot();
        after.order.rotate_right(1);
        Self {
            probe: vec![Ok(boot()), Ok(boot()), Ok(after)],
            files: vec![Ok(vec![1]), Ok(vec![1])],
            yes: true,
            result: Ok(()),
            asked: Cell::new(0),
            reads: Cell::new(0),
            probes: Cell::new(0),
            writes: RefCell::default(),
        }
    }
    fn at(&mut self, n: usize) -> &mut Snapshot {
        self.probe[n].as_mut().unwrap()
    }
    fn check(&self, status: Status, asked: usize, writes: usize) {
        let s = repair(self, |b| match b {
            [1] | [2] => Ok(b[0].to_string()),
            _ => Err(Unknown),
        })
        .unwrap_or_else(|e| e);
        assert_eq!(s, status);
        assert_eq!(self.asked.get(), asked);
        let actions = self.writes.borrow();
        assert_eq!(actions.len(), writes);
        assert!(writes <= 1);
        for id in actions.iter() {
            assert_eq!(id, FIRST);
        }
    }
}
impl Platform for Model {
    fn snapshot(&self) -> Result<Snapshot, Status> {
        let i = self.probes.get();
        self.probes.set(i + 1);
        self.probe[i].clone()
    }
    fn read(&self, volume: &str) -> Result<Vec<u8>, Status> {
        assert!(device(volume));
        let i = self.reads.get();
        self.reads.set(i + 1);
        self.files[i].clone()
    }
    fn confirm(&self) -> bool {
        self.asked.set(self.asked.get() + 1);
        self.yes
    }
    fn first(&self, id: &str) -> Result<(), Status> {
        assert_eq!(
            (self.probes.get(), self.reads.get(), self.asked.get()),
            (2, 2, 1)
        );
        assert!(self.yes);
        self.writes.borrow_mut().push(id.to_string());
        self.result
    }
}
#[test]
fn restores_exactly_one_entry_and_preserves_every_other_position() {
    let pc = Model::new();
    pc.check(Done, 1, 1);
    assert_eq!(pc.probes.get(), 3);
    let mut pc = Model::new();
    pc.at(0).order.rotate_right(1);
    pc.check(First, 0, 0);
    let mut pc = Model::new();
    pc.yes = false;
    pc.check(Cancelled, 1, 0);
    assert_eq!(pc.reads.get(), 1);
}
#[test]
fn no_action_when_unsupported_or_encryption_is_unclear() {
    for status in [Firmware, Query, Error] {
        let mut pc = Model::new();
        pc.probe[0] = Err(status);
        pc.check(status, 0, 0);
    }
    for (plain, expected) in [(None, EncryptionUnknown), (Some(false), Encrypted)] {
        let mut pc = Model::new();
        pc.at(0).plain = plain;
        pc.check(expected, 0, 0);
        let mut pc = Model::new();
        pc.at(1).plain = plain;
        pc.check(expected, 1, 0);
    }
}
#[test]
fn requires_unambiguous_existing_firmware_entries() {
    let mut pc = Model::new();
    pc.at(0).found.clear();
    pc.check(Missing, 0, 0);
    let mut pc = Model::new();
    pc.at(0).found.extend(boot().found);
    pc.check(Ambiguous, 0, 0);
    let mut pc = Model::new();
    pc.at(0).order.swap(0, 1);
    pc.check(Order, 0, 0);
    let mut pc = Model::new();
    pc.at(0).order.remove(0);
    pc.check(Order, 0, 0);
    let mut pc = Model::new();
    pc.at(0).order.push(OTHER.to_ascii_uppercase());
    pc.check(Order, 0, 0);
    let mut pc = Model::new();
    pc.at(0).order.push("foo".to_owned());
    pc.check(Order, 0, 0);
    let mut pc = Model::new();
    pc.at(0).order.pop();
    pc.check(Device, 0, 0);
    let mut pc = Model::new();
    pc.at(0).found[0].id = WINDOWS.to_string();
    pc.check(Device, 0, 0);
    let mut pc = Model::new();
    pc.at(0).found[0].volume = None;
    pc.check(Device, 0, 0);
    for v in [
        "",
        r"Z:",
        r"\Device\HarddiskVolume0",
        r"\Device\HarddiskVolume12\file",
        r"\Device\HarddiskVolume4294967296",
    ] {
        let mut pc = Model::new();
        pc.at(0).found[0].volume = Some(v.to_owned());
        pc.check(Device, 0, 0);
    }
}
#[test]
fn no_write_on_changed_or_unreadable_file() {
    for i in [0, 1] {
        let mut pc = Model::new();
        pc.files[i] = Ok(vec![3]);
        pc.check(Unknown, i, 0);
        for status in [FileMissing, FileUnreadable] {
            let mut pc = Model::new();
            pc.files[i] = Err(status);
            pc.check(status, i, 0);
        }
    }
    let mut pc = Model::new();
    pc.files[1] = Ok(vec![2]);
    pc.check(Changed, 1, 0);
    let mut pc = Model::new();
    pc.at(1).found[0].volume = Some(format!("{DISK}3"));
    pc.check(Changed, 1, 0);
    let mut pc = Model::new();
    pc.at(1).order.swap(1, 2);
    pc.check(Changed, 1, 0);
    let mut pc = Model::new();
    pc.at(1).found[0].id = OTHER.to_string();
    pc.check(Changed, 1, 0);
}
#[test]
fn never_retries_when_write_or_readback_is_uncertain() {
    let mut pc = Model::new();
    pc.result = Err(Error);
    pc.check(Verify, 1, 1);
    assert_eq!(pc.probes.get(), 2);
    let mut pc = Model::new();
    pc.probe[2] = Err(Query);
    pc.check(Verify, 1, 1);
    let mut pc = Model::new();
    pc.at(2).order.swap(1, 2);
    pc.check(Verify, 1, 1);
    let mut pc = Model::new();
    pc.at(2).found.clear();
    pc.check(Verify, 1, 1);
    let mut pc = Model::new();
    pc.at(2).found[0].volume = None;
    pc.check(Verify, 1, 1);
}
#[test]
fn rejects_empty_or_unrecognized_images() {
    assert_eq!(known(b""), Err(Unknown));
    assert_eq!(known(b"MZ"), Err(Unknown));
    assert_eq!(known(&vec![0; LIMIT as usize + 1]), Err(Unknown));
}
#[test]
#[ignore = "reads EFI files extracted from signed FurrBoot packages"]
fn matches_signed_images_and_rejects_each_modified_copy() {
    let root = std::path::PathBuf::from(std::env::var_os("FURROS_DL_REPAIR_TEST").unwrap());
    for version in [11, 14, 19, 21] {
        let mut bytes = std::fs::read(root.join(format!("fb{version}.efi"))).unwrap();
        assert!(known(&bytes).is_ok());
        let n = bytes.len() / 2;
        bytes[n] ^= 1;
        assert_eq!(known(&bytes), Err(Unknown));
    }
}
