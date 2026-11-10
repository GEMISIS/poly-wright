//! What every view shows when there is nothing to show: an empty state
//! with a hint, a pending state, a slice of the wrong shape, a part that
//! does not hold to its contract ([`invalid`]), and a component's error,
//! inline with its message and suggestion.

use egui::{Margin, Stroke, Ui};
use panel_spec::PanelError;
use panel_spec::contract::ContractError;
use panel_spec::slice::ModelSlice;

use crate::controls;
use crate::theme::Theme;

/// What a pending slice says.
pub const PENDING: &str = "Working on it...";

/// What a heavy transform says before anyone asked for it: nothing runs
/// until Refresh is pressed.
pub const NOT_COMPUTED: &str = "Not computed yet";

/// The line under [`NOT_COMPUTED`].
pub const NOT_COMPUTED_HINT: &str = "This takes a while to work out. Press Refresh to start it.";

/// The label of the button that starts a pending heavy transform.
pub const REFRESH: &str = "Refresh";

/// The hint for a selection-fed binding with nothing selected:
/// "Select a brand asset" for a selection of kind `brand_asset`, "Select
/// an enemy" for `enemy`.
pub fn select_hint(name: &str, kind: Option<&str>) -> String {
    let what = kind.unwrap_or(name).replace(['_', '-', '.'], " ");
    format!("Select {}", with_article(&what.trim().to_lowercase()))
}

/// Initialisms said letter by letter, whatever their vowels.
const INITIALISMS: [&str; 12] = [
    "ui", "url", "uri", "api", "id", "html", "sql", "sdk", "svg", "xml", "rpg", "npc",
];

/// The letters whose names start with a vowel sound ("an F", "an S").
const VOWEL_LETTERS: &str = "aefhilmnorsx";

/// Words that start with a silent h ("an hour").
const SILENT_H: [&str; 5] = ["hour", "honest", "honor", "honour", "heir"];

/// Words that start with a vowel said as a consonant ("a unit", "a user",
/// "a one-shot"), as whole words or their stems.
const SAID_AS_CONSONANT: [&str; 18] = [
    "unit", "union", "unique", "univers", "uniform", "unicorn", "unicode", "unity", "use", "usual",
    "usage", "utility", "utensil", "uranium", "eu", "ewe", "one", "once",
];

/// `noun` after its indefinite article, by its first sound, simply: "an
/// enemy", "a sprite", "a unit", "an uninstalled app", "an hour", "a UI
/// element", "an SVG".
pub fn with_article(noun: &str) -> String {
    let lower = noun.to_lowercase();
    let word = lower
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    let spelled = INITIALISMS.contains(&word)
        || (!word.is_empty() && word.len() <= 4 && !word.contains(['a', 'e', 'i', 'o', 'u', 'y']));
    let vowel = match spelled {
        true => word.starts_with(|c| VOWEL_LETTERS.contains(c)),
        false => {
            SILENT_H.iter().any(|start| word.starts_with(start))
                || (word.starts_with(['a', 'e', 'i', 'o', 'u'])
                    && !SAID_AS_CONSONANT
                        .iter()
                        .any(|start| word.starts_with(start)))
        }
    };
    let article = if vowel { "an" } else { "a" };
    format!("{article} {noun}")
}

/// A quiet, centered line of text for an empty view.
pub fn empty(ui: &mut Ui, theme: &Theme, hint: &str) {
    ui.add_space(theme.gap);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(hint).color(theme.text_tertiary));
    });
    ui.add_space(theme.gap);
}

/// The pending state: a spinner and a line.
pub fn pending(ui: &mut Ui, theme: &Theme) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(egui::RichText::new(PENDING).color(theme.text_secondary));
    });
}

/// A heavy transform nobody has started: a calm title and hint, and the
/// Refresh button that starts it; `true` on a press. No spinner: nothing
/// runs yet.
pub fn not_computed(ui: &mut Ui, theme: &Theme) -> bool {
    let mut pressed = false;
    ui.add_space(theme.gap);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(NOT_COMPUTED).color(theme.text_secondary));
        ui.label(
            egui::RichText::new(NOT_COMPUTED_HINT)
                .size(theme.caption_size)
                .color(theme.text_tertiary),
        );
        ui.add_space(theme.gap / 2.0);
        pressed = refresh(ui);
    });
    ui.add_space(theme.gap);
    pressed
}

/// The Refresh button under a pending heavy transform; `true` on a press.
pub fn refresh(ui: &mut Ui) -> bool {
    controls::button(ui, REFRESH, controls::ButtonStyle::Secondary, true).clicked()
}

/// What `slice` is, in a person's words: `a list of items`.
pub fn shape_of(slice: &ModelSlice) -> &'static str {
    match slice {
        ModelSlice::Empty { .. } => "nothing",
        ModelSlice::Pending => "a pending result",
        ModelSlice::Item { .. } => "one item",
        ModelSlice::Asset { .. } => "one item's file",
        ModelSlice::Collection { .. } => "a list of items",
        ModelSlice::Field { .. } => "one field",
        ModelSlice::Log { .. } => "log entries",
        ModelSlice::Value { .. } => "a value",
    }
}

/// What a view that doesn't take this slice says.
pub fn unsupported(ui: &mut Ui, theme: &Theme, view: &str, slice: &ModelSlice) {
    let what = shape_of(slice);
    ui.label(egui::RichText::new(format!("{view} cannot show {what}")).color(theme.text_tertiary));
}

