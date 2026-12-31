//! Restore the priority of a known installed FurrBoot. This operation is
//! independent of the ISO channel. It never writes EFI files or reboots.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::{launch, run_worker};
#[cfg(test)]
mod tests;

const WINDOWS: &str = "{9dea862c-5cdd-4e70-acc1-f32b344d4795}";
const LIMIT: u64 = 16 * 1024 * 1024;
const KNOWN: &str = include_str!("../../assets/furrboot.sha256");

#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Status {
    Done = 0,
    Error = 1,
    Cancelled = 10,
    First = 11,
    Encrypted = 12,
    Firmware = 13,
    Verify = 14,
    Missing = 15,
    Unknown = 16,
    Changed = 17,
    Query = 18,
    Order = 19,
    Device = 20,
    Ambiguous = 21,
    FileMissing = 22,
    FileUnreadable = 23,
    EncryptionUnknown = 24,
}
use Status::*;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    plain: Option<bool>,
    order: Vec<String>,
    found: Vec<Entry>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    volume: Option<String>,
}
#[derive(Debug, Eq, PartialEq)]
struct Plan {
    order: Vec<String>,
    target: String,
    volume: String,
    hash: String,
}
trait Platform {
    fn snapshot(&self) -> Result<Snapshot, Status>;
    fn read(&self, volume: &str) -> Result<Vec<u8>, Status>;
    fn confirm(&self) -> bool;
    fn first(&self, id: &str) -> Result<(), Status>;
}
fn identifier(id: &str) -> bool {
    id.len() == 38
        && id.bytes().enumerate().all(|(i, b)| match i {
            0 => b == b'{',
            37 => b == b'}',
            9 | 14 | 19 | 24 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}
fn device(path: &str) -> bool {
    let Some(id) = path
        .to_ascii_lowercase()
        .strip_prefix(r"\device\harddiskvolume")
        .map(str::to_owned)
    else {
        return false;
    };
    id.bytes().all(|b| b.is_ascii_digit()) && !id.starts_with('0') && id.parse::<u32>().is_ok()
}
fn known(bytes: &[u8]) -> Result<String, Status> {
    if bytes.len() as u64 > LIMIT || !bytes.starts_with(b"MZ") {
        return Err(Unknown);
    }
    let hash = format!("{:x}", Sha256::digest(bytes));
    if KNOWN.lines().any(|approved| approved == hash) {
        Ok(hash)
    } else {
        Err(Unknown)
    }
}
fn ordered(data: &Snapshot) -> Result<Vec<String>, Status> {
    let order: Vec<_> = data.order.iter().map(|s| s.to_ascii_lowercase()).collect();
    if !order.iter().any(|s| s == WINDOWS)
        || !order.iter().all(|n| identifier(n))
        || order.iter().collect::<BTreeSet<_>>().len() != order.len()
    {
        return Err(Order);
    }
    Ok(order)
}

fn plan(
    pc: &impl Platform,
    verify: impl FnOnce(&[u8]) -> Result<String, Status>,
) -> Result<Plan, Status> {
    let data = pc.snapshot()?;
    let order = ordered(&data)?;
    let entry = match data.found.as_slice() {
        [] => return Err(Missing),
        [entry] => entry,
        _ => return Err(Ambiguous),
    };
    let target = entry.id.to_ascii_lowercase();
    let volume = entry.volume.clone().filter(|v| device(v)).ok_or(Device)?;
    if !order.contains(&target) || target == WINDOWS {
        return Err(Device);
    }
    let hash = verify(&pc.read(&volume)?)?;
    if order[0] == target {
        return Err(First);
    }
    if order[0] != WINDOWS {
        return Err(Order);
    }
    match data.plain {
        Some(true) => Ok(Plan {
            order,
            target,
            volume,
            hash,
        }),
        Some(false) => Err(Encrypted),
        None => Err(EncryptionUnknown),
    }
}

fn repair(
    pc: &impl Platform,
    verify: impl Fn(&[u8]) -> Result<String, Status>,
) -> Result<Status, Status> {
    let expected = plan(pc, &verify)?;
    if !pc.confirm() {
        return Ok(Cancelled);
    }
    if plan(pc, &verify)? != expected {
        return Ok(Changed);
    }
    let mut order = expected.order;
    order.retain(|id| id != &expected.target);
    order.insert(0, expected.target.clone());
    // An unconfirmed write is never retried. Windows may have committed it.
    pc.first(&expected.target).map_err(|_| Verify)?;
    let after = pc.snapshot().map_err(|_| Verify)?;
    if ordered(&after).map_err(|_| Verify)? != order {
        return Err(Verify);
    }
    match after.found.as_slice() {
        [entry]
            if entry.id.eq_ignore_ascii_case(&expected.target)
                && entry.volume.as_ref() == Some(&expected.volume) =>
        {
            Ok(Done)
        }
        _ => Err(Verify),
    }
}
