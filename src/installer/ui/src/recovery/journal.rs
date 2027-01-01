//! Only stable protocol fields are shared. Local diagnostics can contain
//! personal disk labels, account names, mount paths or URLs.
use super::*;
use std::fmt::Write as _;

fn stage_name(lang: &str, code: &str) -> Option<&'static str> {
    let code = if code == "configure" { "system" } else { code };
    let row = rows(&cat()["steps"]).iter().find(|row| row[0] == code)?;
    Some(tr(lang, s(&row[1])))
}

fn progress_name(lang: &str, stage: &str, detail: &str) -> String {
    let main = detail.split(" · ").next().unwrap_or_default();
    if cat()["strings"][main].is_object()
        || matches!(
            main,
            "Checking Arch mirrors"
                | "Installing packages"
                | "Package configuration"
                | "Loading ISO package databases"
                | "Verifying package checksums"
                | "Verifying package signatures"
                | "Building initramfs"
                | "Shrinking Windows. Keep power connected."
                | "FurrBoot"
                | "GRUB"
                | "SDDM"
                | "Flathub"
                | "GDM"
                | "Snapper"
                | "NVIDIA"
                | "OK"
        )
    {
        feedback::status(lang, Some(stage), main)
    } else {
        stage_name(lang, stage)
            .unwrap_or_else(|| tr(lang, "Установка"))
            .to_owned()
    }
}

fn support_error(err: &str) -> &str {
    // Only exact backend diagnostics known by feedback::advice are portable.
    if feedback::advice("en", err).is_some() {
        err
    } else {
        "[unrecognized error]"
    }
}

// Retain the shareable history separately from the scrolling terminal. One
// pacstrap run can print thousands of private lines between two stage markers.
#[derive(Default)]
pub(crate) struct Journal {
    entries: VecDeque<Entry>,
    stage: String,
    truncated: bool,
}

enum Entry {
    Stage(String),
    Progress { first: f32, last: f32, label: String },
    Warning(String),
    Error(String),
}

impl Journal {
    pub(crate) fn record(&mut self, line: &str) {
        let entry = if let Some(code) = line.strip_prefix("@@S ") {
            if stage_name("en", code).is_none() {
                self.stage.clear();
                return;
            }
            self.stage = code.to_owned();
            Entry::Stage(self.stage.clone())
        } else if let Some((number, detail)) =
            line.strip_prefix("@@P ").and_then(|v| v.split_once(' '))
        {
            let Some(value) = number.parse::<f32>().ok().filter(|v| (0.0..=100.0).contains(v)) else {
                return;
            };
            let name = progress_name("en", &self.stage, detail);
            if let Some(Entry::Progress { last, label, .. }) = self.entries.back_mut() {
                if name == *label && value >= *last {
                    *last = value;
                    return;
                }
            }
            Entry::Progress { first: value, last: value, label: name }
        } else if let Some(e) = line.strip_prefix("@@E ") {
            Entry::Error(support_error(e).to_owned())
        } else if let Some(w) = line.strip_prefix("@@W ") {
            let msg = pages::install_warning("en", w);
            Entry::Warning(if msg != w { msg } else { "[warning]" }.to_owned())
        } else {
            return;
        };
        if self.entries.len() >= 512 {
            self.entries.pop_front();
            self.truncated = true;
        }
        self.entries.push_back(entry);
    }

    pub(crate) fn document(
        &self,
        inv: &Inventory,
        uefi: bool,
        error: &str,
        offline: bool,
        finished: bool,
    ) -> String {
        // A recovery marker belongs to the last disk scan. It cannot tell
        // us whether this run succeeded, even if progress reached 100%.
        let mut result = support_summary(inv, uefi)
            .replace("\nphase=", "\nscan_phase=")
            .replace("\ncompleted=", "\nscan_completed=");
        let source = if offline { "offline" } else { "online" };
        let outcome = match (finished, error.is_empty()) {
            (false, _) => "running",
            (true, false) => "failed",
            (true, true) => "success",
        };
        let _ = write!(result, "\nsource={source}\ninstallation={outcome}\n\n");
        if self.truncated {
            result.push_str("[earlier records omitted]\n");
        }
        let mut reported = false;
        for entry in &self.entries {
            match entry {
                Entry::Stage(code) => {
                    let _ = writeln!(result, "[{code}]");
                }
                Entry::Progress { first, last, label } => {
                    if first != last {
                        let _ = write!(result, "{first:5.1}% - ");
                    }
                    let _ = writeln!(result, "{last:5.1}%  {label}");
                }
                Entry::Warning(msg) => {
                    let _ = writeln!(result, "WARN   {msg}");
                }
                Entry::Error(msg) => {
                    let _ = writeln!(result, "ERROR  {msg}");
                    reported |= msg == support_error(error);
                }
            }
        }
        if !reported && !error.is_empty() {
            let _ = writeln!(result, "ERROR  {}", support_error(error));
        }
        result
    }
}

