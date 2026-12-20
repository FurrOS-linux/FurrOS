//! Rank HTTPS servers, preserve fallbacks, and probe archives before consuming
//! disk space when the Live system lacks room for the full download.
use crate::{
    bootstrap::{capture, Scratch},
    Result, Value,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
pub const LIST: &str = "/etc/pacman.d/mirrorlist";
fn server(line: &str) -> Option<&str> {
    let (key, value) = line.split_once('=')?;
    if key.trim() != "Server" {
        return None;
    }
    let url = value.split('#').next()?.trim();
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    if host.is_empty()
        || host.contains(['@', '$'])
        || !path.contains("$repo")
        || url.contains('?')
        || url.contains(char::is_whitespace)
    {
        return None;
    }
    Some(url)
}
fn probe(template: &str) -> Option<Duration> {
    let url = format!(
        "{}/extra.db",
        template
            .trim_end_matches('/')
            .replace("$repo", "extra")
            .replace("$arch", "x86_64")
    );
    let start = Instant::now();
    let result = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--location",
            "--max-redirs",
            "2",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "2",
            "--max-time",
            "4",
            "--range",
            "0-65535",
            "--max-filesize",
            "65536",
            "--output",
            "/dev/null",
            "--write-out",
            "%{http_code} %{size_download}",
            "--",
            &url,
        ])
        .output()
        .ok()?;
    (result.status.success() && result.stdout == b"206 65536").then(|| start.elapsed())
}
fn replace(path: &Path, before: &str, after: &str) -> Result<()> {
    if before == after {
        return Ok(());
    }
    let dir = Scratch::new(path.parent().ok_or("missing mirror directory")?)?;
    let tmp = dir.0.join("mirrorlist");
    let perms = path
        .metadata()
        .map_err(|_| "missing mirrorlist")?
        .permissions();
    fs::write(&tmp, after)
        .and_then(|_| fs::set_permissions(&tmp, perms))
        .map_err(|_| "cannot stage mirrorlist")?;
    if fs::read_to_string(path).as_deref().ok() != Some(before) {
        return Err("mirrorlist changed concurrently");
    }
    fs::rename(tmp, path).map_err(|_| "cannot update mirrorlist")
}
fn promote(text: &str, fast: &[&str]) -> String {
    let mut result = String::new();
    for url in fast {
        result += &format!("Server = {url}\n")
    }
    for line in text.lines() {
        if !server(line).is_some_and(|s| fast.contains(&s)) {
            result += line;
            result.push('\n')
        }
    }
    result
}
const BATCH: usize = 16;

// Keep the first configured servers, then sample across the list. Mirror lists
// often group entries by country. Do not select only the first country.
fn probe_order(text: &str) -> Vec<&str> {
    let mut seen = BTreeSet::new();
    let urls: Vec<_> = text
        .lines()
        .filter_map(server)
        .filter(|url| seen.insert(*url))
        .collect();
    if urls.len() <= BATCH {
        return urls;
    }
    let (preferred, rest) = urls.split_at(4);
    let stride = rest.len().div_ceil(BATCH - preferred.len());
    preferred
        .iter()
        .chain((0..stride).flat_map(|offset| rest.iter().skip(offset).step_by(stride)))
        .copied()
        .collect()
}

fn enough(done: usize, responses: &[(Duration, &str)]) -> bool {
    done >= 2 * BATCH
        && responses.len() >= 8
        && (done >= 4 * BATCH
            || responses
                .iter()
                .filter(|(delay, _)| *delay <= Duration::from_secs(1))
                .count()
                >= 2)
}

