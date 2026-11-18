//! Building a proposal: the panel made from the draft the user approved.
//!
//! "Build it" is the user's gesture and the only thing that builds one.
//! The draft is checked once more against the project as it now is, then
//! the panel designer is started on it, from the draft, never from
//! scratch:
//!
//! - the approved spec is written into the task's copy of the project as
//!   the panel's own file before the run starts, so what lands is at least
//!   the draft the user saw, whatever the run does after;
//! - the run skips its plan stage (the plan is the proposal, and the user
//!   already answered its questions): its graph enters at the writers,
//!   with the one panel planned ([`plan`]);
//! - what the proposal says the panel is for is recorded as the plan stage
//!   would have recorded it, so a build that drops it is not delivered
//!   ([`crate::panels::delivered`]).
//!
//! The writer reads the panel as written, checks it and looks at it, and
//! changes only what a check or a look requires. While it builds, the
//! proposal says so ([`ProposalState::Building`]); built, it is done and
//! forgotten; a build that failed leaves it open again as it was.

use std::path::Path;
use std::sync::Arc;

use polywright_context::stage::StagedRun;
use polywright_core::TaskId;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_proposal::{PanelProposal, ProposalBrief, ProposalId, ProposalState};
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::Subject;
use serde_json::{Value, json};

use super::needs::{Made, made_by};
use crate::context_mcp::PlannedMain;
use crate::panels::PANEL_DESIGNER;
use crate::service::Service;
use crate::setup_flow::setup_args;
use crate::tasks::Launch;

/// The constraint that marks a designer task as a proposal's build, before
/// the proposal's id: the task's record keeps it, so the build is known
/// for what it is when it starts and when it ends, a restart between
/// included.
pub(crate) const BUILDS: &str = "Builds the approved proposal ";

/// Why a proposal with no draft is not built.
pub(crate) const NO_DRAFT: &str = "This proposal has no draft that passed the check yet. Say \
    what you want in it, and build it once its draft is drawn.";
/// Why a proposal that is building is not built again.
pub(crate) const BUILDING: &str = "This proposal is being built already.";
/// What a draft the project moved on from says, before the problems.
pub(crate) const STALE: &str = "The project changed since this draft was drawn, so it no \
    longer checks. Ask the proposer to update it:";
/// Why a build with no conversation to report in is refused.
pub(crate) const NOWHERE: &str = "Open the conversation first: the build reports there.";
/// Why a build with no panel designer is refused.
pub(crate) const NO_DESIGNER: &str = "This build of PolyWright has no panel designer.";

/// The proposal a designer task with these `constraints` builds, when it
/// builds one.
pub(crate) fn built_by(constraints: &[String]) -> Option<ProposalId> {
    constraints.iter().find_map(|line| {
        let id = line.strip_prefix(BUILDS)?.trim_end_matches('.');
        Some(ProposalId(id.to_owned()))
    })
}

/// What the build is told after its own words when making what the
/// proposal needs first left something undone (`left`, a line each), so
/// its report says what the panel shows that is not there yet. Nothing
/// when nothing was.
pub(crate) fn left_said(left: &[String]) -> String {
    if left.is_empty() {
        return String::new();
    }
    format!(
        "\n\nMaking what the proposal needs first left this undone, as the agents that made \
         it said. Change nothing for it; where a part of the panel shows or edits something \
         it names, say so in `left_out`, in the user's terms:\n- {}",
        left.join("\n- ")
    )
}

/// What the build's one writer is told: the brief its plan entry holds.
pub(crate) fn writer_brief(brief: &ProposalBrief) -> String {
    let mut said = vec![
        format!(
            "The user approved this panel as a proposal, and its spec is already written in \
             your copy exactly as they approved it. Read it with items__read_panel_spec, check \
             it with items__check_panel_spec, then look at it with items__look_panel. Change \
             only what a check or a look requires, writing it again only then; never drop a \
             component it holds and never add one the proposal does not name. What a repair \
             removes goes in left_out."
        ),
        format!("What it is for: {}", brief.purpose.trim()),
    ];
    let sections: Vec<String> = brief
        .sections
        .iter()
        .map(|section| format!("- {}: {}", section.name, section.shows))
        .collect();
    if !sections.is_empty() {
        said.push(format!("What it holds:\n{}", sections.join("\n")));
    }
    said.join("\n\n")
}

