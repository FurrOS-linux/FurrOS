use super::*;
use crate::json;

const DISK: &str = "/dev/nvme0n1";
const ESP: &str = "/dev/nvme0n1p1";
const WIN: &str = "/dev/nvme0n1p3";
const ROOT: &str = "/dev/nvme0n1p4";

fn fixture() -> (Targets, Value) {
    let table = json!({
        "label": "gpt", "device": DISK, "unit": "sectors", "sectorsize": 512,
        "partitions": [
            {"node":ESP,"start":2048,"size":204800,"uuid":"A1C2D3E4-1234-1234-1234-123456789012"},
            {"node":WIN,"start":239616,"size":1758996480,"uuid":"99998888-7777-6666-5555-444433332222"},
            {"node":ROOT,"start":1759236096,"size":241172480,"uuid":"EEAA3322-7777-6666-5555-444433332222"}
        ]
    });
    let parent = Identity {
        sequence: 2,
        number: "259:0".into(),
        uuid: Value::Null,
        size: 1_024_209_543_168,
        kind: "disk".into(),
    };
    let mut t = Targets(BTreeMap::from([(DISK.to_owned(), parent)]));
    for (row, n) in table["partitions"]
        .as_array()
        .unwrap()
        .iter()
        .zip(["259:4", "259:6"])
    {
        t.0.insert(
            row["node"].as_str().unwrap().to_owned(),
            Identity {
                sequence: 2,
                number: n.into(),
                uuid: json!(row["uuid"].as_str().unwrap().to_ascii_lowercase()),
                size: row["size"].as_u64().unwrap() * 512,
                kind: "part".into(),
            },
        );
    }
    (t, table)
}

fn renumbered(original: &Targets) -> Targets {
    let mut now = original.clone();
    now.0.get_mut(ESP).unwrap().number = "259:2".into();
    now.0.get_mut(WIN).unwrap().number = "259:7".into();
    now.0.insert(
        ROOT.into(),
        Identity {
            sequence: 2,
            number: "259:8".into(),
            uuid: json!("eeaa3322-7777-6666-5555-444433332222"),
            size: 115 << 30,
            kind: "part".into(),
        },
    );
    now
}

fn bounds(disk: &str, parent: &str, path: &str, _: &str) -> Result<(u64, u64)> {
    assert_eq!((disk, parent), (DISK, "259:0"));
    Ok(match path {
        ESP => (1 << 20, 100 << 20),
        WIN => (122_683_392, 900_606_197_760),
        ROOT => (900_728_881_152, 115 << 30),
        _ => return Err(CHANGED),
    })
}

#[test]
fn nvme_minor_changes_only_in_a_checked_transaction_and_then_stays_pinned() {
    let (t, table) = fixture();
    let now = renumbered(&t);
    assert!(t.verify_with(|p| Ok(now.0[p].clone())).is_err());
    let expected = t.gpt_targets(DISK, &table, &[ROOT]).unwrap();
    let mut calls = 0;
    let bound = stable(
        || {
            calls += 1;
            let mut sample = now.clone();
            let esp = sample.0.get_mut(ESP).unwrap();
            match calls {
                1 => esp.uuid = Value::Null,
                2 => esp.number = "259:9".into(),
                _ => (),
            }
            expected.sample(&t.0[DISK], DISK, |p| Ok(sample.0[p].clone()), bounds)
        },
        || {},
    )
    .unwrap();
    assert_eq!(calls, 4);
    assert!(bound == now);
    assert_eq!(bound.source_number(&json!({"source":WIN})), Ok("259:7"));
    for key in [DISK, ESP, WIN, ROOT] {
        assert!(bound
            .verify_with(|p| {
                let mut item = now.0[p].clone();
                if p == key {
                    item.number = "259:11".into();
                }
                Ok(item)
            })
            .is_err());
    }
}

#[test]
fn reject_changes_even_while_another_partition_is_pending() {
    let (t, table) = fixture();
    let expected = t.gpt_targets(DISK, &table, &[ROOT]).unwrap();
    for key in [DISK, ESP, WIN, ROOT] {
        for field in 0..6 {
            let mut next = renumbered(&t);
            if key != ESP {
                next.0.get_mut(ESP).unwrap().uuid = Value::Null;
            }
            let item = next.0.get_mut(key).unwrap();
            match field {
                0 => item.sequence += 1,
                1 => item.uuid = json!("unconfirmed"),
                2 => item.size += 512,
                3 => item.kind = "loop".into(),
                4 => item.number = if key == ROOT { "259:7" } else { "8:1" }.into(),
                _ => {
                    next.0.remove(key);
                }
            }
            assert!(
                expected
                    .sample(
                        &t.0[DISK],
                        DISK,
                        |p| next.0.get(p).cloned().ok_or(CHANGED),
                        bounds
                    )
                    .is_err(),
                "{key} field {field}"
            );
        }
    }
}

#[test]
fn reject_wrong_parent_or_geometry_and_never_adopt_an_unstable_number() {
    let (t, table) = fixture();
    let expected = t.gpt_targets(DISK, &table, &[ROOT]).unwrap();
    let mut now = renumbered(&t);
    for failure in [
        Err(CHANGED),
        Ok((0, 115 << 30)),
        Ok((900_728_881_152, 110 << 30)),
    ] {
        assert!(expected
            .sample(
                &t.0[DISK],
                DISK,
                |p| Ok(now.0[p].clone()),
                |d, n, p, k| if p == ROOT {
                    failure
                } else {
                    bounds(d, n, p, k)
                }
            )
            .is_err());
    }
    let mut count = 0;
    let result = stable(
        || {
            count += 1;
            now.0.get_mut(ESP).unwrap().number = format!("259:{}", 1 + count % 2);
            expected.sample(&t.0[DISK], DISK, |p| Ok(now.0[p].clone()), bounds)
        },
        || {},
    );
    assert_eq!(
        result.err(),
        Some("partition identity did not settle after GPT update")
    );
    assert_eq!(count, 26);
    assert_eq!(t.0[ESP].number, "259:4");
}

#[test]
fn gpt_requires_unambiguous_uuid_node_and_checked_sector_units() {
    let (t, table) = fixture();
    for field in 0..9 {
        let mut bad = table.clone();
        let rows = &mut bad["partitions"];
        match field {
            0 => rows[0]["uuid"] = json!("other"),
            1 => rows[1]["uuid"] = rows[0]["uuid"].clone(),
            2 => rows[2]["node"] = json!(ESP),
            3 => rows[2]["size"] = json!(u64::MAX),
            4 => rows[2]["start"] = json!(u64::MAX),
            5 => rows[1]["size"] = json!(2),
            6 => bad["unit"] = json!("bytes"),
            7 => bad["device"] = json!("/dev/nvme1n1"),
            _ => bad["sectorsize"] = json!(0),
        }
        assert!(t.gpt_targets(DISK, &bad, &[ROOT]).is_err(), "field {field}");
    }
    let mut native = table.clone();
    native["sectorsize"] = json!(4096);
    for row in native["partitions"].as_array_mut().unwrap() {
        for field in ["start", "size"] {
            row[field] = json!(row[field].as_u64().unwrap() / 8);
        }
    }
    let now = renumbered(&t);
    let sample = t
        .gpt_targets(DISK, &native, &[ROOT])
        .unwrap()
        .sample(&t.0[DISK], DISK, |p| Ok(now.0[p].clone()), bounds)
        .unwrap();
    assert!(sample.as_ref() == Some(&now));
}
