use super::{Controller, Finished};
use anyhow::{ensure, Result};
use furros_downloader::boot::{self, power::Action};
use serde_json::{json, Value};

#[derive(Default)]
pub(super) struct Guide {
    pub written: bool,
    pub mode: Option<String>,
    pub retry: Option<Action>,
    pub requested: bool,
}

impl Guide {
    fn allow(&mut self, action: Action, elevated: bool, read: bool, confirmed: bool) -> Result<()> {
        ensure!(
            self.written && read && confirmed,
            "Read and confirm the boot instructions first"
        );
        ensure!(!self.requested, "Power action pending");
        ensure!(
            self.mode
                .as_deref()
                .is_some_and(|mode| action.allowed(mode)),
            "Power option unavailable in this firmware mode"
        );
        let retry = self.retry.take();
        ensure!(
            !elevated || retry == Some(action),
            "Request a normal action first"
        );
        Ok(())
    }
    pub fn complete(&mut self, action: Action, result: &'static str) -> Value {
        self.retry = (result == "permission").then_some(action);
        self.requested = matches!(result, "accepted" | "uncertain");
        json!({"event":"power","result":result})
    }
}
impl Controller {
    pub(super) fn boot_guide(&mut self, lang: String) -> Result<Value> {
        ensure!(
            self.opts.demo || self.guide.written,
            "Complete the USB write first"
        );
        ensure!(!self.guide.requested, "Power action pending");
        let demo = self.opts.demo;
        self.guide.mode = None;
        self.guide.retry = None;
        let words = boot::guide::strings(&lang);
        self.start("guide", move |_, _| {
            let pc = if demo {
                boot::computer_from_oem(
                    &json!({"manufacturer":"Lenovo","model":"ThinkPad"}),
                    "uefi",
                    Some(true),
                )
            } else {
                boot::detect()
            };
            Ok(Finished::Guide(boot::guide::instructions(&lang, &pc)))
        })?;
        Ok(json!({"event":"loading","strings":words,"power":cfg!(windows)&&!demo}))
    }
    pub(super) fn power(
        &mut self,
        action: Action,
        elevated: bool,
        read: bool,
        confirmed: bool,
    ) -> Result<Value> {
        ensure!(
            cfg!(windows) && !self.opts.demo,
            "This session does not allow power actions"
        );
        self.guide.allow(action, elevated, read, confirmed)?;
        self.start("power", move |_, _| {
            Ok(Finished::Power(
                action,
                boot::power::request(action, elevated),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_only_applies_to_the_action_the_user_confirmed() {
        let mut g = Guide::default();
        let act = Action::Firmware;
        assert!(g.allow(act, false, true, true).is_err());
        g.written = true;
        assert!(g.allow(act, false, true, true).is_err());
        g.mode = Some("legacy".into());
        assert!(g.allow(act, false, true, true).is_err());
        assert!(g.allow(Action::Shutdown, false, true, true).is_ok());
        g.mode = Some("uefi".into());
        assert!(g.allow(act, false, false, true).is_err());
        assert!(g.allow(act, false, true, false).is_err());
        assert!(g.allow(act, true, true, true).is_err());
        assert!(g.allow(act, false, true, true).is_ok());
        g.complete(act, "permission");
        assert!(g.allow(Action::Shutdown, true, true, true).is_err());
        g.complete(act, "permission");
        assert!(g.allow(act, true, true, true).is_ok());
        assert!(g.allow(act, true, true, true).is_err());
        g.complete(act, "cancelled");
        assert!(g.allow(act, false, true, true).is_ok());
        g.complete(act, "uncertain");
        assert!(g.allow(act, false, true, true).is_err());
        g.complete(act, "accepted");
        assert!(g.allow(Action::Shutdown, false, true, true).is_err());
    }
}
