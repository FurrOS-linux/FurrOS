//! Migration decisions, signed index checks and the standalone Linux transition.
#[cfg(target_os = "linux")]
pub mod channel47;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

pub type Result<T> = std::result::Result<T, String>;
pub type Fields = BTreeMap<String, String>;
pub type Packages = BTreeMap<String, String>;
pub type Index = BTreeMap<String, Fields>;
pub const TARGET_46: &str = "1.0-beta.4.6";
pub const TARGET_47: &str = "1.0-beta.4.7";
pub const SIGNER: &str = "5F0751FABFB70AB57362FFB4B72F620D0762C85A";
pub const LEGACY_SHA256: &str = "6b01a99124e4f13fdcc7a733e145407b589ab690cc6d7ba79fca24278a124dd8";
pub const HOSTS: [&str; 3] = ["furros.xyz", "furros.ru", "furros.online"];
pub const RELEASES: &str = "https://github.com/FurrOS-linux/FurrOS/releases/download";
pub const SPLIT_FLOOR: &str = "1.0.r202612260000-1";
pub const SPLIT_PACKAGES: [&str; 12] = [
    "furros-academy",
    "furros-branding",
    "furros-control-center",
    "furros-core",
    "furros-desktop",
    "furros-drivers",
    "furros-keyring",
    "furros-mirrorlist",
    "furros-report",
    "furros-staya",
    "furros-update",
    "furros-wallpapers",
];
pub const BASE_PACKAGES: [&str; 7] = [
    "furros-academy",
    "furros-branding",
    "furros-drivers",
    "furros-keyring",
    "furros-mirrorlist",
    "furros-staya",
    "furros-wallpapers",
];

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Stage {
    Legacy,
    R4,
    Arch,
    Ubuntu,
    Done,
    Current,
}
impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::R4 => "r4",
            Self::Arch => "arch",
            Self::Ubuntu => "ubuntu",
            Self::Done => "done",
            Self::Current => "current",
        }
    }
}

fn require(condition: bool, message: impl Into<String>) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

