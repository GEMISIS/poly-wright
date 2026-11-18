//! What a proposal says the project gets first, made when its panel is
//! built ([`NeedFirst`]).
//!
//! "Build it" approves the needs with the panel: the user saw each one,
//! with a kind's exact fields, in the proposal. They are made in the order
//! the proposal lists them, before the panel designer starts, so the panel
//! it builds binds things that are there:
//!
//! - a **kind** is added by PolyWright itself, with exactly the fields the
//!   proposal shows (no agent designs it again, so nothing differs from
//!   what was approved);
//! - **items** and a **command** are saved, as the Project Agent saves one;
//! - the app's **live view** and a **task** are work for an agent, each a
//!   task of its own, in the conversation the build reports in. The build
//!   goes on when it ends well, and stops there when it does not.
//!
//! How far a proposal's needs are made is kept with it
//! ([`PanelProposal::made`]), so a build that stopped part way is taken up
//! where it stopped when the user presses Build it again, and a need is
//! never made twice. Everything made is the project's as any change is:
//! in History, with undo.

use std::sync::Arc;

use polywright_backend::tools::{ItemLinks, ProposedKind, SaveItemArgs};
use polywright_core::jobs::Seen;
use polywright_core::kind::COMMAND;
use polywright_core::panel_proposal::{
    FieldSketch, ItemSketch, NeedFirst, PanelProposal, ProposalId,
};
use polywright_core::report::TaskReport;
use polywright_core::task::TaskResult;
use polywright_core::{ConversationId, TaskId};
use serde_json::{Map, Value, json};

use crate::service::Service;
use crate::setup_flow::setup_args;
use crate::tasks::Launch;

/// The constraint that marks a task as making one of a proposal's needs,
/// before the proposal's id: its record keeps it, so its end is known for
/// what it is, a restart between included.
pub(crate) const MAKES: &str = "Makes what the panel proposal needs first, for proposal ";

/// What a need that could not be made says, before which and why.
pub(crate) const NOT_MADE: &str = "The build stopped at what the proposal needs first";

/// The agent that adds an app's live view client.
pub(crate) const LIVE_VIEW_AGENT: &str = "coder";

/// The proposal a task with these `constraints` makes a need of, when it
/// makes one.
pub(crate) fn made_by(constraints: &[String]) -> Option<ProposalId> {
    constraints.iter().find_map(|line| {
        let id = line.strip_prefix(MAKES)?.trim_end_matches('.');
        Some(ProposalId(id.to_owned()))
    })
}

/// In a proposal's folder, what the tasks that made its needs said they
/// left undone, a line each.
pub(crate) const LEFT_FILE: &str = "left.md";

/// What the task titled `title` said it left undone in `result`: a
/// coder's caveats, another agent's findings on its own work, each a line
/// that names the task.
pub(crate) fn left_undone(title: &str, result: &TaskResult) -> Vec<String> {
    let said: Vec<String> = match &result.report {
        Some(TaskReport::Code(report)) => report.caveats.clone(),
        Some(TaskReport::Checked(report)) => report
            .findings
            .iter()
            .map(|found| format!("{}: {}", found.part, found.problem))
            .collect(),
        None => Vec::new(),
    };
    said.iter()
        .map(|line| format!("{title}: {}", line.trim()))
        .collect()
}

impl super::Proposals {
    /// Keep `left`, what a task that made one of the proposal `id`'s needs
    /// left undone, with what earlier ones did. One that can't be written
    /// is done without: the task's own report has it.
    pub(crate) fn keep_left(&self, id: &ProposalId, left: &[String]) {
        if left.is_empty() {
            return;
        }
        let mut all = self.left(id);
        all.extend(left.iter().map(|line| line.replace('\n', " ")));
        let _ = std::fs::create_dir_all(self.folder(id));
        let _ = std::fs::write(self.folder(id).join(LEFT_FILE), all.join("\n"));
    }

    /// What the tasks that made the proposal `id`'s needs left undone, a
    /// line each.
    pub(crate) fn left(&self, id: &ProposalId) -> Vec<String> {
        let kept = std::fs::read_to_string(self.folder(id).join(LEFT_FILE)).unwrap_or_default();
        kept.lines().map(str::to_owned).collect()
    }
}

/// What making a proposal's needs came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Made {
    /// Every need is made: the panel can be built.
    All,
    /// A task is making the next one: the build goes on when it ends.
    Waiting(TaskId),
}

/// How one need is made.
enum Step {
    /// PolyWright made it, or could not, and why.
    Done(Result<(), String>),
    /// An agent's work: the task to start.
    Task {
        /// The agent, by id.
        agent: String,
        /// The task's title.
        title: String,
        /// What it is to do.
        task: String,
        /// Whether it adds the app's live view client.
        live_view: bool,
        /// The items whose values the code is to read once it is done.
        reads: Vec<String>,
    },
}

/// `id` as a name people read: `tile_set` is "Tile set".
fn humanize(id: &str) -> String {
    let words = id.replace(['_', '-'], " ");
    let mut letters = words.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => words,
    }
}

