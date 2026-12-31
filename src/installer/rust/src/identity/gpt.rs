//! A GPT write may recreate a partition with a different Linux extended
//! minor. Only the two verified GPT transactions may refresh that binding.
use super::{probe, read, stable, Identity, Result, Targets, Value, CHANGED};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[cfg(test)]
mod tests;

fn extended(number: &str) -> bool {
    number
        .strip_prefix("259:")
        .is_some_and(|s| s.parse::<u32>().is_ok())
}

fn attribute(dir: &Path, name: &str) -> Result<String> {
    std::fs::read_to_string(dir.join(name))
        .map(|s| s.trim().to_owned())
        .map_err(|_| CHANGED)
}

// sysfs exposes sector counts in 512-byte units even on native 4K disks.
fn kernel_partition(disk: &str, parent: &str, path: &str, number: &str) -> Result<(u64, u64)> {
    let node = |name: &str| {
        let name = name.strip_prefix("/dev/").ok_or(CHANGED)?;
        Path::new("/sys/class/block")
            .join(name)
            .canonicalize()
            .map_err(|_| CHANGED)
    };
    let base = node(disk)?;
    let part = node(path)?;
    if part.parent() != Some(&base)
        || attribute(&base, "dev")? != parent
        || attribute(&part, "dev")? != number
        || !part.join("partition").is_file()
    {
        return Err(CHANGED);
    }
    let bytes = |name| {
        attribute(&part, name)?
            .parse::<u64>()
            .ok()
            .and_then(|n| n.checked_mul(512))
            .ok_or(CHANGED)
    };
    Ok((bytes("start")?, bytes("size")?))
}

impl Targets {
    // The optional protected Windows boot source is not a formatting target.
    // Pin it before writing, so its number can only change under the same
    // checks as the ESP, and the loader can use the updated strict binding.
    pub fn pin_source(&mut self, source: &Value) -> Result<()> {
        let path = crate::plan::device(&source["source"])?;
        let item = read(path)?;
        if self.0.contains_key(path)
            || item.kind != "part"
            || source["device"] != item.number
            || source["size"] != item.size
            || source["partuuid"] != item.uuid
        {
            return Err("Windows source changed");
        }
        self.0.insert(path.to_owned(), item);
        Ok(())
    }

    pub fn source_number(&self, source: &Value) -> Result<&str> {
        let path = crate::plan::device(&source["source"])?;
        self.0.get(path).map(|id| id.number.as_str()).ok_or(CHANGED)
    }

    // Fail before the first write if even the original table cannot be
    // reconciled. A different minor is never allowed on the pre-write side.
    pub fn verify_gpt(&self, disk: &str, table: &Value) -> Result<()> {
        let expected = self.gpt_targets(disk, table, &[])?;
        let current = expected.sample(&self.0[disk], disk, read, kernel_partition)?;
        if current.as_ref() != Some(self) {
            return Err(CHANGED);
        }
        Ok(())
    }

    // 'table' has already passed the exact before/after comparison in
    // shrink::resize or alongside::layout. Never use a fresh, unchecked
    // inventory as a new baseline. Only commit after two identical samples
    // and a final comparison with the validated table.
    pub fn reconcile_gpt(&mut self, disk: &str, table: &Value, created: &[&str]) -> Result<()> {
        let expected = self.gpt_targets(disk, table, created)?;
        let bound = stable(
            || expected.sample(&self.0[disk], disk, read, kernel_partition),
            || std::thread::sleep(std::time::Duration::from_millis(200)),
        )?;
        if probe::table(disk)? != *table {
            return Err("partition identity changed after GPT update");
        }
        *self = bound;
        Ok(())
    }

    fn gpt_targets(&self, disk: &str, table: &Value, created: &[&str]) -> Result<Expected> {
        let parent = self
            .0
            .get(disk)
            .filter(|d| d.kind == "disk")
            .ok_or(CHANGED)?;
        if table["device"] != disk || table["label"] != "gpt" || table["unit"] != "sectors" {
            return Err(CHANGED);
        }
        let unit = table["sectorsize"]
            .as_u64()
            .filter(|n| matches!(n, 512 | 1024 | 2048 | 4096))
            .ok_or(CHANGED)?;
        let rows = table["partitions"].as_array().ok_or(CHANGED)?;
        let mut parts = BTreeMap::new();
        let old = self.0.keys().map(String::as_str).filter(|p| *p != disk);
        for path in old.chain(created.iter().copied()) {
            let mut matching = rows.iter().filter(|row| row["node"] == path);
            let row = matching.next().ok_or(CHANGED)?;
            let uuid = row["uuid"]
                .as_str()
                .filter(|u| !u.is_empty())
                .ok_or(CHANGED)?;
            if matching.next().is_some()
                || parts.contains_key(path)
                || rows
                    .iter()
                    .filter(|r| {
                        r["uuid"]
                            .as_str()
                            .is_some_and(|u| u.eq_ignore_ascii_case(uuid))
                    })
                    .count()
                    != 1
            {
                return Err(CHANGED);
            }
            let bytes = |key: &str| {
                row[key]
                    .as_u64()
                    .and_then(|v| v.checked_mul(unit))
                    .filter(|&v| v > 0)
                    .ok_or(CHANGED)
            };
            let (start, size) = (bytes("start")?, bytes("size")?);
            if start.checked_add(size).is_none_or(|end| end > parent.size) {
                return Err(CHANGED);
            }
            let mut id = Identity {
                sequence: parent.sequence,
                number: String::new(),
                uuid: Value::String(uuid.to_ascii_lowercase()),
                size,
                kind: "part".into(),
            };
            if let Some(old) = self.0.get(path) {
                id.number.clone_from(&old.number);
                if old != &id {
                    return Err(CHANGED);
                }
            }
            parts.insert(path.to_owned(), (start, id));
        }
        Ok(Expected(parts))
    }
}

struct Expected(BTreeMap<String, (u64, Identity)>);

impl Expected {
    fn sample(
        &self,
        parent: &Identity,
        disk: &str,
        mut inspect: impl FnMut(&str) -> Result<Identity>,
        mut geometry: impl FnMut(&str, &str, &str, &str) -> Result<(u64, u64)>,
    ) -> Result<Option<Targets>> {
        if inspect(disk)? != *parent {
            return Err(CHANGED);
        }
        let mut next = Targets(BTreeMap::from([(disk.to_owned(), parent.clone())]));
        let mut numbers = BTreeSet::from([parent.number.clone()]);
        let mut complete = true;
        for (path, (start, expected)) in &self.0 {
            let actual = inspect(path)?;
            if actual.number.is_empty()
                || !numbers.insert(actual.number.clone())
                || (!expected.number.is_empty()
                    && actual.number != expected.number
                    && !(extended(&expected.number) && extended(&actual.number)))
                || geometry(disk, &parent.number, path, &actual.number)? != (*start, expected.size)
            {
                return Err(CHANGED);
            }
            let mut bound = expected.clone();
            bound.number = actual.number;
            if actual.uuid.is_null() || actual.uuid == "" {
                complete = false;
            } else if actual.uuid != bound.uuid {
                return Err(CHANGED);
            }
            if actual.sequence != bound.sequence
                || actual.kind != bound.kind
                || actual.size != bound.size
            {
                return Err(CHANGED);
            }
            next.0.insert(path.clone(), bound);
        }
        Ok(complete.then_some(next))
    }
}
