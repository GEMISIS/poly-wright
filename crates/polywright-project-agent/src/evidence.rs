//! The Project Creator's evidence, so it recommends nothing out of habit.
//!
//! check_environment tells the creator what the user's own setup says:
//! whether the folder is already under version control, what their other
//! projects use, whether git knows them, and which tools are installed
//! ([`polywright_core::evidence`]). From that the creator decides whether
//! the project needs version control at all. Only when it does, it calls
//! propose_version_control: a one-way door, so the user is asked, with what
//! was found beside the creator's reason, and git is set up only on their
//! yes. Nothing else ever makes the folder a repository.

use std::sync::Arc;

use polywright_backend::tools::ProposeVersionControlArgs;
use polywright_core::conversation::{ConversationKind, CreatorMode, Question, QuestionOption};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::evidence::{self, Surroundings};
use polywright_core::{ConversationId, QuestionId};

use crate::conversation::Purpose;
use crate::service::Service;
use crate::turn::conversation;

/// The version control question's title, its first line.
pub(crate) const VCS_TITLE: &str = "Make this folder a git repository?";

/// What the user is told agreeing does.
pub(crate) const VCS_EFFECT: &str = "This records everything in the folder now as the first \
    commit. PolyWright can't undo it for you.";

/// The tool's result once the folder is a repository.
pub(crate) const GIT_SET_UP: &str =
    "The folder is a git repository now, with what was in it as the first commit.";

/// Why propose_version_control is refused for a project whose files show
/// work that isn't code, such as a film edit or a manuscript.
pub(crate) const NOT_CODE: &str = "This project's files show work that isn't code (see the \
    `project_map` domains), so version control isn't something to set up for it: don't ask the \
    user about it.";

/// Why propose_version_control is refused for a folder git already tracks.
pub(crate) const ALREADY_GIT: &str = "This folder is already a git repository: there is nothing \
    to set up, so don't ask the user about it.";

impl Service {
    /// Where to look, with the projects folder the user chose, if they did.
    fn surroundings_now(&self) -> Surroundings {
        let projects = self
            .user_settings()
            .projects_folder_or(self.surroundings.projects.clone());
        Surroundings {
            projects,
            ..self.surroundings.clone()
        }
    }

    /// check_environment: what the user's setup says, for the creator.
    pub(crate) fn check_environment(&self) -> String {
        let surroundings = self.surroundings_now();
        evidence::gather(&self.project.root, &surroundings).report(&surroundings.projects)
    }

    /// propose_version_control: ask the user, with what was found beside
    /// `args.reason`. Refused for a folder already under version control.
    pub(crate) fn propose_version_control(
        &self,
        id: &ConversationId,
        call: &str,
        args: ProposeVersionControlArgs,
    ) -> Result<Option<String>, String> {
        if self.vcs.is_repo() {
            return Err(ALREADY_GIT.to_string());
        }
        // A project that already exists says what its work is: version
        // control is for code.
        let existing = ConversationKind::Creator(CreatorMode::ExistingProject);
        let map = self.project_map();
        if conversation(&mut self.state(), id).kind == existing
            && !map.domains.is_empty()
            && !map.is_code()
        {
            return Err(NOT_CODE.to_string());
        }
        let surroundings = self.surroundings_now();
        let found = evidence::gather(&self.project.root, &surroundings);
        if let Some((kind, dir)) = found.repository() {
            return Err(format!(
                "This folder is already under version control ({} at {}): there is nothing to \
                 set up, so don't ask the user about it.",
                kind.name(),
                dir.display()
            ));
        }
        let lines = found.version_control_lines(&surroundings.projects);
        let question = version_control_question(&args.reason, &lines);
        self.pose(id, call, question, Purpose::VersionControl);
        Ok(None)
    }

    /// The user answered the version control question with `choice`: git
    /// is set up, on its own task, only when they `agreed`.
    pub(crate) fn version_control_answered(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: &Question,
        choice: &str,
        agreed: bool,
    ) {
        if !agreed {
            self.decided(id, question, choice, DecisionStatus::Rejected);
            let output = format!(
                "The user doesn't want version control for this project now ({choice}). Go on \
                 without it, and don't ask again."
            );
            return self.complete(id, call, output, false);
        }
        self.decided(id, question, choice, DecisionStatus::Accepted);
        let (id, call) = (id.clone(), call.to_string());
        // `git init` and the first commit run git: not on the dispatcher.
        self.spawn(Box::new(move |service| {
            let (output, failed) = match service.vcs.init() {
                Ok(()) => (GIT_SET_UP.to_string(), false),
                Err(error) => (
                    format!(
                        "Couldn't make this folder a git repository: {error}. Tell the user \
                         plainly, and go on without it."
                    ),
                    true,
                ),
            };
            service.refresh_setup();
            service.complete(&id, &call, output, failed);
        }));
    }
}

/// The version control question: a one-way door, with the creator's
/// `reason` and what was `found`, one fact per line.
pub(crate) fn version_control_question(reason: &str, found: &[String]) -> Question {
    let found: Vec<String> = found.iter().map(|line| format!("- {line}")).collect();
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "{VCS_TITLE}\n\n{}\n\nWhat PolyWright found:\n{}\n\n{VCS_EFFECT}",
            reason.trim(),
            found.join("\n")
        ),
        options: vec![
            QuestionOption {
                label: "Use git".to_string(),
                description: "Make this folder a git repository now.".to_string(),
            },
            QuestionOption {
                label: "Not now".to_string(),
                description: "Go on without version control; you can set it up yourself any time."
                    .to_string(),
            },
        ],
        recommended: Some(0),
        allow_free_text: false,
        long_answer: false,
        door: Door::OneWay,
        category: DecisionCategory::Environment,
        impact: Impact::High,
    }
}
