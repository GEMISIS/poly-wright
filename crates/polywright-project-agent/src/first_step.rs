//! The guided first step of a blank project.
//!
//! A new project is set up with its agents, its panels, its toolchain and
//! at most a hello-world skeleton, and no items: nothing is made for the
//! user that they did not ask for. An empty canvas can freeze, so once
//! setting up is over the Project Agent offers one action
//! ([`Service::offer_first_step`]): a question, "Describe what you are
//! making", with no options and room for prose. The offer is kept in the
//! creation record ([`FirstStep`]), so a restart never posts it twice.
//!
//! The answer starts a fenced turn: the Project Agent reads the kinds and
//! the specialists, then calls `propose_structure` with the items to make
//! first, the panels to build and the first tasks. Until the user approves
//! that proposal, every tool that creates, changes or starts something is
//! refused ([`FIRST_STEP_FENCE`]), so nothing exists before they say so. A
//! turn that ends without a proposal says so, and the fence lifts.
//!
//! Accepting saves the items (empty, through the store, so they can be
//! undone), has the panel designer build the panels in one task, and lists
//! the first tasks for the user to start one by one: no paid run starts
//! from the one click. "Change something" sends the user's words back to
//! the agent, which proposes again, fenced again.

use std::collections::BTreeSet;
use std::sync::Arc;

use polywright_backend::tools::{ProposeStructureArgs, SaveItemArgs};
use polywright_core::conversation::{
    ConversationKind, CreatorMode, MessageContent, NoticeTone, Question, QuestionOption, Role,
};
use polywright_core::creation::FirstStep;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::item::ItemKey;
use polywright_core::kind::KindCatalog;
use polywright_core::{ConversationId, QuestionId};

use crate::conversation::{Purpose, Queued};
use crate::fence::MAX_NEW_PANELS;
use crate::generate::NO_DESIGNER;
use crate::panels::PANEL_DESIGNER;
use crate::service::Service;
use crate::setup_flow::setup_args;
use crate::starting::FIX_PROPOSAL;
use crate::tasks::After;
use crate::turn::conversation;

/// The one action a blank project offers once it is set up.
pub(crate) const OFFER: &str = "Describe what you are making. I'll propose the items, panels and \
    first tasks for it; nothing is created until you approve.";

/// How the user's description reaches the Project Agent: the model sees the
/// mark, and knows the turn is the first step.
pub(crate) const FIRST_STEP_MARK: &str = "[first step]";

/// Why a tool that creates, changes or starts something is refused during
/// the first step's turn.
pub(crate) const FIRST_STEP_FENCE: &str = "This is the first step: propose the structure with \
    propose_structure first. Nothing is created or started until the user approves it.";

/// What the user is told when the first step's turn ended with no proposal.
pub(crate) const NOT_PROPOSED: &str = "The Project Agent didn't propose a structure. Answer the \
    question again, or just tell it what to make.";

/// How the card listing the first tasks starts.
pub(crate) const FIRST_TASKS: &str = "First tasks, when you're ready:";

/// How the card listing the first tasks ends.
pub(crate) const START_ONE: &str = "Ask for one by name to start it.";

/// The title of the panel designer's task for the structure's panels.
pub(crate) const PANELS_TITLE: &str = "Build the first panels";

/// Why a structure with nothing in it is refused.
pub(crate) const EMPTY_STRUCTURE: &str = "propose at least one item, panel or task";

/// The tools the first step's turn refuses: each creates, changes or starts
/// something.
pub(crate) const FENCED: [&str; 9] = [
    polywright_backend::tools::DISPATCH_SPECIALIST,
    polywright_backend::tools::FOLLOW_UP_TASK,
    polywright_backend::tools::CREATE_SPECIALIST,
    polywright_backend::tools::SAVE_ITEM,
    polywright_backend::tools::MERGE_ITEMS,
    polywright_backend::tools::PLACE_OUTPUT,
    polywright_backend::tools::KEEP_ATTACHMENT,
    polywright_backend::tools::EDIT_PANEL,
    polywright_backend::tools::RESTORE_PANEL,
];

/// The structure the Project Agent proposed, as the user was asked to
/// confirm it.
#[derive(Debug, Clone)]
pub(crate) struct StructureProposal {
    /// What was proposed.
    pub(crate) args: ProposeStructureArgs,
}

