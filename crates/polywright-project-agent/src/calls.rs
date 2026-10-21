//! Executing the agents' tool calls.
//!
//! Each call either has its result now, or waits: for the user (ask_user,
//! Guide me's dispatch confirmation, propose_project), for a model to be
//! connected (a held dispatch), or for the agent creator
//! (create_specialist). A dispatched task runs on its own: its call is told
//! at once that it started. A call the agent was not given, or whose
//! arguments do not fit, gets an error result saying what was wrong, so the
//! model can correct itself.

use std::sync::Arc;

use chrono::Utc;
use polywright_backend::tools::{
    ASK_USER, AskUserArgs, CHECK_CAPABILITY, CHECK_ENVIRONMENT, CREATE_SPECIALIST,
    CheckEnvironmentArgs, DISPATCH_SPECIALIST, DispatchArgs, FOLLOW_UP_TASK, KEEP_ATTACHMENT,
    KeepAttachmentArgs, LIST_DIR, MESSAGE_TASK, PANEL_VERSIONS, PROPOSE_PANEL, PROPOSE_PROJECT,
    PROPOSE_VERSION_CONTROL, PanelIdArgs, ProposePanelArgs, READ_FILE, READ_PANEL,
    RECORD_ASSUMPTION, REPORT_BUG, RESTORE_PANEL, RecordAssumptionArgs, RestorePanelArgs,
    SAVE_ITEM, SEARCH_FILES, STOP_TASK, SaveItemArgs, TASK_STATUS,
};
use polywright_backend::{AgentDefinition, TurnItem};
use polywright_core::conversation::{
    ConversationKind, MessageContent, Question, QuestionOption, Role,
};
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::panel::valid_panel_id;
use polywright_core::panel_versions::ChangedBy;
use polywright_core::worker::Event;
use polywright_core::workspace::ViewSpec;
use polywright_core::{ConversationId, DecisionId, MARKER_DIR, QuestionId};
use serde_json::Value;

use crate::conversation::{Asked, Outstanding, Purpose, tool_result};
use crate::json_error;
use crate::panel_assets::{
    FolderAssets, ProposedAssets, assets_problem, panel_folder, write_assets,
};
use crate::panels::{document_of, panel_document};
use crate::policy::{self, Verdict};
use crate::service::Service;
use crate::tools::{self, LIMITS};
use crate::turn::conversation;

/// What the Project Agent is told when a task or panel needs project state.
pub(crate) const NO_STATE: &str = "PolyWright has no project state here yet. Ask the user to \
    choose \"Keep state here\" in the banner above the conversation, which creates \
    .polywright/, then try again.";

/// What the Project Agent is told about a panel id that cannot name a file.
pub(crate) const BAD_VIEW_ID: &str = "A panel's id names its file: use 1 to 64 lowercase \
    letters, digits and dashes, such as \"open-todos\".";

/// What a propose_panel call whose document doesn't check is told, before
/// the report.
pub(crate) const NOT_CHECKED: &str = "The panel doesn't check. Fix every error and call \
    propose_panel again with the whole panel:\n";

/// How an assumption is undone when the agent does not say.
pub(crate) const DEFAULT_REVERT: &str = "Tell the Project Agent to change it.";

/// A tool call from the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Call {
    /// The provider's id for the call.
    pub(crate) id: String,
    /// The tool.
    pub(crate) name: String,
    /// Its arguments.
    pub(crate) arguments: Value,
}

/// A call's outcome: its result text now, `None` when it waits, or an error.
type Outcome = Result<Option<String>, String>;

impl Service {
    /// Run `call` for a conversation's agent. Returns its result item, or
    /// `None` when the result comes later.
    pub(crate) fn call_tool(
        self: &Arc<Self>,
        id: &ConversationId,
        kind: ConversationKind,
        call: &Call,
    ) -> Option<TurnItem> {
        let outcome = self.run_call(id, self.agent(kind), call);
        match outcome {
            Ok(Some(output)) => Some(tool_result(&call.id, output, false)),
            Ok(None) => None,
            Err(output) => Some(tool_result(&call.id, output, true)),
        }
    }

