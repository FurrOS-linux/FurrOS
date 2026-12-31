//! Individual assets and ranges of a complete ISO share one byte coordinate
//! system per request. Never append a full response to existing bytes.
use crate::{
    channel::{filename, github_root, mirror_root, Distribution, MIRRORS},
    status, Build, Http, PROMOTED_TAG,
};
use anyhow::{anyhow, ensure, Context, Result};
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, RANGE};
use std::io::Read;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub(crate) struct Source {
    pub host: &'static str,
    pub url: String,
    pub start: u64,
    pub size: u64,
}

pub(crate) struct Reply {
    pub code: u16,
    pub range: Option<String>,
    pub length: Option<u64>,
    pub body: Box<dyn Read>,
}
pub(crate) trait Fetch: Sync {
    fn open(&self, url: &str, first: u64, last: u64, timeout: Duration) -> Result<Reply>;
    fn sum(&self, url: &str) -> Result<String>;
    fn address(&self, a: &crate::Asset) -> String {
        a.browser_download_url.clone()
    }
    fn public(&self) -> bool {
        true
    }
    fn pause(&self, attempt: u32) -> Duration {
        Duration::from_secs(u64::from((5 * attempt).min(30)))
    }
}

impl Fetch for Http {
    fn address(&self, a: &crate::Asset) -> String {
        self.asset_url(a).to_owned()
    }
    fn public(&self) -> bool {
        self.token.is_none()
    }
    fn sum(&self, url: &str) -> Result<String> {
        self.checksum(url, Duration::from_secs(4))
    }
    fn open(&self, url: &str, first: u64, last: u64, timeout: Duration) -> Result<Reply> {
        let response = self
            .request(url, "application/octet-stream")?
            .header(ACCEPT_ENCODING, "identity")
            .header(RANGE, format!("bytes={first}-{last}"))
            .timeout(timeout)
            .send()?
            .error_for_status()?;
        Ok(Reply {
            code: response.status().as_u16(),
            range: response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned),
            length: response.content_length(),
            body: Box::new(response),
        })
    }
}

/// A returned offset of zero on a resumed request explicitly instructs the
/// writer to truncate. Only an entire standalone object can be restarted.
pub(crate) fn checked(
    reply: &Reply,
    first: u64,
    last: u64,
    total: u64,
    whole_file: bool,
) -> Result<u64> {
    ensure!(first <= last && last < total, "Invalid ISO byte range");
    let offset = if reply.code == 206 {
        let expected = format!("bytes {first}-{last}/{total}");
        ensure!(
            reply.range.as_deref() == Some(&expected),
            "Incorrect Content-Range"
        );
        first
    } else {
        ensure!(
            reply.code == 200 && whole_file && last + 1 == total && reply.range.is_none(),
            "Server did not return the requested range"
        );
        0
    };
    ensure!(
        reply.length.is_none_or(|n| n == last - offset + 1),
        "Incorrect response length"
    );
    Ok(offset)
}

#[derive(Clone, Debug)]
pub(crate) struct Mirror {
    pub host: &'static str,
    pub url: String,
    pub by_part: bool,
    pub elapsed: Duration,
}

fn sample(fetch: &dyn Fetch, url: &str, length: u64) -> Result<()> {
    let n = 32u64.min(length.saturating_sub(1));
    ensure!(n != 0, "Empty range probe");
    let mut reply = fetch.open(url, 1, n, Duration::from_secs(4))?;
    checked(&reply, 1, n, length, false)?;
    reply.body.read_exact(&mut [0u8; 32][..n as usize])?;
    Ok(())
}

pub(crate) fn mirrors(fetch: &dyn Fetch, b: &Build, want: &str) -> Vec<Mirror> {
    if !fetch.public()
        || b.distribution == Distribution::Direct
        || b.tag.is_empty()
        || b.tag == "."
        || b.tag == ".."
        || !b
            .tag
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return vec![];
    }
    let probe = |host: &'static str| -> Result<Mirror> {
        let start = Instant::now();
        let base = mirror_root(host, &b.tag);
        let path = format!("{base}{}", filename(&b.tag, &b.iso_name));
        let parts = b.distribution == Distribution::Parts;
        let qs = if parts {
            format!("?rev={want}")
        } else {
            String::new()
        };
        let checksum = match fetch.sum(&format!("{path}.sha256{qs}")) {
            Err(e) if b.base == "ubuntu" && status(&e) == Some(404) => {
                fetch.sum(&format!("{path}.ubuntu.sha256"))?
            }
            result => result?,
        };
        ensure!(checksum == want, "Mirror checksum differs from release");
        let first = b.pieces.first().context("No ISO parts")?;
        let canonical =
            first.browser_download_url == format!("{}{}", github_root(&b.tag), first.name);
        let mut by_part = false;
        if parts || (b.tag == PROMOTED_TAG && canonical && first.name.ends_with(".part1")) {
            by_part = sample(fetch, &format!("{base}{}{qs}", first.name), first.size).is_ok();
        }
        if !by_part {
            ensure!(!parts, "Mirror does not support ranges");
            sample(fetch, &path, b.size)?;
        }
        Ok(Mirror {
            host,
            url: path,
            by_part,
            elapsed: start.elapsed(),
        })
    };
    std::thread::scope(|ctx| {
        let workers = MIRRORS
            .iter()
            .map(|&h| ctx.spawn(move || probe(h)))
            .collect::<Vec<_>>();
        let mut results: Vec<_> = workers
            .into_iter()
            .filter_map(|j| j.join().ok()?.ok())
            .collect();
        results.sort_by_key(|r| r.elapsed);
        results
    })
}

