use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::rc::Rc;

fn request() -> Value {
    json!({"bus":"USB","number":7,"model":"Sample USB","size":8*1024*1024*1024u64,"sector":512,
        "unique_id":null,"identity":"location","serial":"0012","boot":false,"system":false,"offline":false,
        "readonly":false,"count":1,"partitions":[{"number":1,"paths":["U:\\"]}]})
}
fn parse(r: Value) -> Vec<Record> {
    records(json!([r]).to_string().as_bytes()).unwrap()
}

#[test]
fn discovery_skips_ambiguous_internal_and_in_use_drives() {
    for k in [
        "system",
        "boot",
        "offline",
        "readonly",
        "number",
        "identity",
        "count",
        "sector",
        "partitions",
    ] {
        let mut v = request();
        v[k] = Value::Null;
        assert!(parse(v).iter().all(|r| r.candidate().is_none()));
    }
    for (field, val) in [
        ("bus", json!("SATA")),
        ("boot", json!(true)),
        ("system", json!(true)),
        ("readonly", json!(true)),
        ("offline", json!(true)),
        ("serial", json!("")),
        ("number", json!(-1)),
        ("count", json!(2)),
        ("size", json!(0)),
    ] {
        let mut v = request();
        v[field] = val;
        assert!(parse(v).iter().all(|r| r.candidate().is_none()), "{field}");
    }
    let disk = parse(request())[0].candidate().unwrap();
    assert_eq!(disk.path, "Disk 7 · U:");
    assert!(disk.check(512).is_ok());
    for bytes in [0, 511, 513, disk.size + 512] {
        assert!(disk.check(bytes).is_err());
    }
    let mut four = request();
    four["sector"] = json!(4096);
    assert!(parse(four)[0].candidate().unwrap().check(4096).is_err());
}
#[test]
fn confirmation_invalidated_after_unplug_replacement_and_drive_letter_change() {
    let d = parse(request())[0].candidate().unwrap();
    d.confirm(parse(request()), true).unwrap();
    assert!(d.confirm(Vec::new(), false).unwrap_err().is::<Removed>());
    for (k, v) in [
        ("serial", json!("0013")),
        ("number", json!(12)),
        ("identity", json!("changed")),
        ("model", json!("model")),
        ("size", json!(512)),
        ("sector", json!(4096)),
        ("unique_id", json!("different")),
    ] {
        let mut r = request();
        r[k] = v;
        assert!(d.confirm(parse(r), false).is_err(), "{k}");
    }
    let mut r = request();
    r["partitions"][0]["paths"] = json!(["J:\\"]);
    assert!(d.confirm(parse(r.clone()), true).is_err());
    assert!(d.confirm(parse(r), false).is_ok());
    let mut duplicate = parse(request());
    duplicate.extend(parse(request()));
    assert!(d.confirm(duplicate, true).is_err());
}
#[test]
fn locks_one_path_per_volume_and_checks_unnamed_partitions() {
    let mut row = request();
    let guid = r"\\?\Volume{FFBEE123-4512-4FBB-8A56-DDAAFF114322}\";
    row["count"] = json!(3);
    row["partitions"] = json!([{"number":1,"paths":["U:\\",guid]}, {"number":2,"paths":[]}, {"number":3,"paths":["X:\\"]}]);
    let v = parse(row)[0].volumes().unwrap();
    assert_eq!(v.len(), 3);
    assert!(v.contains(guid.trim_end_matches('\\')));
    assert!(v.contains(r"\\.\X:"));
    assert!(v.contains(r"\\?\GLOBALROOT\Device\Harddisk7\Partition2"));
    let mut missing = request();
    missing["partitions"][0]["paths"] = json!(["U:\\folder"]);
    assert!(parse(missing)[0].volumes().is_err());
}

