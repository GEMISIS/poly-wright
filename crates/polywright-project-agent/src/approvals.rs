//! A specialist's requests for the user: showing them, passing the user's
//! answer on, and allowing tool calls without asking when the user lets
//! agents run commands without asking.
//!
//! Running without asking reaches only a specialist's tool approvals, and
//! only those of tasks already running: runs started afterwards are
//! launched unattended by the backend, so they never ask. A specialist's
//! question (a choice, a confirmation, words) still goes to the user, and
//! so does every one-way door the Project Agent guards, which never comes
//! through here at all. Each call allowed this way is recorded on its task
//! and shown as the task's activity, never as a request.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use polywright_backend::{Interaction, InteractionAnswer, InteractionKind};
use polywright_core::decision::Door;
use polywright_core::task::{ALLOW_ONCE, ALLOW_TASK, DENY, DENY_WITH_NOTE, offers_scope};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{TaskAnswer, TaskId, TaskStatus};

use crate::context;
use crate::policy::{self, Verdict};
use crate::service::Service;
use crate::tasks::{LiveTask, NOT_RUNNING};

/// What a task's activity says about a call allowed without asking.
pub(crate) const ALLOWED: &str = "Allowed without asking";

impl Service {
    /// A specialist needs the user. A tool approval is allowed at once,
    /// without showing it, while the user lets agents run commands without
    /// asking; anything else is shown.
    ///
    /// A shell command whose effects stay in the task's workspace runs
    /// without asking under Autonomous; any command a one-way door, and
    /// every command under another level, still asks
    /// ([`policy::panel_command`]). The command is read once, for that and
    /// for the request's door.
    pub(crate) fn needs_input(self: &Arc<Self>, task: &TaskId, interaction: Interaction) {
        let approval = interaction.kind == InteractionKind::ToolApproval;
        let workdir = self.workdir_of(task);
        let shell = policy::shell_category(interaction.tool.as_deref(), &workdir);
        let stays = shell.is_some_and(|category| {
            policy::panel_command(&self.preferences(), category, false) == Verdict::Proceed
        });
        if approval && self.user_settings().run_without_asking {
            let answer = unasked_answer(&interaction);
            self.allow_without_asking(task, interaction, answer);
        } else if approval && stays {
            let once = once_answer(&interaction);
            self.allow_without_asking(task, interaction, once);
        } else {
            let door = policy::interaction_door(interaction.tool.as_deref(), shell, &workdir);
            self.show(task, &interaction, door, &workdir);
        }
    }

    /// The workspace of the live task `task`; empty once it has finished.
    fn workdir_of(&self, task: &TaskId) -> PathBuf {
        let state = self.state();
        let live = state.tasks.get(task);
        live.map(|live| live.record.workdir.clone())
            .unwrap_or_default()
    }

    /// Show the request to the user, as a one-way door unless its tool
    /// only reads inside the task's workspace or runs a command that stays
    /// in it ([`policy::interaction_door`]).
    fn ask_user(&self, task: &TaskId, interaction: &Interaction) {
        let workdir = self.workdir_of(task);
        let tool = interaction.tool.as_deref();
        let door = policy::interaction_door(tool, policy::shell_category(tool, &workdir), &workdir);
        self.show(task, interaction, door, &workdir);
    }

    /// Show the request to the user behind `door`, and wait on it. The
    /// request is shown once it is kept on its task, so an answer to it
    /// finds it there.
    fn show(&self, task: &TaskId, interaction: &Interaction, door: Door, workdir: &Path) {
        let asked = asked_text(interaction, workdir);
        let shown = Event::TaskNeedsInput {
            task: task.clone(),
            interaction: interaction.id.clone(),
            prompt: format!("{asked}{}", answer_help(interaction)),
            door,
            options: interaction.answer_options.clone(),
            call: interaction.call.clone(),
        };
        self.update_task_saying(task, Some(shown), &mut |live| {
            live.interactions
                .insert(interaction.id.clone(), interaction.clone());
            live.record.status = TaskStatus::NeedsAttention {
                reason: asked.clone(),
            };
            Some(format!("Waiting for you: {asked}"))
        });
    }

