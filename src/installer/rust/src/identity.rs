//! Bind confirmation to kernel disk sequence, device number and partition UUID.
use super::{json, probe, strings, Result, Value};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Clone)]
struct Identity {
    sequence: u64,
    number: String,
    uuid: Value,
    size: u64,
    kind: String,
}
fn read(path: &str) -> Result<Identity> {
    let sequence = || {
        probe::read("/usr/bin/blockdev", &["--getdiskseq", path])?
            .trim()
            .parse::<u64>()
            .map_err(|_| "invalid kernel disk sequence")
    };
    let before = sequence()?;
    let row = probe::info(&json!(path))?;
    if before != sequence()? || !matches!(row["ro"], Value::Bool(false)) && row["ro"] != 0 {
        return Err("target changed or is read-only");
    }
    Ok(Identity {
        sequence: before,
        number: row["maj:min"]
            .as_str()
            .ok_or("missing device number")?
            .to_owned(),
        uuid: row
            .get("partuuid")
            .ok_or("missing partition identity")?
            .clone(),
        size: row["size"].as_u64().ok_or("missing device size")?,
        kind: row["type"]
            .as_str()
            .ok_or("missing device type")?
            .to_owned(),
    })
}

#[derive(Default, Clone)]
pub struct Targets(BTreeMap<String, Identity>);
impl Targets {
    pub fn resized(&self, path: &str, old: u64, new: u64) -> Result<Self> {
        let mut next = self.clone();
        let id = next.0.get_mut(path).ok_or("missing NTFS identity")?;
        if id.kind != "part"
            || id.uuid.as_str().is_none_or(str::is_empty)
            || id.size != old
            || new == 0
            || new >= old
        {
            return Err("NTFS identity changed");
        }
        id.size = new;
        Ok(next)
    }
    pub fn whole(&self, disk: &str, uefi: bool) -> Result<Value> {
        let id = self.0.get(disk).ok_or("missing disk identity")?;
        if id.kind != "disk" || id.size < super::disk::MIN {
            return Err("invalid or undersized disk");
        }
        Ok(
            json!({"disk":disk,"uefi":uefi,"mode":"whole","size":id.size,"number":id.number,"sequence":id.sequence,"dry_run":false}),
        )
    }
    pub fn capture(p: &Value, checked: &Value, dry: bool) -> Result<Self> {
        let mut targets = Self::default();
        if dry {
            return Ok(targets);
        }
        for path in strings(&checked["targets"])? {
            let item = read(path)?;
            let disk = p["mode"] != "manual" && p["disk"] == path;
            if item.kind != if disk { "disk" } else { "part" } {
                return Err("unexpected target type");
            }
            targets.0.insert(path.to_owned(), item);
        }
        if let Some(expected) = p.get("confirmed_devices") {
            targets.confirm(expected)?
        }
        Ok(targets)
    }
    fn confirm(&self, expected: &Value) -> Result<()> {
        if expected.as_object().map(|m| m.len()) != Some(self.0.len()) {
            return Err("incomplete confirmation");
        }
        for (path, d) in &self.0 {
            if expected[path] != json!([d.sequence.to_string(), d.uuid, d.size]) {
                return Err("confirmed device has changed");
            }
        }
        Ok(())
    }
    pub fn verify(&self) -> Result<()> {
        self.verify_with(read)
    }
    fn verify_with(&self, mut inspect: impl FnMut(&str) -> Result<Identity>) -> Result<()> {
        for (path, d) in &self.0 {
            if &inspect(path)? != d {
                return Err("target changed before partitioning");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_expected_size_changes_after_shrink() {
        let mut original = Targets::default();
        for (path, number, kind, uuid, size) in [
            ("/dev/sda", "8:0", "disk", Value::Null, 954u64 << 30),
            ("/dev/sda1", "8:1", "part", json!("efi"), 100u64 << 20),
            ("/dev/sda3", "8:3", "part", json!("windows"), 953u64 << 30),
        ] {
            original.0.insert(
                path.into(),
                Identity {
                    sequence: 44,
                    number: number.into(),
                    kind: kind.into(),
                    uuid,
                    size,
                },
            );
        }
        let ntfs = "/dev/sda3";
        let after = original.resized(ntfs, 953 << 30, 453 << 30).unwrap();
        assert_eq!(original.0[ntfs].size, 953 << 30);
        assert!(original.resized(ntfs, 952 << 30, 453 << 30).is_err());
        assert!(after.verify_with(|p| Ok(after.0[p].clone())).is_ok());
        for path in after.0.keys() {
            for field in 0..6 {
                let result = after.verify_with(|p| {
                    let mut row = after.0[p].clone();
                    if p == path {
                        match field {
                            0 => row.sequence += 1,
                            1 => row.number = "8:9".into(),
                            2 => row.uuid = json!("other"),
                            3 => row.size -= 512,
                            4 => row.kind = "loop".into(),
                            _ => return Err("device gone"),
                        }
                    }
                    Ok(row)
                });
                assert!(result.is_err());
            }
        }
        original.0.get_mut("/dev/sda").unwrap().size = 20_000_000_000;
        assert!(original.whole("/dev/sda", true).is_err());
        assert!(Targets::capture(&json!({}), &Value::Null, true)
            .unwrap()
            .0
            .is_empty());
    }
    #[test]
    fn confirmation_matches_only_original_partition() {
        let mut targets = Targets::default();
        targets.0.insert(
            "/dev/vda1".into(),
            Identity {
                sequence: 5,
                number: "254:1".into(),
                kind: "part".into(),
                size: 1024,
                uuid: json!("abc"),
            },
        );
        assert!(targets
            .confirm(&json!({"/dev/vda1":["5","abc",1024]}))
            .is_ok());
        for v in [
            json!({}),
            json!({"/dev/vda1":["6","abc",1024]}),
            json!({"/dev/vda1":["5","def",1024]}),
            json!({"/dev/vda1":["5","abc",512]}),
            json!({"/dev/vdb1":["5","abc",1024]}),
        ] {
            assert!(targets.confirm(&v).is_err())
        }
    }
}
