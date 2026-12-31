use super::*;
use reqwest::{blocking::Client, header::ACCEPT, redirect::Policy as Redirect};
use std::time::Duration;
use url::Url;

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        )
}

struct Windows(Client);
impl Windows {
    fn connect() -> Result<Self> {
        Ok(Self(
            Client::builder()
                .user_agent(concat!("furros-downloader/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(20))
                .redirect(Redirect::custom(|a| {
                    if !allowed(a.url())
                        || !a.previous().iter().all(allowed)
                        || a.previous().len() >= 10
                    {
                        a.error("Unexpected update redirect")
                    } else {
                        a.follow()
                    }
                }))
                .build()?,
        ))
    }
}
impl Desktop for Windows {
    fn inspect(&self, path: &Path) -> Result<Metadata> {
        let bytes = crate::windows::query_for_image(
            include_str!("signature.ps1"),
            30,
            128 * 1024,
            Some(path),
        )
        .context("Windows could not verify the downloader signature")?;
        Ok(serde_json::from_slice(&bytes)?)
    }
    fn page(&self, number: usize) -> Result<Box<dyn Read>> {
        let url =
            format!("https://api.github.com/repos/{REPO}/releases?per_page=100&page={number}");
        Ok(Box::new(
            self.0
                .get(url)
                .header(ACCEPT, "application/vnd.github+json")
                .send()?
                .error_for_status()?,
        ))
    }
    fn fetch(&self, update: &Update) -> Result<Box<dyn Read>> {
        let response = self
            .0
            .get(&update.url)
            .header(ACCEPT, "application/octet-stream")
            .timeout(Duration::from_secs(900))
            .send()?
            .error_for_status()?;
        ensure!(
            response.status() == reqwest::StatusCode::OK,
            "Unexpected download status"
        );
        if let Some(size) = response.content_length() {
            ensure!(size == update.size, "Unexpected update length");
        }
        Ok(Box::new(response))
    }
    fn launch(&self, path: &Path) -> Result<()> {
        std::process::Command::new(path)
            .current_dir(path.parent().context("Missing application directory")?)
            .spawn()?;
        Ok(())
    }
}

fn settings() -> Policy<'static> {
    Policy {
        combined: cfg!(feature = "bundled"),
        publisher: option_env!("FURROS_DL_PUBLISHER_SHA256"),
    }
}
pub fn available() -> bool {
    let policy = settings();
    cfg!(feature = "portable-updates")
        && (!policy.combined
            || (include_str!("../../../../../../VERSION").trim() == "1.0-beta.4.7"
                && policy
                    .publisher
                    .is_some_and(|s| validate_hash(s).is_ok_and(|hash| hash == s))))
}
pub fn check(stop: &AtomicBool) -> Result<Option<Update>> {
    ensure!(available(), "Updates unavailable in this build");
    lookup(
        &Windows::connect()?,
        &std::env::current_exe()?.canonicalize()?,
        settings(),
        stop,
    )
}
pub fn install(update: &Update, confirmed: bool) -> Result<()> {
    ensure!(available() && confirmed, "Updates not authorized");
    publish(
        &Windows::connect()?,
        &std::env::current_exe()?.canonicalize()?,
        settings(),
        update,
        confirmed,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricts_download_redirects_and_does_not_redirect_the_api() {
        for value in [
            "https://github.com/x",
            "https://release-assets.githubusercontent.com/test",
            "https://objects.githubusercontent.com/y",
        ] {
            assert!(allowed(&Url::parse(value).unwrap()));
        }
        for value in [
            "http://github.com/a",
            "https://test@github.com",
            "https://api.github.com/",
            "https://example.net/",
            "https://github.com:8001/",
        ] {
            assert!(!allowed(&Url::parse(value).unwrap()));
        }
    }
    #[test]
    fn a_preview_cannot_request_a_stable_update() {
        if cfg!(feature = "bundled") && include_str!("../../../../../../VERSION").trim() != "1.0-beta.4.7" {
            assert!(!available());
        }
    }
}