    fn run_call(
        self: &Arc<Self>,
        id: &ConversationId,
        agent: &AgentDefinition,
        call: &Call,
    ) -> Outcome {
        let name = call.name.as_str();
        let Some(spec) = agent.tools.iter().find(|tool| tool.name == name) else {
            return Err(unknown_tool(name, agent));
        };
        // Arguments the provider could not parse come as their text: say
        // where it goes wrong, rather than echo a whole panel back.
        if let Value::String(raw) = &call.arguments {
            let parsed = serde_json::from_str::<Value>(raw).err();
            let why = parsed.map_or_else(|| raw.clone(), |error| json_error::explain(raw, &error));
            return Err(format!(
                "The arguments for {name} are not a JSON object: {why}\nCall {name} again with \
                 a JSON object that matches its schema: {}",
                spec.parameters
            ));
        }
        let args = &call.arguments;
        let schema = &spec.parameters;
        let root = &self.project.root;
        match name {
            READ_FILE => tools::parse(name, args, schema)
                .and_then(|args| tools::read_file(root, &args, &LIMITS))
                .map(Some),
            LIST_DIR => tools::parse(name, args, schema)
                .and_then(|args| tools::list_dir(root, &args, &LIMITS))
                .map(Some),
            SEARCH_FILES => tools::parse(name, args, schema)
                .and_then(|args| tools::search_files(root, &args, &LIMITS))
                .map(Some),
            ASK_USER => tools::parse(name, args, schema).map(|args| self.ask(id, &call.id, args)),
            RECORD_ASSUMPTION => tools::parse(name, args, schema)
                .and_then(|args| self.assume(id, args))
                .map(Some),
            DISPATCH_SPECIALIST => tools::parse(name, args, schema)
                .and_then(|args: DispatchArgs| self.dispatch(id, &call.id, args)),
            FOLLOW_UP_TASK => {
                tools::parse(name, args, schema).and_then(|args| self.follow_up(id, &call.id, args))
            }
            TASK_STATUS => tools::parse(name, args, schema)
                .and_then(|args| self.task_status(args))
                .map(Some),
            STOP_TASK => tools::parse(name, args, schema)
                .and_then(|args| self.stop_task_call(args))
                .map(Some),
            MESSAGE_TASK => tools::parse(name, args, schema)
                .and_then(|args| self.message_task_call(args))
                .map(Some),
            CREATE_SPECIALIST => tools::parse(name, args, schema)
                .and_then(|args| self.create_specialist(id, &call.id, args)),
            CHECK_CAPABILITY => tools::parse(name, args, schema)
                .and_then(|args| self.check_capability(id, args))
                .map(Some),
            KEEP_ATTACHMENT => tools::parse(name, args, schema)
                .and_then(|args: KeepAttachmentArgs| self.keep_attachment(&args))
                .map(Some),
            SAVE_ITEM => tools::parse(name, args, schema)
                .and_then(|args: SaveItemArgs| self.save_item(&args))
                .map(Some),
            // A replace built on an old version is refused before it counts
            // as a rejected panel: reading it first is the fix, not another try.
            PROPOSE_PANEL => match tools::parse::<ProposePanelArgs>(name, args, schema) {
                Ok(args) => self
                    .based(&args)
                    .and_then(|()| self.capped_panel(id, || self.propose_panel(id, args))),
                Err(error) => self.capped_panel(id, || Err(error)),
            }
            .map(Some),
            READ_PANEL => tools::parse(name, args, schema)
                .and_then(|args: PanelIdArgs| self.read_panel(&args))
                .map(Some),
            PANEL_VERSIONS => tools::parse(name, args, schema)
                .map(|args: PanelIdArgs| Some(self.panel_versions_call(&args))),
            RESTORE_PANEL => tools::parse(name, args, schema)
                .and_then(|args: RestorePanelArgs| self.restore_panel_call(&args))
                .map(Some),
            PROPOSE_PROJECT => tools::parse(name, args, schema)
                .and_then(|args| self.propose_project(id, &call.id, args)),
            REPORT_BUG => tools::parse(name, args, schema)
                .and_then(|args| self.report_bug(args))
                .map(Some),
            CHECK_ENVIRONMENT => tools::parse::<CheckEnvironmentArgs>(name, args, schema)
                .map(|_| Some(self.check_environment())),
            PROPOSE_VERSION_CONTROL => tools::parse(name, args, schema)
                .and_then(|args| self.propose_version_control(id, &call.id, args)),
            _ => Err(unknown_tool(name, agent)),
        }
    }

