//! Parts longer than their model makes in one request, made in segments
//! and joined: how an agent's design holds to a model's limit instead of
//! refusing the part.
//!
//! A music model makes 30 s a request; a level's track asks for 90 s. The
//! kind holds (up to [`MOST_SEGMENTS`] segments: the kind's own check), and
//! the agent that makes it is designed for it: a stage that makes the
//! segments one after another, each told how the last one ended, into a
//! region of their own, then a join stage that calls `items__media_join`
//! with them and names the part ([`crate::context_mcp`]'s join), whose
//! joined file lands as the part. So:
//!
//! ```mermaid
//! flowchart LR
//!   plan["plan: the brief, split into N segments"] --> make["make: segment 1..N (media model)"]
//!   make -->|"each segment, told how the last ended"| make
//!   make -->|segments region| join["join: items__media_join (the part)"]
//!   join --> report["report: the seams"]
//! ```
//!
//! - **Told.** The agent creator's models and media section says, for each
//!   part over one request, how many segments its ceiling implies
//!   ([`segments_text`]).
//! - **Checked.** An agent's design that makes such a part with no join
//!   stage for it is refused, the finding saying the fix ([`unjoined`]);
//!   with one, it passes. A dispatch or a repair by an agent that joins the
//!   part is not refused for its length ([`Service::joins_for`]).

use panel_spec::contract::ContractError;
use polywright_core::capability::limits::{Ceiling, ceiling_of, exceeds, over_limit};
use polywright_core::kind::{Contract, KindDef, PartSlot};
use serde_json::Value;

use crate::context_mcp::{JOIN_TOOL, tool_name};
use crate::service::Service;

/// The words of a stage a join stage names its part in.
const WORDS: [&str; 3] = ["system_prompt", "prompt", "description"];

/// Whether `words` name `slot` as a word of its own: a slot's name may
/// hold `-` and `_`, so those are part of a word.
fn names(words: &str, slot: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    words
        .split(|c: char| !word(c))
        .any(|said| said.eq_ignore_ascii_case(slot))
}

/// Whether `graph` has a join stage for the part `slot`: a stage that
/// calls `items__media_join` and names the part in its words (its system
/// prompt, prompt or description).
pub(crate) fn joins(graph: &Value, slot: &str) -> bool {
    let join = tool_name(JOIN_TOOL);
    let mut stages = graph["stages"].as_array().into_iter().flatten();
    stages.any(|stage| {
        let mut tools = stage["tools"].as_array().into_iter().flatten();
        let calls = tools.any(|tool| *tool == join);
        let words: Vec<&str> = WORDS
            .iter()
            .filter_map(|key| stage[*key].as_str())
            .collect();
        calls && names(&words.join(" "), slot)
    })
}

/// A part longer than one request makes: the length its kind's spec
/// asks, the most one request makes, and the finding.
pub(crate) type Over = (f64, f64, ContractError);

/// What is over about `slot` of `def`, a sound or clip by its `contract`,
/// when the length its kind's spec asks is more than `ceilings` say one
/// request of any model that could make it makes ([`over_limit`]); `None`
/// within it, or when it asks no length, or nothing is known to be short.
pub(crate) fn over_one_request(
    ceilings: &[Ceiling],
    (def, slot): (&KindDef, &PartSlot),
    contract: Contract,
) -> Option<Over> {
    let seconds = slot.spec.get("seconds").and_then(Value::as_f64)?;
    let limit = ceiling_of(ceilings, def, slot)?;
    exceeds(seconds, limit).then(|| (seconds, limit, over_limit(contract, seconds, limit)))
}

impl Service {
    /// Whether the project agent `agent` joins its part `slot` from
    /// segments ([`joins`]).
    pub(crate) fn joins_for(&self, agent: &str, slot: &str) -> bool {
        let hooked = self.hooked(agent);
        self.project_specialist(agent)
            .is_some_and(|specialist| joins(&specialist.graph, slot))
            || hooked.is_some_and(|hookup| crate::run::sets::joins(&hookup, slot))
    }
}

#[cfg(test)]
mod tests;
