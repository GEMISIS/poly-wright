//! The first step of a new project: an invitation, and a structure the
//! user approves.
//!
//! A new project is set up with its agents, its panels, its toolchain and
//! at most a hello-world skeleton, and no items: nothing is made for the
//! user that they did not ask for. An empty canvas can freeze, so once
//! setting up is over the Project Agent posts one invitation
//! ([`Service::offer_first_step`]), a notice and not a question: the
//! panels' agent buttons start their agents, when they do, and the user
//! can tell it what to make first, or describe the whole project for a
//! proposal of its first items and tasks. It is posted once, as setting up
//! finishes: a restart finds setting up finished and posts nothing.
//!
//! It says only what is true ([`invitation`]). In the live run of
//! 2026-11-11 every agent of the setup was refused, five of six panels had
//! no agent button, and the invitation still began "Each panel's buttons
//! start its agents." The buttons are spoken of only when the panels have
//! some and every one starts an agent the project has. When agents of the
//! setup could not be made, the set-up notice just before it has named
//! them and said how to make them again
//! ([`crate::setup_agents::set_up_notice`]); the invitation adds only what
//! that leaves out, as a warning: once one is made, the user is offered to
//! update the panels for it ([`Service::offer_panel_update`]), which needs
//! the project's jobs to compare against, so it is said only when they are
//! there.
//!
//! It was a question once, "Describe what you are making", waiting for a
//! free-text answer. In a live run (2026-11-10) a setup that made the
//! project's kinds, six agents and six panels still asked it, of a user who
//! had just described the project to the Project Creator, and in the CLI
//! (where a plain message answers the latest free-text question) the
//! user's next request, to make a tile set, was taken as the answer and
//! became a structure proposal. A notice waits for nothing, so the next
//! message is whatever the user meant by it.
//!
//! When the user describes what they are making rather than asking for
//! one thing, the Project Agent's ordinary turn calls `propose_structure`
//! with the items to make first, the panels to build and the first tasks.
//! Its own question is the gate: nothing exists until the user says
//! "Create it". That is enforced, not left to the model: in a round that
//! proposes, and while a proposal waits for its answer, every tool that
//! creates, changes or starts something is refused ([`AWAITS_ANSWER`]).
//! A panel the project already has is never proposed again, since "Create
//! it" would have the designer rewrite it. Accepting saves the items (empty, through the store, so
//! they can be undone), has the panel designer build the panels in one
//! task, and lists the first tasks for the user to start one by one: no
//! paid run starts from the one click. The question says only what this
//! proposal does ([`accept_effect`]): one that proposes no panel never
//! mentions the panel designer. "Change something" sends the user's words
//! back to the agent, which proposes again.

use std::collections::BTreeSet;
use std::sync::Arc;

use polywright_backend::tools::{ProposeStructureArgs, SaveItemArgs};
use polywright_core::conversation::{
    ConversationKind, CreatorMode, MessageContent, NoticeTone, Question, QuestionOption, Role,
};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::item::ItemKey;
use polywright_core::kind::KindCatalog;
use polywright_core::{ConversationId, QuestionId};

use crate::conversation::Purpose;
use crate::fence::MAX_NEW_PANELS;
use crate::generate::NO_DESIGNER;
use crate::panels::PANEL_DESIGNER;
use crate::service::Service;
use crate::setup_flow::setup_args;
use crate::starting::FIX_PROPOSAL;
use crate::tasks::After;
use crate::turn::conversation;

/// How the invitation starts when the panels have agent buttons and each
/// starts an agent the project has.
pub(crate) const PANEL_BUTTONS: &str = "Your panels' agent buttons start their agents.";

/// What the invitation says when agents of the setup could not be made
/// and the user will be offered to update the panels for each once it is
/// made. Which ones, and how to make them, the set-up notice just before
/// it says.
pub(crate) const PANELS_OFFERED: &str = "Once an agent that could not be made is made, I'll \
    offer to add it to the panels.";

/// The invitation a new project gets once it is set up, after
/// [`PANEL_BUTTONS`] and [`PANELS_OFFERED`] when they are true. Only the proposal waits for the
/// user's approval: under Autonomous autonomy a plain request is acted on
/// at once (in the live run of 2026-11-11 the Project Agent saved a tile
/// set and started its draw), so the invitation promises nothing more.
pub(crate) const INVITE: &str = "Tell me what to make first, or describe the whole project and \
    I'll propose its first items and tasks for your approval before anything is created.";

