//! The Project Creator: the interview that sets up a new project.
//!
//! The creator runs the same loop as the Project Agent, with its own agent
//! definition. Its proposal is a one-way door: accepting it creates
//! `.polywright/` with the proposed manifest, makes the folder a git
//! repository if it is not one, and dispatches the scaffolder. When the
//! scaffolder finishes, the interview ends and a fresh Project Agent
//! conversation opens.

use std::collections::BTreeMap;
use std::sync::Arc;

use polywright_backend::tools::{DispatchArgs, ProposeProjectArgs};
use polywright_core::conversation::{MessageContent, Question, QuestionOption, Role};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact, Preferences};
use polywright_core::manifest::{MANIFEST_SCHEMA, ProjectManifest};
use polywright_core::store::TranscriptRecord;
use polywright_core::task::TaskStatus;
use polywright_core::worker::Event;
use polywright_core::{ActivityKind, ActivityOutcome, ConversationId, MARKER_DIR, QuestionId};

use crate::context;
use crate::conversation::{Purpose, new_message};
use crate::service::{Service, State};
use crate::turn::conversation;

/// The specialist that sets a new project up.
pub(crate) const SCAFFOLDER: &str = "scaffolder";

impl Service {
    /// propose_project: ask the user to confirm the proposal.
    pub(crate) fn propose_project(
        &self,
        id: &ConversationId,
        call: &str,
        args: ProposeProjectArgs,
    ) -> Option<String> {
        self.pose(id, call, project_question(&args), Purpose::Create(args));
        None
    }

    /// The user accepted the proposal: set the project up and scaffold it, on
    /// its own task, shown as the activity "Setting up <name>".
    pub(crate) fn create_project(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: Question,
        args: ProposeProjectArgs,
    ) {
        let label = format!("Setting up {}", args.name);
        let activity = self.announce(label, ActivityKind::Background, false);
        let (id, call) = (id.clone(), call.to_string());
        self.spawn(Box::new(move |service| {
            let outcome = match service.set_up_project(&id, &call, &question, args) {
                Ok(()) => ActivityOutcome::Succeeded,
                Err(problem) => {
                    service.complete(&id, &call, problem.clone(), true);
                    ActivityOutcome::Failed { message: problem }
                }
            };
            service.emit(Event::ActivityFinished {
                id: activity,
                outcome,
            });
        }));
    }

    /// Create `.polywright/` and git if needed, record the decision, and
    /// start the scaffolder; or say what went wrong.
    fn set_up_project(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: &Question,
        args: ProposeProjectArgs,
    ) -> Result<(), String> {
        let manifest = ProjectManifest {
            schema: MANIFEST_SCHEMA,
            name: args.name.clone(),
            description: args.description.clone(),
            kind: Some(args.kind.clone()),
            stack: args.stack.clone(),
            preferences: Preferences {
                autonomy: args.autonomy,
                categories: BTreeMap::new(),
            },
        };
        self.init_state(&manifest)
            .and_then(|()| self.store.save_manifest(&manifest))
            .map_err(|error| format!("Could not create {MARKER_DIR}/: {error}"))?;
        if !self.vcs.is_repo() {
            self.vcs.init().map_err(|error| {
                format!(
                    "Created {MARKER_DIR}/, but could not make the folder a git repository: \
                     {error}"
                )
            })?;
        }
        self.refresh_setup();
        let stack = args.stack.join(", ");
        let choice = format!("{}: {} ({stack})", args.name, args.kind);
        self.decided(id, question, &choice, DecisionStatus::Accepted);
        let problem = match self.dispatch_problem(SCAFFOLDER) {
            Some(problem) => problem,
            None => {
                let scaffold = DispatchArgs {
                    specialist: SCAFFOLDER.to_string(),
                    title: format!("Scaffold {}", args.name),
                    task: args.scaffold,
                    constraints: Vec::new(),
                    acceptance: Vec::new(),
                };
                match self.begin_task(id, call, scaffold, Some(args.name)) {
                    Ok(()) => return Ok(()),
                    Err(problem) => problem,
                }
            }
        };
        Err(format!(
            "The project is set up ({MARKER_DIR}/ and git), but the scaffolder could not start: \
             {problem}"
        ))
    }

    /// The scaffolder finished: end the interview, carry over anything the
    /// user sent meanwhile, and open a fresh Project Agent conversation.
    /// Returns its id.
    pub(crate) fn end_creator(
        &self,
        state: &mut State,
        creator: &ConversationId,
        name: &str,
        status: &TaskStatus,
    ) -> ConversationId {
        let interview = conversation(state, creator);
        interview.resume = false;
        let carried = std::mem::take(&mut interview.queue);
        let id = ConversationId::generate();
        let mut fresh = self.fresh(&id, false);
        let status = context::status_label(status);
        let text = format!(
            "{name} is set up; the scaffolder {status}. Tell the Project Agent what to work on \
             next."
        );
        self.record(
            &id,
            &mut fresh,
            TranscriptRecord::Message {
                message: new_message(Role::System, MessageContent::Notice { text }),
            },
        );
        for text in &carried {
            let content = MessageContent::Text { text: text.clone() };
            self.record(
                &id,
                &mut fresh,
                TranscriptRecord::Message {
                    message: new_message(Role::User, content),
                },
            );
        }
        fresh.queue = carried;
        state.conversations.insert(id.clone(), fresh);
        state.current = Some(id.clone());
        self.opened(state, &id);
        id
    }
}

/// The confirmation question for a proposal: a one-way door.
pub(crate) fn project_question(args: &ProposeProjectArgs) -> Question {
    let stack = args.stack.join(", ");
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "Create \"{}\"?\n\n{}\n\nKind: {}\nStack: {stack}\nWhy: {}\n\nThis creates \
             {MARKER_DIR}/ to keep the project's state, makes this folder a git repository if it \
             is not one yet, and starts the scaffolder specialist to set it up.",
            args.name, args.description, args.kind, args.rationale
        ),
        options: vec![
            QuestionOption {
                label: "Create it".to_string(),
                description: "Set the project up as proposed.".to_string(),
            },
            QuestionOption {
                label: "Change something".to_string(),
                description: "Tell the Project Creator what to change first.".to_string(),
            },
        ],
        recommended: None,
        allow_free_text: true,
        door: Door::OneWay,
        category: DecisionCategory::Architecture,
        impact: Impact::High,
    }
}
