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
//!   part is not refused for its length, and the gap review says nothing of
//!   a part some agent joins ([`Service::joins_for`],
//!   [`Service::joined_by_any`]).

use panel_spec::contract::ContractError;
use polywright_core::capability::limits::{Ceiling, ceiling_of, exceeds, over_limit};
use polywright_core::kind::contracts::{MOST_SEGMENTS, segments_for};
use polywright_core::kind::{Contract, KindCatalog, KindDef, KindId, KindRef, PartSlot};
use polywright_core::specialist::ProjectSpecialist;
use serde_json::Value;

use crate::context_mcp::{JOIN_TOOL, tool_name};
use crate::data_parts::said;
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

/// What is over about `slot` of `def` when the length its kind's spec
/// asks is more than `ceilings` say one request of any model that could
/// make it makes ([`over_limit`]); `None` within it, for a part that is no
/// sound or clip, or asks no length, or when nothing is known to be short.
pub(crate) fn over_one_request(
    ceilings: &[Ceiling],
    def: &KindDef,
    slot: &PartSlot,
) -> Option<Over> {
    let contract = slot.contract?.contract;
    let timed = matches!(contract, Contract::Audio | Contract::Video);
    let seconds = slot.spec.get("seconds").and_then(Value::as_f64)?;
    let limit = ceiling_of(ceilings, def, slot).filter(|_| timed)?;
    exceeds(seconds, limit).then(|| (seconds, limit, over_limit(contract, seconds, limit)))
}

/// Each part of the kinds `produces` names in `catalog` longer than one
/// request makes, with its kind and its finding.
fn over<'a>(
    produces: &[KindRef],
    catalog: &'a KindCatalog,
    ceilings: &[Ceiling],
) -> Vec<(&'a KindDef, &'a PartSlot, Over)> {
    let mut found = Vec::new();
    for produced in produces {
        let Some(def) = catalog.get(produced.kind.as_str()) else {
            continue;
        };
        for slot in produced.slots(catalog) {
            if let Some(over) = over_one_request(ceilings, def, slot) {
                found.push((def, slot, over));
            }
        }
    }
    found
}

/// The design problems of an agent that makes `produces` with `graph`:
/// each part longer than one request makes that `graph` has no join stage
/// for ([`joins`]), a line each, saying the fix.
pub(crate) fn unjoined(
    graph: &Value,
    produces: &[KindRef],
    catalog: &KindCatalog,
    ceilings: &[Ceiling],
) -> Vec<String> {
    over(produces, catalog, ceilings)
        .into_iter()
        .filter(|(_, slot, _)| !joins(graph, &slot.name))
        .map(|(def, slot, (_, _, error))| {
            let named = format!("The kind {:?}'s {}", def.id.as_str(), slot.name);
            said(&named, &[error])
        })
        .collect()
}

/// What the agent creator is told of the parts of `catalog`'s kinds longer
/// than one request makes: each, with how many segments its ceiling
/// implies; empty with none.
pub(crate) fn segments_text(catalog: &KindCatalog, ceilings: &[Ceiling]) -> String {
    let every: Vec<KindRef> = catalog
        .kinds()
        .into_iter()
        .map(|kind| KindRef {
            kind: kind.id.clone(),
            slot: None,
        })
        .collect();
    let lines: Vec<String> = over(&every, catalog, ceilings)
        .into_iter()
        .map(|(def, slot, (seconds, limit, _))| {
            let count = segments_for(seconds, limit);
            format!(
                "- {}'s {}: {seconds} s asked; one request makes at most {limit} s, so {count} \
                 segments of at most {limit} s, joined",
                def.id.as_str(),
                slot.name
            )
        })
        .collect();
    match lines.is_empty() {
        true => String::new(),
        false => format!(
            "\n\nParts longer than one request makes (at most {MOST_SEGMENTS} segments each). The \
             agent that makes one makes it in that many segments, one after another, each told \
             how the last one ended, into a region of their own, then joins them in a join stage \
             that calls items__media_join with the segments and names the part:\n{}",
            lines.join("\n")
        ),
    }
}

impl Service {
    /// The problems with `specialist`'s design for the parts it makes
    /// longer than one request makes: each with no join stage
    /// ([`unjoined`]).
    pub(crate) fn segment_issues(
        &self,
        specialist: &ProjectSpecialist,
        catalog: &KindCatalog,
    ) -> Vec<String> {
        let ceilings = self.ceilings();
        unjoined(&specialist.graph, &specialist.produces, catalog, &ceilings)
    }

    /// What the agent creator is told of the parts longer than one request
    /// makes ([`segments_text`]); nothing when the kinds can't be read.
    pub(crate) fn segments_text(&self) -> String {
        let Ok((catalog, _)) = self.kinds() else {
            return String::new();
        };
        segments_text(&catalog, &self.ceilings())
    }

    /// Whether the project agent `agent` joins its part `slot` from
    /// segments ([`joins`]).
    pub(crate) fn joins_for(&self, agent: &str, slot: &str) -> bool {
        let hooked = self.hooked(agent);
        self.project_specialist(agent)
            .is_some_and(|specialist| joins(&specialist.graph, slot))
            || hooked.is_some_and(|hookup| crate::run::sets::joins(&hookup, slot))
    }

    /// Whether some project agent that makes `kind` joins its part `slot`
    /// from segments ([`joins`]).
    pub(crate) fn joined_by_any(&self, kind: &KindId, slot: &str) -> bool {
        let hooked = self.hooked_agents().into_iter();
        let mut long = hooked.filter(|hookup| hookup.for_kind == *kind);
        self.project_specialists().iter().any(|specialist| {
            let makes = specialist.produces.iter().any(|made| made.kind == *kind);
            makes && joins(&specialist.graph, slot)
        }) || long.any(|hookup| crate::run::sets::joins(&hookup, slot))
    }
}

#[cfg(test)]
mod tests;
