//! Telling a running task something: the Project Agent's message_task, and
//! the user's "Tell this task…" (`Command::MessageTask`).
//!
//! A message adjusts a task without stopping it ("use port 3000 instead"):
//! its agents read it on their next turn. Whether it lands is the task's
//! current step's call, and a task that has finished takes none, so each
//! outcome is said in plain words, shown on the task
//! ([`Event::TaskMessaged`]), and only a message that could not be sent at
//! all is an error. The backend says when a task starts or stops taking
//! messages, which the UI shows as whether "Tell this task…" is offered.

use std::sync::Arc;

use polywright_backend::tools::MessageTaskArgs;
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{MessageDelivery, TaskId};

use crate::service::Service;
use crate::task_tools::find;

/// The most bytes of what a running task wrote lately that task_status
/// carries, from the end.
pub(crate) const LATELY_BYTES: usize = 600;

/// What marks the start of what a task wrote lately, when the start was cut.
pub(crate) const EARLIER: &str = "…";

impl Service {
    /// The backend says whether `task` takes messages now: keep it for
    /// task_status, and show it.
    pub(crate) fn takes_messages(&self, task: &TaskId, accepts: Option<bool>) {
        if let Some(live) = self.state().tasks.get_mut(task) {
            live.accepts = accepts;
        }
        self.emit(Event::TaskTakesMessages {
            task: task.clone(),
            accepts,
        });
    }

    /// Tell `task` `text`, show what became of it on the task, and return
    /// the task's title with it. A task that is not running has finished; a
    /// message the backend could not take at all is an error.
    pub(crate) fn tell(
        &self,
        task: &TaskId,
        text: &str,
    ) -> Result<(String, MessageDelivery), String> {
        let live = self
            .state()
            .tasks
            .get(task)
            .map(|live| (live.record.title.clone(), live.activity));
        let (title, delivery) = match live {
            Some((title, activity)) => {
                let sent = self.runtime.block_on(self.backend.send_message(
                    task.clone(),
                    text.to_string(),
                    Vec::new(),
                ));
                let delivery = sent
                    .map_err(|error| format!("Could not send the message to “{title}”: {error}"))?;
                if delivery == MessageDelivery::Delivered {
                    self.emit(Event::ActivityUpdated {
                        id: activity,
                        detail: format!("Told: {text}"),
                    });
                }
                (title, delivery)
            }
            None => {
                let tasks = self.task_records()?;
                let record = find(&tasks, &task.0)?;
                if !record.status.is_terminal() {
                    return Err(format!(
                        "PolyWright isn't following “{}” [{}] right now, so a message can't \
                         reach it.",
                        record.title, task.0
                    ));
                }
                (record.title.clone(), MessageDelivery::Finished)
            }
        };
        self.emit(Event::TaskMessaged {
            task: task.clone(),
            text: text.to_string(),
            delivery,
        });
        Ok((title, delivery))
    }

    /// message_task: tell a running task the user's adjustment, and say what
    /// became of it. Only a delivered message is a success.
    pub(crate) fn message_task_call(&self, args: MessageTaskArgs) -> Result<String, String> {
        let task = TaskId(args.task);
        let (title, delivery) = self.tell(&task, &args.message)?;
        let id = &task.0;
        match delivery {
            MessageDelivery::Delivered => Ok(format!(
                "Told “{title}” [{id}]. Its agents read the message on their next turn, and the \
                 task goes on with the change."
            )),
            MessageDelivery::NotTaking => Err(format!(
                "“{title}” [{id}] is on a step that doesn't take messages, so it wasn't told. \
                 Tell the user: a later step may take it, or the task can be stopped and \
                 started again with the change."
            )),
            MessageDelivery::Finished => Err(format!(
                "“{title}” [{id}] has already finished, so it wasn't told. Use follow_up_task \
                 to build on what it did."
            )),
        }
    }

    /// MessageTask: the user's "Tell this task…", on its own blocking task.
    /// A message that could not be sent is refused, saying why.
    pub(crate) fn message_task(self: &Arc<Self>, task: TaskId, text: String) {
        self.spawn(Box::new(move |service| {
            if let Err(problem) = service.tell(&task, &text) {
                service.refuse_with(NoticeLevel::Warning, Subject::Task(task), problem);
            }
        }));
    }

    /// What task_status adds for a task still running: whether it takes
    /// messages now, and what its current step wrote lately. Nothing for a
    /// task that is not running, or for what the backend cannot say.
    pub(crate) fn live_detail(&self, task: &TaskId) -> String {
        let accepts = self.state().tasks.get(task).map(|live| live.accepts);
        let Some(accepts) = accepts else {
            return String::new();
        };
        let mut detail = match accepts {
            Some(true) => "\nIt takes messages now: message_task reaches it.".to_string(),
            Some(false) => "\nThe step it is on doesn't take messages.".to_string(),
            None => String::new(),
        };
        let progress = self.runtime.block_on(self.backend.progress(task.clone()));
        if let Ok(lately) = progress.as_deref().map(str::trim)
            && !lately.is_empty()
        {
            detail.push_str(&format!(
                "\nLately it wrote:\n{}",
                tail(lately, LATELY_BYTES)
            ));
        }
        detail
    }
}

/// The last `limit` bytes of `text` at a character boundary, marked
/// [`EARLIER`] when its start was cut.
pub(crate) fn tail(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let start = text.ceil_char_boundary(text.len() - limit);
    format!("{EARLIER}{}", text.get(start..).unwrap_or_default())
}

#[cfg(test)]
mod tests;