pub(crate) fn display(ui: &mut egui::Ui, lang: &str, log: &VecDeque<String>) {
    egui::Frame::NONE
        .fill(SIDE)
        .inner_margin(12)
        .corner_radius(10)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("logs")
                .auto_shrink([false, true])
                .max_height(240.)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.;
                    ui.set_min_width(ui.available_width());
                    let mut stage = "";
                    for line in log {
                        let (msg, color) = if let Some(code) = line.strip_prefix("@@S ") {
                            stage = code;
                            (stage_name(lang, code).unwrap_or(code).to_owned(), AQUA)
                        } else if let Some((n, desc)) =
                            line.strip_prefix("@@P ").and_then(|v| v.split_once(' '))
                        {
                            (
                                format!("{n:>5}%   {}", feedback::status(lang, Some(stage), desc)),
                                INK,
                            )
                        } else if let Some(err) = line.strip_prefix("@@E ") {
                            (err.to_owned(), BAD)
                        } else if let Some(w) = line.strip_prefix("@@W ") {
                            (pages::install_warning(lang, w).to_owned(), WARN)
                        } else if line.starts_with("@@C ") {
                            continue;
                        } else {
                            (line.to_owned(), DIM)
                        };
                        ui.add(
                            egui::Label::new(Text::new(msg).color(color).monospace().size(14.))
                                .wrap(),
                        );
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_shares_stage_and_gpt_error_without_private_fields() {
        let data: VecDeque<String> = VecDeque::from([
            "@@S disk".into(),
            "@@P 42.0 Размечаю диск · private".into(),
            "@@C private".into(),
            "raw private".into(),
            "@@E private".into(),
            "@@P NaN private".into(),
            "@@W private".into(),
            "@@S private".into(),
            "@@P 47.0 private".into(),
        ]);
        let msg = "partition identity changed after GPT update";
        let mut journal = Journal::default();
        for line in data { journal.record(&line); }
        let doc = journal.document(&Inventory::default(), true, msg, true, true);
        assert!(
            doc.contains(msg) && doc.contains("42.0%") && doc.contains("[disk]"),
            "{doc}"
        );
        assert!(!doc.contains("private") && !doc.contains("NaN"));
    }

    #[test]
    fn large_package_transaction_preserves_disk_stage_without_raw_output() {
        let mut log = Journal::default();
        log.record("@@S prepare");
        log.record("@@S disk");
        log.record("@@P 42.0 private path");
        log.record("@@S packages");
        for i in 0..=2300 {
            log.record("private installer output");
            let value = 44. + i as f32 / 100.;
            log.record(&format!("@@P {value:.1} Installing packages · {i}/2300 private"));
        }
        log.record("@@S finish");
        log.record("@@P 100.0 OK");
        let inv = Inventory::default();
        let running = log.document(&inv, true, "", true, false);
        assert!(running.contains("installation=running"));
        assert!(!running.contains("installation=success"));
        let done = log.document(&inv, true, "", true, true);
        assert!(done.contains("[disk]") && done.contains("42.0%"));
        assert!(done.contains("44.0% -  67.0%"));
        assert!(done.contains("[finish]") && done.contains("100.0%"));
        assert!(done.contains("installation=success"));
        assert!(done.contains("scan_phase=no-live-record"));
        assert!(!done.contains("\ncompleted="));
        assert!(!done.contains("private") && !done.contains("omitted"));
        assert!(done.len() < 1024);
        let failed = log.document(&inv, true, "unknown private failure", true, true);
        assert!(failed.contains("installation=failed"));
        assert!(!failed.contains("private"));
    }

    #[test]
    fn clipped_diagnostics_are_marked_and_keep_the_final_error() {
        let mut log = Journal::default();
        for _ in 0..900 {
            log.record("@@W private warning");
        }
        let msg = "partition identity changed after GPT update";
        log.record(&format!("@@E {msg}"));
        let doc = log.document(&Inventory::default(), false, msg, false, true);
        assert!(doc.contains("[earlier records omitted]"));
        assert_eq!(doc.matches(msg).count(), 1);
        assert!(!doc.contains("private"));
        assert_eq!(log.entries.len(), 512);
    }
}
