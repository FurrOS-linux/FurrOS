use super::*;
use furros_downloader::update::Update;

#[derive(Default)]
pub(super) struct Updates {
    pub job: Option<Thread>,
    offer: Option<Update>,
}

pub(crate) fn enabled(opts: &super::super::Args) -> bool {
    #[cfg(windows)]
    let portable = furros_downloader::update::available();
    #[cfg(not(windows))]
    let portable = false;
    portable
        && !opts.demo
        && !cfg!(feature = "local-offline")
        && opts.repo == furros_downloader::REPO
        && opts.tag.is_none()
        && opts.sha256.is_none()
}

fn discover(stop: &AtomicBool) -> Result<Option<Update>> {
    #[cfg(windows)]
    return furros_downloader::update::check(stop);
    #[cfg(not(windows))]
    {
        let _ = stop;
        bail!("Windows only")
    }
}
fn install(item: &Update, consent: bool) -> Result<Finished> {
    #[cfg(windows)]
    {
        furros_downloader::update::install(item, consent)?;
        Ok(Finished::Message(json!({"event":"upgraded"})))
    }
    #[cfg(not(windows))]
    {
        let _ = (item, consent);
        bail!("Windows only")
    }
}

impl Updates {
    pub fn complete(&mut self, answer: Result<Option<Update>>) -> Value {
        if let Some(thread) = self.job.take() {
            thread.join();
        }
        self.offer = None;
        match answer {
            Err(e) => failure("check_update", &e),
            Ok(offer) => {
                self.offer = offer;
                json!({"event":"updates","version":self.offer.as_ref().map(|u|&u.version)})
            }
        }
    }
    fn take(&mut self, version: &str, confirmed: bool) -> Result<Update> {
        let update = self.offer.take().context("No active update")?;
        ensure!(
            confirmed && self.job.is_none() && update.version == version,
            "Update requires a fresh confirmation"
        );
        Ok(update)
    }
}
impl Controller {
    pub(super) fn check_update(&mut self) -> Result<Value> {
        ensure!(
            enabled(&self.opts) && self.updates.job.is_none(),
            "Update check unavailable"
        );
        self.updates.offer = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let send = self.send.clone();
        let worker = thread::Builder::new()
            .name("check_update".into())
            .spawn(move || {
                let answer = protected(|| discover(&stop));
                let _ = send.send(Event::Updates(answer));
            })?;
        self.updates.job = Some(Thread { cancel, worker });
        Ok(json!({"event":"started","task":"check_update"}))
    }
    pub(super) fn apply_update(&mut self, version: &str, confirmed: bool) -> Result<Value> {
        ensure!(enabled(&self.opts), "Updates disabled");
        let item = self.updates.take(version, confirmed)?;
        self.start("upgrade", move |_, _| install(&item, confirmed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Update {
        Update {
            version: "1.2.3".into(),
            name: "fixture.exe".into(),
            url: String::new(),
            size: 1,
            digest: String::new(),
            combined: true,
        }
    }
    #[test]
    fn only_a_freshly_selected_version_can_be_confirmed_once() {
        let mut state = Updates::default();
        for (version, yes, valid) in [
            ("1.2.4", true, false),
            ("1.2.3", false, false),
            ("1.2.3", true, true),
        ] {
            let event = state.complete(Ok(Some(example())));
            assert_eq!(event, json!({"event":"updates","version":"1.2.3"}));
            assert_eq!(state.take(version, yes).is_ok(), valid);
            assert!(state.take("1.2.3", true).is_err());
        }
        state.complete(Ok(Some(example())));
        state.complete(Ok(None));
        assert!(state.take("1.2.3", true).is_err());
    }
    #[test]
    fn demo_custom_versions_and_custom_sources_never_check_for_updates() {
        use clap::Parser;
        for args in [
            vec!["--demo"],
            vec!["--tag", "v1"],
            vec!["--sha256", "abc"],
            vec!["--repo", "example/fixture"],
        ] {
            let args =
                super::super::super::Args::try_parse_from(std::iter::once("client").chain(args))
                    .unwrap();
            assert!(!enabled(&args));
        }
    }
}
