//! Whether a proposal's brief holds together, before it is kept and shown:
//! what the proposer wrote names a panel it may propose, a component the
//! catalog has, and, for each thing the project is to get first, something
//! that can be made and is not there already. A brief with a problem is
//! sent back with every problem, so the proposer fixes it in one write.

use std::collections::{BTreeMap, BTreeSet};

use panel_spec::catalog::Catalog;
use panel_spec::model::{KindInfo, ModelInfo};
use panel_spec::shape::Shape;
use polywright_core::kind::COMMAND;
use polywright_core::panel;
use polywright_core::panel_proposal::{ItemSketch, NeedFirst, PanelProposal, ProposalBrief};
use serde_json::Value;

use super::draft::sketched_info;
use crate::service::Service;

/// What a brief that doesn't hold together is sent back under.
pub(crate) const FIX_BRIEF: &str = "The proposal wasn't kept. Fix each of these and call \
    set_proposal again with the whole proposal:";

/// What a brief that was kept says.
pub(crate) const KEPT: &str = "Kept, and shown to the user. Now call draft_panel with the \
    panel's whole spec, so they see it drawn.";

/// Whether `id` can name a kind, an item or a command: 1 to 64 lowercase
/// letters, digits, `-` and `_`, starting with a letter or a digit.
pub(crate) fn plain_id(id: &str) -> bool {
    let first = id.bytes().next();
    (1..=64).contains(&id.len())
        && first.is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// The key of the command a need or a draft names by `id`.
pub(crate) fn command_key(id: &str) -> String {
    format!("{COMMAND}/{id}")
}

/// Whether `value` is one a field of `shape` holds.
fn fits(shape: &Shape, value: &Value) -> bool {
    match shape {
        Shape::Text => value.is_string(),
        Shape::Number => value.is_number(),
        Shape::Bool => value.is_boolean(),
        Shape::Enum(choices) => value
            .as_str()
            .is_some_and(|said| choices.iter().any(|choice| choice == said)),
        _ => true,
    }
}

/// What is wrong with the values and links `item` of `kind` is sketched
/// with, against the kind as `info` has it; `there` says whether an item
/// is in the project or made before this one.
fn sketch_problems(
    kind: &str,
    item: &ItemSketch,
    info: &KindInfo,
    there: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let id = &item.id;
    let fields = item.fields.iter().filter_map(|(field, value)| {
        match info.record.field(&format!("/{field}")) {
            None => Some(format!(
                "{kind}/{id} sets {field}, which a {kind} does not hold; its fields are {}.",
                info.record.field_names().join(", ")
            )),
            Some(shape) if !fits(&shape, value) => Some(format!(
                "{kind}/{id} sets {field} to {value}, which is not what the field holds; \
                 write the value the project's code or files have for it."
            )),
            Some(_) => None,
        }
    });
    let linked = item.linked();
    let links = linked.iter().flat_map(|(name, to)| {
        let names: Vec<&str> = info.links.keys().map(String::as_str).collect();
        let Some(known) = info.links.get(name) else {
            return vec![format!(
                "{kind}/{id} links by {name:?}, which a {kind} does not have; its links are \
                 {}. A new kind gets a link from a field that holds link:<kind>.",
                names.join(", ")
            )];
        };
        if to.is_empty() {
            return vec![format!(
                "{kind}/{id} links {name} to nothing; write the item it points at as kind/id, \
                 or a list of them."
            )];
        }
        let wrong = |to: &String| {
            let of = to.split_once('/').map(|(of, _)| of);
            match known.target.as_deref() {
                Some(wanted) if of != Some(wanted) => Some(format!(
                    "{kind}/{id} links {name} to {to}, which is not a {wanted}."
                )),
                _ if !there(to) => Some(format!(
                    "{kind}/{id} links {name} to {to}, which is not there; list the item it \
                     links to before it."
                )),
                _ => None,
            }
        };
        to.iter().filter_map(wrong).collect()
    });
    fields.chain(links).collect()
}

impl Service {
    /// What is wrong with `brief`, written for `proposal`: nothing when it
    /// may be kept.
    pub(crate) fn brief_problems(
        &self,
        proposal: &PanelProposal,
        brief: &ProposalBrief,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        for (name, text) in [("title", &brief.title), ("purpose", &brief.purpose)] {
            if text.trim().is_empty() {
                problems.push(format!("{name}: say it; it is empty."));
            }
        }
        if brief.sections.is_empty() {
            problems.push("sections: list each part of the panel; there is none.".to_owned());
        }
        problems.extend(self.panel_id_problem(proposal, &brief.panel_id));
        if let Some(main) = &brief.main
            && !Catalog::builtin().components.contains_key(&main.component)
        {
            problems.push(format!(
                "main.component: there is no component {:?}; name one the panel format lists, \
                 such as view.preview_frame.",
                main.component
            ));
        }
        problems.extend(self.needs_problems(&brief.needs_first));
        problems
    }

    /// What is wrong with `id` as the id of the panel `proposal` is for.
    fn panel_id_problem(&self, proposal: &PanelProposal, id: &str) -> Option<String> {
        if !panel::valid_panel_id(id) {
            return Some(format!(
                "panel_id: {id:?} is not a panel id; use 1-64 lowercase letters, digits and dashes."
            ));
        }
        match &proposal.reworks {
            Some(reworked) if reworked != id => Some(format!(
                "panel_id: this proposal reworks the panel {reworked}; keep its id."
            )),
            None if self.panel_there(id) => Some(format!(
                "panel_id: the project already has a panel {id}; pick another id for a new \
                 panel."
            )),
            _ => None,
        }
    }

    /// What is wrong with what `needs` asks the project to get first, in
    /// the order it is made: each need may use what an earlier one makes.
    fn needs_problems(&self, needs: &[NeedFirst]) -> Vec<String> {
        let model = self.model();
        let agents = self.button_agents();
        let mut problems = Vec::new();
        // What the needs so far make.
        let mut kinds: BTreeMap<&str, KindInfo> = BTreeMap::new();
        let mut made: BTreeSet<String> = BTreeSet::new();
        let mut commands: BTreeSet<String> = BTreeSet::new();
        for (at, need) in needs.iter().enumerate() {
            let mut say = |problem: String| problems.push(format!("needs_first[{at}]: {problem}"));
            match need {
                NeedFirst::Kind { id, fields, .. } => {
                    if !plain_id(id) {
                        say(format!(
                            "{id:?} is not a kind id; use a short lowercase word."
                        ));
                    } else if model.kind(id).is_some() || kinds.contains_key(id.as_str()) {
                        say(format!(
                            "the project already keeps a kind {id}; bind it, and leave it out here."
                        ));
                    }
                    for (field, to) in fields
                        .iter()
                        .filter_map(|field| Some((field, field.link()?.0)))
                    {
                        let known = to == id || kinds.contains_key(to) || model.kind(to).is_some();
                        if !known {
                            say(format!(
                                "the field {} of {id} links to a kind {to:?} that is not there; \
                                 list that kind first, or name one the project keeps.",
                                field.name
                            ));
                        }
                    }
                    kinds.insert(id.as_str(), sketched_info(fields));
                    if fields.is_empty() {
                        say(format!(
                            "the kind {id} has no fields; list what an item of it holds."
                        ));
                    }
                    let mut names = BTreeSet::new();
                    for field in fields {
                        if !plain_id(&field.name) || !names.insert(&field.name) {
                            say(format!(
                                "the field {:?} of {id} is not a name of its own; use \
                                 snake_case, each once.",
                                field.name
                            ));
                        }
                    }
                }
                NeedFirst::Items {
                    kind,
                    items: wanted,
                    ..
                } => {
                    let info = kinds
                        .get(kind.as_str())
                        .cloned()
                        .or_else(|| model.kind(kind));
                    if info.is_none() {
                        say(format!(
                            "there is no kind {kind}; list it as a kind need before its items."
                        ));
                    }
                    if wanted.is_empty() {
                        say(format!("no {kind} item is named; name each one to make."));
                    }
                    for item in wanted {
                        let key = format!("{kind}/{}", item.id);
                        if !plain_id(&item.id) {
                            say(format!(
                                "{:?} is not an item id; use lowercase letters, digits, - and _.",
                                item.id
                            ));
                        } else if model.item_exists(&key) {
                            say(format!("the project already has {key}; bind it instead."));
                        }
                        let there = |to: &str| model.item_exists(to) || made.contains(to);
                        info.iter()
                            .flat_map(|info| sketch_problems(kind, item, info, &there))
                            .for_each(&mut say);
                        made.insert(key);
                    }
                }
                NeedFirst::Command { id, argv, .. } => {
                    let key = command_key(id);
                    if !plain_id(id) {
                        say(format!(
                            "{id:?} is not a command id; use lowercase letters, digits, - and _."
                        ));
                    } else if model.item_exists(&key) || !commands.insert(key.clone()) {
                        say(format!("the project already has {key}; bind it instead."));
                    }
                    if argv.iter().all(|word| word.trim().is_empty()) {
                        say(format!("the command {id} runs nothing; give its argv."));
                    }
                }
                NeedFirst::LiveView { command, .. } => {
                    if !model.item_exists(command) && !commands.contains(command) {
                        say(format!(
                            "there is no command {command} to run the app with; name one of \
                             the project's commands by key (command/<id>), or list it as a \
                             command need first."
                        ));
                    }
                }
                NeedFirst::Task {
                    specialist, reads, ..
                } => {
                    if !agents.iter().any(|agent| agent == specialist) {
                        say(format!(
                            "there is no agent {specialist}; name one of {}.",
                            agents.join(", ")
                        ));
                    }
                    for key in reads {
                        if !model.item_exists(key) && !made.contains(key) {
                            say(format!(
                                "the task reads {key}, which is not there; name an item the \
                                 project has by key (kind/id), or list it as an items need \
                                 before the task."
                            ));
                        }
                    }
                }
            }
        }
        problems
    }
}
