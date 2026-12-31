//! Exercise the real process protocol, including the concurrent workers.
//! A child gets its own PATH so that parallel tests never see the fixture.
#![cfg(target_os = "linux")]
use furros_build_tools::{digest, fetch};
use std::{
    env,
    fs::{self, File},
    os::unix::fs::{FileExt, PermissionsExt},
    process::Command,
};

const LEN: u64 = 32 * 1024 * 1024 + 39;

#[test]
fn mirror_protocol() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let input = base.join("input");
    let source = File::create_new(&input).unwrap();
    source.set_len(LEN).unwrap();
    for (offset, marker) in [(0, b'A'), (16 * 1024 * 1024, b'B'), (LEN - 1, b'C')] {
        source.write_all_at(&[marker], offset).unwrap();
    }
    drop(source);
    let hash = digest(&input).unwrap();
    let fake = base.join("curl");
    fs::write(
        &fake,
        r#"#!/usr/bin/bash
set -eu
range=
while (( $# )); do
    case "$1" in
      -o) path=$2; shift ;;
      --range) range=$2; shift ;;
      --) url=$2; break ;;
    esac
    shift
done
printf '%s %s\n' "$url" "$range" >>calls
if [[ -z "$range" ]]; then
    [[ "$CASE" != split ]] || exit 9
    cp input "$path"
    if [[ "$CASE" == failed || "$url" == https://mirror1.test/p ]]; then
        printf '!' >>"$path"
    fi
    exit 0
fi
start=${range%-*}
end=${range#*-}
n=$((end-start+1))
dd if=input of="$path" bs=1M iflag=skip_bytes,count_bytes skip="$start" count="$n" status=none
if [[ "$CASE" == ignored ]]; then
    printf '200'
elif [[ "$CASE" == badheader && "$n" != 1048576 ]]; then
    printf '206 bytes %s-%s/%s' "$start" "$end" 33554472
else
    if [[ "$CASE" == corrupt || "$CASE" == failed ]]; then
        printf 'X' | dd of="$path" conv=notrunc status=none
    fi
    printf '206 bytes %s-%s/%s' "$start" "$end" 33554471
fi
"#,
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    for case in ["split", "ignored", "badheader", "corrupt", "failed"] {
        let path = base.join(case);
        fs::create_dir(&path).unwrap();
        fs::hard_link(&input, path.join("input")).unwrap();
        let paths = env::join_paths([base, std::path::Path::new("/usr/bin")]).unwrap();
        let run = Command::new(env::current_exe().unwrap())
            .current_dir(&path)
            .env("CASE", case)
            .env("PATH", paths)
            .env("FURROS_TEST_FETCH_HASH", &hash)
            .args(["--exact", "protocol_worker", "--nocapture"])
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let calls = fs::read_to_string(path.join("calls")).unwrap();
        let full = calls.lines().filter(|l| l.ends_with(' ')).count();
        assert_eq!(full, if case == "split" { 0 } else { 2 }, "{case}: {calls}");
        assert_eq!(
            calls.lines().filter(|l| l.ends_with(" 0-1048575")).count(),
            2
        );
        if case == "split" {
            for span in [" 0-16777215", " 16777216-33554431", " 33554432-33554470"] {
                assert_eq!(calls.lines().filter(|l| l.ends_with(span)).count(), 1);
            }
        }
        let dest = path.join("dest");
        if case == "failed" {
            assert!(!dest.exists());
        } else {
            assert_eq!(dest.metadata().unwrap().len(), LEN);
            fs::remove_file(dest).unwrap();
        }
        assert_eq!(
            fs::read_dir(&path).unwrap().count(),
            2,
            "{case} left temporary files"
        );
    }
}

#[test]
fn protocol_worker() {
    let Ok(hash) = env::var("FURROS_TEST_FETCH_HASH") else {
        return;
    };
    let urls = [
        "https://mirror1.test/p".to_owned(),
        "https://mirror2.test/p".to_owned(),
    ];
    let result = fetch::fetch("dest".as_ref(), &urls, Some(LEN), &hash);
    assert_eq!(
        result.is_err(),
        env::var("CASE").as_deref() == Ok("failed"),
        "{result:?}"
    );
}
