use super::{Controller, Finished, Image};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};

#[derive(Default, Debug, Eq, PartialEq, Clone, Copy)]
pub(super) enum Access {
    #[default]
    Unavailable,
    Offered,
    Prepared,
    Stopped,
}
impl Access {
    pub(super) fn allowed(self, restart: bool, confirmed: bool) -> bool {
        confirmed
            && matches!(
                (self, restart),
                (Self::Offered, false) | (Self::Prepared, true)
            )
    }
    pub(super) fn finish(&mut self, outcome: &str) -> Value {
        *self = match outcome {
            "ready" if *self == Self::Offered => Self::Prepared,
            "cancelled" => *self,
            "blocked" | "failed" => Self::Offered,
            _ => Self::Stopped,
        };
        json!({"event":"live","state":outcome,"can_restart":*self==Self::Prepared})
    }
}
impl Controller {
    pub(super) fn live_offer(&mut self, image: &Image) {
        if !cfg!(all(windows, feature = "windows-live"))
            || self.opts.demo
            || self.opts.sha256.is_some()
            || self.live_scan.is_some()
            || self.closing
        {
            return;
        }
        let source = image.clone();
        let image = image.clone();
        let send = self.send.clone();
        self.live_scan = std::thread::Builder::new()
            .name("live-options".into())
            .spawn(move || {
                let offered = super::protected(|| offer(&image)).unwrap_or(false);
                let _ = send.send(super::Event::Offer(image, offered));
            })
            .ok();
        if self.live_scan.is_none() {
            let _ = self.send.send(super::Event::Offer(source, false));
        }
    }
    pub(super) fn live_result(&mut self, source: &Image, offered: bool) -> Option<Value> {
        if let Some(worker) = self.live_scan.take() {
            let _ = worker.join();
        }
        if self.closing || self.guide.written {
            return None;
        }
        let active = self.image.clone()?;
        if *source != active {
            self.live_offer(&active);
            return None;
        }
        if self.access != Access::Unavailable {
            return None;
        }
        if !offered {
            return Some(json!({"event":"live_unavailable"}));
        }
        self.access = Access::Offered;
        Some(json!({"event":"live_offer"}))
    }
    pub(super) fn live(&mut self, restart: bool, confirmed: bool, lang: String) -> Result<Value> {
        ensure!(
            cfg!(all(windows, feature = "windows-live")) && !self.opts.demo && !self.guide.written,
            "USB-free installation is unavailable"
        );
        ensure!(
            matches!(lang.as_str(), "ru" | "en" | "es" | "de" | "pl"),
            "Invalid language"
        );
        ensure!(
            self.access.allowed(restart, confirmed),
            "Live confirmation required"
        );
        let image = self.image.clone().context("No verified Live image")?;
        self.devices.clear();
        self.start("live", move |tx, _| {
            let result = launch(restart, lang, image, tx).unwrap_or(if restart {
                "uncertain"
            } else {
                "failed"
            });
            Ok(Finished::Live(result))
        })
    }
}

#[cfg(all(windows, feature = "windows-live"))]
fn offer(image: &Image) -> Result<bool> {
    furros_downloader::live::offer(&image.path, image.size, &image.digest)
}
#[cfg(all(windows, feature = "windows-live"))]
fn launch(
    restart: bool,
    lang: String,
    image: Image,
    tx: &super::Sender<super::Event>,
) -> Result<&'static str> {
    use furros_downloader::live::{launch, Action};
    launch(
        if restart {
            Action::Restart
        } else {
            Action::Prepare
        },
        lang,
        image.path,
        image.size,
        image.digest,
        |stage, done, total| {
            let _ = tx.send(super::Event::Info(json!({
                "event": "live_progress", "stage": stage, "done": done, "total": total
            })));
        },
    )
}
#[cfg(not(all(windows, feature = "windows-live")))]
fn offer(_: &Image) -> Result<bool> {
    Ok(false)
}
#[cfg(not(all(windows, feature = "windows-live")))]
fn launch(_: bool, _: String, _: Image, _: &super::Sender<super::Event>) -> Result<&'static str> {
    anyhow::bail!("Windows Live is not bundled")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prepare_and_restart_are_separate_consent_steps() {
        let mut state = Access::default();
        for restart in [false, true] {
            assert!(!state.allowed(restart, true));
        }
        state = Access::Offered;
        assert!(state.allowed(false, true));
        assert!(!state.allowed(false, false) && !state.allowed(true, true));
        state.finish("cancelled");
        assert_eq!(state, Access::Offered);
        state.finish("ready");
        assert!(!state.allowed(false, true) && !state.allowed(true, false));
        assert!(state.allowed(true, true));
        state.finish("cancelled");
        assert_eq!(state, Access::Prepared);
        for outcome in ["recovery", "uncertain", "restarting", "backup", "unknown"] {
            let mut s = state;
            s.finish(outcome);
            assert!(!s.allowed(true, true) && !s.allowed(false, true));
        }
        state.finish("blocked");
        assert!(!state.allowed(true, true));
    }
}