    /// Allow a tool call without asking, for the rest of its task when the
    /// request offers that, and record it quietly: on the task's record and
    /// as its activity. If the backend does not take the answer, the user
    /// is asked after all, so the task never waits unseen.
    fn allow_without_asking(
        self: &Arc<Self>,
        task: &TaskId,
        interaction: Interaction,
        answer: InteractionAnswer,
    ) {
        let call = interaction
            .tool
            .clone()
            .unwrap_or_else(|| interaction.prompt.clone());
        let task = task.clone();
        self.spawn(Box::new(move |service| {
            let answered = service.runtime.block_on(service.backend.answer(
                task.clone(),
                interaction.id.clone(),
                answer,
            ));
            match answered {
                Ok(()) => service.update_task(&task, &mut |live| {
                    live.record.auto_approved.push(call.clone());
                    if matches!(live.record.status, TaskStatus::NeedsAttention { .. }) {
                        live.record.status = TaskStatus::Running { stage: None };
                    }
                    Some(format!("{ALLOWED}: {call}"))
                }),
                Err(error) => {
                    tracing::warn!(%error, "a tool call could not be allowed without asking");
                    service.ask_user(&task, &interaction);
                }
            }
        }));
    }

    /// The user now lets agents run commands without asking: allow every
    /// tool call a running task is waiting on, as later ones will be.
    pub(crate) fn allow_waiting(self: &Arc<Self>) {
        let waiting: Vec<(TaskId, Interaction)> = {
            let mut state = self.state();
            let mut waiting = Vec::new();
            for (task, live) in &mut state.tasks {
                let approvals: Vec<String> = live
                    .interactions
                    .values()
                    .filter(|asked| asked.kind == InteractionKind::ToolApproval)
                    .map(|asked| asked.id.clone())
                    .collect();
                for id in approvals {
                    let asked = live.interactions.remove(&id).expect("listed just now");
                    waiting.push((task.clone(), asked));
                }
            }
            waiting
        };
        for (task, interaction) in waiting {
            self.emit(Event::TaskInputSettled {
                task: task.clone(),
                interaction: interaction.id.clone(),
            });
            let answer = unasked_answer(&interaction);
            self.allow_without_asking(&task, interaction, answer);
        }
    }

    /// AnswerTask: pass the user's answer to the backend; the task is then
    /// running again. The request is settled at once, so nothing answers it
    /// twice; if the answer is refused, or the backend does not take it, it
    /// waits again.
    ///
    /// The answer to a yes-or-no question is kept on the task as it is
    /// sent ([`Service::keep_answer`]): what the user really answered, even
    /// when the backend's reply to it is lost.
    pub(crate) fn answer_task(
        self: &Arc<Self>,
        task: TaskId,
        interaction: String,
        answer: TaskAnswer,
    ) {
        if polywright_core::blueprints::is_question(&interaction) {
            return self.answer_blueprint(&task, &interaction, answer);
        }
        let known = self
            .state()
            .tasks
            .get_mut(&task)
            .map(|live| live.interactions.remove(&interaction));
        let Some(asked) = known else {
            let subject = Subject::Task(task);
            return self.refuse_with(NoticeLevel::Warning, subject, NOT_RUNNING.to_string());
        };
        let answer = match interaction_answer(asked.as_ref(), answer) {
            Ok(answer) => answer,
            Err(message) => {
                self.still_asking(&task, asked);
                return self.refuse_with(NoticeLevel::Warning, Subject::Task(task), message);
            }
        };
        self.keep_answer(&task, asked.as_ref(), &answer);
        self.spawn(Box::new(move |service| {
            let answered =
                service
                    .runtime
                    .block_on(service.backend.answer(task.clone(), interaction, answer));
            match answered {
                Ok(()) => {
                    service.update_task(&task, &mut |live| {
                        live.record.status = TaskStatus::Running { stage: None };
                        Some(context::status_label(&live.record.status))
                    });
                    service.ask_next(&task);
                }
                Err(error) => {
                    service.still_asking(&task, asked);
                    let message = format!("Could not pass your answer to the task: {error}");
                    service.refuse_with(NoticeLevel::Error, Subject::Task(task), message);
                }
            }
        }));
    }
}

