use furros_downloader::{
    channel::{github_root, Channel, PART_BYTES},
    Http,
};
use serde_json::{json, Value};

const STABLE: &str = include_str!("../../../../tools/images-1.0-beta.4.7.json");
const PREVIEW: &str = include_str!("../../../../tools/images-1.0-beta.4.6.json");
const VERSION: &str = "1.0-beta.4.7";
const RC: &str = "1.0-beta.4.7-rc2";

fn stable() -> Channel {
    Channel::from_manifest(VERSION, STABLE.as_bytes()).unwrap()
}
fn rc() -> Channel {
    // Fixtures only. A 4.7 executable must never consume the 4.7 RC2 manifest or vice versa.
    Channel::from_manifest(RC, STABLE.replace(VERSION, RC).as_bytes()).unwrap()
}
fn release(c: &Channel) -> Value {
    let mut assets = vec![];
    let root = github_root(c.tag());
    for (name, pin) in c.images() {
        let ubuntu = name.contains("-ubuntu-");
        let preview = c.tag().ends_with("-rc4");
        for (i, d) in pin.parts.iter().enumerate() {
            let suffix = if ubuntu {
                format!(".ubuntu.part{}-of-{}", i + 1, pin.parts.len())
            } else if preview {
                format!(".preview.part{}", i + 1)
            } else {
                format!(".part{}", i + 1)
            };
            assets.push(json!({"name":format!("{name}{suffix}"),"size":(pin.length-PART_BYTES*i as u64).min(PART_BYTES),
                "state":"uploaded","digest":format!("sha256:{d}"),"browser_download_url":format!("{root}{name}{suffix}")}));
        }
        let sum = if ubuntu {
            format!("{name}.ubuntu.sha256")
        } else {
            format!("{name}.sha256")
        };
        assets.push(
            json!({"name":sum,"state":"uploaded","browser_download_url":format!("{root}{sum}")}),
        );
        assets.push(json!({"name":format!("{name}.sig"),"state":"uploaded","browser_download_url":format!("{root}{name}.sig")}));
    }
    json!({"tag_name":c.tag(),"prerelease":c.tag().contains("-rc") || c.tag() == "v1.0-beta5","draft":false,"assets":assets})
}
fn rejects(c: &Channel, r: &Value) {
    assert!(c.select(&serde_json::to_vec(r).unwrap()).is_err())
}
#[test]
fn separate_complete_channels() {
    let a = stable();
    let b = rc();
    let client = Http::new(None).unwrap();
    rejects(&a, &release(&b));
    rejects(&b, &release(&a));
    for c in [a, b] {
        let mut r = release(&c);
        r["assets"][0].as_object_mut().unwrap().remove("digest");
        let builds = c.select(&serde_json::to_vec(&r).unwrap()).unwrap();
        assert_eq!(builds.len(), 2);
        for b in builds {
            let pin = &c.images()[&b.iso_name];
            assert_eq!(client.expected_hash(&b, None).unwrap(), pin.sha256);
            assert!(client.expected_hash(&b, Some(&"f".repeat(64))).is_err());
            assert_eq!(b.pieces.len(), pin.parts.len());
            assert_eq!(
                b.pieces[0].digest.as_ref().unwrap(),
                &format!("sha256:{}", pin.parts[0])
            );
            assert_eq!(b.offline, b.iso_name.contains("-offline-"));
        }
    }
}

#[test]
fn beta5_validates_the_same_pinned_images_before_and_after_promotion() {
    const VERSION5: &str = "1.0-beta5";
    let c = Channel::from_manifest(VERSION5, STABLE.replace(VERSION, VERSION5).as_bytes()).unwrap();
    let mut r = release(&c);
    assert_eq!(c.tag(), "v1.0-beta5");
    assert_eq!(c.select(&serde_json::to_vec(&r).unwrap()).unwrap().len(), 2);
    for other in [stable(), rc()] {
        rejects(&c, &release(&other));
        rejects(&other, &r);
    }
    for pre in [true, false] {
        r["prerelease"] = json!(pre);
        assert_eq!(c.select(&serde_json::to_vec(&r).unwrap()).unwrap().len(), 2);
        let mut bad = r.clone();
        bad["draft"] = json!(true);
        rejects(&c, &bad);
        let mut bad = r.clone();
        bad["assets"][0]["digest"] = json!("sha256:00");
        rejects(&c, &bad);
        let mut bad = r.clone();
        bad["tag_name"] = json!("v1.0-beta6");
        rejects(&c, &bad);
    }
    r["prerelease"] = Value::Null;
    rejects(&c, &r);
}

#[test]
fn old_dual_base_uses_ubuntu_sidecars() {
    let c = Channel::from_manifest("1.0-beta.4.6", PREVIEW.as_bytes()).unwrap();
    let builds = c
        .select(&serde_json::to_vec(&release(&c)).unwrap())
        .unwrap();
    let u = builds.iter().find(|b| b.base == "ubuntu").unwrap();
    assert_eq!(builds.len(), 3);
    assert!(
        u.offline
            && u.pieces[0]
                .browser_download_url
                .contains(".iso.ubuntu.part1-of-")
    );
    assert!(u.pieces[0].name.ends_with(".iso.part1"));
}

#[test]
fn malformed_or_wrong_release_is_not_a_fallback_request() {
    for c in [stable(), rc()] {
        for field in ["draft", "prerelease", "tag_name", "assets"] {
            let mut r = release(&c);
            r.as_object_mut().unwrap().remove(field);
            rejects(&c, &r);
        }
        let mut r = release(&c);
        r["prerelease"] = json!(!r["prerelease"].as_bool().unwrap());
        rejects(&c, &r);
        let mut r = release(&c);
        r["draft"] = json!(true);
        rejects(&c, &r);
        for (k, v) in [
            ("size", json!(0)),
            ("state", json!("new")),
            ("digest", json!("sha256:00")),
            ("browser_download_url", json!("https://example.test/other")),
            ("name", json!("other.iso.part1")),
        ] {
            let mut r = release(&c);
            r["assets"][0][k] = v;
            rejects(&c, &r);
        }
        let mut r = release(&c);
        let assets = r["assets"].as_array_mut().unwrap();
        let dup = assets[0].clone();
        assets.push(dup);
        rejects(&c, &r);
        let mut r = release(&c);
        r["assets"].as_array_mut().unwrap().remove(0);
        rejects(&c, &r);
    }
}
#[test]
fn invalid_manifests_are_rejected() {
    for raw in [
        STABLE.replace("2346663936", "5476227072"),
        STABLE.replace("2346663936", "0"),
        STABLE.replace("2346663936", "234"),
        STABLE.replacen('{', "{\"tag\":\"duplicate\",", 1),
        STABLE.replace("32768,", "99999999999,"),
        STABLE.replace("x86_64", "i686"),
        STABLE.replace("sha256", "digest"),
    ] {
        assert!(Channel::from_manifest(VERSION, raw.as_bytes()).is_err());
    }
    assert!(Channel::from_manifest(RC, STABLE.as_bytes()).is_err());
    assert!(Channel::from_manifest(VERSION, PREVIEW.as_bytes()).is_err());
}

#[test]
#[ignore = "reads the two published 4.7 editions, no image download"]
fn published_47() {
    let c = stable();
    let results = c.find(&Http::new(None).unwrap()).unwrap();
    assert_eq!(results.len(), 2);
    for b in results {
        let pin = &c.images()[&b.iso_name];
        assert_eq!(b.size, pin.length);
        assert_eq!(b.pieces.len(), pin.parts.len());
        println!("{} {} {}", b.iso_name, b.size, b.pieces.len());
    }
}
