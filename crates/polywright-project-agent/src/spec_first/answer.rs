//! A plan task's answer, read: checked against the schema of the values
//! it was asked for and against the part's contract with the kind's
//! values, then saved on the item through the store.
//!
//! The save is one change to the item's fields, by the agent in the plan's
//! run ([`Actor::Agent`]), held unless the item is still at the version
//! the answer was checked against and fenced to that item, so the record's
//! `modified_by` names the agent, its version goes one on, the panels
//! showing it refresh, and History can undo it like any other edit.
//!
//! ```mermaid
//! flowchart LR
//!   answer["submit_output: JSON"] --> parse["one JSON object"]
//!   parse --> schema["the missing values' schema"]
//!   schema --> spec["the part's spec: kind's values, then the item's"]
//!   spec -->|holds| save["SetField by the agent, at the item's version"]
//!   parse & schema & spec -->|breaks| refused["refused: what was wrong, for the repair"]
//! ```

use std::collections::BTreeSet;

use panel_spec::contract::{self, ContractError};
use panel_spec::schema::{humanize, validate};
use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_context::{Envelope, RunScope};
use polywright_core::item::ItemRecord;
use polywright_core::kind::spec_field;
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use serde_json::{Map, Value};

use super::graph::{schema_of, words};
use super::{Outcome, Pending};
use crate::mend::Failure;
use crate::service::Service;

/// What a plan's answer came to against the part's spec.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Checked {
    /// It holds: the item with the answer in its fields, and the answer.
    Holds(Box<ItemRecord>, Map<String, Value>),
    /// It breaks the schema or the contract: each problem.
    Breaks(Vec<ContractError>),
}

/// The JSON object `summary` holds first, after anything before it (a
/// fence, a word); what is wrong when it holds none.
pub(crate) fn parse(summary: &str) -> Result<Map<String, Value>, Box<ContractError>> {
    let at = summary.find('{').unwrap_or(summary.len());
    let body = summary.get(at..).unwrap_or_default();
    let mut values = serde_json::Deserializer::from_str(body).into_iter::<Value>();
    match values.next() {
        Some(Ok(Value::Object(values))) => Ok(values),
        _ => Err(Box::new(
            ContractError::new(
                "",
                "one JSON object of the values asked for",
                panel_spec::pointer::describe(&Value::String(summary.to_owned())),
            )
            .fix("answer with submit_output: one JSON object holding exactly the values asked for"),
        )),
    }
}

/// What the plan's card says once `values` were saved on `pending`'s
/// item: each value in a few words, and what runs next.
pub(crate) fn said(pending: &Pending, values: &Map<String, Value>) -> String {
    let parts: Vec<String> = values
        .iter()
        .map(|(param, value)| {
            let name = humanize(param).to_lowercase();
            let Some(list) = value.as_array() else {
                return format!("{name} {value}");
            };
            let names: Vec<&str> = list.iter().filter_map(|one| one["name"].as_str()).collect();
            let mut part = format!("{} {name}", list.len());
            if !names.is_empty() {
                part.push_str(&format!(" ({})", names.join(", ")));
            }
            part
        })
        .collect();
    format!(
        "Planned {}'s {} and saved them on it: {}. Next: {}.",
        pending.item,
        words(&pending.params),
        parts.join("; "),
        pending.args.title
    )
}

impl Service {
    /// When `record` is a plan task, read its answer in `result`, as its
    /// run ended in `status`: checked, saved on the item, its card saying
    /// what was saved; or, refused, what was wrong kept for its repair.
    /// What it came to is kept with the plan. Whether it is a plan task: a
    /// plan's answer is never read as a report.
    pub(crate) fn read_plan(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) -> bool {
        let plans = self.spec_plans();
        let Some(mut pending) = plans.get(&record.id) else {
            return false;
        };
        if *status != TaskStatus::Succeeded {
            return true;
        }
        let outcome = match self.check_plan(&pending, &result.summary) {
            Ok(Checked::Holds(item, values)) => match self.save_plan(record, &pending, *item) {
                Ok(()) => {
                    let said = said(&pending, &values);
                    result.summary = said.clone();
                    Outcome::Saved(said)
                }
                Err(why) => Outcome::Unsaved(why),
            },
            Ok(Checked::Breaks(errors)) => {
                let diffs = crate::mend::diffs(None, None, None, &errors);
                pending.failures.push(Failure {
                    late: false,
                    task: record.id.clone(),
                    diffs,
                });
                Outcome::Refused(format!(
                    "The planned {} didn't hold to the spec:\n{}",
                    words(&pending.params),
                    contract::lines(&errors)
                ))
            }
            Err(why) => Outcome::Unsaved(why),
        };
        pending.outcome = Some(outcome);
        plans.put(&record.id, pending);
        true
    }

    /// `summary`, the plan for `pending`, against the item as it is now:
    /// one JSON object of exactly the values asked for, holding to their
    /// schema, that completes the part's spec over the kind's values and
    /// the item's others. Err when the item or its part is gone.
    pub(crate) fn check_plan(&self, pending: &Pending, summary: &str) -> Result<Checked, String> {
        let (catalog, _) = self.kinds()?;
        let key = &pending.item;
        let gone = || format!("{key} or its {} part is gone", pending.slot);
        let record = self.item(key)?.ok_or_else(gone)?;
        let kind = key.kind.as_str();
        let def = catalog.get(kind);
        let slot = def.and_then(|def| def.parts.iter().find(|part| part.name == pending.slot));
        let contract = slot.and_then(|slot| slot.contract);
        let (Some(def), Some(slot), Some(contract)) = (def, slot, contract) else {
            return Err(gone());
        };
        let values = match parse(summary) {
            Ok(values) => values,
            Err(error) => return Ok(Checked::Breaks(vec![*error])),
        };
        let answer = Value::Object(values.clone());
        let schema = schema_of(contract.contract, &pending.params);
        let wrong = contract::from_schema(validate(&schema, &answer), &answer);
        if !wrong.is_empty() {
            return Ok(Checked::Breaks(wrong));
        }
        let mut item = record;
        for (param, value) in &values {
            let field = spec_field(def, &slot.name, param);
            item.fields.insert(field, value.clone());
        }
        Ok(match catalog.part_spec(kind, &slot.name, &item.fields) {
            Some(Err(errors)) => Checked::Breaks(errors),
            _ => Checked::Holds(Box::new(item), values),
        })
    }

    /// Save `item`'s fields, the plan `record` answered for `pending`, as
    /// one change by the plan's agent in its run, held unless the item is
    /// still at the version it was checked at, and fenced to that item;
    /// why not, when it couldn't be saved.
    pub(crate) fn save_plan(
        &self,
        record: &TaskRecord,
        pending: &Pending,
        item: ItemRecord,
    ) -> Result<(), String> {
        let key = pending.item.to_string();
        let mutation = Mutation::SetField {
            item: key.clone(),
            path: String::new(),
            value: Value::Object(item.fields.clone()),
        };
        let actor = Actor::Agent {
            id: pending.args.specialist.clone(),
            run: Some(record.id.0.clone()),
        };
        let origin = Origin::Run {
            id: record.id.0.clone(),
        };
        let scope = RunScope {
            mutate_items: BTreeSet::from([key.clone()]),
            ..RunScope::default()
        };
        let envelope = Envelope::new(mutation, actor, origin)
            .base(item.version)
            .scope(scope);
        let saved = self.model().apply(envelope);
        saved.map(drop).map_err(|refusal| {
            format!(
                "PolyWright couldn't save {key}'s planned values: {}",
                refusal.panel_error().message
            )
        })
    }
}