#[derive(Default)]
struct State {
    bytes: Cursor<Vec<u8>>,
    fault: Option<i32>,
    short: Option<usize>,
    bad: Option<u64>,
    persistent: bool,
    opens: usize,
    refresh: usize,
    resets: usize,
    writes: Vec<(u64, usize)>,
}
#[derive(Clone, Default)]
struct Stick(Rc<RefCell<State>>);
impl Seek for Stick {
    fn seek(&mut self, where_: SeekFrom) -> std::io::Result<u64> {
        self.0.borrow_mut().bytes.seek(where_)
    }
}
impl Read for Stick {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().bytes.read(buf)
    }
}
impl Write for Stick {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut s = self.0.borrow_mut();
        if let Some(code) = s.fault.take() {
            return Err(std::io::Error::from_raw_os_error(code));
        }
        let at = s.bytes.position();
        let count = s.short.take().unwrap_or(buf.len());
        s.writes.push((at, count));
        if count <= buf.len() {
            s.bytes.write_all(&buf[..count])?;
        }
        Ok(count)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        let mut s = self.0.borrow_mut();
        if let Some(offset) = s.bad {
            s.bytes.get_mut()[offset as usize] ^= 0x40;
            if !s.persistent {
                s.bad = None;
            }
        }
        Ok(())
    }
}
impl media::Target for Stick {
    fn reset(&mut self) -> Result<()> {
        self.0.borrow_mut().resets += 1;
        Ok(())
    }
    fn refresh(&mut self) -> Result<()> {
        self.0.borrow_mut().refresh += 1;
        Ok(())
    }
}
const LEN: usize = 256 * 1024 + 512;
fn image() -> Vec<u8> {
    (0..LEN).map(|p| ((p / 43) % 251) as u8).collect()
}
fn run(s: &Stick, data: Vec<u8>) -> Result<()> {
    let digest = format!("{:x}", Sha256::digest(image()));
    media::write(
        &mut Cursor::new(data),
        LEN as u64,
        &digest,
        |retry| {
            assert_eq!(retry, s.0.borrow().opens > 0);
            s.0.borrow_mut().opens += 1;
            Ok(s.clone())
        },
        &mut |_, n, total| assert!(n <= total),
    )
}

#[test]
fn image_is_verified_before_the_first_device_open() {
    let s = Stick::default();
    for data in [vec![0; LEN], image()[..LEN - 1].to_vec()] {
        assert!(run(&s, data).is_err());
    }
    assert_eq!(s.0.borrow().opens, 0);
}
#[test]
fn aligned_short_writes_are_retried_and_first_34_sectors_written_last() {
    let s = Stick::default();
    s.0.borrow_mut().short = Some(512);
    run(&s, image()).unwrap();
    let b = s.0.borrow();
    assert_eq!(b.writes[0], (34 * 512, 512));
    assert_eq!(b.writes[1].0, 35 * 512);
    assert_eq!(b.writes.last(), Some(&(0, 34 * 512)));
    assert_eq!(b.bytes.get_ref(), &image());
    assert_eq!(b.refresh, 1);
}
#[test]
fn impossible_write_counts_never_trigger_a_layout_reset() {
    for count in [0, 513, LEN + 512] {
        let s = Stick::default();
        s.0.borrow_mut().short = Some(count);
        assert!(run(&s, image()).is_err());
        let b = s.0.borrow();
        assert_eq!((b.opens, b.refresh, b.resets), (1, 0, 0));
    }
}
#[test]
fn reopens_transient_removal_without_repartitioning() {
    for (code, reset) in [(433, 0), (1167, 0), (5, 1), (87, 1), (1, 1)] {
        let s = Stick::default();
        s.0.borrow_mut().fault = Some(code);
        run(&s, image()).unwrap();
        let b = s.0.borrow();
        assert_eq!((b.opens, b.refresh, b.resets), (2, 1, reset));
        assert_eq!(b.bytes.get_ref(), &image());
    }
    let s = Stick::default();
    s.0.borrow_mut().fault = Some(23);
    assert!(run(&s, image()).is_err());
    assert_eq!(s.0.borrow().opens, 1);
}
#[test]
fn repairs_only_the_bad_blocks_then_rechecks_the_whole_stick() {
    for at in [0, 158000, 262144] {
        let s = Stick::default();
        s.0.borrow_mut().bad = Some(at);
        run(&s, image()).unwrap();
        let b = s.0.borrow();
        assert_eq!((b.opens, b.refresh, b.resets), (2, 1, 0));
        assert_eq!(b.bytes.get_ref(), &image());
        assert_eq!(
            b.writes[2..].iter().map(|p| p.1).sum::<usize>(),
            if at == 262144 { 512 } else { 131072 }
        );
    }
}
#[test]
fn repeated_corruption_is_never_reported_as_success() {
    let s = Stick::default();
    s.0.borrow_mut().bad = Some(200000);
    s.0.borrow_mut().persistent = true;
    assert!(run(&s, image()).unwrap_err().to_string().contains("131072"));
    let b = s.0.borrow();
    assert_eq!((b.opens, b.refresh, b.resets), (2, 0, 0));
}
