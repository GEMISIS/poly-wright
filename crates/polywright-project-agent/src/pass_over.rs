//! The words for a sound or clip's length against what a model makes, and
//! what a task kept of the models its run was started without.
//!
//! A task an agent saved in the old format ran may have been started
//! without the models recorded as too short, or too long, for it
//! ([`PassedOver`]): a refusal the run met is laid to the model it started
//! on ([`started_on`]), and its notes say it when it ends, after a reopen
//! as before ([`note_passed_over`]). Such agents no longer run
//! ([`crate::agent_convert`]), so no new task is started that way.

use polywright_core::capability::limits::{self, Reach};
use polywright_core::kind::{KindDef, PartSlot};

/// `seconds` in words: whole when it is, else to a tenth.
pub(crate) fn said_seconds(seconds: f64) -> String {
    let text = format!("{seconds:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_string()
}

/// What a timed part is made as, and what for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Timed {
    /// The type it writes.
    pub(crate) mime: String,
    /// What it is for: the slot's purpose.
    pub(crate) purpose: Option<String>,
}

/// The type and purpose `part` of `def` is made for: its media family
/// and the slot's purpose. A refusal up front names its models from this.
pub(crate) fn timed_need((def, part): (&KindDef, &PartSlot)) -> Timed {
    let mime = limits::timed_family(&part.accepts)
        .unwrap_or_default()
        .to_string();
    let purpose = limits::slot_purpose(def, part, &mime);
    Timed { mime, purpose }
}

/// What `model` makes, as `reach` stands to a length asked of it: "up to
/// N s" for the most it makes (seen, documented or corrected), or "N s or
/// more" for one that makes more. The one way a refusal up front, a
/// pass-over and the models and media section say it.
pub(crate) fn said_reach(model: &str, reach: Reach) -> String {
    match reach {
        Reach::Short(most) => format!("{model} makes up to {} s", said_seconds(most)),
        Reach::Long(least) => format!("{model} makes {} s or more", said_seconds(least)),
        Reach::Reaches => format!("{model} may make it"),
    }
}

#[cfg(test)]
mod tests;