impl Service {
    /// Offer a new project its first step in `home`, the Project Agent's
    /// conversation, once: a project that already existed, or one that was
    /// offered before, gets nothing.
    pub(crate) fn offer_first_step(&self, home: &ConversationId) {
        let Some(record) = self.creation_record() else {
            return;
        };
        if record.mode != CreatorMode::NewProject || record.first_step.is_some() {
            return;
        }
        let question = offer_question();
        let id = question.id.clone();
        {
            let mut state = self.state();
            let Some(conversation) = state.conversations.get_mut(home) else {
                return;
            };
            if conversation.kind != ConversationKind::ProjectAgent {
                return;
            }
            self.post(
                home,
                conversation,
                Role::Agent,
                MessageContent::Question(question),
            );
        }
        self.change_record(&mut |record| {
            record.first_step = Some(FirstStep::Offered {
                question: id.clone(),
            });
        });
    }

    /// Whether `question` is the first step's offer, which waits with no
    /// tool call behind it.
    pub(crate) fn asks_first_step(&self, question: &QuestionId) -> bool {
        matches!(
            self.creation_record().and_then(|record| record.first_step),
            Some(FirstStep::Offered { question: asked }) if asked == *question
        )
    }

    /// The user answered the offer in `id` with `description`: the Project
    /// Agent's next turn is the first step's, fenced, and hears the
    /// description under its mark.
    pub(crate) fn first_step_answered(self: &Arc<Self>, id: &ConversationId, description: &str) {
        let description = description.trim();
        self.change_record(&mut |record| record.first_step = Some(FirstStep::Described));
        let next = {
            let mut state = self.state();
            let conversation = conversation(&mut state, id);
            conversation.first_step_turn = true;
            conversation
                .queue
                .push_back(Queued::from(format!("{FIRST_STEP_MARK} {description}")));
            self.decide(&mut state, id)
        };
        self.resume(id, next);
    }

    /// Whether the turn running in `id` is the first step's, which refuses
    /// every tool that creates, changes or starts something.
    pub(crate) fn first_step_fenced(&self, id: &ConversationId) -> bool {
        self.state()
            .conversations
            .get(id)
            .is_some_and(|conversation| conversation.first_step_turn)
    }

    /// The first step's turn in `id` (`conversation`, with the state's
    /// lock held) ended without a proposal: say so, and lift the fence.
    pub(crate) fn first_step_unproposed_locked(
        &self,
        id: &ConversationId,
        conversation: &mut crate::conversation::Conversation,
    ) {
        if !conversation.first_step_turn {
            return;
        }
        conversation.first_step_turn = false;
        self.post(
            id,
            conversation,
            Role::System,
            MessageContent::Notice {
                text: NOT_PROPOSED.to_string(),
                tone: NoticeTone::Warning,
            },
        );
    }

    /// propose_structure: ask the user to confirm the proposal. The fence
    /// lifts: the turn did what the first step asks.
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
        conversation(&mut self.state(), id).first_step_turn = false;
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
    /// id, too many panels, a task for a specialist nobody knows, or
    /// nothing at all.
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
        self.change_record(&mut |record| record.first_step = Some(FirstStep::Done));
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

    /// The user wants the structure changed (`choice`): the next turn is
    /// fenced again, and hears what they said.
    pub(crate) fn structure_declined(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: &Question,
        choice: &str,
    ) {
        self.decided(id, question, choice, DecisionStatus::Rejected);
        conversation(&mut self.state(), id).first_step_turn = true;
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

/// The offer: one action, in the user's own words.
pub(crate) fn offer_question() -> Question {
    Question {
        id: QuestionId::generate(),
        prompt: OFFER.to_string(),
        options: Vec::new(),
        recommended: None,
        allow_free_text: true,
        long_answer: true,
        door: Door::TwoWay,
        category: DecisionCategory::Product,
        impact: Impact::High,
    }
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
    text.push_str(&format!("\n\n{ACCEPT_EFFECT}"));
    Question {
        id: QuestionId::generate(),
        prompt: text,
        options: vec![
            QuestionOption {
                label: "Create it".to_string(),
                description: "Save the items, build the panels and list the tasks.".to_string(),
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

/// What accepting a structure does.
pub(crate) const ACCEPT_EFFECT: &str = "Accepting saves the items (empty, for you and the \
    agents to fill), has the panel designer build the panels, and lists the tasks for you to \
    start one by one. Nothing runs until you ask.";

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
