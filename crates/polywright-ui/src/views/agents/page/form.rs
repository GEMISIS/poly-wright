//! Changing an agent: its name, what it does, its focus and why it uses
//! its models, in fields where the overview was; and the bar that saves
//! the change, or throws it away, with what the design check found.

use eframe::egui::{self, Align, Layout, Margin, Stroke, Ui};
use polywright_core::specialist::ProjectSpecialist;

use crate::icons::{self, Icon};
use crate::model::agent_pages::PageState;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, CardOpts, Size, TextArea, card, text_field};

/// What the save bar says while there is nothing to save.
pub(crate) const NO_CHANGES: &str = "No changes yet.";

/// What the save bar says while there are changes to save.
pub(crate) const UNSAVED: &str = "Unsaved changes. Saving checks the agent first.";

/// What the save bar says while the definition doesn't read.
pub(crate) const FIX_DEFINITION: &str = "Fix the definition to save it.";

/// What the save bar says over the problems the design check found.
pub(crate) const CANT_SAVE: &str = "PolyWright can't save this yet:";

/// What the user asked of the save bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bar {
    /// Save the change.
    Save,
    /// Throw it away.
    Discard,
}

/// A quiet label over a field.
fn label(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.label(Text::Label.color(text, p.text_tertiary));
    ui.add_space(space::S4);
}

/// The fields for what the agent is, over `draft`.
pub(crate) fn overview(ui: &mut Ui, draft: &mut ProjectSpecialist) {
    card(ui, CardOpts::default(), |ui| {
        label(ui, "NAME");
        text_field(ui, &mut draft.name, "Agent name", "What it's called");
        ui.add_space(space::S12);
        label(ui, "WHAT IT DOES");
        TextArea::new(&mut draft.description, "What the agent does")
            .placeholder("What it's for, for the Project Agent to choose it by")
            .rows(2, 6)
            .show(ui);
        ui.add_space(space::S12);
        label(ui, "FOCUS");
        let mut focus = draft.focus.clone().unwrap_or_default();
        let field = TextArea::new(&mut focus, "Its focus")
            .placeholder("What its work centres on, in words, such as the UI")
            .rows(1, 3)
            .show(ui);
        if field.response.changed() {
            draft.focus = (!focus.trim().is_empty()).then_some(focus);
        }
        ui.add_space(space::S12);
        label(ui, "WHY THESE MODELS");
        TextArea::new(&mut draft.model_reason, "Why it uses its models")
            .placeholder("Why a stage runs on models other than PolyWright's role lists")
            .rows(2, 5)
            .show(ui);
    });
}

/// The save bar: whether there is anything to save, what the design check
/// found the last time, and Discard and Save, which waits while the
/// definition being written doesn't read (`blocked`). Returns what was
/// asked.
pub(crate) fn bar(ui: &mut Ui, state: &PageState, blocked: bool) -> Option<Bar> {
    let p = colors(ui);
    let mut asked = None;
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !state.problems.is_empty() {
                problems(ui, &state.problems);
                ui.add_space(space::S8);
            }
            ui.horizontal(|ui| {
                let changed = state.changed();
                let said = match (state.saving, blocked, changed) {
                    (true, ..) => "Checking and saving…",
                    (false, true, _) => FIX_DEFINITION,
                    (false, false, true) => UNSAVED,
                    (false, false, false) => NO_CHANGES,
                };
                ui.label(Text::Callout.color(said, p.text_secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save = Button::primary("Save changes")
                        .size(Size::Small)
                        .loading(state.saving)
                        .enabled(changed && !state.saving && !blocked);
                    if save.show(ui).clicked() {
                        asked = Some(Bar::Save);
                    }
                    let discard = Button::secondary("Discard changes")
                        .size(Size::Small)
                        .enabled(!state.saving);
                    if discard.show(ui).clicked() {
                        asked = Some(Bar::Discard);
                    }
                });
            });
        });
    asked
}

/// What the design check found, each in a line beside a warning.
fn problems(ui: &mut Ui, problems: &[String]) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 18.0), egui::Sense::hover());
        let mark = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(14.0));
        icons::paint(ui.painter(), mark, Icon::Warning, p.warning);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S2;
            ui.label(Text::BodyStrong.color(CANT_SAVE, p.tone(Tone::Warning)));
            for problem in problems {
                let line = Text::Callout.color(format!("• {problem}"), p.text);
                ui.add(egui::Label::new(line).wrap());
            }
        });
    });
}
