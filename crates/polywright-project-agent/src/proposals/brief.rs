//! Whether a proposal's brief holds together, before it is kept and shown:
//! what the proposer wrote names a panel it may propose, a component the
//! catalog has, and, for each thing the project is to get first, something
//! that can be made and is not there already. A brief with a problem is
//! sent back with every problem, so the proposer fixes it in one write.

use std::collections::BTreeSet;

use panel_spec::catalog::Catalog;
use panel_spec::model::ModelInfo;
use polywright_core::kind::COMMAND;
use polywright_core::panel;
use polywright_core::panel_proposal::{NeedFirst, PanelProposal, ProposalBrief};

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
        let mut kinds: BTreeSet<&str> = BTreeSet::new();
        let mut commands: BTreeSet<String> = BTreeSet::new();
        for (at, need) in needs.iter().enumerate() {
            let mut say = |problem: String| problems.push(format!("needs_first[{at}]: {problem}"));
            match need {
                NeedFirst::Kind { id, fields, .. } => {
                    if !plain_id(id) {
                        say(format!(
                            "{id:?} is not a kind id; use a short lowercase word."
                        ));
                    } else if model.kind(id).is_some() || !kinds.insert(id.as_str()) {
                        say(format!(
                            "the project already keeps a kind {id}; bind it, and leave it out here."
                        ));
                    }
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
                    if model.kind(kind).is_none() && !kinds.contains(kind.as_str()) {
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
                NeedFirst::Task { specialist, .. } => {
                    if !agents.iter().any(|agent| agent == specialist) {
                        say(format!(
                            "there is no agent {specialist}; name one of {}.",
                            agents.join(", ")
                        ));
                    }
                }
            }
        }
        problems
    }
}