/// The kind a proposal sketches as `id` with `fields`, as PolyWright adds
/// it: each field with what it holds and what it is for, exactly as the
/// proposal shows them.
pub(crate) fn sketched_kind(id: &str, fields: &[FieldSketch], why: &str) -> ProposedKind {
    let named = fields
        .iter()
        .any(|field| NAMES.contains(&field.name.as_str()));
    let name = json!({"name": NAMES[0], "type": "string", "description": "What it is called."});
    let values = fields.iter().filter(|field| field.link().is_none());
    let values: Vec<Value> = (!named)
        .then_some(name)
        .into_iter()
        .chain(values.map(sketched_field))
        .collect();
    let refs: Vec<Value> = fields
        .iter()
        .filter_map(|field| {
            let (kind, many) = field.link()?;
            Some(json!({
                "name": field.name, "kind": kind, "many": many, "description": field.about,
            }))
        })
        .collect();
    let kind = json!({
        "id": id,
        "name": humanize(id),
        "description": why,
        "fields": values,
        "refs": refs,
    });
    serde_json::from_value(kind).expect("a sketched kind is a kind")
}

/// The fields an item's name is kept in, the first a kind has: a sketched
/// kind with neither is given the first, so no item's name is dropped.
pub(crate) const NAMES: [&str; 2] = ["name", "title"];

/// One sketched field, as a kind's field: its type from what it `holds`
/// (text when it says something else), an enum's choices as its options.
fn sketched_field(field: &FieldSketch) -> Value {
    let holds = field.holds.trim();
    let kind = match holds {
        "number" | "integer" | "boolean" => holds,
        _ => "string",
    };
    let mut made = json!({"name": field.name, "type": kind, "description": field.about});
    if holds.contains('|') {
        let choices: Vec<&str> = holds.split('|').map(str::trim).collect();
        made["options"] = json!(choices.join(", "));
    }
    made
}

/// What a task whose code is to read the values of the items `reads` is
/// told after its own words: where each one's values go, so that a panel
/// that edits them changes what the code reads. Nothing when it reads
/// none.
pub(crate) fn bound_how(reads: &[String]) -> String {
    if reads.is_empty() {
        return String::new();
    }
    let each: Vec<String> = reads
        .iter()
        .map(|key| {
            let (kind, id) = key.split_once('/').unwrap_or((key, ""));
            let file = polywright_context::bound::values_path(kind, id);
            format!(
                "- {key}: its values file is `{file}`, a JSON object of its fields that you \
                 write with the values the items input gives; or each value is a constant \
                 marked `polywright: {key}.<field>`."
            )
        })
        .collect();
    format!(
        "\n\nThe code reads these items' values the one way your rules give for a project \
         like this, a values file it loads or constants marked for PolyWright, and never \
         from `.polywright/`. PolyWright keeps that file or constant in step when the user \
         edits the item, and the task is done only when each item is bound one of those \
         ways:\n{}",
        each.join("\n")
    )
}

/// The links `item` was sketched with, as a save takes them.
pub(crate) fn linked(item: &ItemSketch) -> Vec<ItemLinks> {
    item.linked()
        .into_iter()
        .map(|(name, items)| ItemLinks { name, items })
        .collect()
}

impl Service {
    /// The fields an item of `kind` called `name` starts with: its name,
    /// in the kind's `name` field, else its `title`, when it has either.
    pub(crate) fn named_fields(&self, kind: &str, name: &str) -> Map<String, Value> {
        let kinds = self.store.load_kinds().unwrap_or_default();
        let schema = kinds
            .iter()
            .find(|known| known.id.as_str() == kind)
            .and_then(|kind| serde_json::to_value(kind).ok());
        let has = |field: &str| {
            schema
                .as_ref()
                .and_then(|kind| kind["fields"]["properties"].get(field))
                .is_some()
        };
        let field = NAMES.into_iter().find(|field| has(field));
        field
            .map(|field| Map::from_iter([(field.to_owned(), json!(name))]))
            .unwrap_or_default()
    }

    /// The kind `id`, which a proposal just added, counts as one the
    /// project's panels were planned with: the panel the user is building
    /// is for it, so they are not then asked whether to update the panels
    /// for it ([`Service::offer_panel_update`]).
    fn kind_planned(&self, id: &str) {
        let Some(mut jobs) = self.store.load_jobs().ok().flatten() else {
            return;
        };
        let added = Seen {
            kinds: vec![id.to_owned()],
            agents: Vec::new(),
        };
        jobs.offered = jobs.offered.with(&added);
        if let Err(error) = self.store.save_jobs(&jobs) {
            self.store_failed(&error);
        }
    }

    /// Save the item `kind`/`id` with `fields` and `links`.
    fn save_need(
        &self,
        kind: &str,
        id: &str,
        fields: Map<String, Value>,
        links: Vec<ItemLinks>,
    ) -> Result<(), String> {
        let save = SaveItemArgs {
            kind: kind.to_owned(),
            item: id.to_owned(),
            fields,
            links,
            text: None,
        };
        self.save_item(&save).map(|_| ())
    }