/// The build's plan, as its plan stage would have written it: the one
/// panel, with [`writer_brief`].
pub(crate) fn plan(brief: &ProposalBrief) -> String {
    json!([{
        "id": brief.panel_id,
        "title": brief.title,
        "brief": writer_brief(brief),
        "jobs": [],
    }])
    .to_string()
}

/// Make `graph`, the panel designer's, start at its writers with `plan`
/// already written: the proposal is the plan.
pub(crate) fn enter_at_writers(graph: &mut Value, plan: String) {
    graph["entry"] = json!("write");
    let regions = graph
        .get_mut("layout")
        .and_then(|layout| layout.get_mut("regions"))
        .and_then(Value::as_array_mut);
    let region = regions
        .into_iter()
        .flatten()
        .find(|region| region["name"] == "plan");
    if let Some(region) = region {
        region["seed"] = json!({"literal": plan});
    }
}

impl Service {
    /// Build: start the panel designer on the proposal `id`'s approved
    /// draft, at the user's gesture. Refused, saying why, when there is
    /// nothing to build yet or the draft no longer checks.
    pub(crate) fn build_proposal(self: &Arc<Self>, id: &ProposalId) {
        match self.panels.proposals.get(id) {
            // A set's panels are built one after another.
            Some(proposal) if proposal.set => self.build_set(&proposal),
            _ => self.build_one(id),
        }
    }

    /// Build the one proposal `id`: its task starts, or the build stops
    /// there, with why, and the panels of its set that waited their turn
    /// are open again.
    pub(crate) fn build_one(self: &Arc<Self>, id: &ProposalId) {
        let refuse = |why: String| self.refuse(Subject::Settings, why);
        let Some(proposal) = self.panels.proposals.get(id) else {
            return refuse(super::NO_SUCH_PROPOSAL.to_string());
        };
        match self.start_build(&proposal) {
            Ok(task) => {
                self.panels.proposals.change(id, |proposal| {
                    proposal.state = ProposalState::Building { task };
                });
                self.list_proposals();
            }
            Err(why) => {
                // What was made before it stopped is kept, and said.
                self.panels.proposals.change(id, |proposal| {
                    proposal.state = ProposalState::Open;
                });
                self.release_queue(&proposal.conversation);
                self.list_proposals();
                refuse(why);
            }
        }
    }

    /// Start the build of `proposal`: its task, or why not.
    fn start_build(self: &Arc<Self>, proposal: &PanelProposal) -> Result<TaskId, String> {
        if let ProposalState::Building { .. } = proposal.state {
            return Err(BUILDING.to_string());
        }
        let draft = self.panels.proposals.draft_text(&proposal.id);
        let (Some(brief), Some(draft)) = (&proposal.brief, draft) else {
            return Err(NO_DRAFT.to_string());
        };
        // It reports where it was asked for, else where the user is.
        let conversation = {
            let state = self.state();
            let asked = proposal.origin.clone();
            asked
                .filter(|origin| state.conversations.contains_key(origin))
                .or_else(|| state.current.clone())
        };
        let conversation = conversation.ok_or_else(|| NOWHERE.to_string())?;
        // What it needs first is made first; an agent's part of that is a
        // task, and the build goes on when it ends ([`super::needs`]).
        let made = self.make_needs(proposal, &brief.needs_first, &conversation)?;
        if let Made::Waiting(task) = made {
            return Ok(task);
        }
        // The project may have moved since the draft was drawn.
        self.check_draft(proposal, &draft)
            .map_err(|problems| format!("{STALE}\n{problems}"))?;
        let designer = self.catalog.specialist(PANEL_DESIGNER).cloned();
        let definition = designer.ok_or_else(|| NO_DESIGNER.to_string())?;
        let title = format!("Build the {} panel", brief.title.trim());
        let task = match &proposal.reworks {
            Some(panel) => format!(
                "Rework the panel {panel} as the user approved it in a proposal: its new spec \
                 is written in your copy."
            ),
            None => format!(
                "Build the panel {} as the user approved it in a proposal: its spec is written \
                 in your copy.",
                brief.panel_id
            ),
        };
        let task = format!(
            "{task}{}",
            left_said(&self.panels.proposals.left(&proposal.id))
        );
        let mut args = setup_args(PANEL_DESIGNER, &title, task);
        args.constraints = vec![format!("{BUILDS}{}.", proposal.id.0)];
        if proposal.reworks.is_none() {
            args.new_panels = vec![brief.panel_id.clone()];
        }
        let context = self.call_context(&args, proposal.words.clone());
        let launched = self.launch_refusing(Launch {
            args,
            definition,
            conversation,
            caller: None,
            scout: None,
            context,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        });
        launched.map_err(String::from)
    }

