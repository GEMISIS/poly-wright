//! Designing a new project's model, and reviewing it, as stages of their
//! own before anything is made from it.
//!
//! The Project Creator's proposal sketches the kinds. Once the user accepts
//! it, and before any agent is designed, any media made or any panel
//! planned, the model designer ([`polywright_backend::AgentCatalog::model_designer`])
//! designs the model and reviews it, in one Leviath run of small stages:
//!
//! ```mermaid
//! flowchart LR
//!   design["Design the model (check_model until ok)"] -->|model written| review["Review the model"]
//!   review -->|revise: findings| design
//!   review -->|approve| done["Hand back the model"]
//! ```
//!
//! The design stage writes the kinds as structured data and runs the kind
//! design check on them itself (the context server's `check_model`), the
//! edge into the review waits for the checked model, the review sends it
//! back with findings at most twice, and the output's validator runs the
//! check again, so what comes back as approved holds to every contract.
//! PolyWright checks it once more ([`model_problems`]), saves its kinds over
//! the proposal's, and only then designs the agents, scaffolds and plans
//! ([`Service::after_model`]). A model the review didn't approve, or that
//! didn't come back, goes no further: the steps say why, the user is told
//! what the review found, and nothing is made from it.

use std::sync::Arc;

use polywright_backend::tools::{ModelDesigned, ModelFinding, ModelVerdict};
use polywright_core::ConversationId;
use polywright_core::capability::limits::ceiling_of;
use polywright_core::conversation::CreatorMode;
use polywright_core::conversation::NoticeTone;
use polywright_core::creation::MODEL_TASK;
use polywright_core::kind::{KindDef, PartSlot};
use polywright_core::task::TaskRecord;
use polywright_core::worker::{CreationStep, StepState};

use crate::creator::Proposal;
use crate::generate::starting_request;
use crate::service::Service;
use crate::setup_flow::{answer, setup_args};
use crate::starting::model_problems;

/// What the model designer is asked.
pub(crate) const MODEL_TASK_TEXT: &str = "Design this project's model from the request and \
    the sketch: every kind, every part's contract and complete spec, and their links. Then \
    review it against the request, and hand it back once it is approved.";

/// The ReviewModel step's failure when the model wasn't approved.
pub(crate) const NOT_APPROVED: &str = "The model wasn't approved.";

/// The DesignModel step's failure when no model came back.
pub(crate) const NO_MODEL: &str = "No model came back.";

/// The setup waiting on the model designer: the creator's conversation
/// and its proposal call, and what the user accepted.
#[derive(Debug, Clone)]
pub(crate) struct PendingModel {
    /// The creator's conversation.
    pub(crate) conversation: ConversationId,
    /// Its `propose_project` call.
    pub(crate) call: String,
    /// The proposal the user accepted.
    pub(crate) proposal: Proposal,
}

impl Service {
    /// Whether setting up designs the model before anything else: the
    /// catalog's model designer has a graph.
    pub(crate) fn designs_models(&self) -> bool {
        !self.catalog.model_designer.graph.is_null()
    }

    /// Give the model designer's task `task`, working in `copy`, a desk
    /// that reads (its `check_model` is the context server's, which holds
    /// each sound's or clip's length to the desk's ceilings), and declare
    /// the context tools on `graph`. A task a panel request started to add
    /// kinds ([`crate::tasks::After::Kinds`]) has the project's kinds on
    /// its desk, which its model is checked beside ([`crate::kinds_first`]).
    pub(crate) fn model_desk(
        &self,
        task: &polywright_core::TaskId,
        copy: &std::path::Path,
        graph: &mut serde_json::Value,
    ) {
        let adds = self.state().tasks.get(task).is_some_and(|live| {
            let after = live.caller.as_ref().map(|caller| &caller.after);
            matches!(after, Some(crate::tasks::After::Kinds(_)))
        });
        let desk = polywright_context::stage::RunDesk {
            run: task.0.clone(),
            agent: self.catalog.model_designer.id.clone(),
            workspace: Some(copy.to_path_buf()),
            ceilings: self.ceilings(),
            kinds: match adds {
                true => self.store.load_kinds().unwrap_or_default(),
                false => Vec::new(),
            },
            ..polywright_context::stage::RunDesk::default()
        };
        if let Err(error) = self.open_desk(&desk, graph, crate::context_mcp::Access::Read) {
            tracing::warn!(%error, task = %task.0, "the model designer's desk could not be written");
        }
    }

    /// Design the model for `pending`'s proposal, once the media models it
    /// would be held to are measured ([`Service::measure_media`]), which
    /// the designer starts after.
    pub(crate) fn design_model(self: &Arc<Self>, pending: PendingModel) {
        if let Some(pending) = self.measure_media(pending) {
            self.start_design(pending);
        }
    }

