//! Exact responses from published release paths or an isolated local staging server.
use crate::{command_text, fetch, strict_json};
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{fs, process::Command};
use tempfile::NamedTempFile;

pub mod images;
pub mod packages;
#[cfg(test)]
mod tests;

pub struct Endpoint(String);
impl Endpoint {
    pub fn project(host: &str) -> Result<Self> {
        ensure!(fetch::HOSTS.contains(&host), "Unknown project mirror");
        Ok(Self(format!("https://{host}")))
    }
    pub fn local(port: u16) -> Result<Self> {
        ensure!(port != 0, "Invalid staging port");
        Ok(Self(format!("http://127.0.0.1:{port}")))
    }
}

fn check_curl(output: &str, protocol: &str) -> Result<()> {
    // Older versions cannot stop responses without Content-Length at the requested limit.
    let mut fields = output.split_whitespace();
    ensure!(fields.next() == Some("curl"), "Unrecognized curl version");
    let version = fields.next().context("Missing curl version")?;
    let mut parts = version.split('.');
    let major = parts.next().context("Missing curl major")?.parse::<u32>()?;
    let minor = parts.next().context("Missing curl minor")?.parse::<u32>()?;
    ensure!((major, minor) >= (8, 4), "curl 8.4 or newer is required");
    ensure!(
        output
            .lines()
            .filter_map(|s| s.strip_prefix("Protocols:"))
            .any(|list| list.split_whitespace().any(|p| p == protocol)),
        "curl does not support {protocol}"
    );
    Ok(())
}
pub(crate) fn require_curl(protocol: &str) -> Result<()> {
    let output = command_text(
        Command::new("curl")
            .env("LC_ALL", "C")
            .args(["-q", "--version"]),
    )?;
    check_curl(&output, protocol)
}

fn utc(format: &str) -> Result<String> {
    Ok(
        command_text(Command::new("date").env("LC_ALL", "C").args(["-u", format]))?
            .trim()
            .to_owned(),
    )
}
enum Request {
    File { conditional: bool },
    Sample { offset: u64 },
}

struct Response {
    body: NamedTempFile,
    status: u16,
    headers: Value,
    oversized: bool,
}
impl Response {
    fn header(&self, name: &str) -> Result<Option<&str>> {
        let Some(value) = self.headers.get(name) else {
            return Ok(None);
        };
        let values = value.as_array().context("Malformed response header")?;
        ensure!(values.len() == 1, "Repeated {name} field");
        Ok(Some(
            values[0].as_str().context("Malformed response field")?,
        ))
    }
}
fn read(endpoint: &Endpoint, path: &str, request: Request) -> Result<Response> {
    let mut curl = Command::new("curl");
    let body = NamedTempFile::new()?;
    // Do not follow redirects, so an unavailable mirror cannot pass via a fallback.
    let protocol = if endpoint.0.starts_with("https://") {
        "=https"
    } else {
        "=http"
    };
    curl.args([
        "-q",
        "--silent",
        "--show-error",
        "--globoff",
        "--proto",
        protocol,
        "--noproxy",
        "*",
        "--connect-timeout",
        "12",
        "--header",
        "Accept-Encoding: identity",
        "--write-out",
        "%{response_code}\n%{header_json}",
        "--output",
    ])
    .arg(body.path());
    let limit = match request {
        Request::File { conditional } => {
            curl.args([
                "--user-agent",
                "FurrOS-Mirror-Check/4.7",
                "--max-time",
                "300",
                "--speed-limit",
                "1",
                "--speed-time",
                "30",
            ]);
            if conditional {
                let now = utc("+%a, %d %b %Y %H:%M:%S GMT")?;
                curl.arg("--header")
                    .arg(format!("If-Modified-Since: {now}"));
            }
            if path.ends_with(".deb") || path.ends_with(".pkg.tar.zst") {
                fetch::LIMIT
            } else {
                32 << 20
            }
        }
        Request::Sample { offset } => {
            let last = offset
                .checked_add(crate::media::SAMPLE - 1)
                .context("Invalid range")?;
            curl.args([
                "--user-agent",
                "furros-downloader/1.0",
                "--max-time",
                "35",
                "--range",
                &format!("{offset}-{last}"),
            ]);
            crate::media::SAMPLE
        }
    };
    let reply = curl
        .arg("--max-filesize")
        .arg(limit.to_string())
        .arg("--")
        .arg(format!("{}{path}", endpoint.0))
        .output()
        .context("Run curl")?;
    let oversized = reply.status.code() == Some(63);
    if !reply.status.success() && !oversized {
        bail!(
            "Download failed: {}",
            String::from_utf8_lossy(&reply.stderr).trim()
        );
    }
    let split = reply
        .stdout
        .iter()
        .position(|b| *b == b'\n')
        .context("Missing HTTP status")?;
    let status = std::str::from_utf8(&reply.stdout[..split])?.parse()?;
    let headers = strict_json::object(&reply.stdout[split + 1..])?;
    let res = Response {
        status,
        headers,
        body,
        oversized,
    };
    ensure!(
        res.header("content-encoding")?
            .unwrap_or("identity")
            .eq_ignore_ascii_case("identity"),
        "Unexpected content encoding"
    );
    ensure!(
        fs::metadata(res.body.path())?.len() <= limit,
        "File exceeds the size limit"
    );
    Ok(res)
}
