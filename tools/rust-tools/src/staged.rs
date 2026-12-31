//! Validate package manifests and prepare file-ownership plans.
use crate::{arch::REQUIRED, regular};
use anyhow::{bail, Context, Result};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
const GENERATED: [&str; 2] = ["furros-keyring", "furros-mirrorlist"];
const META: &str = "furros-desktop";

const FILE_LIST: &str = "usr/share/furros/files.list";
const REPO_INPUTS: [&str; 3] = ["usr/share/furros/pkgs", "usr/share/furros/repo", FILE_LIST];
#[derive(Clone, Debug)]
pub struct Package {
    pub pkgver: String,
    pub pkgrel: u64,
    description: String,
    dependencies: Vec<String>,
    paths: Vec<String>,
}
fn relative_path(s: &str) -> Result<()> {
    if s.is_empty()
        || s.starts_with('/')
        || s.contains('\\')
        || s.chars().any(|c| (c as u32) < 32)
        || s.split('/').any(|p| ["", ".", ".."].contains(&p))
    {
        bail!("Invalid staged package path {s:?}")
    };
    Ok(())
}
fn strings(v: &Value) -> Result<Vec<String>> {
    v.as_array()
        .context("Expected array")?
        .iter()
        .map(|x| Ok(x.as_str().context("Expected string")?.to_owned()))
        .collect()
}
pub fn manifests(folder: &Path) -> Result<BTreeMap<String, Package>> {
    let mut result = BTreeMap::new();
    let name_re = Regex::new(r"^furros-[a-z0-9][a-z0-9-]*$")?;
    let ver_re = Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._+]*$")?;
    let dep_re = Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._+:-]*(?:[<>=]+[a-zA-Z0-9._+:-]+)?$")?;
    for p in fs::read_dir(folder)? {
        let p = p?.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        };
        let name = p
            .file_stem()
            .context("missing manifest name")?
            .to_string_lossy()
            .to_string();
        let metadata: Value = serde_json::from_slice(&fs::read(&p)?)?;
        let o = metadata.as_object().context("invalid manifest object")?;
        if !name_re.is_match(&name)
            || o.len() != 5
            || !["pkgver", "pkgrel", "description", "dependencies", "paths"]
                .iter()
                .all(|k| o.contains_key(*k))
        {
            bail!("Invalid staged package manifest {}", p.display())
        };
        let version = metadata["pkgver"].as_str().context("invalid pkgver")?;
        let release = metadata["pkgrel"].as_u64().context("invalid pkgrel")?;
        if !ver_re.is_match(version) || release < 1 {
            bail!("Invalid pkgver or pkgrel in {}", p.display())
        };
        let description = metadata["description"]
            .as_str()
            .context("invalid description")?;
        if description.is_empty() || description.chars().any(|c| (c as u32) < 32) {
            bail!("Invalid description")
        };
        let dependencies = strings(&metadata["dependencies"])?;
        if dependencies.iter().any(|d| !dep_re.is_match(d)) {
            bail!("Invalid dependencies")
        };
        let paths = strings(&metadata["paths"])?;
        for p in &paths {
            relative_path(p)?;
            if p.contains(['?', '[', ']'])
                || (p.contains('*') && (p.matches('*').count() != 1 || !p.ends_with('*')))
            {
                bail!("Unsupported staged path pattern {p:?}")
            }
        }
        if paths.iter().collect::<BTreeSet<_>>().len() != paths.len()
            || (!paths.is_empty()) == (GENERATED.contains(&name.as_str()) || name == META)
        {
            bail!("Unexpected staged paths")
        };
        result.insert(
            name,
            Package {
                pkgver: version.into(),
                pkgrel: release,
                description: description.into(),
                dependencies,
                paths,
            },
        );
    }
    if !REQUIRED.iter().all(|n| result.contains_key(*n)) {
        bail!("Missing staged package manifests")
    };
    check_dependencies(&result)?;
    Ok(result)
}
fn check_dependencies(defs: &BTreeMap<String, Package>) -> Result<()> {
    fn visit(
        name: &str,
        defs: &BTreeMap<String, Package>,
        checked: &mut BTreeSet<String>,
        visiting: &mut BTreeSet<String>,
    ) -> Result<()> {
        if visiting.contains(name) {
            bail!("Circular staged dependency through {name}")
        };
        if checked.contains(name) {
            return Ok(());
        };
        visiting.insert(name.into());
        for spec in &defs[name].dependencies {
            let dep = spec.split(['<', '>', '=']).next().unwrap();
            if dep.starts_with("furros-") {
                if !defs.contains_key(dep) || dep == META {
                    bail!("Invalid staged dependency {name} -> {dep}")
                };
                visit(dep, defs, checked, visiting)?
            }
        }
        checked.insert(name.into());
        visiting.remove(name);
        Ok(())
    }
    let mut checked = BTreeSet::new();
    let mut visiting = BTreeSet::new();
    visit("furros-update", defs, &mut checked, &mut visiting)?;
    let base: BTreeSet<_> = ["furros-core", "furros-update", GENERATED[0], GENERATED[1]]
        .map(str::to_owned)
        .into_iter()
        .collect();
    if checked != base {
        bail!("The terminal updater must depend only on the FurrOS base packages")
    };
    for name in defs.keys() {
        visit(name, defs, &mut checked, &mut visiting)?
    }
    Ok(())
}
pub(crate) fn owners_for<'a>(
    p: &str,
    defs: &'a BTreeMap<String, Package>,
) -> Vec<(&'a String, &'a String)> {
    let mut owners = vec![];
    for (name, pkg) in defs {
        for selector in &pkg.paths {
            let yes = if let Some(prefix) = selector.strip_suffix('*') {
                p.starts_with(prefix)
            } else {
                p == selector
            };
            if yes {
                owners.push((name, selector))
            }
        }
    }
    owners
}

