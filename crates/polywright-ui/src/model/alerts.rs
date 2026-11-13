//! What deserves a desktop notification while the user is away from
//! PolyWright: setting the project up finishing, or pausing until the
//! user continues it, and a task finishing, failing or needing the user.
//!
//! The model only notes them; the shell decides whether to show one (the
//! user turned notifications on, and the window is not in front, or the
//! project is not on screen) and words it with the project's name.

use polywright_core::TaskId;
use polywright_core::task::TaskRecord;
use polywright_core::worker::{CreationStep, SetupPause, StepState};

use super::creation::Creation;

/// Something worth telling the user about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Alert {
    /// Setting the project up is over.
    SetupFinished {
        /// How the panels came out, such as "3 panels", when they did.
        panels: Option<String>,
        /// Whether a step did not finish.
        gaps: bool,
    },
    /// Setting the project up is paused, and waits for the user to
    /// continue it: read back after PolyWright closed, it came to a step
    /// that only the user starts; or its starting setup didn't make it
    /// into the project.
    SetupPaused(SetupPause),
    /// A task ended.
    TaskEnded {
        /// The task.
        task: TaskId,
        /// Its title.
        title: String,
        /// Why it failed, in its first line, when it did.
        failed: Option<String>,
    },
    /// What a panel asked to open can't be opened.
    CantOpen {
        /// Why, in a sentence.
        why: String,
    },
    /// A file or folder the user made, renamed or deleted in the file
    /// browser wasn't.
    CantChange {
        /// Why, in a sentence.
        why: String,
    },
    /// A task waits for the user.
    TaskNeedsYou {
        /// The task.
        task: TaskId,
        /// Its title, when the shell knows it.
        title: Option<String>,
        /// What it asks, in its first line.
        asks: String,
    },
}

impl Alert {
    /// Whether it is said in the window, as a toast, even for the project
    /// on screen when no desktop notification goes out: a panel's
    /// notification, what it asked to open that can't be, and a change
    /// in the file browser that didn't happen have nowhere else to show.
    /// The rest show in the project itself.
    pub(crate) fn toasts_in_sight(&self) -> bool {
        matches!(self, Self::CantOpen { .. } | Self::CantChange { .. })
    }
}

/// The alert for setting up that `creation` says is over.
pub(crate) fn setup_finished(creation: &Creation) -> Alert {
    let panels = creation
        .steps
        .iter()
        .find(|known| known.step == CreationStep::Panels && known.state == StepState::Done)
        .and_then(|known| known.detail.clone());
    Alert::SetupFinished {
        panels,
        gaps: creation.failed(),
    }
}

/// The alert a task's change from `old` to `new` deserves: one when it
/// succeeds or fails, none when the user cancelled it or nothing ended.
pub(crate) fn task_changed(old: Option<&TaskRecord>, new: &TaskRecord) -> Option<Alert> {
    if old.is_some_and(|old| old.status == new.status) {
        return None;
    }
    let failed = match &new.status {
        polywright_core::TaskStatus::Succeeded => None,
        polywright_core::TaskStatus::Failed { message } => Some(first_line(message)),
        _ => return None,
    };
    Some(Alert::TaskEnded {
        task: new.id.clone(),
        title: new.title.clone(),
        failed,
    })
}

/// The first line of `text`, trimmed.
pub(crate) fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_string()
}

#[cfg(test)]
mod tests {
    use polywright_core::TaskStatus;
    use polywright_core::worker::CreationProgress;

    use super::*;
    use crate::tests::fixtures::task_at;

    #[test]
    fn a_finished_setup_says_how_the_panels_came_out() {
        let mut creation = Creation::default();
        assert_eq!(
            setup_finished(&creation),
            Alert::SetupFinished {
                panels: None,
                gaps: false
            }
        );
        creation.progressed(CreationProgress {
            step: CreationStep::Panels,
            state: StepState::Done,
            detail: Some("3 panels".to_string()),
            retries: Vec::new(),
        });
        creation.progressed(CreationProgress {
            step: CreationStep::Scaffold,
            state: StepState::Failed("no".to_string()),
            detail: None,
            retries: Vec::new(),
        });
        assert_eq!(
            setup_finished(&creation),
            Alert::SetupFinished {
                panels: Some("3 panels".to_string()),
                gaps: true
            }
        );
    }

    #[test]
    fn only_an_end_the_user_did_not_choose_is_worth_an_alert() {
        let running = task_at("t", "Add auth", TaskStatus::Running { stage: None }, 0);
        let mut done = running.clone();
        done.status = TaskStatus::Succeeded;
        assert_eq!(
            task_changed(Some(&running), &done),
            Some(Alert::TaskEnded {
                task: done.id.clone(),
                title: "Add auth".to_string(),
                failed: None,
            })
        );
        assert_eq!(task_changed(Some(&done), &done), None, "no change");
        let mut failed = running.clone();
        failed.status = TaskStatus::Failed {
            message: " Tests failed \nstack".to_string(),
        };
        assert_eq!(
            task_changed(None, &failed),
            Some(Alert::TaskEnded {
                task: failed.id.clone(),
                title: "Add auth".to_string(),
                failed: Some("Tests failed".to_string()),
            })
        );
        let mut cancelled = running.clone();
        cancelled.status = TaskStatus::Cancelled;
        assert_eq!(task_changed(Some(&running), &cancelled), None);
        assert_eq!(task_changed(None, &running), None);
        assert_eq!(first_line(""), "");
    }
}