/// Draw the empty or pending slice's state, returning `true` when it did
/// (so a view returns early). The hint of an empty slice wins over the
/// default.
pub fn stateful(ui: &mut Ui, theme: &Theme, slice: &ModelSlice, fallback: &str) -> bool {
    match slice {
        ModelSlice::Empty { hint } => {
            let hint = if hint.is_empty() { fallback } else { hint };
            empty(ui, theme, hint);
            true
        }
        ModelSlice::Pending => {
            pending(ui, theme);
            true
        }
        _ => false,
    }
}

/// The most of a part's problems its invalid state lists.
pub const MAX_REASONS: usize = 3;

/// What an invalid part says a person can do besides its fix: its agent
/// is never started from here, only by a press of its own button.
pub const ASK_AGENT: &str = "ask its agent to remake it";

/// A part that does not hold to its contract, as [`invalid`] shows it.
#[derive(Debug, Clone, Copy)]
pub struct Invalid<'a> {
    /// What is wrong, in a line: `This map can't be read as a tile map`.
    pub title: &'a str,
    /// Its problems, first first.
    pub errors: &'a [ContractError],
    /// The fix offered (its label) and whether it can be pressed now;
    /// `None` when there is none.
    pub fix: Option<(&'a str, bool)>,
    /// The part, named (`hero.sprite`): a panel shows its full notice once
    /// per part, and the views after the first say `same as above`. Empty
    /// for a notice that is never shared.
    pub part: &'a str,
}

/// What a view says in place of a notice an earlier view of its panel
/// already showed for the same part.
pub const SAME_AS_ABOVE: &str = "same as above";

/// Where egui's memory keeps the parts whose notice was drawn this pass.
const NOTICED: &str = "invalid parts noticed";

/// Forget the parts noticed, for a panel to start its own.
pub fn forget_notices(ui: &Ui) {
    ui.data_mut(|data| data.remove::<Noticed>(egui::Id::unique(NOTICED)));
}

/// The parts noticed so far, and the pass they were noticed in.
#[derive(Clone, Default)]
struct Noticed {
    pass: u64,
    parts: Vec<String>,
}

/// Note that `part` has its notice, and whether it had one already this
/// pass (a new pass starts over).
fn seen_before(ui: &Ui, part: &str) -> bool {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| {
        let noticed = data.get_temp_mut_or_default::<Noticed>(egui::Id::unique(NOTICED));
        if noticed.pass != pass {
            *noticed = Noticed {
                pass,
                parts: Vec::new(),
            };
        }
        let seen = noticed.parts.iter().any(|noticed| noticed == part);
        if !seen {
            noticed.parts.push(part.to_owned());
        }
        seen
    })
}

/// A part that does not hold to its contract: its title, its first
/// [`MAX_REASONS`] problems (and how many more), and its fix, with the
/// words that its agent can remake it ([`ASK_AGENT`]). Never
/// reinterpreted, never fixed by itself: `true` only on a press of the
/// fix. A part named in `invalid.part` shows all of this once per panel;
/// a later view of it shows one grey line ([`SAME_AS_ABOVE`]).
pub fn invalid(ui: &mut Ui, theme: &Theme, invalid: &Invalid<'_>) -> bool {
    if !invalid.part.is_empty() && seen_before(ui, invalid.part) {
        ui.label(
            egui::RichText::new(format!("{SAME_AS_ABOVE}: {}", invalid.part))
                .size(theme.caption_size)
                .color(theme.text_tertiary),
        );
        return false;
    }
    let mut pressed = false;
    egui::Frame::NONE
        .fill(theme.warn.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, theme.warn))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(invalid.title).color(theme.text));
            for error in invalid.errors.iter().take(MAX_REASONS) {
                ui.label(
                    egui::RichText::new(error.to_string())
                        .size(theme.caption_size)
                        .color(theme.text_secondary),
                );
            }
            let more = invalid.errors.len().saturating_sub(MAX_REASONS);
            if more > 0 {
                ui.label(
                    egui::RichText::new(format!("and {more} more"))
                        .size(theme.caption_size)
                        .color(theme.text_tertiary),
                );
            }
            ui.add_space(theme.gap / 2.0);
            ui.horizontal_wrapped(|ui| {
                let words = match invalid.fix {
                    Some((label, enabled)) => {
                        let style = controls::ButtonStyle::Primary;
                        pressed = controls::button(ui, label, style, enabled).clicked();
                        format!("or {ASK_AGENT}")
                    }
                    None => format!("You can {ASK_AGENT}"),
                };
                ui.label(egui::RichText::new(words).color(theme.text_secondary));
            });
        });
    pressed
}

/// A component's error, inline: its code and message, what it expected and
/// got, and the suggestions.
pub fn error(ui: &mut Ui, theme: &Theme, error: &PanelError) {
    egui::Frame::NONE
        .fill(theme.error.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, theme.error))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(format!("{}: {}", error.code, error.message))
                    .color(theme.error),
            );
            let detail = [
                error
                    .expected
                    .as_ref()
                    .map(|expected| format!("Expected {expected}")),
                error.actual.as_ref().map(|actual| format!("Got {actual}")),
            ];
            for line in detail.into_iter().flatten() {
                ui.label(egui::RichText::new(line).color(theme.text_secondary));
            }
            if !error.suggestions.is_empty() {
                ui.label(
                    egui::RichText::new(format!("Try: {}", error.suggestions.join(", ")))
                        .color(theme.text_secondary),
                );
            }
        });
}

#[cfg(test)]
mod tests;
