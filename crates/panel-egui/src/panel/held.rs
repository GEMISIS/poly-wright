//! What a pane's view drew, held: the height a split sizes a pane by
//! (see `need::pane_least`) is measured once per subject and width, not
//! once per frame.
//!
//! A command's card grows when its run ends (its status, its error lines,
//! its log's button) and a list when an item is made; measured every
//! frame, that growth re-sized the split and moved everything above it
//! the moment output arrived (the demo's Implement the Game panel). Held,
//! the pane keeps its height and what arrives scrolls inside it. The hold
//! is per instance, for one subject (the item, file or list the slice
//! shows) at one width: a selection that moves to another item, a pane
//! that gets narrower or wider, and a slice still pending are measured
//! afresh, as before.

use std::collections::BTreeMap;

use panel_spec::slice::ModelSlice;

/// What was measured for one instance: of which subject, at which width.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    /// What the slice showed ([`subject`]).
    pub subject: String,
    /// How wide the pane was.
    pub width: f32,
    /// How tall the view drew.
    pub drawn: f32,
}

/// What `slice` is about, for the hold: `None` for one still pending
/// (nothing settled to hold), else the item or file it shows, or the
/// shape of it (a list, a log) when it shows no one thing.
pub fn subject(slice: &ModelSlice) -> Option<String> {
    Some(match slice {
        ModelSlice::Pending => return None,
        ModelSlice::Item { item } => item.key.clone(),
        ModelSlice::Asset { item, slot } => format!("{}#{slot}", item.key),
        ModelSlice::Field { item, path, .. } => format!("{item}{path}"),
        ModelSlice::Empty { .. } => "empty".to_owned(),
        ModelSlice::Collection { .. } => "collection".to_owned(),
        ModelSlice::Log { .. } => "log".to_owned(),
        ModelSlice::Value { .. } => "value".to_owned(),
    })
}

/// How far a pane's width may move before its view is measured again.
const SAME_WIDTH: f32 = 0.5;

/// The height the view of `instance` counts for its pane: `drawn`, this
/// frame's, when there is nothing held for it of `subject` at `width`
/// (then held from now on); else what was held. With no subject (the
/// slice is pending) nothing is held and `drawn` is taken as it is.
pub fn drawn(
    held: &mut BTreeMap<String, Held>,
    instance: &str,
    subject: Option<String>,
    width: f32,
    drawn: f32,
) -> f32 {
    let Some(subject) = subject else {
        held.remove(instance);
        return drawn;
    };
    if let Some(kept) = held.get(instance)
        && kept.subject == subject
        && (kept.width - width).abs() <= SAME_WIDTH
    {
        return kept.drawn;
    }
    held.insert(
        instance.to_owned(),
        Held {
            subject,
            width,
            drawn,
        },
    );
    drawn
}

#[cfg(test)]
mod tests;