pub fn split_files(
    root: &Path,
    defs: &BTreeMap<String, Package>,
) -> Result<BTreeMap<String, Vec<String>>> {
    let root = root.canonicalize()?;
    let file_list = root.join(FILE_LIST);
    if !file_list.canonicalize()?.starts_with(&root) {
        bail!("The package file list is outside the staged root")
    };
    let mut allocated: BTreeMap<_, Vec<String>> =
        defs.keys().map(|n| (n.clone(), vec![])).collect();
    let mut seen: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut matches = BTreeSet::new();
    for row in fs::read_to_string(file_list)?.lines() {
        let p = row
            .strip_prefix('/')
            .context("Expected an absolute path in files.list")?;
        relative_path(p)?;
        if seen.contains_key(p) {
            bail!("Duplicate staged package path {p}")
        };
        let rel = Path::new(p);
        if REPO_INPUTS.iter().any(|i| rel.starts_with(i)) {
            bail!("Repository inputs cannot be packaged from files.list: {p}")
        };
        let source = root.join(rel);
        if !source
            .parent()
            .context("No parent")?
            .canonicalize()?
            .starts_with(&root)
        {
            bail!("Staged package path is outside airootfs: {p}")
        };
        if fs::symlink_metadata(source).is_err() {
            bail!("Missing staged package path {p}")
        };
        let owners = owners_for(p, defs);
        if owners.len() > 1 {
            bail!("Multiple staged package rules claim {p}: {owners:?}")
        };
        let owner = owners.first().map(|(n, _)| (*n).clone());
        for (n, s) in owners {
            matches.insert((n.clone(), s.clone()));
        }
        if let Some(n) = &owner {
            allocated.get_mut(n).unwrap().push(p.into())
        };
        seen.insert(p.into(), owner);
    }
    for (p, owner) in &seen {
        for parent in Path::new(p).ancestors().skip(1) {
            if let Some(old) = seen.get(parent.to_str().context("Invalid UTF-8 path")?) {
                bail!(
                    "Overlapping staged paths {} ({:?}) and {p} ({owner:?})",
                    parent.display(),
                    old
                )
            }
        }
    }
    let missing = seen
        .iter()
        .filter(|(_, o)| o.is_none())
        .map(|(p, _)| p.as_str())
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        bail!("Unowned staged paths: {}", missing.join(", "))
    };
    for (n, pkg) in defs {
        for selector in &pkg.paths {
            if !selector.ends_with('*') && !matches.contains(&(n.clone(), selector.clone())) {
                bail!("{n} requires {selector}: files.list must include it")
            }
        }
    }
    if allocated["furros-branding"].is_empty() {
        bail!("The staged input has no furros-branding payload")
    };
    for n in ["furros-control-center", "furros-update"] {
        let name = format!("usr/local/bin/{n}");
        if !allocated[n].contains(&name) {
            bail!("{n} must include {name}")
        };
        let source = root.join(name);
        regular(&source)?;
        let marker = if n == "furros-update" {
            b"--center-system)".as_slice()
        } else {
            b"--center-system".as_slice()
        };
        if !fs::read(source)?.windows(marker.len()).any(|x| x == marker) {
            bail!("Incompatible {n}: expected --center-system support")
        }
    }
    Ok(allocated)
}
fn lines(values: impl IntoIterator<Item = String>) -> String {
    values.into_iter().map(|s| format!("{s}\n")).collect()
}
pub fn prepare(root: &Path, output: &Path, defs: &BTreeMap<String, Package>) -> Result<()> {
    let allocated = split_files(root, defs)?;
    fs::create_dir(output)?;
    fs::write(output.join("packages"), lines(defs.keys().cloned()))?;
    for (n, p) in defs {
        let target = output.join(n);
        fs::create_dir(&target)?;
        fs::write(
            target.join("metadata"),
            lines(
                [
                    p.pkgver.clone(),
                    p.pkgrel.to_string(),
                    p.description.clone(),
                ]
                .into_iter()
                .chain(p.dependencies.iter().cloned()),
            ),
        )?;
        fs::write(target.join("paths"), lines(allocated[n].clone()))?
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkout;
    #[test]
    fn fixtures() {
        let defs = manifests(&checkout().join("packages/staged")).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut list = vec![];
        for pkg in defs.values() {
            for p in &pkg.paths {
                if !p.ends_with('*') {
                    let path = root.join(p);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, p).unwrap();
                    list.push(format!("/{p}"));
                }
            }
        }
        fs::write(
            root.join("usr/local/bin/furros-control-center"),
            "ELF --center-system",
        )
        .unwrap();
        fs::write(root.join("usr/local/bin/furros-update"), "--center-system)").unwrap();
        fs::create_dir_all(root.join("usr/share/wallpapers")).unwrap();
        fs::write(root.join("usr/share/wallpapers/FurrOS_neon"), "fixture").unwrap();
        list.push("/usr/share/wallpapers/FurrOS_neon".into());
        fs::create_dir_all(root.join(FILE_LIST).parent().unwrap()).unwrap();
        fs::write(root.join(FILE_LIST), lines(list.clone())).unwrap();
        assert_eq!(
            split_files(root, &defs)
                .unwrap()
                .values()
                .map(Vec::len)
                .sum::<usize>(),
            list.len()
        );
        list.push("/usr/share/furros/../../../windows".into());
        fs::write(root.join(FILE_LIST), lines(list)).unwrap();
        assert!(split_files(root, &defs).is_err())
    }
}
