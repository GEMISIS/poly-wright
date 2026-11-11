//! What a plan task is asked, and the graph it runs: one text stage that
//! answers with JSON for the values the item's spec lacks.
//!
//! The graph is built here from the agent's design, as a drawing job's is
//! ([`crate::job_graph`]): it keeps the design's inputs, its references
//! (the regions that take pictures) and its text model, which the plan
//! runs on (the open role's list, when the design declares none), and
//! none of its media stages. Its one stage may only submit its answer, at
//! a low iteration cap, held to the schema of exactly the missing
//! parameters, each described as the contract describes it.
//!
//! ```mermaid
//! flowchart LR
//!   spec["spec_needed: the item, the part, what it lacks"] --> plan["plan_spec (plan model)"]
//!   task["task: what the user asked"] --> plan
//!   plan -->|submit_output| answer["JSON of exactly the missing values"]
//! ```

use std::fmt::Write as _;

use panel_spec::contract::{self, Contract, ContractError, ContractRef};
use panel_spec::schema::humanize;
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindDef, PartSlot, spec_field};
use serde_json::{Map, Value, json};

use super::SPEC;
use crate::context_mcp::OWN_TOOLS;
use crate::job_graph::{Kept, kept, permissions, plan_model, routing, text_model};
use crate::mend::RepairDiff;

/// The plan task's one stage.
pub(crate) const STAGE: &str = "plan_spec";

/// The most turns the plan takes: it reads what it is sent and answers.
pub(crate) const MAX_ITERATIONS: u32 = 4;

/// What a plan task asks for: the item, the part, and the values its spec
/// lacks that the item gives.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ask {
    /// The item, as its record is now.
    pub(crate) item: ItemRecord,
    /// Its kind's name and what the kind is.
    pub(crate) kind: (String, String),
    /// The part's slot.
    pub(crate) slot: PartSlot,
    /// The contract the part holds to.
    pub(crate) contract: ContractRef,
    /// The parameters to plan, by their contract names.
    pub(crate) params: Vec<String>,
    /// The item's field each parameter is kept in, in the same order.
    pub(crate) fields: Vec<String>,
    /// What the contract found wrong.
    pub(crate) errors: Vec<ContractError>,
}

impl Ask {
    /// The plan for `item` (of the kind `def`) of the values `params` its
    /// `slot`'s spec (holding to `contract`) lacks, `errors` what was
    /// found.
    pub(crate) fn new(
        (item, def): (&ItemRecord, &KindDef),
        (slot, contract): (&PartSlot, ContractRef),
        params: Vec<String>,
        errors: &[ContractError],
    ) -> Self {
        let fields = params
            .iter()
            .map(|param| spec_field(def, &slot.name, param))
            .collect();
        Self {
            item: item.clone(),
            kind: (def.name.clone(), def.description.clone()),
            slot: slot.clone(),
            contract,
            params,
            fields,
            errors: errors.to_vec(),
        }
    }

    /// The task's title, for both its steps: "Plan Forest Temple's tiles,
    /// then draw its sheet". The item names the part, never the slot, which
    /// a designer may name like the field ("Plan the tiles's tiles", live
    /// run 15); the slot only says what is made.
    pub(crate) fn title(&self) -> String {
        let pictures = self
            .slot
            .accepts
            .iter()
            .any(|mime| mime.starts_with("image/"));
        let verb = if pictures { "draw" } else { "make" };
        format!(
            "Plan {}'s {}, then {verb} its {}",
            name_of(&self.item),
            words(&self.params),
            self.slot.name
        )
    }

    /// The schema its answer holds to.
    pub(crate) fn schema(&self) -> Value {
        schema_of(self.contract.contract, &self.params)
    }

