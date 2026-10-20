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

use std::sync::Arc;

use polywright_backend::{Interaction, InteractionAnswer, InteractionKind};
use polywright_core::task::{ALLOW_ONCE, ALLOW_TASK, DENY, DENY_WITH_NOTE};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{TaskAnswer, TaskId, TaskStatus};

use crate::context;
use crate::policy;
use crate::service::Service;
use crate::tasks::{NOT_RUNNING, answer_help};

/// What a task's activity says about a call allowed without asking.
pub(crate) const ALLOWED: &str = "Allowed without asking";

impl Service {
    /// A specialist needs the user. A tool approval is allowed at once,
    /// without showing it, while the user lets agents run commands without
    /// asking; anything else is shown.
    pub(crate) fn needs_input(self: &Arc<Self>, task: &TaskId, interaction: Interaction) {
        let unasked = interaction.kind == InteractionKind::ToolApproval
            && self.user_settings().run_without_asking;
        if unasked {
            self.allow_without_asking(task, interaction);
        } else {
            self.ask_user(task, &interaction);
        }
    }

    /// Show the request to the user: always a one-way door.
    fn ask_user(&self, task: &TaskId, interaction: &Interaction) {
        let asked = match &interaction.tool {
            Some(tool) => format!("{}\n{tool}", interaction.prompt),
            None => interaction.prompt.clone(),
        };
        self.emit(Event::TaskNeedsInput {
            task: task.clone(),
            interaction: interaction.id.clone(),
            prompt: format!("{asked}{}", answer_help(interaction)),
            door: policy::interaction_door(),
            options: interaction.answer_options.clone(),
        });
        self.update_task(task, &mut |live| {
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
    fn allow_without_asking(self: &Arc<Self>, task: &TaskId, interaction: Interaction) {
        let call = interaction
            .tool
            .clone()
            .unwrap_or_else(|| interaction.prompt.clone());
        let answer = unasked_answer(&interaction);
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
            self.allow_without_asking(&task, interaction);
        }
    }

    /// AnswerTask: pass the user's answer to the backend; the task is then
    /// running again. The request is settled at once, so nothing answers it
    /// twice; if the answer is refused, or the backend does not take it, it
    /// waits again.
    pub(crate) fn answer_task(
        self: &Arc<Self>,
        task: TaskId,
        interaction: String,
        answer: TaskAnswer,
    ) {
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
        self.spawn(Box::new(move |service| {
            let answered =
                service
                    .runtime
                    .block_on(service.backend.answer(task.clone(), interaction, answer));
            match answered {
                Ok(()) => service.update_task(&task, &mut |live| {
                    live.record.status = TaskStatus::Running { stage: None };
                    Some(context::status_label(&live.record.status))
                }),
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
    /// `asked` was not answered after all: it waits again, while its task
    /// runs.
    fn still_asking(&self, task: &TaskId, asked: Option<Interaction>) {
        if let (Some(asked), Some(live)) = (asked, self.state().tasks.get_mut(task)) {
            live.interactions.insert(asked.id.clone(), asked);
        }
    }
}

/// How a tool call is allowed without asking: for the rest of its task
/// when the request offers that, otherwise once.
pub(crate) fn unasked_answer(interaction: &Interaction) -> InteractionAnswer {
    if interaction.offers(ALLOW_TASK) {
        InteractionAnswer::Option {
            id: ALLOW_TASK.to_string(),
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

#[cfg(test)]
mod tests;
