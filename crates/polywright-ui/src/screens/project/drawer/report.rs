//! What a task's answer said in fields, under its result: the coder's
//! checks, what blocked it and its caveats, a project agent's findings, and
//! what either changed beyond its focus.

use eframe::egui::{self, Ui};
use polywright_core::report::{Beyond, CheckedReport, CodeReport, Outcome, TaskReport, check_line};

use super::tasks::section;
use crate::theme::{Text, colors};

/// The heading over what a task's agent changed outside its focus, and why.
pub(crate) const BEYOND_FOCUS: &str = "Beyond the focus";

/// The heading over the coder's checks.
pub(crate) const CHECKS: &str = "Checks";

/// The heading over the decisions that stopped the coder.
pub(crate) const BLOCKED: &str = "Blocked";

/// The heading over the coder's caveats.
pub(crate) const CAVEATS: &str = "Caveats";

/// The heading over what a project agent's check found.
pub(crate) const FINDINGS: &str = "Findings";

/// Show `report`'s fields.
pub(crate) fn show(ui: &mut Ui, report: &TaskReport) {
    match report {
        TaskReport::Code(report) => code(ui, report),
        TaskReport::Checked(report) => checked(ui, report),
    }
    beyond(ui, report.beyond_focus());
}

/// A line of `text`, wrapped, in `color`.
fn line(ui: &mut Ui, text: &str, color: egui::Color32) {
    ui.add(egui::Label::new(Text::Callout.color(text, color)).wrap());
}

/// The coder's: what blocked it, each check, and its caveats.
fn code(ui: &mut Ui, report: &CodeReport) {
    let p = colors(ui);
    if !report.blocked.is_empty() {
        section(ui, BLOCKED);
        for blocked in &report.blocked {
            line(ui, &blocked.decision, p.text);
            let options = format!("Options: {}", blocked.options.join("; "));
            line(ui, &options, p.text_secondary);
            let recommended = format!("Recommended: {}", blocked.recommendation);
            line(ui, &recommended, p.text_secondary);
        }
    }
    section(ui, CHECKS);
    for (step, check) in report.verified.steps() {
        let color = match check.outcome {
            Outcome::Passed => p.text_secondary,
            Outcome::Failed => p.danger,
            Outcome::NotRun => p.text_tertiary,
        };
        line(ui, &check_line(step, check), color);
    }
    if !report.caveats.is_empty() {
        section(ui, CAVEATS);
        for caveat in &report.caveats {
            line(ui, caveat, p.text_secondary);
        }
    }
}

/// A project agent's: what its check found.
fn checked(ui: &mut Ui, report: &CheckedReport) {
    if report.findings.is_empty() {
        return;
    }
    let p = colors(ui);
    section(ui, FINDINGS);
    for finding in &report.findings {
        let said = format!("{}: {}", finding.part, finding.problem);
        line(ui, &said, p.text);
        line(ui, &format!("Fix: {}", finding.fix), p.text_secondary);
    }
}

/// What it changed outside its focus, a line each.
fn beyond(ui: &mut Ui, beyond: &[Beyond]) {
    if beyond.is_empty() {
        return;
    }
    let p = colors(ui);
    section(ui, BEYOND_FOCUS);
    for change in beyond {
        line(
            ui,
            &format!("{}: {}", change.path, change.why),
            p.text_secondary,
        );
    }
}