    /// What the plan is sent in [`SPEC`]: the item, its part and what it
    /// lacks, each value's field and what it is; and, when an answer was
    /// refused before, what was wrong with it (`told`).
    pub(crate) fn text(&self, told: &[RepairDiff]) -> String {
        let mut text = String::from("The item: ");
        crate::items::describe(&mut text, &self.item, "");
        let (name, about) = &self.kind;
        let _ = write!(text, "It is a {name}");
        if !about.is_empty() {
            let _ = write!(text, ": {about}");
        }
        let given = Value::Object(self.slot.spec.clone());
        let _ = write!(
            text,
            ".\nIts {} part holds to {}: {}. What the kind gives its spec: {}.\n\
             What the part lacks, which this item gives, each kept in the item's field named:\n",
            self.slot.name,
            self.contract,
            self.contract.contract.summary(),
            contract::describe(&given),
        );
        let schema = self.schema();
        for (param, field) in self.params.iter().zip(&self.fields) {
            let about = schema["properties"][param]["description"]
                .as_str()
                .unwrap_or_default();
            let _ = writeln!(text, "- {param} (the field {field}): {about}");
        }
        let _ = write!(
            text,
            "What PolyWright found:\n{}\nPropose exactly {} for this item, fitting its name, \
             its fields and what the task asks.",
            contract::lines(&self.errors),
            self.params.join(", ")
        );
        if !told.is_empty() {
            let told = serde_json::to_string_pretty(told).unwrap_or_default();
            let _ = write!(
                text,
                "\n\nYour last answer was refused. Fix exactly what each check says, and keep \
                 what held:\n{told}"
            );
        }
        text
    }
}

/// What the user calls `item`: its name ([`polywright_context::registry::name_of`]),
/// else the last part of its key (`mira` for `dancer/mira`), never the whole
/// `kind/key` path in a possessive.
pub(crate) fn name_of(item: &ItemRecord) -> String {
    polywright_context::registry::name_of(item).unwrap_or_else(|| {
        let id = &item.id.0;
        id.rsplit('/').next().unwrap_or(id).to_owned()
    })
}

/// `params` as words: "tiles", "tile size and tiles".
pub(crate) fn words(params: &[String]) -> String {
    let named: Vec<String> = params
        .iter()
        .map(|param| humanize(param).to_lowercase())
        .collect();
    match named.as_slice() {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => named.concat(),
    }
}

/// The schema of an answer giving exactly `params` of `contract`'s spec,
/// each as the contract describes it.
pub(crate) fn schema_of(contract: Contract, params: &[String]) -> Value {
    let all = contract.spec_schema();
    let properties: Map<String, Value> = params
        .iter()
        .filter_map(|param| Some((param.clone(), all["properties"].get(param)?.clone())))
        .collect();
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": params,
        "properties": properties,
    })
}

/// The graph a plan for `ask` runs, from the agent's `design`.
pub(crate) fn build(design: &Value, ask: &Ask) -> Value {
    let says = "What PolyWright needs before the part can be made: the item, its part's \
                contract and the values its spec lacks.";
    let Kept {
        inputs,
        mut regions,
        ..
    } = kept(design, (SPEC, says), &[SPEC, "conversation"]);
    regions.extend([
        json!({"name": SPEC, "kind": "pinned", "budget": "6%", "volatility": "stable"}),
        json!({"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 10},
               "budget": "6%"}),
    ]);
    let model = plan_model(text_model(design).unwrap_or_else(|| json!({})));
    let names = ask.params.join(", ");
    let item = ask.item.key();
    json!({
        "title": design["title"],
        "description": design["description"],
        "entry": STAGE,
        "tool_permissions": permissions(),
        "inputs": inputs,
        "layout": {"total_budget_tokens": 0, "regions": regions},
        "stages": [{
            "name": STAGE,
            "description": format!("Plan {item}'s {} values: {names}", ask.slot.name),
            "model": model,
            "mode": "output",
            "tools": ["submit_output"],
            OWN_TOOLS: true,
            "max_iterations": MAX_ITERATIONS,
            "allow_complete": true,
            "require_output": true,
            "tool_routing": routing(),
            "output": {
                "format": "json",
                "schema": ask.schema(),
                "instructions": format!(
                    "One JSON object holding exactly {names}, as the schema says, written \
                     whole as the text of submit_output's `content`."
                ),
            },
            "system_prompt": format!(
                "You work for PolyWright. Before {item}'s {slot} part can be made, its spec \
                 needs values the item gives and doesn't have yet: {names}. `{SPEC}` says what \
                 the item is, what the part holds to and what it lacks; `task` says what the \
                 user asked for. Propose those values, fitting the item and the request, and \
                 submit them with submit_output: one JSON object with exactly {names}, as the \
                 output's schema says. Never ask the user, never make a file, and never answer \
                 anything else.",
                slot = ask.slot.name,
            ),
        }],
        "edges": [],
    })
}
