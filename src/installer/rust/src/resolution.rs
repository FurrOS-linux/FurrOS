//! Resolve the local ISO profile against a fresh pacman database, never the
//! running Live system. Optional downloads are separate from this transaction.
use crate::{
    bootstrap::{capture, config, Scratch, OFFLINE},
    json, keep_windows, packages, signed, strings, transaction, Result, Value,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
};

fn groups(available: &str, membership: &str, targets: &[&str]) -> Result<Value> {
    let names: BTreeSet<_> = available.lines().collect();
    let mut groups: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for row in membership.lines() {
        let mut fields = row.split_whitespace();
        if let (Some(key), Some(pkg), None) = (fields.next(), fields.next(), fields.next()) {
            if names.contains(pkg) && targets.contains(&key) {
                groups.entry(key).or_default().insert(pkg);
            }
        }
    }
    for name in targets {
        if !names.contains(name) && !groups.contains_key(name) {
            eprintln!("Missing package: {name}");
            return Err("required package unavailable");
        }
    }
    Ok(json!(groups))
}

pub fn templates(root: &Path, de: &str) -> Result<()> {
    if let Some(files) = crate::preflight::CATALOG["tiling_configs"][de].as_array() {
        for file in files {
            let path = root
                .join(de)
                .join(".config")
                .join(file.as_str().ok_or("invalid desktop template")?);
            if !path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                return Err("missing desktop template");
            }
        }
    }
    Ok(())
}
pub fn online(
    p: &mut Value,
    hw: &Value,
    snapshot: &super::network::Snapshot,
    ask: &mut super::extras::Questions,
    report: &mut impl Write,
) -> Result<crate::bootstrap::Base> {
    let de = p["desktop"].as_str().ok_or("missing desktop")?;
    templates(Path::new("/usr/share/furros/skel"), de)?;
    let available = snapshot.pacman(&["-Slq"], &[])?;
    let members = snapshot.pacman(&["-Sgg"], &[])?;
    let check = |ids: &[&str]| -> Result<()> {
        let selected = packages::selected(
            &json!({"plan":p,"bundles":ids,"gpu":hw["packages"],"bios":!Path::new("/sys/firmware/efi").is_dir()}),
        )?;
        let names = strings(&selected)?;
        groups(&available, &members, &names)?;
        snapshot.pacman(&["-Sp", "--print-format", "%n", "--noconfirm"], &names)?;
        Ok(())
    };
    let bundles = resolve_bundles(p, ask, report, check)?;
    p["apps"] = json!(bundles);
    let selection = packages::selected(
        &json!({"plan":p,"bundles":bundles,"gpu":hw["packages"],"bios":!Path::new("/sys/firmware/efi").is_dir()}),
    )?;
    let mut targets = strings(&selection)?;
    let groups = groups(&available, &members, &targets)?;
    let trust = signed::Trust::new()?;
    let dkms = crate::drivers::needs_headers(hw, false);
    let deps = trust.install_dependencies(
        Path::new(signed::REPO),
        keep_windows::detect()?.is_none(),
        dkms,
    )?;
    for name in strings(&deps)? {
        if !targets.contains(&name) {
            targets.push(name)
        }
    }
    let mut player = None;
    let mut extra = Vec::new();
    if let Some(name) = crate::wallpaper::player(p) {
        let check = (|| {
            let dependencies = trust.dependencies(&[name])?;
            let mut merged = targets.clone();
            for item in strings(&dependencies)? {
                if !merged.contains(&item) {
                    merged.push(item);
                    extra.push(item.to_owned())
                }
            }
            snapshot.pacman(&["-Sp", "--print-format", "%n", "--noconfirm"], &merged)?;
            Ok::<_, &'static str>(())
        })();
        if let Err(e) = check {
            ask.skip(report, name, e)?
        } else {
            player = Some(name);
            targets.extend(extra.iter().map(String::as_str));
        }
    }
    let mut base = crate::bootstrap::Base::from_selection(
        &json!({"targets":targets,"groups":groups,"multilib":snapshot.multilib}),
    )?;
    snapshot.pacman(&["-Sp", "--print-format", "%n", "--noconfirm"], &targets)?;
    base.player = player;
    Ok(base)
}
pub fn offline(
    p: &Value,
    hw: &Value,
    report: &mut impl Write,
    drivers: &mut crate::drivers::Drivers,
    ask: &mut crate::extras::Questions,
) -> Result<Value> {
    if p["desktop"] != "xfce" || p["offline"] != true {
        return Err("invalid offline profile");
    }
    let _ = writeln!(
        report,
        "@@P 4.0 {}",
        if p["ui_lang"] == "en" {
            "Checking ISO package selection"
        } else {
            "Проверяю пакеты ISO"
        }
    );
    let work = Scratch::new(Path::new("/tmp"))?;
    let conf = work.0.join("pacman-local.conf");
    fs::write(&conf, config(OFFLINE, OFFLINE, false)?)
        .map_err(|_| "cannot write local package configuration")?;
    let base = [
        "--config",
        conf.to_str().ok_or("invalid path")?,
        "--dbpath",
        work.0.to_str().ok_or("invalid path")?,
    ];
    let pacman = |args: &[&str]| capture("/usr/bin/pacman", &[&base[..], args].concat());
    pacman(&["-Sy", "--noconfirm"])?;
    let selection = packages::selected(
        &json!({"plan":p,"bundles":[],"bios":!Path::new("/sys/firmware/efi").is_dir()}),
    )?;
    let mut targets = strings(&selection)?;
    let available = pacman(&["-Slq"])?;
    let members = pacman(&["-Sgg"])?;
    let groups = groups(&available, &members, &targets)?;
    let deps = signed::Trust::new()?.install_dependencies(
        Path::new(signed::REPO),
        keep_windows::detect()?.is_none(),
        crate::drivers::needs_headers(hw, true),
    )?;
    for name in strings(&deps)? {
        if !targets.contains(&name) {
            targets.push(name)
        }
    }
    transaction::package_args(&json!({"config":conf,"packages":targets}))?;
    pacman(
        &[
            &["-Sp", "--print-format", "%n", "--noconfirm"][..],
            &targets,
        ]
        .concat(),
    )?;
    let mut selection = json!({"targets":targets,"groups":groups,"multilib":false});
    {
        let mut base = crate::bootstrap::Base::from_selection(&selection)?;
        *drivers = crate::drivers::Drivers::prepare(
            p,
            hw,
            &mut base,
            false,
            |names| {
                pacman(
                    &[
                        &["-Sp", "--print-format", "%n %P", "--noconfirm"][..],
                        names,
                    ]
                    .concat(),
                )
            },
            ask,
            report,
        )?;
        selection["targets"] = base.targets;
    }
    Ok(selection)
}
#[test]
fn expand_available_packages_only() {
    let items = groups(
        "linux\nfoo\nbar\n",
        "desk foo\ndesk baz\ndesk bar\nother bar\n",
        &["linux", "desk"],
    )
    .unwrap();
    assert_eq!(items, json!({"desk":["bar","foo"]}));
    assert!(groups("linux", "desk missing", &["desk"]).is_err());
}