impl Service {
    /// A request of `task`'s is no longer open: answered here or anywhere
    /// else, timed out or cancelled. Its prompt goes and the task reads as
    /// running, unless another of its requests (another sub-agent's) still
    /// waits, which is shown next. One already answered here is gone.
    pub(crate) fn input_settled(&self, task: &TaskId, interaction: &str) {
        let removed = self
            .state()
            .tasks
            .get_mut(task)
            .and_then(|live| live.interactions.remove(interaction));
        if removed.is_none() {
            return;
        }
        self.emit(Event::TaskInputSettled {
            task: task.clone(),
            interaction: interaction.to_string(),
        });
        // It needed attention while the request waited
        // ([`hold_for_requests`]), which holds it there while another does.
        self.update_task(task, &mut |live| {
            live.record.status = TaskStatus::Running { stage: None };
            Some(context::status_label(&live.record.status))
        });
        self.ask_next(task);
    }

    /// Show the next request `task` still waits on, if any: a task's
    /// sub-agents may ask at once, and only one request shows at a time.
    fn ask_next(&self, task: &TaskId) {
        let next = self
            .state()
            .tasks
            .get(task)
            .and_then(|live| live.interactions.values().next().cloned());
        if let Some(next) = next {
            self.ask_user(task, &next);
        }
    }

    /// `asked` was not answered after all: it waits again, while its task
    /// runs.
    fn still_asking(&self, task: &TaskId, asked: Option<Interaction>) {
        if let (Some(asked), Some(live)) = (asked, self.state().tasks.get_mut(task)) {
            live.interactions.insert(asked.id.clone(), asked);
        }
    }
}

/// What a request asks, in words: its prompt, then its tool's call, and
/// that it reads outside the task's `workdir` when it does.
fn asked_text(interaction: &Interaction, workdir: &Path) -> String {
    let Some(tool) = &interaction.tool else {
        return interaction.prompt.clone();
    };
    match policy::reads_outside(tool, workdir) {
        true => format!("{}\n{tool}\n{}", interaction.prompt, policy::READS_OUTSIDE),
        false => format!("{}\n{tool}", interaction.prompt),
    }
}

/// `live`'s status while any request of its, its own or a sub-agent's,
/// waits on the user: it needs attention, whatever moved it on meanwhile
/// (the backend's status, a stage change, a sibling allowed without
/// asking), so no waiting request goes unseen. A status already needing
/// attention keeps its reason; a finished task stays finished.
pub(crate) fn hold_for_requests(live: &mut LiveTask) {
    let Some(first) = live.interactions.values().next() else {
        return;
    };
    let status = &live.record.status;
    if status.is_terminal() || matches!(status, TaskStatus::NeedsAttention { .. }) {
        return;
    }
    live.record.status = TaskStatus::NeedsAttention {
        reason: asked_text(first, &live.record.workdir),
    };
}

/// How a tool call is allowed without asking: for the rest of its task
/// when the request offers that with something to keep
/// ([`offers_scope`]), otherwise once. A run scope that keeps nothing
/// allows the call once whatever it is called, so it is not sent as more.
pub(crate) fn unasked_answer(interaction: &Interaction) -> InteractionAnswer {
    if offers_scope(&interaction.answer_options, ALLOW_TASK) {
        InteractionAnswer::Option {
            id: ALLOW_TASK.to_string(),
            feedback: None,
        }
    } else {
        once_answer(interaction)
    }
}

/// How a command is allowed on its own merits: once, never for the rest of
/// its task, since the next command is read again.
fn once_answer(interaction: &Interaction) -> InteractionAnswer {
    if interaction.offers(ALLOW_ONCE) {
        InteractionAnswer::Option {
            id: ALLOW_ONCE.to_string(),
            feedback: None,
        }
    } else {
        InteractionAnswer::Approve
    }
}

