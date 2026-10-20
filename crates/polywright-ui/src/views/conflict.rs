//! The conflict sheet: the one time a person decides how a task's changes
//! land.
//!
//! A task's changes land on their own, and a file both the task and the
//! user changed goes to the conflict resolver first. Only a file it could
//! not settle comes here: "This task and your edits both changed App.tsx",
//! with the resolver's reason in a quiet line, and Keep mine, Use the
//! task's, and Compare, which shows the user's version against the task's
//! in the diff view. Closing it decides nothing; Decide on the task's card
//! opens it again. With several files waiting it shows them one at a time.

use eframe::egui::{self, Align, Align2, Id, Key, Layout, Margin, Modifiers, Rect, Ui, vec2};
use polywright_core::task::{ConflictChoice, OpenConflict, TaskRecord};
use polywright_core::{Command, TaskId};

use super::diff_view;
use super::landing::acting;
use super::messages::icon_tile;
use super::{Out, UiState};
use crate::diff::{self, DiffLine};
use crate::icons::Icon;
use crate::model::tasks::Tasks;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, Size, dialog_close};

/// The sheet's width, in points.
pub(crate) const WIDTH: f32 = 560.0;

/// The sheet's inner margin.
const MARGIN: f32 = 24.0;

/// How far below the window's top the sheet hangs.
const SHEET_TOP: f32 = 96.0;

/// How tall Compare's diff is at most.
const COMPARE_HEIGHT: f32 = 260.0;

/// What keeps the user's version.
pub(crate) const KEEP_MINE: &str = "Keep mine";

/// What takes the task's version.
pub(crate) const USE_THEIRS: &str = "Use the task's";

/// What takes the version from before the task, for an undo.
pub(crate) const UNDO_ANYWAY: &str = "Undo it anyway";

/// What shows the two versions side by side.
pub(crate) const COMPARE: &str = "Compare";

/// What hides them again.
pub(crate) const HIDE_COMPARE: &str = "Hide comparison";

/// What a binary file's sheet says.
pub(crate) const BINARY: &str = "This is a binary file, so one version has to win.";

/// The sheet's close control, which decides nothing.
pub(crate) const CLOSE: &str = "Decide later";

/// What the sheet says when the resolver gave no reason.
pub(crate) const NO_REASON: &str =
    "The conflict resolver couldn't tell which version to keep, so it's your call.";

/// The conflict sheet, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sheet {
    /// The task whose files wait for the user.
    pub(crate) task: TaskId,
    /// Compare's diff, while it shows, for the file it was opened on.
    pub(crate) compare: Option<(String, Vec<DiffLine>)>,
}

impl Sheet {
    /// The sheet on `task`'s first waiting file.
    pub(crate) fn on(task: &TaskId) -> Self {
        Self {
            task: task.clone(),
            compare: None,
        }
    }
}

/// The last part of `path`: the file's own name.
pub(crate) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The sheet's title for `conflict` of `record`.
pub(crate) fn title(record: &TaskRecord, conflict: &OpenConflict) -> String {
    let name = file_name(&conflict.path);
    match record
        .landing
        .as_ref()
        .is_some_and(|landing| landing.undoing)
    {
        true => format!(
            "Undoing “{}” and your edits both changed {name}",
            record.title
        ),
        false => format!("This task and your edits both changed {name}"),
    }
}

/// The files of `record` that wait for the user.
pub(crate) fn waiting(record: &TaskRecord) -> Vec<&OpenConflict> {
    record
        .open_conflicts()
        .iter()
        .filter(|conflict| conflict.unresolved.is_some())
        .collect()
}

/// What the user did in the sheet this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Act {
    /// Chose a version.
    Choose(ConflictChoice),
    /// Showed or hid Compare.
    Compare,
    /// Closed it, deciding nothing.
    Close,
}

/// Show the sheet while it is open on a task with a file that waits. It
/// closes itself once none does.
pub(crate) fn show(ui: &Ui, tasks: &Tasks, ui_state: &mut UiState, out: &mut Out<'_>) {
    let Some(sheet) = ui_state.conflict.clone() else {
        return;
    };
    let record = tasks.get(&sheet.task);
    let shown = record.and_then(|record| Some((record, waiting(record).first().copied()?)));
    let Some((record, conflict)) = shown else {
        ui_state.conflict = None;
        return;
    };
    let count = waiting(record).len();
    let compare = sheet
        .compare
        .as_ref()
        .filter(|(path, _)| *path == conflict.path)
        .map(|(_, lines)| lines.as_slice());
    // While a choice settles, the sheet offers no other.
    let act = dialog(ui, record, conflict, count, compare, tasks);
    let compare = match act {
        Some(Act::Choose(choice)) => {
            out.outbox.push(Command::ResolveConflict {
                task: record.id.clone(),
                path: conflict.path.clone(),
                choice,
            });
            None
        }
        Some(Act::Compare) if compare.is_none() => {
            Some((conflict.path.clone(), diff::parse(&conflict.compare)))
        }
        Some(Act::Compare) => None,
        Some(Act::Close) => {
            ui_state.conflict = None;
            return;
        }
        None => sheet.compare,
    };
    ui_state.conflict = Some(Sheet {
        task: sheet.task,
        compare,
    });
}

