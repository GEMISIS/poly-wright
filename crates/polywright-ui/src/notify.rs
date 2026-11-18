//! Desktop notifications: the seam the binary fills with the platform's
//! own, and the words of each one.
//!
//! The shell notes what deserves a notification as events arrive
//! (in its model's alerts) and hands each one, worded here, to a
//! [`Notifier`] when the user turned notifications on and the project is
//! out of sight: the window is in the background, or the project is set up
//! behind the start page. Clicking one brings the window forward on the
//! project, and on the task it is about. A notifier never waits: it shows
//! notifications and listens for clicks on threads of its own.

use std::path::{Path, PathBuf};

use polywright_core::TaskId;
use polywright_core::worker::SetupPause;

use crate::model::alerts::Alert;

/// What a notification opens when it is clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationTarget {
    /// The project's folder.
    pub project: PathBuf,
    /// The task it is about, if it is about one.
    pub task: Option<TaskId>,
}

/// One desktop notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// Its title, such as "“web demo” is ready".
    pub title: String,
    /// The line under it.
    pub body: String,
    /// What clicking it opens.
    pub target: NotificationTarget,
}

/// Shows desktop notifications and says which were clicked. The binary's
/// uses the operating system's; tests record them.
pub trait Notifier {
    /// Show `notification`. Returns at once.
    fn notify(&mut self, notification: Notification);

    /// What the notifications clicked since the last call open. Returns at
    /// once.
    fn clicked(&mut self) -> Vec<NotificationTarget>;
}

/// `alert`, about the project called `name` in `root`, as a notification.
pub(crate) fn notification(alert: &Alert, name: &str, root: &Path) -> Notification {
    let (title, body, task) = match alert {
        Alert::SetupFinished { gaps: true, .. } => (
            format!("“{name}” is ready"),
            "Setting it up finished, but some steps didn’t. Open it to see what’s left."
                .to_string(),
            None,
        ),
        Alert::SetupFinished {
            panels: Some(panels),
            gaps: false,
        } => (
            format!("“{name}” is ready"),
            format!("Setting it up finished: {panels}."),
            None,
        ),
        Alert::SetupFinished {
            panels: None,
            gaps: false,
        } => (
            format!("“{name}” is ready"),
            "Setting it up finished. Open it to start working.".to_string(),
            None,
        ),
        Alert::SetupPaused(SetupPause::ReadBack) => (
            format!("Setting up “{name}” is paused"),
            "Nothing new starts until you continue. Open it to continue setting up.".to_string(),
            None,
        ),
        Alert::SetupPaused(SetupPause::StartingSetup) => (
            format!("Setting up “{name}” is paused"),
            "Its starting setup didn't make it into the project. Open it to continue setting up."
                .to_string(),
            None,
        ),
        Alert::TaskEnded {
            task,
            title,
            failed: None,
        } => (
            format!("“{title}” finished"),
            format!("In {name}."),
            Some(task),
        ),
        Alert::TaskEnded {
            task,
            title,
            failed: Some(why),
        } => (format!("“{title}” failed"), why.clone(), Some(task)),
        Alert::CantOpen { why } | Alert::CantChange { why } => {
            (why.clone(), format!("In {name}."), None)
        }
        Alert::TaskNeedsYou { task, title, asks } => {
            let title = match title {
                Some(title) => format!("“{title}” needs you"),
                None => format!("A task in {name} needs you"),
            };
            (title, asks.clone(), Some(task))
        }
    };
    Notification {
        title,
        body,
        target: NotificationTarget {
            project: root.to_path_buf(),
            task: task.cloned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(alert: Alert) -> (String, String, Option<TaskId>) {
        let note = notification(&alert, "web demo", Path::new("/p/web-demo"));
        assert_eq!(note.target.project, PathBuf::from("/p/web-demo"));
        (note.title, note.body, note.target.task)
    }

    #[test]
    fn a_finished_setup_says_the_project_is_ready() {
        let ready = |panels: Option<&str>, gaps| Alert::SetupFinished {
            panels: panels.map(str::to_string),
            gaps,
        };
        assert_eq!(
            words(ready(Some("4 panels"), false)),
            (
                "“web demo” is ready".to_string(),
                "Setting it up finished: 4 panels.".to_string(),
                None
            )
        );
        assert_eq!(
            words(ready(None, false)).1,
            "Setting it up finished. Open it to start working."
        );
        assert!(
            words(ready(Some("4 panels"), true))
                .1
                .contains("some steps didn’t")
        );
    }

    #[test]
    fn a_paused_setup_says_what_it_waits_for() {
        assert_eq!(
            words(Alert::SetupPaused(SetupPause::ReadBack)),
            (
                "Setting up “web demo” is paused".to_string(),
                "Nothing new starts until you continue. Open it to continue setting up."
                    .to_string(),
                None
            )
        );
        // Paused for its starting setup, it says what happened instead.
        assert_eq!(
            words(Alert::SetupPaused(SetupPause::StartingSetup)),
            (
                "Setting up “web demo” is paused".to_string(),
                "Its starting setup didn't make it into the project. Open it to continue \
                 setting up."
                    .to_string(),
                None
            )
        );
    }

    #[test]
    fn what_cant_be_opened_says_why_in_the_project() {
        let why = "There's no panel “x” to open.".to_string();
        assert_eq!(
            words(Alert::CantOpen { why: why.clone() }),
            (why, "In web demo.".to_string(), None)
        );
    }

    #[test]
    fn a_task_s_end_or_request_names_it() {
        let task = TaskId("t".to_string());
        let ended = |failed: Option<&str>| Alert::TaskEnded {
            task: task.clone(),
            title: "Add auth".to_string(),
            failed: failed.map(str::to_string),
        };
        assert_eq!(
            words(ended(None)),
            (
                "“Add auth” finished".to_string(),
                "In web demo.".to_string(),
                Some(task.clone())
            )
        );
        assert_eq!(
            words(ended(Some("Tests failed"))),
            (
                "“Add auth” failed".to_string(),
                "Tests failed".to_string(),
                Some(task.clone())
            )
        );
        let needs = |title: Option<&str>| Alert::TaskNeedsYou {
            task: task.clone(),
            title: title.map(str::to_string),
            asks: "Run npm install?".to_string(),
        };
        assert_eq!(words(needs(Some("Add auth"))).0, "“Add auth” needs you");
        assert_eq!(
            words(needs(None)),
            (
                "A task in web demo needs you".to_string(),
                "Run npm install?".to_string(),
                Some(task)
            )
        );
    }
}