/// The user's answer to a specialist's request, in the backend's terms.
///
/// An option the request lists goes by its word, its note only with a
/// refusal; one it does not list is refused. Allow and Deny go by the
/// request's own words for them when it lists them (`allow`, `deny`, and
/// `deny-feedback` with a note), and otherwise as before: Allow picks the
/// first option of a choice, passes the note (or "Yes") for a question
/// asking for words, and approves anything else once.
pub(crate) fn interaction_answer(
    interaction: Option<&Interaction>,
    answer: TaskAnswer,
) -> Result<InteractionAnswer, String> {
    let offers = |id: &str| interaction.is_some_and(|asked| asked.offers(id));
    let lists = interaction.is_some_and(|asked| !asked.answer_options.is_empty());
    match answer {
        TaskAnswer::Option { id, .. } if lists && !offers(&id) => Err(format!(
            "That request can’t be answered with “{id}”; it may have changed. Try again."
        )),
        TaskAnswer::Option { id, note } => {
            let feedback = note.filter(|_| id.starts_with(DENY));
            Ok(InteractionAnswer::Option { id, feedback })
        }
        TaskAnswer::Allow { note } => Ok(allow(interaction, note)),
        TaskAnswer::Deny { note: Some(note) } if offers(DENY_WITH_NOTE) => {
            Ok(InteractionAnswer::Option {
                id: DENY_WITH_NOTE.to_string(),
                feedback: Some(note),
            })
        }
        TaskAnswer::Deny { note: None } if offers(DENY) => Ok(InteractionAnswer::Option {
            id: DENY.to_string(),
            feedback: None,
        }),
        TaskAnswer::Deny { note } => Ok(InteractionAnswer::Deny { feedback: note }),
        TaskAnswer::Choose { option } => choose(interaction, option),
    }
}

/// The user's pick among a question's options: refused unless the question
/// still offers it, so a stale pick never answers a different question.
fn choose(interaction: Option<&Interaction>, option: String) -> Result<InteractionAnswer, String> {
    let offered = interaction.is_some_and(|asked| {
        asked.kind == InteractionKind::Choice && asked.options.contains(&option)
    });
    match offered {
        true => Ok(InteractionAnswer::Choice(option)),
        false => Err(format!(
            "That question doesn’t offer “{option}”; it may have changed. Try again."
        )),
    }
}

/// What Allow means for `interaction`.
fn allow(interaction: Option<&Interaction>, note: Option<String>) -> InteractionAnswer {
    let kind = interaction.map(|asked| {
        (
            asked.kind,
            asked.options.first().cloned(),
            asked.offers(ALLOW_ONCE),
        )
    });
    match kind {
        Some((InteractionKind::Choice, Some(first), _)) => InteractionAnswer::Choice(first),
        Some((InteractionKind::FreeText, _, _)) => {
            InteractionAnswer::Text(note.unwrap_or_else(|| "Yes".to_string()))
        }
        Some((_, _, true)) => InteractionAnswer::Option {
            id: ALLOW_ONCE.to_string(),
            feedback: None,
        },
        _ => InteractionAnswer::Approve,
    }
}

/// What Approve means for a specialist's question, as lines added to its
/// prompt: the options, if any, one `- option` line each under `Options:`
/// (so an option may hold a comma), then a line starting `Approve` that
/// quotes what it picks, sends or runs. The UI reads these lines to offer
/// each option and to label its Approve button.
pub(crate) fn answer_help(interaction: &Interaction) -> String {
    match (
        interaction.kind,
        interaction.options.first(),
        &interaction.tool,
    ) {
        (InteractionKind::Choice, Some(first), _) => {
            let options: Vec<String> = interaction
                .options
                .iter()
                .map(|option| format!("- {option}"))
                .collect();
            format!(
                "\nOptions:\n{}\nApprove chooses \"{first}\"",
                options.join("\n")
            )
        }
        (InteractionKind::FreeText, _, _) => {
            "\nApprove sends your note as the answer, or \"Yes\" without one".to_string()
        }
        (InteractionKind::Confirm, _, _) => "\nApprove answers \"yes\"".to_string(),
        (InteractionKind::ToolApproval, _, Some(tool)) => format!("\nApprove runs \"{tool}\" once"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests;
