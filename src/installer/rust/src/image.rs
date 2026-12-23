//! Build-time checks use the same catalog, signed repository and package
//! verification as the Live installation. No target disks are opened.
use crate::{
    bootstrap::Base, json, packages, preflight::CATALOG, resolution, signed, strings, Result, Value,
};
use std::collections::BTreeSet;
use std::path::Path;

fn offline(repo: Option<&Path>) -> Result<Value> {
    let choice = packages::selected(
        &json!({"plan":{"desktop":"xfce","offline":true,"encrypt":true},"bundles":[],"bios":true}),
    )?;
    let mut list: BTreeSet<_> = strings(&choice)?.into_iter().collect();
    for method in CATALOG["inputs"]
        .as_object()
        .ok_or("missing input methods")?
        .values()
    {
        list.extend(strings(&method["fonts"])?);
        list.extend(strings(&method["fcitx5"])?);
        list.extend(["fcitx5", "fcitx5-configtool", "fcitx5-gtk", "fcitx5-qt"]);
    }
    let deps;
    if let Some(repo) = repo {
        let mut names = vec![];
        if !signed::entries(repo, "furrboot", true)?.is_empty() {
            names.push("furrboot");
        }
        let drivers = ["nvidia-580xx-dkms", "nvidia-580xx-utils"];
        for driver in drivers {
            if !signed::entries(repo, driver, true)?.is_empty() {
                names.extend(drivers);
                list.insert("linux-headers");
                break;
            }
        }
        let trust = signed::Trust::at(repo)?;
        trust.verify(&repo.join("furros.db"))?;
        deps = trust.dependencies_at(repo, &names)?;
        list.extend(strings(&deps)?);
    }
    Ok(json!(list))
}
fn output(list: &Value) -> Result<()> {
    crate::transaction::package_args(&json!({"config":"/tmp/pacman-local.conf","packages":list}))?;
    println!("{}", strings(list)?.join("\n"));
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let (mode, paths) = args.split_first().ok_or("missing command")?;
    match (mode.as_str(), paths) {
        ("--verify-repository", [root]) => {
            let repo = Path::new(root);
            let trust = signed::Trust::at(repo)?;
            trust.verify(&repo.join("furros.files"))?;
            trust.install_dependencies(repo, true)?;
            Ok(())
        }
        ("--verify-desktop-templates", [root]) => {
            for de in CATALOG["tiling_configs"]
                .as_object()
                .ok_or("missing templates")?
                .keys()
            {
                resolution::templates(Path::new(root), de)?;
            }
            Ok(())
        }
        ("--list-packages", [path]) => {
            let plan: Value =
                serde_json::from_slice(&std::fs::read(path).map_err(|_| "missing package plan")?)
                    .map_err(|_| "invalid package plan")?;
            output(&packages::selected(
                &json!({"plan":plan,"bundles":plan.get("apps").cloned().unwrap_or(json!([])),"gpu":["mesa"],"bios":true}),
            )?)
        }
        ("--list-offline-packages", [repo]) | ("--verify-offline-packages", [_, repo]) => {
            let dir = Path::new(repo);
            let packages = offline(Some(dir))?;
            if paths.len() == 1 {
                return output(&packages);
            }
            let mut base =
                Base::from_selection(&json!({"targets":packages,"groups":{},"multilib":false}))?;
            base.prefetch_at(&paths[0], true, &mut std::io::stderr())
        }
        _ => Err("invalid build arguments"),
    }
}
#[test]
fn offline_image_covers_all_input_methods() {
    let result = offline(None).unwrap();
    let names = strings(&result).unwrap();
    for n in ["limine", "linux", "cryptsetup", "fcitx5", "firefox"] {
        assert!(names.contains(&n));
    }
    for method in CATALOG["inputs"].as_object().unwrap().values() {
        for n in ["fonts", "fcitx5"] {
            for p in strings(&method[n]).unwrap() {
                assert!(names.contains(&p));
            }
        }
    }
}
#[test]
fn templates_present() {
    run(&[
        "--verify-desktop-templates".into(),
        std::env::var("FURROS_TEST_SKEL").unwrap_or_else(|_| {
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../profile/airootfs/usr/share/furros/skel"
            )
            .into()
        }),
    ])
    .unwrap()
}
