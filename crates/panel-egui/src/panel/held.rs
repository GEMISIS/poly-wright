//! What a component alone in a pane needs, held: for one subject at one
//! width, the height a split sizes its pane by (see `need::pane_least`)
//! grows with what the component holds, and never shrinks.
//!
//! A command's card changes when its run ends (its status, its error
//! lines) and a list when an item is made; measured every frame, a card
//! a few points shorter re-sized the split and moved everything around it
//! the moment output arrived (the demo's Implement the Game panel). Held,
//! the pane keeps its height when what it holds gets shorter. When it
//! gets taller the pane grows with it: content with a natural height is
//! never scrolled inside its pane. The hold is per instance, for one
//! subject (the item, file or list the slice shows) at one width: a
//! selection that moves to another item, a pane that gets narrower or
//! wider, a view that starts or stops growing to its room, and a slice
//! still pending are measured afresh.

use std::collections::BTreeMap;

use panel_spec::slice::ModelSlice;

use super::need::Need;

/// What was measured for one instance: of which subject, at which width.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    /// What the slice showed ([`subject`]).
    pub subject: String,
    /// How wide the pane was.
    pub width: f32,
    /// What it needed, at most so far.
    pub need: Need,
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

/// What `instance` counts as needing for its pane: `need`, this frame's,
/// or more when more was held for it of `subject` at `width` (and the
/// most is held from now on). With no subject (the slice is pending)
/// nothing is held and `need` is taken as it is.
pub fn need(
    held: &mut BTreeMap<String, Held>,
    instance: &str,
    subject: Option<String>,
    width: f32,
    need: Need,
) -> Need {
    let Some(subject) = subject else {
        held.remove(instance);
        return need;
    };
    let kept = held.get(instance).filter(|kept| {
        kept.subject == subject
            && (kept.width - width).abs() <= SAME_WIDTH
            && kept.need.grows == need.grows
    });
    let most = match kept {
        Some(kept) => Need {
            least: kept.need.least.max(need.least),
            ..need
        },
        None => need,
    };
    held.insert(
        instance.to_owned(),
        Held {
            subject,
            width,
            need: most,
        },
    );
    most
}

#[cfg(test)]
mod tests;
