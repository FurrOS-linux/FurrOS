use super::*;

fn layout(unit: u64, rows: Value) -> Value {
    json!({"unit":"sectors","label":"gpt","firstlba":34,"lastlba":8190,"sectorsize":unit,"partitions":rows})
}

#[test]
fn unsorted_gpt_uses_first_largest_aligned_interval() {
    let t = layout(
        512,
        json!([{"start":6144,"size":128},{"start":4096,"size":128}]),
    );
    assert_eq!(
        free_ranges(&t, 512, 8192 * 512).unwrap(),
        json!({"range":[2048,4095],"bytes":1<<20,"unit":512})
    );
    let t = layout(
        4096,
        json!([{"start":4096,"size":4095},{"start":34,"size":222}]),
    );
    assert_eq!(
        free_ranges(&t, 4096, 8192 * 4096).unwrap(),
        json!({"range":[256,4095],"bytes":15<<20,"unit":4096})
    );
    let tie = layout(
        4096,
        json!([{"start":3328,"size":512},{"start":6912,"size":1279}]),
    );
    assert_eq!(
        free_ranges(&tie, 4096, 8192 * 4096).unwrap()["range"],
        json!([256, 3327])
    );
}

#[test]
fn empty_gpt_and_full_disk_do_not_reclaim_headers() {
    let mut t = layout(512, json!([]));
    t.as_object_mut().unwrap().remove("partitions");
    let g = free_ranges(&t, 512, 8192 * 512).unwrap();
    assert_eq!(g["range"], json!([2048, 6143]));
    t["partitions"] = json!([{"start":34,"size":8157}]);
    let g = free_ranges(&t, 512, 8192 * 512).unwrap();
    assert_eq!(g["bytes"], 0);
    assert!(g["range"].is_null());
}

#[test]
fn rejects_inconsistent_gpt_bounds_and_indices() {
    for rows in [
        json!(null),
        json!([{}]),
        json!([{"start":33,"size":1}]),
        json!([{"start":8190,"size":2}]),
        json!([{"start":2048,"size":0}]),
        json!([{"start":512,"size":u64::MAX}]),
        json!([{"start":200,"size":400},{"start":100,"size":101}]),
    ] {
        assert!(free_ranges(&layout(512, rows), 512, 8192 * 512).is_err());
    }
    let t = layout(512, json!([]));
    for (k, v) in [
        ("label", json!("dos")),
        ("unit", json!("bytes")),
        ("sectorsize", json!(4096)),
        ("firstlba", json!(1)),
        ("lastlba", json!(u64::MAX)),
        ("lastlba", json!(8191)),
        ("lastlba", json!(32)),
    ] {
        let mut bad = t.clone();
        bad[k] = v;
        assert!(free_ranges(&bad, 512, 8192 * 512).is_err());
    }
    assert!(free_ranges(&t, 512, 8192 * 512 - 1).is_err());
    assert!(free_ranges(&t, 0, 0).is_err());
}

// Separate from ordinary unit tests: exercises util-linux on newly created
// sparse files only. No loop devices, elevated privileges or hardware needed.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires sfdisk with --sector-size"]
fn real_sparse_gpt() {
    use std::{fs, io::Write, path::PathBuf};
    struct Sparse(PathBuf);
    impl Drop for Sparse {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    let mib = 1u64 << 20;
    for unit in [512u64, 1024, 2048, 4096] {
        let align = mib / unit;
        for n in 0..16 {
            let name = std::env::temp_dir()
                .join(format!("furros-gpt-{}-{unit}-{n}.img", std::process::id()));
            let file = fs::File::create_new(&name).unwrap();
            let guard = Sparse(name);
            let bytes = 256 * mib + n * unit;
            file.set_len(bytes).unwrap();
            drop(file);

            let mut input = String::from("label: gpt\n");
            let mut rows = vec![
                (align, 16 * align + n),
                (60 * align + n, 42 * align - n),
                (156 * align, 44 * align + n),
            ];
            if n % 2 == 1 {
                rows.reverse();
            }
            if n == 0 {
                rows.clear();
            }
            for (start, len) in &rows {
                input.push_str(&format!("start={start},size={len}\n"));
            }
            let arg = unit.to_string();
            let mut child = Command::new("/usr/bin/sfdisk")
                .args(["--quiet", "--sector-size", &arg])
                .arg(&guard.0)
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            assert!(child.wait().unwrap().success());
            let dump = read(
                "/usr/bin/sfdisk",
                &["--sector-size", &arg, "-J", guard.0.to_str().unwrap()],
            )
            .unwrap();
            let doc: Value = serde_json::from_str(&dump).unwrap();
            let t = &doc["partitiontable"];
            let result = free_ranges(t, unit, bytes).unwrap();

            // Independent oracle: check every complete MiB against the original
            // occupied spans, without sorting or subtracting GPT partitions.
            let mut run = 0;
            let mut best = 0;
            let mut at = 0;
            for i in 0..bytes / mib {
                let left = i * align;
                let right = left + align;
                if left < t["firstlba"].as_u64().unwrap()
                    || right - 1 > t["lastlba"].as_u64().unwrap()
                    || rows
                        .iter()
                        .any(|&(first, len)| left < first + len && right > first)
                {
                    run = 0;
                    continue;
                }
                run += 1;
                if run > best {
                    best = run;
                    at = i + 1 - run;
                }
            }
            assert_eq!(result["bytes"], best * mib);
            assert_eq!(
                result["range"],
                json!([at * align, (at + best) * align - 1])
            );
            println!("GPT {unit} {n} {} {}", result["range"], result["bytes"]);
        }
    }
}