/// Draw the sheet for `conflict`, one of `count` files waiting. Returns
/// what the user did.
fn dialog(
    ui: &Ui,
    record: &TaskRecord,
    conflict: &OpenConflict,
    count: usize,
    compare: Option<&[DiffLine]>,
    tasks: &Tasks,
) -> Option<Act> {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin::same(MARGIN as i8));
    let mut act = None;
    // Hung from the top like a sheet, so it grows downward when Compare
    // opens rather than jumping to stay centered.
    let id = Id::unique("polywright-conflict-sheet");
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, SHEET_TOP));
    let response = egui::Modal::new(id)
        .area(area)
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            ui.set_width(WIDTH - 2.0 * MARGIN);
            contents(ui, record, conflict, count, compare, tasks, &mut act);
            let inner = ui.min_rect();
            let sheet = Rect::from_min_max(
                inner.min - vec2(MARGIN, MARGIN),
                inner.max + vec2(MARGIN, MARGIN),
            );
            if dialog_close(ui, sheet, CLOSE).clicked() {
                act = Some(Act::Close);
            }
        });
    let escape = response.is_top_modal
        && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    if escape {
        act = Some(Act::Close);
    }
    act
}

/// The sheet's contents, top to bottom.
fn contents(
    ui: &mut Ui,
    record: &TaskRecord,
    conflict: &OpenConflict,
    count: usize,
    compare: Option<&[DiffLine]>,
    tasks: &Tasks,
    act: &mut Option<Act>,
) {
    let p = colors(ui);
    ui.add_space(space::S12);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S16;
        icon_tile(ui, Icon::Diff, 44.0, Tone::Warning);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S4;
            let heading = Text::Title.color(title(record, conflict), p.text);
            ui.add(egui::Label::new(heading).wrap());
            let from = format!("From “{}”", record.title);
            ui.label(Text::Callout.color(from, p.text_secondary));
            ui.label(Text::Mono.color(&conflict.path, p.text_tertiary));
        });
    });
    ui.add_space(space::S16);
    let why = conflict
        .unresolved
        .as_deref()
        .filter(|why| !why.trim().is_empty());
    let why = why.unwrap_or(NO_REASON);
    ui.add(egui::Label::new(Text::Callout.color(why, p.text_secondary)).wrap());
    if conflict.binary {
        ui.add_space(space::S8);
        ui.add(egui::Label::new(Text::Callout.color(BINARY, p.text_secondary)).wrap());
    }
    if count > 1 {
        ui.add_space(space::S8);
        let more = format!("1 of {count} files waiting for you");
        ui.label(Text::Caption.color(more, p.text_tertiary));
    }
    if let Some(lines) = compare {
        ui.add_space(space::S16);
        diff_view::counts(ui, lines);
        ui.add_space(space::S8);
        diff_view::lines_view(ui, lines, "polywright-conflict-compare", COMPARE_HEIGHT);
    }
    ui.add_space(space::S20);
    footer(ui, record, conflict, compare.is_some(), tasks, act);
}

/// Compare on the left; Keep mine and the task's version on the right, or
/// what was chosen while it settles.
fn footer(
    ui: &mut Ui,
    record: &TaskRecord,
    conflict: &OpenConflict,
    comparing: bool,
    tasks: &Tasks,
    act: &mut Option<Act>,
) {
    let undoing = record
        .landing
        .as_ref()
        .is_some_and(|landing| landing.undoing);
    ui.horizontal(|ui| {
        let compare = match comparing {
            true => HIDE_COMPARE,
            false => COMPARE,
        };
        let can_compare = !conflict.compare.trim().is_empty();
        let shown = Button::ghost(compare)
            .icon(Icon::Diff)
            .size(Size::Regular)
            .enabled(can_compare)
            .show(ui);
        if shown.clicked() {
            *act = Some(Act::Compare);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if acting(ui, &record.id, tasks) {
                return;
            }
            let theirs = match undoing {
                true => UNDO_ANYWAY,
                false => USE_THEIRS,
            };
            if Button::primary(theirs).show(ui).clicked() {
                *act = Some(Act::Choose(ConflictChoice::UseTheirs));
            }
            if Button::secondary(KEEP_MINE).show(ui).clicked() {
                *act = Some(Act::Choose(ConflictChoice::KeepMine));
            }
        });
    });
}

#[cfg(test)]
mod tests;
