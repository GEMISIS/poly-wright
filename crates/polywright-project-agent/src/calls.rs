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

use polywright_backend::tools::{
    ASK_USER, AskUserArgs, CHECK_CAPABILITY, CHECK_ENVIRONMENT, CREATE_SPECIALIST,
    CheckEnvironmentArgs, DISPATCH_SPECIALIST, DispatchArgs, DispatchCall, EDIT_PANEL,
    EditPanelArgs, FIND_ITEMS, FOLLOW_UP_TASK, FindItemsArgs, KEEP_ATTACHMENT, KeepAttachmentArgs,
    LIST_DIR, MERGE_ITEMS, MESSAGE_TASK, MergeItemsArgs, PANEL_VERSIONS, PLACE_OUTPUT,
    PROPOSE_PROJECT, PROPOSE_VERSION_CONTROL, PanelIdArgs, PlaceOutputArgs, READ_FILE, READ_PANEL,
    RECORD_ASSUMPTION, REPORT_BUG, RESTORE_PANEL, RecordAssumptionArgs, RestorePanelArgs,
    SAVE_ITEM, SEARCH_FILES, STOP_TASK, SaveItemArgs, TASK_STATUS,
};
use polywright_backend::tools::{
    COPY_ITEM, CopyItemArgs, SET_KIND, SET_PANEL, SetKindArgs, SetPanelArgs,
};
use polywright_backend::tools::{
    DESCRIBE_CATALOG, DRAFT_PANEL, DROP_PANEL, DescribeCatalogArgs, DraftPanelArgs, DropPanelArgs,
    PROPOSE_PANEL, ProposePanelArgs, SET_PROPOSAL, SetProposalArgs,
};
use polywright_backend::{AgentDefinition, TurnItem};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{
    ConversationKind, MessageContent, Question, QuestionOption, Role,
};
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::{ConversationId, DecisionId, QuestionId};
use serde_json::Value;

use crate::conversation::{Asked, Outstanding, Purpose, tool_result};
use crate::json_error;
use crate::policy::{self, Verdict};
use crate::service::Service;
use crate::tools::{self, LIMITS};
use crate::turn::conversation;

/// What the Project Agent is told when a task or panel needs project state.
pub(crate) const NO_STATE: &str = "PolyWright has no project state here yet. Ask the user to \
    choose \"Keep state here\" in the banner above the conversation, which creates \
    .polywright/, then try again.";

/// How an assumption is undone when the agent does not say.
pub(crate) const DEFAULT_REVERT: &str = "Tell the Project Agent to change it.";

/// Why a question that was not asked was decided as it was, for the ledger.
pub(crate) const NOT_ASKED_WHY: &str = "The Project Agent recommended it, and your autonomy \
    setting leaves a choice like this, which is easy to undo, to the agent.";