    /// ask_user: show the question; its result is the user's answer.
    fn ask(&self, id: &ConversationId, call: &str, args: AskUserArgs) -> Option<String> {
        let options: Vec<QuestionOption> = args
            .options
            .into_iter()
            .map(|option| QuestionOption {
                label: option.label,
                description: option.description,
            })
            .collect();
        let question = Question {
            id: QuestionId::generate(),
            prompt: args.question,
            recommended: args.recommended.filter(|index| *index < options.len()),
            allow_free_text: args.allow_free_text || options.is_empty(),
            door: policy::door(args.category, args.door),
            category: args.category,
            impact: args.impact,
            options,
        };
        self.pose(id, call, question, Purpose::Ask);
        None
    }

    /// Show `question` and wait on it for `call`.
    pub(crate) fn pose(
        &self,
        id: &ConversationId,
        call: &str,
        question: Question,
        purpose: Purpose,
    ) {
        let mut state = self.state();
        let conversation = conversation(&mut state, id);
        let from = crate::context::asked_from(&conversation.records);
        self.post(
            id,
            conversation,
            Role::Agent,
            MessageContent::Question(question.clone()),
        );
        conversation.outstanding.push(Outstanding {
            call: call.to_string(),
            asked: Some(Box::new(Asked {
                question,
                purpose,
                from,
            })),
        });
    }

    /// record_assumption: proceed if the policy allows it, else refuse.
    fn assume(&self, id: &ConversationId, args: RecordAssumptionArgs) -> Result<String, String> {
        let verdict = policy::assumption(
            &self.preferences(),
            args.category,
            Door::TwoWay,
            args.impact,
        );
        if let Verdict::Ask(reason) = verdict {
            return Err(format!(
                "Not allowed to assume this: ask the user with ask_user instead ({})",
                reason.explain()
            ));
        }
        let revert = args.revert.unwrap_or_else(|| DEFAULT_REVERT.to_string());
        self.note_assumption(
            id,
            agent_decision(
                id,
                args.summary,
                args.assumption,
                args.rationale,
                (args.category, args.impact),
                revert,
            ),
        );
        Ok("recorded".to_string())
    }

    /// Show an assumption the agent made, and record it.
    pub(crate) fn note_assumption(&self, id: &ConversationId, record: DecisionRecord) {
        let mut state = self.state();
        self.post(
            id,
            conversation(&mut state, id),
            Role::Agent,
            MessageContent::Assumption {
                decision: record.id.clone(),
                text: record.choice.clone(),
            },
        );
        self.record_decision(&mut state, record);
    }