    /// Start designing the model for `pending`'s proposal, which waits for
    /// it ([`Service::model_designed`]).
    pub(crate) fn start_design(self: &Arc<Self>, pending: PendingModel) {
        let args = setup_args(
            &self.catalog.model_designer.id,
            "Design the project's model",
            MODEL_TASK_TEXT.to_string(),
        );
        let proposal = &pending.proposal.args;
        let sketch = serde_json::to_string_pretty(&proposal.kinds).unwrap_or_default();
        let mut request = starting_request(proposal);
        let workflow = crate::starting::workflow_words(proposal);
        request.push_str(&workflow.map(|w| format!("\n\n{w}")).unwrap_or_default());
        // The contracts, with the most the models connected were seen to
        // make of a sound or clip, so the designer asks for no more.
        let mut contracts = panel_spec::contract::schemas();
        contracts["limits"] = self.known_limits();
        let context = vec![
            ("request".to_string(), request),
            ("sketch".to_string(), sketch),
            ("contracts".to_string(), contracts.to_string()),
        ];
        let definition = self.catalog.model_designer.clone();
        let home = pending.conversation.clone();
        self.progress(CreationStep::DesignModel, StepState::Running, None);
        self.progress(CreationStep::ReviewModel, StepState::Pending, None);
        self.state().pending_model = Some(pending.clone());
        if let Err(problem) = self.launch_in(&home, MODEL_TASK, args, definition, context) {
            self.state().pending_model = None;
            self.model_failed(
                pending,
                (CreationStep::DesignModel, NO_MODEL),
                vec![problem],
            );
        }
    }

    /// The model designer's run ended: carry the setup on with its approved
    /// model, or stop it with why.
    pub(crate) fn model_designed(self: &Arc<Self>, task: &TaskRecord) {
        let Some(pending) = self.state().pending_model.take() else {
            return;
        };
        let Some(answer) = answer::<ModelDesigned>(task) else {
            let why = crate::context::status_label(&task.status);
            return self.model_failed(pending, (CreationStep::DesignModel, NO_MODEL), vec![why]);
        };
        let detail = format!("{} kinds", answer.kinds.len());
        self.progress(CreationStep::DesignModel, StepState::Done, Some(detail));
        let mut problems = finding_lines(&answer.findings);
        if answer.verdict == ModelVerdict::Approve {
            let ceilings = self.ceilings();
            let ceiling = |kind: &KindDef, slot: &PartSlot| ceiling_of(&ceilings, kind, slot);
            problems.extend(model_problems(&answer.kinds, &ceiling).1);
        }
        if answer.verdict == ModelVerdict::Revise || !problems.is_empty() {
            return self.model_failed(pending, (CreationStep::ReviewModel, NOT_APPROVED), problems);
        }
        let PendingModel {
            conversation,
            call,
            mut proposal,
        } = pending;
        proposal.args.kinds = answer.kinds;
        let folders = proposal.mode == CreatorMode::NewProject;
        if let Err(error) = self.save_kinds(&proposal.args.kinds, folders) {
            let pending = PendingModel {
                conversation,
                call,
                proposal,
            };
            let failed = (CreationStep::ReviewModel, NOT_APPROVED);
            return self.model_failed(pending, failed, vec![error.to_string()]);
        }
        self.progress(
            CreationStep::ReviewModel,
            StepState::Done,
            Some("approved".to_string()),
        );
        self.after_model(&conversation, &call, proposal);
    }

    /// The model for `pending` won't be approved, for `problems`: the step
    /// fails, the user is told what was found, and setting up stops there,
    /// with no agent, media or panel made from it.
    fn model_failed(
        self: &Arc<Self>,
        pending: PendingModel,
        (step, why): (CreationStep, &str),
        problems: Vec<String>,
    ) {
        let detail = problems.join("\n");
        self.progress(
            step,
            StepState::Failed(why.to_string()),
            Some(detail.clone()),
        );
        if step == CreationStep::DesignModel {
            self.progress(CreationStep::ReviewModel, StepState::Skipped, None);
        }
        self.change_record(&mut |record| record.jobs_first = false);
        self.state().starting_panels = None;
        let name = &pending.proposal.args.name;
        let notice = format!(
            "{name}'s model wasn't approved, so nothing was made from it yet: {why}\n\n{detail}\n\n\
             Ask the Project Agent to design its kinds again."
        );
        let result = format!("The project's model wasn't approved: {why}\n{detail}");
        self.close_interview(
            &pending.conversation,
            &pending.call,
            result,
            true,
            (notice, NoticeTone::Warning),
        );
    }
}

/// What a model review found, a line each: the kind, its part when it
/// is about one, the problem and its fix.
pub(crate) fn finding_lines(findings: &[ModelFinding]) -> Vec<String> {
    findings
        .iter()
        .map(|finding| match &finding.part {
            Some(part) => format!(
                "{}'s {part}: {} ({})",
                finding.kind, finding.problem, finding.fix
            ),
            None => format!("{}: {} ({})", finding.kind, finding.problem, finding.fix),
        })
        .collect()
}

#[cfg(test)]
mod tests;
