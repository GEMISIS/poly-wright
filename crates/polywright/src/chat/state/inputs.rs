//! A task's request for input in `polywright chat`: printed once, and
//! answered with `/approve` or `/deny` (or, for a command's approval, for
//! the rest of a step or a task, or for everything after a confirmation).

use polywright_core::decision::Door;
use polywright_core::task::{ALLOW_ONCE, offers_scope};
use polywright_core::{AnswerChoice, Command, TaskAnswer, TaskId, ToolCall};

use super::{ChatState, LEFT_OFF, NO_TASK_INPUT, Plan, Reply, Wait, render};

/// A task's request for input, waiting for `/approve` or `/deny`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingInput {
    /// The task.
    pub task: TaskId,
    /// The backend's id for the request.
    pub interaction: String,
    /// The answers it offers, by word.
    pub options: Vec<AnswerChoice>,
}

impl PendingInput {
    /// Whether it offers the answer with word `id`.
    pub(super) fn offers(&self, id: &str) -> bool {
        self.options.iter().any(|option| option.id == id)
    }
}

impl ChatState {
    /// A task's request, printed once and kept by its id until it is
    /// answered or settled: shown again (the next of a task's requests,
    /// say), it is neither kept twice nor printed again.
    pub(super) fn needs_input(
        &mut self,
        pending: PendingInput,
        prompt: &str,
        door: Door,
        call: Option<&ToolCall>,
    ) -> String {
        if self
            .inputs
            .iter()
            .any(|known| known.interaction == pending.interaction)
        {
            return String::new();
        }
        let door = match door {
            Door::OneWay => " (a one-way door: hard to undo)",
            Door::TwoWay => "",
        };
        let tool = pending.offers(ALLOW_ONCE);
        let more = render::longer(&pending.options);
        let words = render::answer_words(&pending.options);
        let prompt = match words.is_empty() {
            true => prompt,
            // The words below say what its option lines would.
            false => prompt.split("\nOptions:").next().unwrap_or(prompt),
        };
        let how = match words.is_empty() {
            true => format!(
                "/approve [NOTE] lets it go ahead{once}; /deny [NOTE] refuses.",
                once = if tool { " once" } else { "" }
            ),
            false => words,
        };
        // The prompt holds a one-line summary of a call; what it would run
        // is under it whole, unless the prompt already says all of it.
        let whole = call
            .filter(|call| !prompt.contains(&call.arguments))
            .map(whole_call)
            .unwrap_or_default();
        let text = format!(
            "task {} needs your input{door}: {prompt}\n{whole}  {how}{more}\n",
            render::short_id(&pending.task.0),
        );
        self.inputs.push(pending);
        self.block(text)
    }

    pub(super) fn task_input_plan(&mut self, answer: TaskAnswer) -> Plan {
        match self.inputs.pop() {
            Some(pending) => Plan::send(
                Command::AnswerTask {
                    task: pending.task.clone(),
                    interaction: pending.interaction,
                    answer,
                },
                Wait::Task(pending.task),
            ),
            None => Plan::Say(NO_TASK_INPUT.to_string()),
        }
    }

    /// `/approve step` or `/approve task`: the latest request, for longer,
    /// when it offers that with something to keep ([`offers_scope`]).
    pub(super) fn scoped_plan(&mut self, id: &str, reach: &str) -> Plan {
        match self.inputs.last() {
            Some(pending) if offers_scope(&pending.options, id) => {
                self.task_input_plan(TaskAnswer::option(id))
            }
            Some(pending) => Plan::Say(render::not_longer(&pending.options, id, reach)),
            None => Plan::Say(NO_TASK_INPUT.to_string()),
        }
    }

    /// The line after `/approve all`: `yes` lets agents run commands without
    /// asking, which allows the commands already waiting too, so they no
    /// longer wait here; anything else leaves the setting off.
    pub(super) fn confirmed_all(&mut self, input: &super::super::input::Input) -> Plan {
        if !yes(input) {
            return Plan::Say(LEFT_OFF.to_string());
        }
        self.inputs.retain(|pending| !pending.offers(ALLOW_ONCE));
        Plan::send(
            Command::SetRunWithoutAsking(true),
            Wait::Reply(Reply::Setup),
        )
    }
}

/// The whole of `call`, under a line saying so and indented, so a command
/// of many lines reads as one block.
fn whole_call(call: &ToolCall) -> String {
    let lines: String = call
        .arguments
        .lines()
        .map(|line| format!("    {line}\n"))
        .collect();
    format!("  {} in full:\n{lines}", call.name)
}

/// Whether `input` answers a confirmation yes.
pub(super) fn yes(input: &super::super::input::Input) -> bool {
    matches!(input, super::super::input::Input::Message(text)
        if ["yes", "y"].contains(&text.to_lowercase().as_str()))
}