pub fn release(text: &str) -> Fields {
    text.lines()
        .filter_map(|line| {
            line.split_once('=')
                .map(|(key, value)| (key.to_owned(), value.trim_matches(['"', '\'']).to_owned()))
        })
        .collect()
}
fn get<'a>(fields: &'a Fields, key: &str) -> &'a str {
    fields.get(key).map_or("", String::as_str)
}
fn decimal(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn old_beta_version(version: &str) -> bool {
    let Some(s) = version.strip_prefix("1.0-beta.") else {
        return false;
    };
    let parts: Vec<_> = s.split('.').collect();
    if !parts.iter().all(|v| decimal(v)) {
        return false;
    }
    match parts[0] {
        "1" | "2" | "3" => true,
        "4" => parts.len() == 1 || matches!(parts[1], "0" | "1" | "2"),
        _ => false,
    }
}

/// Pure equivalent of migrate_all.stage(), plus early package ownership evidence supplied
/// by the caller, rather than guesses based on version labels alone.
pub fn stage_46(text: &str, journal: bool, complete: bool, retry: bool) -> Result<Stage> {
    let f = release(text);
    let id = get(&f, "ID");
    let version = get(&f, "VERSION_ID");
    let bases: Vec<_> = get(&f, "ID_LIKE").split_whitespace().collect();
    if journal && !complete && id == "arch" {
        return Ok(Stage::Legacy);
    }
    require(id == "furros", "Нужна установленная FurrOS.")?;
    if bases.contains(&"ubuntu") {
        require(
            !bases.contains(&"arch")
                && version == "26.04"
                && get(&f, "VERSION_CODENAME") == "resolute",
            "Неподдерживаемая основа Ubuntu. Настройки не изменены.",
        )?;
        return Ok(if get(&f, "FURROS_VERSION") == TARGET_46 && !retry {
            Stage::Done
        } else {
            Stage::Ubuntu
        });
    }
    require(
        bases.is_empty() || bases.contains(&"arch"),
        "Не удалось определить основу FurrOS.",
    )?;
    if version == TARGET_46 {
        return Ok(if retry { Stage::Arch } else { Stage::Done });
    }
    if matches!(version, "1.0-beta.4.3.2.1" | "1.0-beta.4.5") {
        return Ok(Stage::Arch);
    }
    if version == "1.0-beta.4.3.2" || version == "1.0-beta.4.3" && (!journal || complete) {
        return Ok(Stage::R4);
    }
    if version == "1.0" && get(&f, "BUILD_ID") == "rolling"
        || old_beta_version(version)
        || version == "1.0-beta.4.3" && journal && !complete
    {
        return Ok(Stage::Legacy);
    }
    Err("Неподдерживаемая версия FurrOS. Откат не выполняется.".into())
}

pub fn stage_47(
    text: &str,
    interrupted: bool,
    complete: bool,
    early_native: bool,
) -> Result<Stage> {
    let f = release(text);
    let bases: Vec<_> = get(&f, "ID_LIKE").split_whitespace().collect();
    require(
        !bases.contains(&"ubuntu")
            && (bases.is_empty() || bases.contains(&"arch") || get(&f, "ID") == "arch"),
        "Этот выпуск предназначен только для FurrOS Arch.",
    )?;
    if get(&f, "ID") == "furros" && get(&f, "VERSION_ID") == TARGET_47 && bases.contains(&"arch") {
        return Ok(Stage::Current);
    }
    let stage = stage_46(text, interrupted, complete, false)?;
    if matches!(stage, Stage::Arch | Stage::Done)
        || matches!(stage, Stage::Legacy | Stage::R4) && (!interrupted || complete) && early_native
    {
        return Ok(Stage::Arch);
    }
    require(
        stage == Stage::Legacy,
        "Не подтверждены владельцы системных файлов. Сначала проверьте pacman -Dk.",
    )?;
    Ok(Stage::Legacy)
}

pub fn check_boot_guard(boot_id: &str, guards: &[(bool, Option<&str>)]) -> Result<()> {
    require(
        !boot_id.trim().is_empty()
            && !guards.iter().any(|(symlink, value)| {
                *symlink || value.is_some_and(|v| v.trim() == boot_id.trim())
            }),
        "Сначала перезагрузитесь, затем повторите ту же команду.",
    )
}

pub fn check_not_snapshot(cmdline: &str) -> Result<()> {
    require(!cmdline.split_whitespace().any(|s| s == "systemd.volatile=overlay"),
        "Временный снимок. Сохраните файлы отдельно и выберите обычный пункт FurrOS в меню загрузки.")
}

pub fn local_packages(output: &str) -> Packages {
    output
        .lines()
        .filter(|row| row.starts_with("furros-") || row.starts_with("nvidia-580xx-utils "))
        .filter_map(|row| {
            row.split_once(' ')
                .map(|(name, version)| (name.into(), version.into()))
        })
        .collect()
}

#[path = "../../../../src/signed_status.rs"]
mod signed_status;

pub fn validate_signer(status: &str, signer: &str) -> Result<()> {
    require(
        signed_status::signed_by(status, signer),
        "Подпись репозитория не соответствует ключу FurrOS.",
    )
}

pub fn validate_preview_tag(tag: &str) -> Result<()> {
    let n = tag.strip_prefix("v1.0-beta.4.6-rc").unwrap_or("");
    require(
        decimal(n) && n.len() <= 4 && !n.starts_with('0'),
        "Неверный тег канала 4.6.",
    )
}

pub fn urls(base: &str, version: &str, preview: &str) -> Result<Vec<String>> {
    let suffix = if base == "ubuntu" {
        "apt/amd64"
    } else {
        "x86_64"
    };
    let mut result: Vec<_> = HOSTS
        .iter()
        .map(|h| format!("https://{h}/repo/{version}/{suffix}"))
        .collect();
    if version == "1.0-beta.4.5" {
        result.push(format!("{RELEASES}/v{version}"));
    }
    if version == TARGET_46 {
        validate_preview_tag(preview)?;
        result.push(format!("{RELEASES}/{preview}"));
    }
    Ok(result)
}
pub fn urls_47() -> Vec<String> {
    HOSTS
        .iter()
        .map(|h| format!("https://{h}/repo/{TARGET_47}/x86_64"))
        .chain(std::iter::once(format!("{RELEASES}/v{TARGET_47}")))
        .collect()
}
pub fn source_bytes(base: &str, servers: &[String]) -> Vec<u8> {
    servers
        .iter()
        .map(|url| {
            if base == "ubuntu" {
                format!("{url}/\n")
            } else {
                format!("Server = {url}\n")
            }
        })
        .collect::<String>()
        .into_bytes()
}
pub fn stock_early_lists() -> Vec<Vec<String>> {
    let mut out = vec![];
    for version in ["1.0-beta.4.2", "1.0-beta.4.3", "1.0-beta.4.3.2"] {
        out.push(
            ["xyz", "online", "ru"]
                .iter()
                .map(|h| format!("https://furros.{h}/repo/{version}/x86_64"))
                .collect(),
        );
        if version != "1.0-beta.4.3.2" {
            out.push(
                std::iter::once(format!("{RELEASES}/v{version}"))
                    .chain(
                        ["ru", "xyz", "online"]
                            .iter()
                            .map(|h| format!("https://furros.{h}/repo/{version}/x86_64")),
                    )
                    .collect(),
            );
        }
    }
    out
}
pub fn validate_arch(raw: &[u8], servers: &[String], policy: &[&str], preview: &str) -> Result<()> {
    require(
        [
            "PackageRequired",
            "PackageTrustedOnly",
            "DatabaseRequired",
            "DatabaseTrustedOnly",
        ]
        .iter()
        .all(|p| policy.contains(p)),
        "Нужны обязательные доверенные подписи пакетов и базы FurrOS.",
    )?;
    if stock_early_lists()
        .iter()
        .any(|s| s == servers && source_bytes("arch", s) == raw)
    {
        return Ok(());
    }
    let mut allowed: BTreeSet<_> = HOSTS
        .iter()
        .map(|h| format!("https://{h}/repo/x86_64"))
        .collect();
    for version in ["1.0-beta.4.3.2.1", "1.0-beta.4.5", TARGET_46] {
        allowed.extend(urls("arch", version, preview)?);
    }
    let text = std::str::from_utf8(raw).map_err(|e| e.to_string())?;
    let actual: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let expected: Vec<_> = servers.iter().map(|s| format!("Server = {s}")).collect();
    let known = servers
        == ["https://github.com/alexmoondev/FurrOS/releases/download/x86_64-beta.4.2-test"]
        || (!servers.is_empty() && servers.iter().all(|s| allowed.contains(s)));
    require(
        known && actual == expected,
        "Нестандартные источники FurrOS. Список зеркал оставлен без изменений.",
    )?;
    let target = urls("arch", TARGET_46, preview)?;
    require(
        !servers.iter().any(|s| target.contains(s)) || servers.iter().all(|s| target.contains(s)),
        "В одном списке смешаны разные версии FurrOS. Проверьте конфигурацию pacman.",
    )
}

/// Parse pacman database descriptions, rejecting duplicate fields/packages.
pub fn index_descriptions(listing: &str) -> Result<Index> {
    let mut result = Index::new();
    let mut entry = String::new();
    fn finish(entry: &str, result: &mut Index) -> Result<()> {
        if entry.trim().is_empty() {
            return Ok(());
        }
        let mut fields = Fields::new();
        for section in entry.trim().split("\n\n") {
            let (key, value) = section
                .split_once('\n')
                .ok_or("Invalid Arch index field.")?;
            require(!fields.contains_key(key), "Invalid Arch index field.")?;
            fields.insert(key.into(), value.into());
        }
        let name = fields
            .get("%NAME%")
            .filter(|x| !x.is_empty())
            .ok_or("Missing or repeated Arch package name.")?
            .clone();
        require(
            !result.contains_key(&name),
            "Missing or repeated Arch package name.",
        )?;
        result.insert(name, fields);
        Ok(())
    }
    for line in listing.split_inclusive('\n') {
        if line.trim_end_matches('\n') == "%FILENAME%" && !entry.trim().is_empty() {
            finish(&entry, &mut result)?;
            entry.clear();
        }
        entry.push_str(line);
    }
    finish(&entry, &mut result)?;
    Ok(result)
}
fn version_valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.as_bytes()[0].is_ascii_digit()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+_:~-".contains(&b))
}
fn digest_valid(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// The comparison callback must implement native Arch vercmp; it is not lexical comparison.
pub fn require_split<'a>(
    index: &'a Index,
    assets: Option<&BTreeSet<String>>,
    mut compare: impl FnMut(&str, &str) -> Result<Ordering>,
) -> Result<&'a Fields> {
    let missing: Vec<_> = SPLIT_PACKAGES
        .iter()
        .filter(|n| !index.contains_key(**n))
        .copied()
        .collect();
    require(
        missing.is_empty(),
        format!("Incomplete Arch repository. Missing {}", missing.join(", ")),
    )?;
    for name in SPLIT_PACKAGES {
        let fields = &index[name];
        let version = get(fields, "%VERSION%");
        let arch = get(fields, "%ARCH%");
        let filename = get(fields, "%FILENAME%");
        require(
            matches!(arch, "any" | "x86_64")
                && version_valid(version)
                && filename
                    == format!(
                        "{name}-{}-{arch}.pkg.tar.zst",
                        version.rsplit(':').next().unwrap_or("")
                    )
                && digest_valid(get(fields, "%SHA256SUM%"))
                && compare(version, SPLIT_FLOOR)? != Ordering::Less
                && assets
                    .is_none_or(|s| s.contains(filename) && s.contains(&format!("{filename}.sig"))),
            format!("Invalid split package or signature metadata for {name}"),
        )?;
    }
    Ok(&index["furros-core"])
}
pub fn validate_planned_package_versions(
    index: &Index,
    packages: &Packages,
    mut compare: impl FnMut(&str, &str) -> Result<Ordering>,
) -> Result<()> {
    for name in SPLIT_PACKAGES {
        if let Some(installed) = packages.get(name) {
            let v = get(index.get(name).ok_or("Missing package")?, "%VERSION%");
            require(
                compare(v, installed)? != Ordering::Less,
                format!("Версия {name} на зеркале старее установленной."),
            )?;
        }
    }
    Ok(())
}
pub type Transaction = BTreeMap<String, (String, String)>;
pub fn parse_transaction(text: &str, allowed: &BTreeSet<String>) -> Result<Transaction> {
    fn valid(s: &str, extra: &[u8], lower: bool) -> bool {
        !s.is_empty()
            && s.bytes().all(|b| {
                (if lower {
                    b.is_ascii_lowercase() || b.is_ascii_digit()
                } else {
                    b.is_ascii_alphanumeric()
                }) || extra.contains(&b)
            })
    }
    let mut plan = Transaction::new();
    for line in text.lines().filter(|s| !s.trim().is_empty()) {
        let invalid = "Pacman returned an unexpected or duplicate planned package.";
        let (repository, rest) = line.split_once('/').ok_or(invalid)?;
        let (package, version) = rest.split_once(' ').ok_or(invalid)?;
        require(
            valid(repository, b"_-", true)
                && valid(package, b"@+_.-", false)
                && valid(version, b"+_.:-", false)
                && allowed.contains(repository)
                && !plan.contains_key(package),
            invalid,
        )?;
        plan.insert(package.into(), (repository.into(), version.into()));
    }
    require(
        !plan.is_empty(),
        "Pacman did not return the expected package plan.",
    )?;
    Ok(plan)
}
pub fn should_restore_sources(
    before_pkg: &Packages,
    after_pkg: &Packages,
    before_version: &str,
    after_version: Option<&str>,
) -> bool {
    !before_pkg.is_empty() && before_pkg == after_pkg && after_version == Some(before_version)
}

pub mod repository;
pub mod source_file;