    /// Make the `items` of `kind` a proposal sketched, each with its name
    /// and the values it was shown with.
    fn save_sketched(&self, kind: &str, items: &[ItemSketch]) -> Result<(), String> {
        items.iter().try_for_each(|item| {
            let mut fields = self.named_fields(kind, &item.name);
            fields.extend(item.fields.clone());
            self.save_need(kind, &item.id, fields, linked(item))
        })
    }

    /// How `need` is made: by PolyWright now, with how that went, or by an
    /// agent, as the task to start.
    fn make(&self, need: &NeedFirst) -> Step {
        match need {
            NeedFirst::Kind { id, fields, why } => {
                let kind = sketched_kind(id, fields, why);
                let saved = self.save_kinds(&[kind], true);
                if saved.is_ok() {
                    self.kind_planned(id);
                }
                Step::Done(saved.map_err(|error| error.to_string()))
            }
            NeedFirst::Items { kind, items, .. } => Step::Done(self.save_sketched(kind, items)),
            NeedFirst::Command {
                id, title, argv, ..
            } => {
                let fields = json!({"title": title, "argv": argv});
                let fields = fields.as_object().cloned().unwrap_or_default();
                Step::Done(self.save_need(COMMAND, id, fields, Vec::new()))
            }
            NeedFirst::Task {
                specialist,
                title,
                what,
                reads,
            } => Step::Task {
                agent: specialist.clone(),
                title: title.clone(),
                task: format!("{what}{}", bound_how(reads)),
                live_view: false,
                reads: reads.clone(),
            },
            NeedFirst::LiveView { command, why } => {
                let argv = self.command_argv(command);
                let task = format!(
                    "Add PolyWright's live view client to the app that {command} runs (`{argv}`), \
                     so it draws into a panel: {why}. The client only runs when `PIPEUI_VIEW` is \
                     set, so normal runs are unchanged, and it adds no new dependency. It is \
                     done when `polywright surface-test -- {argv}` passes and the project's own \
                     tests still pass."
                );
                Step::Task {
                    agent: LIVE_VIEW_AGENT.to_owned(),
                    title: format!("Add a live view to {command}"),
                    task,
                    live_view: true,
                    reads: Vec::new(),
                }
            }
        }
    }

    /// What the command item `key` runs, as one line; its key when it
    /// can't be read.
    fn command_argv(&self, key: &str) -> String {
        let item = polywright_core::item::ItemKey::parse(key)
            .ok()
            .and_then(|key| self.item(&key).ok().flatten());
        let argv = item.and_then(|item| item.fields.get("argv").cloned());
        let words: Vec<String> = argv
            .and_then(|argv| serde_json::from_value(argv).ok())
            .unwrap_or_default();
        match words.is_empty() {
            true => key.to_owned(),
            false => words.join(" "),
        }
    }

    /// Make `needs`, what `proposal` needs first, from where it stands, reporting
    /// in `conversation`: every need PolyWright makes itself, up to the
    /// first that is an agent's work, which is started. Why not, when one
    /// can't be made: the build stops there, with what was made kept.
    pub(crate) fn make_needs(
        self: &Arc<Self>,
        proposal: &PanelProposal,
        needs: &[NeedFirst],
        conversation: &ConversationId,
    ) -> Result<Made, String> {
        let proposals = &self.panels.proposals;
        for (at, need) in needs.iter().enumerate().skip(proposal.made) {
            let stopped = |why: String| format!("{NOT_MADE} ({}): {why}", need.said());
            match self.make(need) {
                Step::Done(made) => made.map_err(stopped)?,
                Step::Task {
                    agent,
                    title,
                    task,
                    live_view,
                    reads,
                } => {
                    let asked = (agent.as_str(), title.as_str(), task, live_view);
                    let task = self.start_need(proposal, asked, reads, conversation);
                    return task.map(Made::Waiting).map_err(stopped);
                }
            }
            proposals.change(&proposal.id, |proposal| proposal.made = at + 1);
        }
        Ok(Made::All)
    }

    /// Start the task that makes a need of `proposal`, in `conversation`:
    /// `agent` doing `task`, titled `title`, adding a live view client
    /// when `live_view`, about the items `reads`.
    fn start_need(
        self: &Arc<Self>,
        proposal: &PanelProposal,
        (agent, title, task, live_view): (&str, &str, String, bool),
        reads: Vec<String>,
        conversation: &ConversationId,
    ) -> Result<TaskId, String> {
        let definition = self.item_agent(agent, conversation)?;
        let mut args = setup_args(agent, title, task);
        args.live_view = live_view;
        // The items whose values the code is to read are the task's own:
        // it is handed them as any task about items is.
        args.items = reads;
        if let Some(problem) = self.items_problem(&args) {
            return Err(problem);
        }
        args.constraints = vec![format!("{MAKES}{}.", proposal.id.0)];
        let context = self.call_context(&args, proposal.words.clone());
        let launched = self.launch_refusing(Launch {
            args,
            definition,
            conversation: conversation.clone(),
            caller: None,
            scout: None,
            context,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        });
        launched.map_err(String::from)
    }
}
