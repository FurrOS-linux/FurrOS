use std::{fs, process::Command};

#[test]
fn same_output_as_portable_migrator() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pacman.conf");
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tools/migration/legacy-mirrors.sh"
    );
    let geo = "Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch";
    for input in [
        format!("[core]\n{geo}\n[extra]\n{geo}\n[multilib]\n{geo}\n[furros]\n{geo}"),
        format!("# note\n [core] # note\n #Server=example\n\t{geo} # a\n[core-testing]\n{geo}"),
        format!("[extra]\n{geo}\nInclude=custom\n[multilib]\n{geo}\n CacheServer=local\n"),
        format!("[extra]\n{geo}\n[extra]\n{geo}\n[multilib]\n{geo}\n[custom]\n{geo}"),
        format!("[core]\n{geo}\n{geo}\n[multilib]\n{geo}/\n[extra]\n{geo}"),
        format!("[core]\r\n{geo}\r\n[extra]\r\nServer = example\r\n{geo}\r\n"),
        format!("[core]\n[extra]\nInclude = local\n# ignored\n[custom]\n{geo}"),
        format!("[extra]\n{}\n", geo.replace(" = ", "=\t")),
    ] {
        fs::write(&path, input.as_bytes()).unwrap();
        let legacy = Command::new("bash")
            .arg(script)
            .arg("print")
            .env("arch_config", &path)
            .output()
            .unwrap();
        let native = Command::new(env!("CARGO_BIN_EXE_repair_mirrors"))
            .arg("print")
            .stdin(fs::File::open(&path).unwrap())
            .output()
            .unwrap();
        assert!(legacy.status.success(), "{:?}", legacy.stderr);
        assert!(native.status.success(), "{:?}", native.stderr);
        assert_eq!(native.stdout, legacy.stdout, "{input}");
        assert_eq!(fs::read(&path).unwrap(), input.as_bytes());
    }
}

#[test]
#[ignore = "requires bubblewrap and unprivileged user namespaces"]
fn complete_upgrade_in_isolated_root() {
    let status = Command::new("bash")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/transition.sh"))
        .arg(env!("CARGO_BIN_EXE_update_journal"))
        .arg(env!("CARGO_BIN_EXE_repair_mirrors"))
        .status()
        .unwrap();
    assert!(status.success());
}