/// Why a tool that creates, changes or starts something is refused while a
/// structure is proposed.
pub(crate) const AWAITS_ANSWER: &str = "The proposal is waiting for the user's answer: nothing \
    is created or started until they accept it. Say what you would do, and wait for their answer.";

/// The tools refused while a structure is proposed ([`AWAITS_ANSWER`]):
/// each creates, changes or starts something.
pub(crate) const FENCED: [&str; 11] = [
    polywright_backend::tools::DISPATCH_SPECIALIST,
    polywright_backend::tools::FOLLOW_UP_TASK,
    polywright_backend::tools::CREATE_SPECIALIST,
    polywright_backend::tools::SAVE_ITEM,
    polywright_backend::tools::COPY_ITEM,
    polywright_backend::tools::MERGE_ITEMS,
    polywright_backend::tools::PLACE_OUTPUT,
    polywright_backend::tools::KEEP_ATTACHMENT,
    polywright_backend::tools::EDIT_PANEL,
    polywright_backend::tools::RESTORE_PANEL,
    polywright_backend::tools::PROPOSE_PANEL,
];

/// How the card listing the first tasks starts.
pub(crate) const FIRST_TASKS: &str = "First tasks, when you're ready:";

/// How the card listing the first tasks ends.
pub(crate) const START_ONE: &str = "Ask for one by name to start it.";

/// The title of the panel designer's task for the structure's panels.
pub(crate) const PANELS_TITLE: &str = "Build the first panels";

/// Why a structure with nothing in it is refused.
pub(crate) const EMPTY_STRUCTURE: &str = "propose at least one item, panel or task";

/// The structure the Project Agent proposed, as the user was asked to
/// confirm it.
#[derive(Debug, Clone)]
pub(crate) struct StructureProposal {
    /// What was proposed.
    pub(crate) args: ProposeStructureArgs,
}

impl Service {
    /// Invite a new project to its first step in `home`, the Project
    /// Agent's conversation. Setting up finishes once, so this runs once; a
    /// project that already existed gets nothing.
    pub(crate) fn offer_first_step(&self, home: &ConversationId) {
        let Some(record) = self.creation_record() else {
            return;
        };
        if record.mode != CreatorMode::NewProject {
            return;
        }
        let failed = !record.failed_agents().is_empty();
        // The offer compares the project with what its jobs saw.
        let offered = failed && self.store.load_jobs().ok().flatten().is_some();
        let text = invitation(self.panel_buttons(), offered);
        let tone = match offered {
            true => NoticeTone::Warning,
            false => NoticeTone::Success,
        };
        {
            let mut state = self.state();
            let Some(conversation) = state.conversations.get_mut(home) else {
                return;
            };
            if conversation.kind != ConversationKind::ProjectAgent {
                return;
            }
            let notice = MessageContent::Notice { text, tone };
            self.post(home, conversation, Role::Agent, notice);
        }
    }

    /// Whether the project's panels have agent buttons (`ctl.invoke`),
    /// and each starts an agent the project has: a built-in one or its
    /// own. One naming an agent there is none of starts nothing.
    pub(crate) fn panel_buttons(&self) -> bool {
        let agents = self.button_agents();
        let panels = crate::gaps::project_panels(&self.project.root);
        let mut started = panels
            .iter()
            .flat_map(|(spec, _)| crate::panel_look::started_agents(spec))
            .peekable();
        started.peek().is_some() && started.all(|agent| agents.iter().any(|known| known == agent))
    }

