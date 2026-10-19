//! The Report dialog's GitHub stages: the banner over a conversation the
//! Project Agent proposed, the review of exactly what will be filed, filing,
//! the filed issue, and the note when filing falls back to the browser.
//!
//! Filing is a one-way door: nothing is sent until the user has seen the
//! issue's exact title and body, made the way the bug filer makes them
//! (`diagnostics::issue_body`), and chosen File on GitHub.

use eframe::egui::{self, Margin, OpenUrl, ScrollArea, Stroke, Ui};
use polywright_core::Command;
use polywright_core::diagnostics::{GIST_LINE, GIST_URL, LOCAL_LINE};

use super::view::{plain_card, tile};
use super::{FILE_ON_GITHUB, Report, Stage};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, Size, card, section_label, spinner, toggle};

/// What the banner says while the proposed conversation goes in.
pub(crate) const INCLUDED: &str = "Your conversation with the Project Agent will be included";

/// What the banner says once the user left it out.
pub(crate) const EXCLUDED: &str = "Your conversation with the Project Agent is left out";

/// The banner's toggle.
pub(crate) const EXCLUDE: &str = "Exclude conversation";

/// The review's heading.
pub(crate) const REVIEW: &str = "This is exactly what will be filed";

/// What the review says about where it goes.
pub(crate) const REVIEW_NOTE: &str = "PolyWright files it on GEMISIS/poly-wright with your task \
    runner’s GitHub tools. Once filed, it can’t be taken back.";

/// What the review says of the line every issue ends with.
pub(crate) fn closing_note() -> String {
    let gist = GIST_LINE.replace(GIST_URL, "<the gist’s address>");
    format!("Then one last line: “{gist}”, or, if no gist can be made, “{LOCAL_LINE}”")
}

/// What the button that skips filing says.
pub(crate) const IN_BROWSER: &str = "Open in browser instead";

/// What the fallback note says before the reason.
pub(crate) const NOT_FILED: &str = "PolyWright didn’t file it itself";

/// What the filed issue's button says.
pub(crate) const OPEN_FILED: &str = "Open the issue";

/// The warning over a conversation the Project Agent proposed including,
/// with its always-visible way out.
pub(crate) fn conversation_banner(ui: &mut Ui, report: &mut Report) {
    let p = colors(ui);
    let included = report.conversation_included();
    let words = if included { INCLUDED } else { EXCLUDED };
    egui::Frame::NONE
        .fill(p.warning_subtle)
        .stroke(Stroke::new(1.0, p.warning.gamma_multiply(0.45)))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                icons::show(ui, Icon::Warning, 16.0, p.warning);
                ui.add(
                    egui::Label::new(Text::BodyStrong.color(words, p.tone(Tone::Warning))).wrap(),
                );
            });
            ui.add_space(space::S8);
            let mut excluded = !included;
            if toggle(ui, &mut excluded, EXCLUDE).clicked() {
                report.exclude_conversation(excluded);
            }
        });
}

/// The issue as it will be filed: its title and body, word for word.
pub(crate) fn review(ui: &mut Ui, report: &Report) {
    let p = colors(ui);
    let Some((title, body)) = report.preview() else {
        ui.vertical_centered(|ui| {
            ui.add_space(space::S24);
            spinner(ui, 24.0);
            ui.add_space(space::S12);
            ui.label(Text::Callout.color("Reading the report…", p.text_secondary));
            ui.add_space(space::S24);
        });
        return;
    };
    ui.label(Text::Headline.color(REVIEW, p.text));
    ui.add_space(space::S4);
    ui.add(egui::Label::new(Text::Callout.color(REVIEW_NOTE, p.text_secondary)).wrap());
    ui.add_space(space::S16);
    section_label(ui, "Title");
    ui.add_space(space::S8);
    card(ui, plain_card(), |ui| {
        ui.add(egui::Label::new(Text::BodyStrong.color(&title, p.text)).wrap());
    });
    ui.add_space(space::S16);
    section_label(ui, "Body");
    ui.add_space(space::S8);
    card(ui, plain_card(), |ui| {
        ScrollArea::vertical()
            .id_salt("polywright-report-issue-body")
            .max_height(260.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add(egui::Label::new(Text::MonoSmall.color(&body, p.text_secondary)).wrap());
            });
    });
    ui.add_space(space::S8);
    ui.add(egui::Label::new(Text::Caption.color(closing_note(), p.text_tertiary)).wrap());
}

/// The report being filed.
pub(crate) fn filing(ui: &mut Ui) {
    let p = colors(ui);
    ui.vertical_centered(|ui| {
        ui.add_space(space::S24);
        spinner(ui, 28.0);
        ui.add_space(space::S16);
        ui.label(Text::Headline.color("Filing it on GitHub…", p.text));
        ui.add_space(space::S4);
        let note = "A specialist is creating the issue. This can take a minute.";
        ui.add(egui::Label::new(Text::Callout.color(note, p.text_secondary)).wrap());
        ui.add_space(space::S24);
    });
}

/// The filed issue, and a way to it.
pub(crate) fn filed(ui: &mut Ui, url: &str) {
    let p = colors(ui);
    ui.vertical_centered(|ui| {
        ui.add_space(space::S12);
        tile(ui, Icon::Check, Tone::Success, 48.0);
        ui.add_space(space::S16);
        ui.label(Text::Headline.color("Filed on GitHub", p.text));
        ui.add_space(space::S4);
        ui.add(egui::Label::new(Text::Mono.color(url, p.text)).wrap());
        ui.add_space(space::S24);
    });
    let open = Button::primary(OPEN_FILED)
        .trailing_icon(Icon::External)
        .size(Size::Large)
        .fill_width();
    if open.show(ui).clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(url));
    }
}

/// Why the report goes to the browser after all, above the browser way.
pub(crate) fn fallback_note(ui: &mut Ui, message: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.info_subtle)
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                icons::show(ui, Icon::Info, 16.0, p.info);
                ui.vertical(|ui| {
                    ui.label(Text::BodyStrong.color(NOT_FILED, p.text));
                    ui.add(egui::Label::new(Text::Callout.color(message, p.text_secondary)).wrap());
                });
            });
        });
}

/// The footer's buttons while reviewing or filing, right to left. Returns
/// whether one closes the dialog.
pub(crate) fn actions(ui: &mut Ui, report: &mut Report, commands: &mut Vec<Command>) -> bool {
    let filing = matches!(report.stage, Stage::Filing(_));
    let file = Button::primary(FILE_ON_GITHUB)
        .loading(filing)
        .enabled(report.preview().is_some());
    if file.show(ui).clicked() {
        commands.extend(report.file());
    }
    if Button::secondary(IN_BROWSER)
        .enabled(!filing)
        .show(ui)
        .clicked()
    {
        report.in_browser(None);
    }
    Button::ghost("Cancel").show(ui).clicked()
}