pub(crate) fn choices(
    fetch: &dyn Fetch,
    b: &Build,
    index: usize,
    want: &str,
    mirrors: &[Mirror],
) -> Result<Vec<Source>> {
    let part = b.pieces.get(index).context("No such ISO part")?;
    let offset = b.pieces[..index]
        .iter()
        .try_fold(0u64, |acc, p| acc.checked_add(p.size))
        .context("Invalid part offset")?;
    let mut sources = vec![Source {
        host: "github",
        url: fetch.address(part),
        start: 0,
        size: part.size,
    }];
    for m in mirrors {
        if m.by_part {
            let (root, _) = m
                .url
                .rsplit_once('/')
                .ok_or_else(|| anyhow!("Invalid mirror path"))?;
            let qs = if b.distribution == Distribution::Parts {
                format!("?rev={want}")
            } else {
                String::new()
            };
            sources.push(Source {
                host: m.host,
                url: format!("{root}/{}{qs}", part.name),
                start: 0,
                size: part.size,
            });
        } else {
            sources.push(Source {
                host: m.host,
                url: m.url.clone(),
                start: offset,
                size: b.size,
            });
        }
    }
    if b.distribution == Distribution::Channel {
        for m in mirrors.iter().filter(|m| m.by_part) {
            sources.push(Source {
                host: m.host,
                url: m.url.clone(),
                start: offset,
                size: b.size,
            });
        }
    }
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reply(code: u16, range: Option<&str>, len: u64) -> Reply {
        Reply {
            code,
            range: range.map(str::to_owned),
            length: Some(len),
            body: Box::new(std::io::empty()),
        }
    }
    #[test]
    fn exact_range_or_an_explicit_restart() {
        assert_eq!(
            checked(&reply(206, Some("bytes 8-11/16"), 4), 8, 11, 16, false).unwrap(),
            8
        );
        assert!(checked(&reply(206, Some("bytes 8-11/16"), 5), 8, 11, 16, false).is_err());
        assert!(checked(&reply(206, Some("bytes 7-10/16"), 4), 8, 11, 16, false).is_err());
        assert!(checked(&reply(206, None, 4), 8, 11, 16, false).is_err());
        assert!(checked(&reply(200, None, 16), 8, 11, 16, false).is_err());
        assert_eq!(checked(&reply(200, None, 16), 8, 15, 16, true).unwrap(), 0);
    }
}

#[test]
#[ignore = "reads published checksums and small ranges of the signed 4.7 media"]
fn public_ranges() {
    use crate::channel::Channel;
    use sha2::{Digest, Sha256};
    let c = Channel::from_manifest(
        "1.0-beta.4.7",
        include_bytes!("../../../../tools/images-1.0-beta.4.7.json"),
    )
    .unwrap();
    let http = Http::new(None).unwrap();
    for build in c.find(&http).unwrap() {
        let pin = &c.images()[&build.iso_name];
        let mut origins = mirrors(&http, &build, &pin.sha256);
        if origins.len() < MIRRORS.len() {
            println!(
                "{} initially available, trying the probes a second time",
                origins.len()
            );
            for entry in mirrors(&http, &build, &pin.sha256) {
                if !origins.iter().any(|m| m.host == entry.host) {
                    origins.push(entry);
                }
            }
        }
        for x in &origins {
            let mut n = 0;
            for (off, hash) in &pin.samples {
                let end = off + 4095;
                let mut reply = http
                    .open(&x.url, *off, end, Duration::from_secs(15))
                    .or_else(|e| {
                        eprintln!("{} sample {off} failed on first attempt ({e})", x.host);
                        http.open(&x.url, *off, end, Duration::from_secs(20))
                    })
                    .unwrap();
                checked(&reply, *off, end, build.size, false).unwrap();
                let mut data = [0u8; 4096];
                reply.body.read_exact(&mut data).unwrap();
                assert_eq!(&format!("{:x}", Sha256::digest(data)), hash);
                n += 1;
            }
            println!(
                "{} {} samples={} part_ranges={}",
                x.host, build.iso_name, n, x.by_part
            );
        }
        assert_eq!(origins.len(), MIRRORS.len());
    }
}