    /// propose_panel: check the panel's pipeui document (an object, or a
    /// string holding one) with its assets (the call's, then its
    /// folder's), running its inline transform tests,
    /// then write the call's assets into its folder and save its panel
    /// file, kept where the call says, else where the panel it replaces is,
    /// else where the project keeps panels. A document that doesn't check
    /// comes back with its report, for the agent to fix and call again.
    /// Autonomous accepts it, and so does the workspace generation that
    /// follows the user's approval of the project, which counts it as one
    /// of its panels.
    fn propose_panel(&self, id: &ConversationId, args: ProposePanelArgs) -> Result<String, String> {
        if !self.store.exists() {
            return Err(NO_STATE.to_string());
        }
        if !valid_panel_id(&args.id) {
            return Err(BAD_VIEW_ID.to_string());
        }
        if let Some(problem) = assets_problem(&args.assets) {
            return Err(format!(
                "{problem} Fix the assets and call propose_panel again."
            ));
        }
        let generating = self.generating(id);
        let accepted = generating || policy::accept_view(&self.preferences());
        let title = args.title.clone();
        let view_id = args.id.clone();
        let mut workspace = self
            .store
            .load_workspace()
            .map_err(|error| format!("Could not read the workspace: {error}"))?;
        let known = workspace.views.iter().position(|known| known.id == args.id);
        let storage = args
            .storage
            .or_else(|| known.map(|at| workspace.views[at].storage))
            .unwrap_or_else(|| self.panel_storage());
        let document = document_of(args.pipeui)?;
        let document = panel_document(document, &args.id, &args.title, &args.description);
        let folder = panel_folder(&self.project.root, storage, &args.id);
        let assets = ProposedAssets {
            assets: args.assets,
            folder: FolderAssets {
                dir: folder.clone(),
            },
        };
        let mut report = (self.validate_panel)(&document, &assets);
        self.check_kinds(&document, &mut report);
        if !report.is_ok() {
            return Err(format!("{NOT_CHECKED}{report}"));
        }
        let ids = [args.id.clone()];
        let changing = self.panel_change();
        self.before_panel_change(&ids);
        write_assets(&folder, &assets.assets)
            .map_err(|error| format!("Could not write the panel's assets: {error}"))?;
        let warnings = match report.warnings.is_empty() {
            true => String::new(),
            false => format!(" Worth fixing:\n{report}"),
        };
        let view = ViewSpec {
            id: args.id,
            title: args.title,
            description: args.description,
            doc: document,
            accepted,
            storage,
            error: None,
        };
        match known {
            Some(at) => workspace.views[at] = view,
            None => workspace.views.push(view),
        }
        self.store
            .save_workspace(&workspace)
            .map_err(|error| format!("Could not save the panel in {MARKER_DIR}/: {error}"))?;
        self.after_panel_change(&ids, ChangedBy::Agent, "");
        drop(changing);
        let version = self.panel_hash(&view_id).unwrap_or_default();
        if generating {
            self.generated_panel(id, &view_id);
        } else if accepted {
            self.note_assumption(
                id,
                agent_decision(
                    id,
                    format!("Added the panel \"{title}\""),
                    format!("Show the panel \"{title}\" in the workspace"),
                    "Autonomous mode accepts the panels the Project Agent proposes.".to_string(),
                    (DecisionCategory::Design, Impact::Low),
                    "Remove the panel from the Panels list.".to_string(),
                ),
            );
        }
        self.emit(Event::Workspace(workspace));
        Ok(if accepted {
            format!("Added the panel \"{title}\" to the workspace, at version {version}.{warnings}")
        } else {
            format!(
                "Proposed the panel \"{title}\", at version {version}; it shows as Proposed until \
                 the user accepts or removes it.{warnings}"
            )
        })
    }
}

/// A two-way decision the agent made, accepted under the user's preferences.
pub(crate) fn agent_decision(
    id: &ConversationId,
    summary: String,
    choice: String,
    rationale: String,
    (category, impact): (DecisionCategory, Impact),
    revert: String,
) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId::generate(),
        at: Utc::now(),
        conversation: Some(id.clone()),
        task: None,
        summary,
        choice,
        rationale,
        door: Door::TwoWay,
        category,
        impact,
        decided_by: DecidedBy::Agent,
        status: DecisionStatus::Accepted,
        revert: Some(revert),
    }
}

/// The error for a tool the agent was not given.
pub(crate) fn unknown_tool(name: &str, agent: &AgentDefinition) -> String {
    let known: Vec<&str> = agent.tools.iter().map(|tool| tool.name.as_str()).collect();
    format!(
        "There is no tool called \"{name}\". The tools you can call are: {}.",
        known.join(", ")
    )
}

#[cfg(test)]
mod tests;
