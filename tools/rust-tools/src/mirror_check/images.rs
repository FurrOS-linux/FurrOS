//! Publish the sampled ISO status page. Full verification remains the downloader's job.
use super::{read, utc, Endpoint, Request};
use crate::{
    arch, checkout, digest,
    fetch::HOSTS,
    inputs,
    media::{self, SAMPLE},
};
use anyhow::{ensure, Context, Result};
use std::{
    io::Write,
    path::{Path, PathBuf},
    thread,
};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum State {
    Ok,
    Bad,
    Mismatch,
    Full,
}
impl State {
    fn text(self) -> (&'static str, &'static str) {
        match self {
            Self::Ok => ("ok", "Проверка пройдена"),
            Self::Full => ("full", "Только целиком"),
            Self::Bad => ("bad", "Ошибка"),
            Self::Mismatch => ("mismatch", "Содержимое отличается"),
        }
    }
}

struct Iso {
    label: String,
    name: String,
    size: u64,
    samples: Vec<(u64, String)>,
}
pub fn default_manifest() -> PathBuf {
    checkout().join(format!("tools/images-{}.json", arch::BETA))
}

fn inventory(path: &Path) -> Result<Vec<Iso>> {
    let data = inputs::read_manifest(path)?;
    let v = arch::BETA;
    ensure!(
        data["tag"] == format!("v{v}") && data.as_object().is_some_and(|o| o.len() == 3),
        "Expected exactly the two images for {v}"
    );
    let mut list = Vec::new();
    for (name, edition) in media::image_names(v)
        .into_iter()
        .zip(["Arch Lite", "Arch Offline"])
    {
        let size = data[&name]["length"].as_u64().context("Missing ISO size")?;
        let ranges = data[&name]["samples"]
            .as_array()
            .context("Missing samples")?;
        ensure!(
            size >= media::MIN_LENGTH && ranges.len() == 3,
            "Invalid image metadata for {name}"
        );
        let mut next = 0;
        let mut samples = Vec::new();
        for row in ranges {
            ensure!(
                row.as_array().is_some_and(|v| v.len() == 2),
                "Invalid sample for {name}"
            );
            let start = row[0].as_u64().context("Missing sample offset")?;
            ensure!(
                (next..=size - SAMPLE).contains(&start),
                "Overlapping or invalid sample for {name}"
            );
            next = start + SAMPLE;
            samples.push((start, arch::sha(&row[1])?.to_owned()));
        }
        let label = format!("Beta 5 · {edition}");
        list.push(Iso {
            label,
            name,
            size,
            samples,
        });
    }
    Ok(list)
}

pub(super) fn sample(
    endpoint: &Endpoint,
    path: &str,
    size: u64,
    offset: u64,
    sha: &str,
) -> Result<State> {
    let reply = read(endpoint, path, Request::Sample { offset })?;
    if reply.status == 200 && reply.header("content-length")? == Some(size.to_string().as_str()) {
        return Ok(State::Full);
    }
    let expected = format!("bytes {offset}-{}/{size}", offset + SAMPLE - 1);
    if reply.status != 206
        || reply.oversized
        || reply.header("content-range")? != Some(expected.as_str())
        || reply.body.as_file().metadata()?.len() != SAMPLE
    {
        return Ok(State::Bad);
    }
    Ok(if digest(reply.body.path())? == sha {
        State::Ok
    } else {
        State::Mismatch
    })
}

fn check(iso: &Iso, endpoint: &Endpoint) -> State {
    let path = format!("/downloads/releases/v{}/{}", arch::BETA, iso.name);
    for (offset, sha) in &iso.samples {
        let state = sample(endpoint, &path, iso.size, *offset, sha).unwrap_or(State::Bad);
        if state != State::Ok {
            return state;
        }
    }
    State::Ok
}

fn publish(dir: &Path, images: &[Iso], entries: &[State]) -> Result<()> {
    let mut rows = String::new();
    let (batches, extra) = entries.as_chunks::<{ HOSTS.len() }>();
    ensure!(
        extra.is_empty() && batches.len() == images.len(),
        "Missing ISO mirror results"
    );
    for (iso, results) in images.iter().zip(batches) {
        rows.push_str(&format!("<tr><th>{}</th>", iso.label));
        for (host, value) in HOSTS.into_iter().zip(results) {
            let (class, text) = value.text();
            if *value != State::Ok {
                println!("{host} {} {class}", iso.label)
            }
            rows.push_str(&format!("<td class=\"{class}\">{text}</td>"));
        }
        rows.push_str("</tr>");
    }
    let header = HOSTS.map(|host| format!("<th>{host}</th>")).concat();
    let time = utc();
    let date = time.format("%d.%m.%Y %H:%M").to_string();
    let millis = u64::try_from(time.timestamp_millis())?;
    let html = include_str!("status.html")
        .replace("{{utc}}", &date)
        .replace("{{epoch}}", &millis.to_string())
        .replace("{{header}}", &header)
        .replace("{{rows}}", &rows);
    let mut out = NamedTempFile::new_in(dir)?;
    out.write_all(html.as_bytes())?;
    #[cfg(unix)]
    {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};
        out.as_file()
            .set_permissions(Permissions::from_mode(0o644))?;
    }
    out.as_file().sync_all()?;
    out.persist(dir.join("index.html"))?;
    Ok(())
}

pub fn update(dir: &Path, manifest: &Path) -> Result<()> {
    let images = inventory(manifest)?;
    ensure!(dir.is_dir(), "Missing status directory");
    super::require_curl("https")?;
    let entries = thread::scope(|scope| {
        let mut jobs = Vec::new();
        for iso in &images {
            for host in HOSTS {
                let endpoint = Endpoint::project(host)?;
                jobs.push(scope.spawn(move || check(iso, &endpoint)));
            }
        }
        jobs.into_iter()
            .map(|j| j.join().ok().context("Mirror task failed"))
            .collect::<Result<Vec<_>>>()
    })?;
    publish(dir, &images, &entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn public_beta_samples_and_all_page_states() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let pair = inventory(&default_manifest()).unwrap();
        assert_eq!(pair.len(), 2);
        let target = dir.join("index.html");
        fs::write(&target, "previous").unwrap();
        use State::*;
        publish(dir, &pair, &[Ok, Full, Mismatch, Bad, Ok, Ok]).unwrap();
        let page = fs::read_to_string(&target).unwrap();
        assert!(page.contains("Beta 5 · Arch Lite"));
        assert!(page.contains("Beta 5 · Arch Offline"));
        assert!(!page.contains(arch::STABLE));
        assert!(!page.contains("{{") && !page.contains("previous"));
        for cls in ["ok", "full", "mismatch", "bad"] {
            assert!(page.contains(&format!("class=\"{cls}\"")))
        }
        let name = pair[0].name.as_str();
        let mut data = inputs::read_manifest(&default_manifest()).unwrap();
        let path = dir.join("changed.json");
        for bad in [
            serde_json::json!(pair[0].size - 50),
            serde_json::json!(pair[0].samples[0].0),
            serde_json::json!(false),
        ] {
            data[name]["samples"][2][0] = bad;
            fs::write(&path, data.to_string()).unwrap();
            assert!(update(dir, &path).is_err());
            assert_eq!(fs::read_to_string(&target).unwrap(), page);
        }
        assert!(inventory(&checkout().join("tools/images-1.0-beta.4.6.json")).is_err());
        assert!(inventory(&checkout().join("tools/images-1.0-beta.4.7.json")).is_err());
    }
}
