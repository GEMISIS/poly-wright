//! A Video's playback, two ways (contract §17.8.1): what its player says
//! goes into the panel's data, and what the panel's controls change goes to
//! its player, without either echoing the other.
//!
//! For each bound name ([`polywright_a2ui::MEDIA_BINDS`]), [`Synced`]
//! remembers what the player last said (`heard`) and what it was last told
//! (`told`):
//!
//! - When the player says something new about a name, that is where it
//!   stands now: both are updated, and the data is written when it differs.
//! - When the data differs from both, a control changed it: the player is
//!   told. Time counts as the same within [`TIME_SLACK`] seconds, since it
//!   moves on as the player plays.

use std::collections::BTreeMap;

use polywright_a2ui::{Bind, Target};
use serde_json::{Map, Value};

/// How far apart two times may be and still count as the same, in seconds.
pub(crate) const TIME_SLACK: f64 = 0.3;

/// What one player last said and was last told, by bound name.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Synced {
    /// What the player last said.
    pub(crate) heard: BTreeMap<String, Value>,
    /// What the player was last told.
    pub(crate) told: BTreeMap<String, Value>,
}

/// What one frame of syncing comes to.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Step {
    /// What to tell the player, if anything changed: `{"time": 4.5}`.
    pub(crate) control: Option<Value>,
    /// What to write into the panel's data, and where.
    pub(crate) edits: Vec<(Target, Value)>,
}

/// Whether `a` and `b`, the values of `name`, count as the same.
fn same(name: &str, a: &Value, b: &Value) -> bool {
    match (name, a.as_f64(), b.as_f64()) {
        ("time", Some(a), Some(b)) => (a - b).abs() < TIME_SLACK,
        _ => a == b,
    }
}

/// Sync a player whose bound values are `bind` (as the data holds them
/// now), and which said `report` since the last frame, if anything.
pub(crate) fn sync(
    bind: &BTreeMap<String, Bind>,
    synced: &mut Synced,
    report: Option<&Value>,
) -> Step {
    let mut step = Step::default();
    let said = report.and_then(Value::as_object);
    for (name, bound) in bind {
        let news = said
            .and_then(|said| said.get(name))
            .filter(|value| synced.heard.get(name) != Some(*value));
        if let Some(value) = news {
            synced.heard.insert(name.clone(), value.clone());
            synced.told.insert(name.clone(), value.clone());
            if !same(name, &bound.value, value) {
                step.edits.push((bound.target.clone(), value.clone()));
            }
        }
    }
    let mut control = Map::new();
    for (name, bound) in bind {
        if bound.value.is_null() || step.edits.iter().any(|(target, _)| *target == bound.target) {
            continue;
        }
        let known = |seen: &BTreeMap<String, Value>| {
            seen.get(name)
                .is_some_and(|value| same(name, &bound.value, value))
        };
        if !known(&synced.heard) && !known(&synced.told) {
            synced.told.insert(name.clone(), bound.value.clone());
            control.insert(name.clone(), bound.value.clone());
        }
    }
    step.control = (!control.is_empty()).then_some(Value::Object(control));
    step
}

#[cfg(test)]
mod tests;
