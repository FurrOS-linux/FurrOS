use super::{protected, Controller, Event};
use anyhow::{ensure, Result};
use furros_downloader::nousb::{assess, view};
use serde_json::{json, Value};
use std::thread;

impl Controller {
    /// Discovery can finish while the dialog is open. Keep this read-only
    /// request independent of the download task and of its cancellation.
    pub(super) fn conditions(&mut self, lang: String, size: Option<u64>) -> Result<Value> {
        ensure!(
            !self.closing && self.probe.is_none(),
            "Compatibility check is already running"
        );
        let demo = self.opts.demo;
        ensure!(
            demo || cfg!(windows),
            "Windows compatibility requires Windows"
        );
        let send = self.send.clone();
        let size = size.filter(|&n| n > 0);
        self.probe = Some(
            thread::Builder::new()
                .name("conditions".into())
                .spawn(move || {
                    let response = protected(|| {
                        let snapshot = if demo {
                            #[cfg(debug_assertions)]
                            {
                                if size.is_none() {
                                    json!({"denied":["disk","partitions"], "elevated":false})
                                } else {
                                    serde_json::from_str(include_str!("../../nousb/example.json"))?
                                }
                            }
                            #[cfg(not(debug_assertions))]
                            {
                                Value::Null
                            }
                        } else {
                            furros_downloader::nousb::inventory()
                        };
                        Ok(view::dialog(assess(&snapshot, size), &lang))
                    });
                    let _ = send.send(Event::Conditions(
                        response.unwrap_or_else(|_| json!({"event":"conditions"})),
                    ));
                })?,
        );
        Ok(json!({"event":"started","task":"conditions"}))
    }
}