pub fn rank(path: &Path, progress: impl FnMut(usize, usize)) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Err("Linux required");
    }
    let path = path.canonicalize().map_err(|_| "missing mirrorlist")?;
    let text = fs::read_to_string(&path).map_err(|_| "cannot read mirrorlist")?;
    let urls = probe_order(&text);
    let mut progress = progress;
    let mut times = vec![];
    let mut done = 0;
    for chunk in urls.chunks(BATCH) {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = chunk
                .iter()
                .map(|&url| (url, scope.spawn(move || probe(url))))
                .collect();
            for (url, job) in jobs {
                if let Ok(Some(time)) = job.join() {
                    times.push((time, url))
                }
            }
        });
        done += chunk.len();
        progress(done, urls.len());
        // Pacman retains every untested fallback, and the low-RAM installer
        // still checks each requested archive before changing partitions.
        if enough(done, &times) {
            break;
        }
    }
    if times.is_empty() {
        return Err("Arch mirrors unavailable. Connect via Wi-Fi or Ethernet and retry.");
    }
    times.sort_unstable();
    let fast: Vec<_> = times.iter().map(|(_, url)| *url).collect();
    replace(&path, &text, &promote(&text, &fast))
}
fn valid_response(code: &str, length: &str, kind: &str, size: u64) -> bool {
    code == "200"
        && !kind.to_ascii_lowercase().starts_with("text/html")
        && (length.is_empty() || length.parse::<u64>() == Ok(size))
}
pub fn available(files: &Value, report: &mut impl Write) -> Result<()> {
    let mut pending = BTreeMap::new();
    let mut servers = BTreeMap::new();
    for (name, row) in files.as_object().ok_or("invalid mirror plan")? {
        let repo = row[0].as_str().ok_or("invalid repo")?;
        let size = row[1].as_u64().ok_or("invalid archive size")?;
        if !servers.contains_key(repo) {
            let text = capture("/usr/bin/pacman-conf", &["--repo", repo, "Server"])?;
            let list: Vec<_> = text
                .lines()
                .filter(|s| s.starts_with("https://"))
                .map(str::to_owned)
                .collect();
            servers.insert(repo, list);
        }
        pending.insert(name.as_str(), (repo, size));
    }
    let total = pending.len();
    let deadline = Instant::now() + Duration::from_secs(180);
    for n in 0..servers.values().map(Vec::len).max().unwrap_or(0) {
        if pending.is_empty() {
            return Ok(());
        }
        let items: Vec<_> = pending
            .iter()
            .filter_map(|(&name, &(repo, size))| {
                let base = servers[repo].get(n)?.trim_end_matches('/');
                let escaped = name
                    .replace('+', "%2B")
                    .replace(':', "%3A")
                    .replace('@', "%40");
                Some((name, format!("{base}/{escaped}"), size))
            })
            .collect();
        for batch in items.chunks(96) {
            let timeout = deadline
                .saturating_duration_since(Instant::now())
                .as_secs()
                .min(55);
            if timeout == 0 {
                return Err("mirror availability check timed out");
            }
            let mut cmd = Command::new("/usr/bin/timeout");
            cmd.arg(format!("{timeout}s")).args([
                "/usr/bin/curl",
                "-q",
                "--silent",
                "--parallel",
                "--parallel-max",
                "16",
                "--head",
                "--location",
                "--max-redirs",
                "2",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "3",
                "--max-time",
                "8",
                "--write-out",
                "%{urlnum} %{http_code} %header{content-length} %{content_type}\n",
            ]);
            for (_, url, _) in batch {
                cmd.args(["--output", "/dev/null", "--url", url]);
            }
            let output = cmd.output().map_err(|_| "cannot check package mirrors")?;
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let fields: Vec<_> = line.splitn(4, ' ').collect();
                if let [index, status, length, kind] = fields[..] {
                    if let Some((name, _, size)) =
                        index.parse::<usize>().ok().and_then(|i| batch.get(i))
                    {
                        if valid_response(status, length, kind, *size) {
                            pending.remove(name);
                        }
                    }
                }
            }
            let done = total - pending.len();
            let _ = writeln!(
                report,
                "@@P {:.1} Arch Linux · {done}/{total}",
                10. + 25. * done as f64 / total as f64
            );
        }
    }
    if !pending.is_empty() {
        return Err("cannot verify availability of all packages before partitioning");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_spans_the_list_and_preserves_every_fallback() {
        for size in [0, 1, 16, 17, 32, 35, 91, 425] {
            let mut list = (0..size)
                .map(|id| format!("Server = https://m{id}/$repo\n"))
                .collect::<String>();
            if size > 1 {
                list += "Server = https://m1/$repo\n";
            }
            let urls = probe_order(&list);
            assert_eq!(urls.len(), size);
            let known: BTreeSet<_> = list.lines().filter_map(server).collect();
            assert_eq!(urls.iter().copied().collect::<BTreeSet<_>>(), known);
            if size > 16 {
                assert_eq!(urls[1], "https://m1/$repo");
                let fast = &urls[..8];
                let updated = promote(&list, fast);
                assert_eq!(
                    updated.lines().filter_map(server).collect::<BTreeSet<_>>(),
                    known
                );
            }
            if size == 425 {
                assert!(urls[..16].contains(&"https://m400/$repo"));
            }
        }
    }
    #[test]
    fn slow_or_unreachable_servers_extend_the_search() {
        let fast = vec![(Duration::from_millis(220), "ok"); 8];
        let slow = vec![(Duration::from_millis(1800), "busy"); 8];
        assert!(!enough(16, &fast));
        assert!(enough(32, &fast));
        assert!(!enough(32, &slow));
        assert!(enough(64, &slow));
        assert!(!enough(128, &fast[..7]));
        assert!(!enough(128, &[]));
    }
    #[test]
    fn stable_fallbacks() {
        let text = "# comment\nServer = https://slow/$repo\nServer = https://fast/$repo # 2\n";
        assert_eq!(
            promote(text, &["https://fast/$repo"]),
            "Server = https://fast/$repo\n# comment\nServer = https://slow/$repo\n"
        );
        for bad in [
            "Server = http://example/$repo",
            "Server = https://x@y/$repo",
            "Server = https://x/path",
            "Server = https://x/$repo?a",
        ] {
            assert_eq!(server(bad), None)
        }
    }
    #[test]
    fn reject_error_page() {
        assert!(!valid_response(
            "200",
            "123",
            "text/html; charset=utf-8",
            123
        ));
        assert!(!valid_response(
            "200",
            "124",
            "application/octet-stream",
            123
        ));
        assert!(!valid_response("404", "", "", 123));
        assert!(valid_response(
            "200",
            "123",
            "application/octet-stream",
            123
        ));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn no_mirror_stops_without_changing_configuration() {
    let tmp = Scratch::new(Path::new("/tmp")).unwrap();
    let file = tmp.0.join("mirrorlist");
    let text = "# no active servers\n";
    fs::write(&file, text).unwrap();
    assert!(rank(&file, |_, _| panic!()).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), text);
}