    /// Why the tool `name`, called in `id` in a round whose calls include a
    /// proposal (`proposing`), is refused: it creates, changes or starts
    /// something while a structure is proposed, in that round or waiting
    /// for the user's answer.
    pub(crate) fn awaits_answer(
        &self,
        id: &ConversationId,
        name: &str,
        proposing: bool,
    ) -> Option<&'static str> {
        if !FENCED.contains(&name) {
            return None;
        }
        let waiting = || {
            self.state()
                .conversations
                .get(id)
                .is_some_and(|conversation| {
                    conversation.outstanding.iter().any(|outstanding| {
                        outstanding
                            .asked
                            .as_ref()
                            .is_some_and(|asked| matches!(asked.purpose, Purpose::Structure(_)))
                    })
                })
        };
        (proposing || waiting()).then_some(AWAITS_ANSWER)
    }

    /// propose_structure: ask the user to confirm the proposal.
    pub(crate) fn propose_structure(
        &self,
        id: &ConversationId,
        call: &str,
        args: ProposeStructureArgs,
    ) -> Result<Option<String>, String> {
        let problems = self.structure_problems(&args);
        if !problems.is_empty() {
            return Err(format!("{FIX_PROPOSAL}\n- {}", problems.join("\n- ")));
        }
        let proposal = StructureProposal { args };
        let name = match self.manifest() {
            Some(manifest) => manifest.name,
            None => self.project.name.clone(),
        };
        let question = structure_question(&proposal, &name);
        self.pose(id, call, question, Purpose::Structure(proposal));
        Ok(None)
    }

    /// What is wrong with the proposal `args`, a line each: an item of a
    /// kind the project lacks, or one there is already, an id that is no
    /// id, too many panels, a panel the project has already, a task for a
    /// specialist nobody knows, or nothing at all.
    pub(crate) fn structure_problems(&self, args: &ProposeStructureArgs) -> Vec<String> {
        let mut problems = Vec::new();
        if args.items.is_empty() && args.panels.is_empty() && args.tasks.is_empty() {
            problems.push(EMPTY_STRUCTURE.to_string());
        }
        let kinds: BTreeSet<String> = self
            .store
            .load_kinds()
            .unwrap_or_default()
            .iter()
            .map(|kind| kind.id.to_string())
            .collect();
        let mut seen = BTreeSet::new();
        for item in &args.items {
            let key = format!("{}/{}", item.kind, item.item);
            if !kinds.contains(&item.kind) {
                problems.push(format!(
                    "{key}: the project has no kind \"{}\"; its kinds are {}",
                    item.kind,
                    kinds.iter().cloned().collect::<Vec<_>>().join(", ")
                ));
                continue;
            }
            let Ok(parsed) = ItemKey::parse(&key) else {
                problems.push(format!(
                    "{key}: an item's id is lowercase letters, digits, - and _"
                ));
                continue;
            };
            if !seen.insert(key.clone()) {
                problems.push(format!("{key} is proposed twice"));
            } else if self.store.load_item(&parsed).ok().flatten().is_some() {
                problems.push(format!("{key} is an item already"));
            }
        }
        if args.panels.len() > MAX_NEW_PANELS {
            problems.push(format!(
                "at most {MAX_NEW_PANELS} panels, one per tool or editor; {} were proposed",
                args.panels.len()
            ));
        }
        let mut ids = BTreeSet::new();
        let existing = self.existing_panels();
        for panel in &args.panels {
            let id = panel.id.trim();
            let plain = !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !plain {
                problems.push(format!(
                    "the panel id \"{id}\" is not lowercase letters, digits and dashes"
                ));
            } else if !ids.insert(id.to_string()) {
                problems.push(format!("the panel {id} is proposed twice"));
            } else if existing.contains(id) {
                problems.push(format!(
                    "the panel {id} exists already; propose only new panels, and ask the \
                     panel_designer to change one the project has"
                ));
            }
        }
        for task in &args.tasks {
            let Some(specialist) = task.specialist.as_deref().map(str::trim) else {
                continue;
            };
            if specialist.is_empty() {
                continue;
            }
            if self.catalog.specialist(specialist).is_none()
                && self.project_specialist(specialist).is_none()
            {
                problems.push(format!(
                    "the task \"{}\" names no specialist the project has: \"{specialist}\"",
                    task.title
                ));
            }
        }
        problems
    }

    /// The user accepted the structure `proposal` for `call` in `id`: save
    /// its items, have the panel designer build its panels, list its tasks,
    /// and tell the agent what happened. Runs off the dispatcher, since
    /// starting a task runs git.
    pub(crate) fn structure_accepted(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: &Question,
        proposal: StructureProposal,
        choice: &str,
    ) {
        self.decided(id, question, choice, DecisionStatus::Accepted);
        let args = proposal.args;
        let (mut made, mut failed) = (Vec::new(), Vec::new());
        let kinds = self.store.load_kinds().unwrap_or_default();
        for item in &args.items {
            let key = format!("{}/{}", item.kind, item.item);
            let mut fields = item.fields.clone();
            if let Some(name) = item
                .name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
            {
                let kind = kinds.iter().find(|kind| kind.id.as_str() == item.kind);
                let schema = kind.and_then(|kind| serde_json::to_value(kind).ok());
                let has = |field: &str| {
                    schema
                        .as_ref()
                        .and_then(|kind| kind["fields"]["properties"].get(field))
                        .is_some()
                };
                for field in ["name", "title"] {
                    if has(field) && !fields.contains_key(field) {
                        fields.insert(field.to_string(), serde_json::Value::String(name.into()));
                        break;
                    }
                }
            }
            let save = SaveItemArgs {
                kind: item.kind.clone(),
                item: item.item.clone(),
                fields,
                links: Vec::new(),
                text: None,
            };
            match self.save_item(&save) {
                Ok(_) => made.push(key),
                Err(why) => failed.push(format!("{key}: {why}")),
            }
        }
        let mut lines = Vec::new();
        if !made.is_empty() {
            lines.push(format!("Items saved: {}.", made.join(", ")));
        }
        if !failed.is_empty() {
            lines.push(format!("Items not saved: {}.", failed.join("; ")));
        }
        if !args.panels.is_empty() {
            let ids: Vec<String> = args.panels.iter().map(|panel| panel.id.clone()).collect();
            let mut dispatch = setup_args(PANEL_DESIGNER, PANELS_TITLE, panels_task(&args, &made));
            dispatch.new_panels = ids.clone();
            dispatch.items = made.clone();
            let designer = self.catalog.specialist(PANEL_DESIGNER).cloned();
            let started = designer
                .ok_or_else(|| NO_DESIGNER.to_string())
                .and_then(|definition| {
                    self.begin_call(id, call, dispatch, After::Report, definition)
                });
            match started {
                Ok(task) => lines.push(format!(
                    "The panel designer is building the panels {} (task {}).",
                    ids.join(", "),
                    task.0
                )),
                Err(problem) => lines.push(format!(
                    "The panels couldn't be started: {problem} Ask for them any time."
                )),
            }
        }
        if !args.tasks.is_empty() {
            let listed: Vec<String> = args
                .tasks
                .iter()
                .enumerate()
                .map(|(at, task)| {
                    let who = task
                        .specialist
                        .as_deref()
                        .map(str::trim)
                        .filter(|who| !who.is_empty())
                        .map(|who| format!(" ({who})"))
                        .unwrap_or_default();
                    format!(
                        "{}. {}{who}: {}",
                        at + 1,
                        task.title.trim(),
                        task.what.trim()
                    )
                })
                .collect();
            let text = format!("{FIRST_TASKS}\n{}\n{START_ONE}", listed.join("\n"));
            let mut state = self.state();
            let conversation = conversation(&mut state, id);
            self.post(
                id,
                conversation,
                Role::System,
                MessageContent::Notice {
                    text,
                    tone: NoticeTone::Success,
                },
            );
            lines.push(format!(
                "The first tasks are listed for the user to start one by one; none was started: {}.",
                args.tasks
                    .iter()
                    .map(|task| task.title.trim())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        lines.push("Nothing else was created or started.".to_string());
        self.complete(id, call, lines.join("\n"), false);
    }

    /// The user wants the structure changed (`choice`): the agent hears
    /// what they said, and proposes again.
    pub(crate) fn structure_declined(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: &Question,
        choice: &str,
    ) {
        self.decided(id, question, choice, DecisionStatus::Rejected);
        self.complete(
            id,
            call,
            format!(
                "The user wants to change something: {choice}\nPropose the structure again with \
                 propose_structure, changed as they ask."
            ),
            false,
        );
    }

    /// The folders the project's own kinds keep their files in, relative to
    /// the project root, each without a trailing slash.
    pub(crate) fn kind_folders(&self) -> Vec<String> {
        self.store
            .load_kinds()
            .unwrap_or_default()
            .into_iter()
            .filter(|kind| !KindCatalog::is_core(kind.id.as_str()))
            .filter_map(|kind| kind.layout.map(|layout| layout.folder))
            .map(|folder| folder.trim().trim_matches('/').to_string())
            .filter(|folder| !folder.is_empty())
            .collect()
    }
}

/// The invitation: [`PANEL_BUTTONS`] when the panels' agent `buttons` all
/// start the project's agents, [`PANELS_OFFERED`] when agents of the setup
/// failed and will be `offered` to the panels once made, then [`INVITE`].
pub(crate) fn invitation(buttons: bool, offered: bool) -> String {
    let said = [
        (buttons, PANEL_BUTTONS),
        (offered, PANELS_OFFERED),
        (true, INVITE),
    ];
    let said: Vec<&str> = said
        .into_iter()
        .filter_map(|(true_now, words)| true_now.then_some(words))
        .collect();
    said.join(" ")
}

/// The confirmation question for `proposal`, in the project `name`: what
/// it holds, and exactly what accepting does.
pub(crate) fn structure_question(proposal: &StructureProposal, name: &str) -> Question {
    let args = &proposal.args;
    let mut text = format!(
        "Create this structure for {name}?\n\n{}",
        args.summary.trim()
    );
    if !args.items.is_empty() {
        let items: Vec<String> = args
            .items
            .iter()
            .map(|item| {
                let called = item
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|called| !called.is_empty())
                    .map(|called| format!(": {called}"))
                    .unwrap_or_default();
                format!("- {}/{}{called}", item.kind, item.item)
            })
            .collect();
        text.push_str(&format!("\n\nItems:\n{}", items.join("\n")));
    }
    if !args.panels.is_empty() {
        let panels: Vec<String> = args
            .panels
            .iter()
            .map(|panel| {
                format!(
                    "- {} ({}): {}",
                    panel.title.trim(),
                    panel.id,
                    panel.what.trim()
                )
            })
            .collect();
        text.push_str(&format!("\n\nPanels:\n{}", panels.join("\n")));
    }
    if !args.tasks.is_empty() {
        let tasks: Vec<String> = args
            .tasks
            .iter()
            .map(|task| {
                let who = task
                    .specialist
                    .as_deref()
                    .map(str::trim)
                    .filter(|who| !who.is_empty())
                    .map(|who| format!(" ({who})"))
                    .unwrap_or_default();
                format!("- {}{who}: {}", task.title.trim(), task.what.trim())
            })
            .collect();
        text.push_str(&format!("\n\nFirst tasks:\n{}", tasks.join("\n")));
    }
    text.push_str(&format!("\n\n{}", accept_effect(args)));
    Question {
        id: QuestionId::generate(),
        prompt: text,
        options: vec![
            QuestionOption {
                label: "Create it".to_string(),
                description: create_it(args),
            },
            QuestionOption {
                label: "Change something".to_string(),
                description: "Tell the Project Agent what to change first.".to_string(),
            },
        ],
        recommended: None,
        allow_free_text: true,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Product,
        impact: Impact::High,
    }
}

/// How what accepting a structure does ends.
pub(crate) const NOTHING_RUNS: &str = "Nothing runs until you ask.";

/// What accepting the structure `args` does, from what it proposes: a
/// structure with no panel never mentions the panel designer. A proposal
/// always has something in it ([`EMPTY_STRUCTURE`]).
pub(crate) fn accept_effect(args: &ProposeStructureArgs) -> String {
    let does = proposed(
        args,
        [
            "saves the items (empty, for you and the agents to fill)",
            "has the panel designer build the panels",
            "lists the tasks for you to start one by one",
        ],
    );
    format!("Accepting {}. {NOTHING_RUNS}", joined(&does))
}

/// What the "Create it" option of the structure `args` says it does.
pub(crate) fn create_it(args: &ProposeStructureArgs) -> String {
    let does = joined(&proposed(
        args,
        ["save the items", "build the panels", "list the tasks"],
    ));
    let mut chars = does.chars();
    let first: String = chars
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .collect();
    format!("{first}{}.", chars.as_str())
}

/// Of `[items, panels, tasks]`, what `args` proposes.
fn proposed(args: &ProposeStructureArgs, said: [&'static str; 3]) -> Vec<&'static str> {
    let has = [
        !args.items.is_empty(),
        !args.panels.is_empty(),
        !args.tasks.is_empty(),
    ];
    said.into_iter()
        .zip(has)
        .filter_map(|(said, has)| has.then_some(said))
        .collect()
}

/// `parts`, at least one, as a list in a sentence: "a", "a and b",
/// "a, b and c".
fn joined(parts: &[&str]) -> String {
    let (last, rest) = parts.split_last().unwrap_or((&"", &[]));
    match rest.is_empty() {
        true => (*last).to_string(),
        false => format!("{} and {last}", rest.join(", ")),
    }
}

/// The panel designer's task for the structure's panels: each with what it
/// shows and edits, bound to the items just made.
pub(crate) fn panels_task(args: &ProposeStructureArgs, made: &[String]) -> String {
    let panels: Vec<String> = args
        .panels
        .iter()
        .map(|panel| {
            format!(
                "- {} ({}): {}",
                panel.title.trim(),
                panel.id,
                panel.what.trim()
            )
        })
        .collect();
    let mut text = format!(
        "Build the first panels of this project, one per tool or editor, as the user approved \
         them:\n{}",
        panels.join("\n")
    );
    if !made.is_empty() {
        text.push_str(&format!(
            "\n\nBind each panel to the project's real items, which were just made and are \
             empty until the user and the agents fill them: {}.",
            made.join(", ")
        ));
    }
    text
}

#[cfg(test)]
mod tests;