/// What ask_user answers for a question that was not put to the user: go on
/// with the recommended option, `label`, and say so.
pub(crate) fn not_asked(label: &str) -> String {
    format!(
        "Not asked: at the user's autonomy setting this choice is yours to make. Go on with the \
         option you recommended, \"{label}\". It is recorded as an assumption; say in your reply \
         what you assumed, in a sentence, so the user can correct it. Don't ask this again."
    )
}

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
        if let Some(refused) = self.nothing_started(id, name) {
            return Err(refused);
        }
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
            DISPATCH_SPECIALIST => {
                tools::parse(name, args, schema).and_then(|asked: DispatchCall| {
                    // What marks a task as a repair is PolyWright's own:
                    // a model's call never sets it.
                    let args = DispatchArgs {
                        repairing: None,
                        ..asked.args
                    };
                    self.dispatch_call(id, &call.id, DispatchCall { args, ..asked })
                })
            }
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
            polywright_backend::tools::RUN_JOB => tools::parse(name, args, schema)
                .and_then(|args| self.run_job(id, &args))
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
            COPY_ITEM => tools::parse(name, args, schema)
                .and_then(|args: CopyItemArgs| self.copy_item(&args))
                .map(Some),
            SET_KIND => tools::parse(name, args, schema)
                .and_then(|args: SetKindArgs| self.set_kind(&args))
                .map(Some),
            SET_PANEL => tools::parse(name, args, schema)
                .and_then(|args: SetPanelArgs| self.set_panel(&args))
                .map(Some),
            FIND_ITEMS => tools::parse(name, args, schema)
                .and_then(|args: FindItemsArgs| self.find_items_call(&args))
                .map(Some),
            MERGE_ITEMS => tools::parse(name, args, schema)
                .and_then(|args: MergeItemsArgs| self.merge_items_call(id, &args))
                .map(Some),
            PLACE_OUTPUT => tools::parse(name, args, schema)
                .and_then(|args: PlaceOutputArgs| self.place_output_call(&args))
                .map(Some),
            READ_PANEL => tools::parse(name, args, schema)
                .and_then(|args: PanelIdArgs| self.read_panel(&args))
                .map(Some),
            EDIT_PANEL => tools::parse(name, args, schema)
                .and_then(|args: EditPanelArgs| self.edit_panel(&args))
                .map(Some),
            PANEL_VERSIONS => tools::parse(name, args, schema)
                .map(|args: PanelIdArgs| Some(self.panel_versions_call(&args))),
            RESTORE_PANEL => tools::parse(name, args, schema)
                .and_then(|args: RestorePanelArgs| self.restore_panel_call(&args))
                .map(Some),
            PROPOSE_PROJECT => tools::parse(name, args, schema)
                .and_then(|args| self.propose_project(id, &call.id, args)),
            polywright_backend::tools::PROPOSE_STRUCTURE => tools::parse(name, args, schema)
                .and_then(|args| self.propose_structure(id, &call.id, args)),
            REPORT_BUG => tools::parse(name, args, schema)
                .and_then(|args| self.report_bug(args))
                .map(Some),
            CHECK_ENVIRONMENT => tools::parse::<CheckEnvironmentArgs>(name, args, schema)
                .map(|_| Some(self.check_environment())),
            PROPOSE_VERSION_CONTROL => tools::parse(name, args, schema)
                .and_then(|args| self.propose_version_control(id, &call.id, args)),
            PROPOSE_PANEL => tools::parse(name, args, schema)
                .and_then(|args: ProposePanelArgs| self.propose_panel(id, &args))
                .map(Some),
            polywright_backend::tools::SUGGEST_PANEL => tools::parse(name, args, schema)
                .and_then(|args| self.suggest_panel(&args))
                .map(Some),
            SET_PROPOSAL => tools::parse(name, args, schema)
                .and_then(|args: SetProposalArgs| self.set_proposal(id, args))
                .map(Some),
            DROP_PANEL => tools::parse(name, args, schema)
                .and_then(|args: DropPanelArgs| self.drop_panel(id, &args))
                .map(Some),
            DRAFT_PANEL => tools::parse(name, args, schema)
                .and_then(|args: DraftPanelArgs| self.draft_panel(id, &args))
                .map(Some),
            DESCRIBE_CATALOG => tools::parse::<DescribeCatalogArgs>(name, args, schema)
                .map(|_| Some(panel_spec::catalog::describe_catalog().to_string())),
            _ => Err(unknown_tool(name, agent)),
        }
    }

    /// ask_user: show the question; its result is the user's answer. A
    /// question the user's autonomy does not call for
    /// ([`policy::pose_question`]) is not shown: its recommended option is
    /// recorded as an assumption, and the result says to go on with it.
    fn ask(&self, id: &ConversationId, call: &str, args: AskUserArgs) -> Option<String> {
        let options: Vec<QuestionOption> = args
            .options
            .into_iter()
            .map(|option| QuestionOption {
                label: option.label,
                description: option.description,
            })
            .collect();
        let recommended = args.recommended.filter(|index| *index < options.len());
        let label = recommended
            .and_then(|index| options.get(index))
            .map(|option| option.label.clone());
        let posed = policy::pose_question(
            &self.preferences(),
            args.category,
            args.door,
            args.impact,
            label.is_some(),
        );
        if let Some(label) = label.filter(|_| !posed) {
            self.note_assumption(
                id,
                agent_decision(
                    id,
                    args.question.clone(),
                    format!("{label} (in place of asking: {})", args.question),
                    NOT_ASKED_WHY.to_string(),
                    (args.category, args.impact),
                    DEFAULT_REVERT.to_string(),
                ),
            );
            return Some(not_asked(&label));
        }
        let question = Question {
            id: QuestionId::generate(),
            prompt: args.question,
            recommended,
            allow_free_text: args.allow_free_text || options.is_empty(),
            long_answer: args.long_answer,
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
        at: Timestamp::now(),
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
