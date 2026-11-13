//! The measured check: what a drawn panel holds that it does not show.
//!
//! While a panel draws, each place where content can end up larger than
//! the room it is shown in says by how much: a split's pane (down or past
//! its right edge) and a view over its pinned controls. Collections
//! scrolling their own rows (tables, logs, trees, documents and code
//! editors filling their room) never report: that is how they are meant to
//! read. What is left is cut off, and [`cut_off`] lists it for the last
//! frame drawn, with no model involved: tests assert it is empty, the
//! gallery fails a scene that has any, and the designer's look step is
//! told it in words ([`Cut::words`]).
//!
//! A layout is sized by what its parts measured the frame before, so it
//! settles over a few frames; each measure that moves says so, and
//! [`settled`] tells whether the last frame moved any:
//! what a frame that was still moving cut off is not yet the panel's.
//!
//! ```mermaid
//! flowchart LR
//!   show[PanelView::show] --> begin[begin: clears the panel]
//!   pane[a pane or a pinned view] --> report
//!   report --> memory[(the context's memory)]
//!   measure[a measure that moved] --> moved
//!   moved --> memory
//!   memory --> check[cut_off and settled: the last frame's]
//! ```

use std::collections::BTreeMap;

use egui::{Context, Id, Ui};

/// Something drawn smaller than what it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// The panel it is on.
    pub panel: String,
    /// The component's id on the panel (its slot), or the slots of the
    /// pane that is cut when it holds more than one.
    pub component: String,
    /// What the component is called, for a person.
    pub title: String,
    /// The part of it that is cut, when it is one (its right side).
    pub part: Option<String>,
    /// How many points of it don't show.
    pub by: f32,
}

impl Cut {
    /// What is cut off, in a sentence: "The right side in Frames
    /// (`frames`) is cut off: 30 points of it don't show."
    pub fn words(&self) -> String {
        let part = self
            .part
            .as_ref()
            .map_or_else(String::new, |part| format!("{part} in "));
        format!(
            "{part}{} (`{}`) is cut off: {} points of it don't show.",
            self.title,
            self.component,
            self.by.round()
        )
    }
}

/// How far content may run past its room before it counts as cut: what
/// rounding to pixels leaves.
pub const SLACK: f32 = 1.0;

/// Where the context keeps each panel's cuts, with the pass that drew them.
fn kept_id() -> Id {
    Id::unique("panel cut off")
}

/// Where the context keeps the last pass a measure moved in.
fn moved_id() -> Id {
    Id::unique("panel measure moved")
}

/// Each panel's cuts: the pass it was drawn in, and what was cut.
type Kept = BTreeMap<String, (u64, Vec<Cut>)>;

/// The panel being drawn and the component of it whose view is drawing:
/// its id on the panel (slot) and what it is called.
#[derive(Clone, Default)]
struct Current {
    /// The panel.
    panel: Option<String>,
    /// The component's id and title.
    component: Option<(String, String)>,
}

/// Where the context keeps what is being drawn.
fn current_id() -> Id {
    Id::unique("panel cut off current")
}

/// Change what is being drawn with `change`.
fn drawing(ui: &Ui, change: impl FnOnce(&mut Current)) {
    ui.data_mut(|data| change(data.get_temp_mut_or_default::<Current>(current_id())));
}

/// Say that the view of the component `component`, called `title`, draws
/// now.
pub(crate) fn enter(ui: &Ui, component: &str, title: &str) {
    drawing(ui, |now| {
        now.component = Some((component.to_owned(), title.to_owned()));
    });
}

/// Say that the view that was drawing is done.
pub(crate) fn leave(ui: &Ui) {
    drawing(ui, |now| now.component = None);
}

/// Say that the panel that began is done: what draws after it is none of
/// its.
pub(crate) fn end(ui: &Ui) {
    drawing(ui, |now| *now = Current::default());
}

/// Report that `part` of the view drawing now (`The title of node `a``) is
/// cut by `by`, for a part that cannot say which component it is in.
/// Nothing when no panel's view is drawing (a diagram in the shell's own
/// pages).
pub(crate) fn report_current(ui: &Ui, part: String, by: f32) {
    let now: Current = ui
        .data(|data| data.get_temp(current_id()))
        .unwrap_or_default();
    if let Current {
        panel: Some(panel),
        component: Some((component, title)),
    } = now
    {
        keep(
            ui,
            Cut {
                panel,
                component,
                title,
                part: Some(part),
                by,
            },
        );
    }
}

/// Start a frame of `panel`: what it reported before is dropped.
pub(crate) fn begin(ui: &Ui, panel: &str) {
    let pass = ui.ctx().cumulative_pass_nr();
    drawing(ui, |now| {
        *now = Current {
            panel: Some(panel.to_owned()),
            component: None,
        };
    });
    ui.data_mut(|data| {
        let kept: &mut Kept = data.get_temp_mut_or_default(kept_id());
        kept.insert(panel.to_owned(), (pass, Vec::new()));
    });
}

/// Report that `shown` points of something holding `holds` show, when
/// that is short of it by more than [`SLACK`]: what is cut is made
/// (`cut`) only then.
pub(crate) fn report(ui: &Ui, cut: &dyn Fn() -> Cut, holds: f32, shown: f32) {
    let by = holds - shown;
    if by <= SLACK {
        return;
    }
    keep(ui, Cut { by, ..cut() });
}

/// Keep `cut` for its panel, when the panel began this frame.
fn keep(ui: &Ui, cut: Cut) {
    let now = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| {
        let kept: &mut Kept = data.get_temp_mut_or_default(kept_id());
        // Only a panel that began this frame keeps what it cut.
        if let Some((pass, cuts)) = kept.get_mut(&cut.panel)
            && *pass == now
        {
            cuts.push(cut);
        }
    });
}

/// Say that a measure kept for the next frame moved this frame (a pane's
/// need, a view's least, a row's height), and draw again.
pub(crate) fn moved(ui: &Ui) {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| data.insert_temp(moved_id(), pass));
    ui.ctx().request_repaint();
}

/// Whether the pass `pass` is the last one drawn with `ctx`, read after it
/// ended (or while it runs).
fn is_last(ctx: &Context, pass: u64) -> bool {
    pass + 1 >= ctx.cumulative_pass_nr()
}

/// Everything cut off in the last frame drawn with `ctx`, panel by panel:
/// empty when everything shows whole. A panel not drawn in it reports
/// nothing.
pub fn cut_off(ctx: &Context) -> Vec<Cut> {
    let kept: Kept = ctx
        .data(|data| data.get_temp(kept_id()))
        .unwrap_or_default();
    kept.into_values()
        .filter(|(pass, _)| is_last(ctx, *pass))
        .flat_map(|(_, cuts)| cuts)
        .collect()
}

/// Whether the last frame drawn with `ctx` moved no measure: what it
/// drew is what the layout settles on.
pub fn settled(ctx: &Context) -> bool {
    let moved: Option<u64> = ctx.data(|data| data.get_temp(moved_id()));
    moved.is_none_or(|pass| !is_last(ctx, pass))
}

#[cfg(test)]
mod tests;
