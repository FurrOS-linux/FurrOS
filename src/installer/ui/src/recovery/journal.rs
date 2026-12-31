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

pub(crate) fn document(
    inv: &Inventory,
    uefi: bool,
    log: &VecDeque<String>,
    error: &str,
    offline: bool,
) -> String {
    let mut result = support_summary(inv, uefi);
    let source = if offline { "offline" } else { "online" };
    let _ = write!(result, "\nsource={source}\n\n");
    let mut stage = "";
    let mut reported = false;
    for line in log {
        if let Some(code) = line.strip_prefix("@@S ") {
            if stage_name("en", code).is_some() {
                stage = code;
                let _ = writeln!(result, "[{code}]");
            }
        } else if let Some((number, detail)) =
            line.strip_prefix("@@P ").and_then(|v| v.split_once(' '))
        {
            if let Some(value) = number
                .parse::<f32>()
                .ok()
                .filter(|v| (0.0..=100.0).contains(v))
            {
                let _ = writeln!(
                    result,
                    "{value:5.1}%  {}",
                    progress_name("en", stage, detail)
                );
            }
        } else if let Some(e) = line.strip_prefix("@@E ") {
            let _ = writeln!(result, "ERROR  {}", support_error(e));
            reported |= e == error;
        } else if let Some(w) = line.strip_prefix("@@W ") {
            let msg = pages::install_warning("en", w);
            let safe = if msg != w { msg } else { "[warning]" };
            let _ = writeln!(result, "WARN   {safe}");
        }
    }
    if !reported && !error.is_empty() {
        let _ = writeln!(result, "ERROR  {}", support_error(error));
    }
    result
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
        let data = VecDeque::from([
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
        let doc = document(&Inventory::default(), true, &data, msg, true);
        assert!(
            doc.contains(msg) && doc.contains("42.0%") && doc.contains("[disk]"),
            "{doc}"
        );
        assert!(!doc.contains("private") && !doc.contains("NaN"));
    }
}