fn resolve_bundles(
    p: &Value,
    ask: &mut super::extras::Questions,
    report: &mut impl Write,
    mut check: impl FnMut(&[&str]) -> Result<()>,
) -> Result<Vec<&'static str>> {
    check(&[])?;
    let mut bundles = Vec::new();
    for row in super::extras::selected(p, "apps")? {
        let id = row["id"].as_str().ok_or("missing application id")?;
        bundles.push(id);
        if let Err(e) = check(&bundles) {
            ask.skip(report, id, e)?;
            bundles.pop();
        }
    }
    Ok(bundles)
}
#[test]
fn resolve_selected_apps_together_before_partition() {
    let mut ask = super::extras::Questions {
        interactive: false,
        input: &mut std::io::empty(),
    };
    let p = json!({"apps":["office","chat"]});
    let mut calls = Vec::new();
    let result = resolve_bundles(&p, &mut ask, &mut Vec::new(), |ids| {
        calls.push(json!(ids));
        if ids.len() > 1 {
            Err("conflict")
        } else {
            Ok(())
        }
    })
    .unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(result.len(), 1);
    assert_eq!(calls[1], json!(result));
    assert_eq!(calls[2].as_array().unwrap().len(), 2);
    assert!(resolve_bundles(&p, &mut ask, &mut Vec::new(), |_| Err("base missing")).is_err());
}
