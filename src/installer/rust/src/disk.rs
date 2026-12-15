use super::{json, Result, Value};

const MIB: u64 = 1 << 20;
pub const MIN: u64 = 20 << 30;
const KEEP: u64 = 10 << 30;

// Input and output use inclusive boundaries in the caller's units.
pub fn largest_gap(input: &Value) -> Result<Value> {
    let unit = input["unit"].as_u64().ok_or("missing sector size")?;
    if !matches!(unit, 1 | 512 | 1024 | 2048 | 4096) {
        return Err("invalid sector size");
    }
    let align = MIB / unit;
    let mut best = None;
    let mut size = 0;
    for gap in input["gaps"].as_array().ok_or("invalid free space")? {
        let first = gap[0].as_u64().ok_or("invalid gap start")?;
        let last = gap[1].as_u64().ok_or("invalid gap end")?;
        if first > last {
            return Err("reversed gap");
        }
        let start = first.div_ceil(align);
        let end = last.checked_add(1).ok_or("gap overflow")? / align;
        let length = end.saturating_sub(start);
        if length > size {
            size = length;
            best = Some((start * align, end * align - 1));
        }
    }
    let bytes = size.checked_mul(MIB).ok_or("gap overflow")?;
    Ok(json!({"range":best,"bytes":bytes}))
}

pub fn shrink(input: &Value) -> Result<Value> {
    let size = input["size"].as_u64().ok_or("invalid partition size")?;
    let min = input["min"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or("missing NTFS minimum")?;
    let floor = min.checked_add(KEEP).ok_or("partition overflow")?;
    let available = size.saturating_sub(floor);
    let room = available / (1 << 30) * (1 << 30);
    let mut result = json!({"room":room});
    if let Some(value) = input.get("bytes") {
        let give = value.as_u64().ok_or("invalid shrink size")?;
        if give < MIN || give > available {
            return Err("insufficient space for shrink");
        }
        let new = (size - give) / MIB * MIB;
        if new < floor {
            return Err("insufficient Windows reserve");
        }
        result["new"] = json!(new);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aligned_gap_wins_over_larger_raw_gap() {
        let r = largest_gap(&json!({"unit":512,"gaps":[[1,4097],[6144,10239]]})).unwrap();
        assert_eq!(r["range"], json!([6144, 10239]));
        assert_eq!(r["bytes"], 2 * MIB);
    }
    #[test]
    fn handles_4k_and_tiny_gaps() {
        let r = largest_gap(&json!({"unit":4096,"gaps":[[1,255],[256,511]]})).unwrap();
        assert_eq!(r["bytes"], MIB);
        assert!(largest_gap(&json!({"unit":512,"gaps":[[0,u64::MAX]]})).is_err());
        assert!(largest_gap(&json!({"unit":0,"gaps":[]})).is_err());
    }
    #[test]
    fn exact_reserve() {
        let mut data = json!({"size":40u64<<30,"min":10u64<<30,"bytes":MIN});
        assert_eq!(shrink(&data).unwrap()["new"], MIN);
        data["size"] = json!((40u64 << 30) - 1);
        assert!(shrink(&data).is_err());
    }
}