    /// Where the panel `id` is kept in the project, or would be: where it
    /// is now, else where the project keeps its panels.
    fn build_storage(&self, id: &str) -> PanelStorage {
        let root = &self.project.root;
        [PanelStorage::Committed, PanelStorage::Local]
            .into_iter()
            .find(|storage| panel::panel_path(root, *storage, id).is_file())
            .unwrap_or_else(|| self.panel_storage())
    }

    /// Before a proposal's build runs: for the designer task `task` whose
    /// record `constraints` mark it as one, working in `copy`, write the
    /// approved draft as the panel's file there, record what the proposal
    /// says the panel is for, and make `graph` enter at its writers with
    /// the proposal as its plan. Nothing for any other task, or for a
    /// proposal that is gone.
    pub(crate) fn seed_build(
        &self,
        task: &TaskId,
        constraints: &[String],
        copy: &Path,
        graph: &mut Value,
    ) {
        let proposals = &self.panels.proposals;
        let found = built_by(constraints).and_then(|id| {
            let proposal = proposals.get(&id)?;
            let draft = proposals.draft_text(&id)?;
            Some((proposal.brief?, draft))
        });
        let Some((brief, draft)) = found else {
            return;
        };
        let storage = self.build_storage(&brief.panel_id);
        let file = panel::panel_path(copy, storage, &brief.panel_id);
        if let Err(error) = polywright_core::files::write_atomic(&file, draft.as_bytes()) {
            // The writer is told to read it: with none there, it writes
            // the panel from its brief.
            tracing::warn!(%error, task = %task.0, "a build's approved draft could not be written");
        }
        if let Some(main) = &brief.main {
            let planned = PlannedMain {
                component: main.component.clone(),
                what: main.what.clone(),
                entry: None,
            };
            let mains = StagedRun::new(&self.project.root, &task.0)
                .dir()
                .join("main");
            let text = serde_json::to_vec(&planned).expect("a main is JSON");
            if let Err(error) =
                polywright_core::files::write_atomic(&mains.join(&brief.panel_id), &text)
            {
                tracing::warn!(%error, task = %task.0, "a build's main could not be recorded");
            }
        }
        enter_at_writers(graph, plan(&brief));
    }

    /// A designer task ended `status`: when it built a proposal, the
    /// proposal is done and forgotten once its panel was added, and open
    /// again, as it was, when the build failed or was stopped.
    pub(crate) fn build_ended(
        self: &Arc<Self>,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &TaskResult,
    ) {
        if let Some(id) = made_by(&record.constraints) {
            if *status == TaskStatus::Succeeded {
                let left = super::needs::left_undone(&record.title, result);
                self.panels.proposals.keep_left(&id, &left);
            }
            return self.need_ended(&id, status);
        }
        let Some(id) = built_by(&record.constraints) else {
            return;
        };
        let proposals = &self.panels.proposals;
        match status {
            // Built: the next panel of its set takes its turn.
            TaskStatus::Succeeded => {
                let built = proposals.remove(&id);
                self.list_proposals();
                if let Some(built) = built {
                    self.build_next(&built.conversation);
                }
            }
            _ => {
                let open = proposals.change(&id, |proposal| proposal.state = ProposalState::Open);
                if let Some(open) = open {
                    self.release_queue(&open.conversation);
                }
                self.list_proposals();
            }
        }
    }

    /// The task that made one of the proposal `id`'s needs ended `status`:
    /// made, the build the user started goes on with what comes next;
    /// otherwise it stops there, and the proposal is open again with what
    /// was made kept, for Build it to take up.
    fn need_ended(self: &Arc<Self>, id: &ProposalId, status: &TaskStatus) {
        let made = *status == TaskStatus::Succeeded;
        let changed = self.panels.proposals.change(id, |proposal| {
            proposal.state = ProposalState::Open;
            proposal.made += usize::from(made);
        });
        match changed {
            Some(_) if made => {
                let id = id.clone();
                self.spawn(Box::new(move |service| service.build_one(&id)));
            }
            Some(stopped) => self.release_queue(&stopped.conversation),
            None => {}
        }
        self.list_proposals();
    }
}
