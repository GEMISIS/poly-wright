//! The background worker: the only place PolyWright does I/O for the shell.
//!
//! The UI holds a [`WorkerLink`] and never blocks on it: it queues
//! [`Command`]s and, once per frame, drains whatever [`Event`]s have arrived.
//! The worker holds the matching [`WorkerEndpoint`], does the slow work, and
//! wakes the UI through a [`Repaint`] callback after every event so results
//! appear on the next frame instead of waiting for the next input.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use crate::activity::{ActivityIds, ActivityKind, ActivityOutcome};
use crate::{ActivityId, Project, ProjectSummary};

/// Wakes the UI so it repaints and drains new events.
///
/// In the app this wraps `egui::Context::request_repaint`; tests pass a no-op
/// or a counter.
pub type Repaint = Arc<dyn Fn() + Send + Sync>;

/// A request from the UI to the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Read the project's summary.
    LoadSummary,
    /// Cancel an activity, if it is still running and can be cancelled.
    Cancel(ActivityId),
}

/// Something the worker reports back to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// An activity started.
    ActivityStarted {
        /// The new activity's id.
        id: ActivityId,
        /// A short description, such as "Scanning todo-web".
        label: String,
        /// What kind of work it is.
        kind: ActivityKind,
        /// Whether [`Command::Cancel`] can stop it.
        cancellable: bool,
    },
    /// An activity finished.
    ActivityFinished {
        /// The activity that finished.
        id: ActivityId,
        /// How it ended.
        outcome: ActivityOutcome,
    },
    /// The project summary was read, or the reason it could not be.
    SummaryLoaded(Result<ProjectSummary, String>),
}

/// The UI's end of the worker channel. No method ever waits.
pub struct WorkerLink {
    commands: Sender<Command>,
    events: Receiver<Event>,
}

impl WorkerLink {
    /// Queue `command` for the worker. Returns `false` if the worker has stopped.
    pub fn send(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
    }

    /// Every event that has arrived since the last call, without waiting.
    /// Returns an empty `Vec` (which does not allocate) when nothing is pending.
    pub fn drain(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

/// The worker's end of the channel.
pub struct WorkerEndpoint {
    commands: Receiver<Command>,
    events: Sender<Event>,
    repaint: Repaint,
}

impl WorkerEndpoint {
    /// Wait for the next command. Returns `None` once the UI's link is gone.
    pub fn recv(&self) -> Option<Command> {
        self.commands.recv().ok()
    }

    /// The next command if one is already queued, without waiting.
    pub fn try_recv(&self) -> Option<Command> {
        self.commands.try_recv().ok()
    }

    /// Send `event` to the UI and wake it. Returns `false` if the UI has gone.
    pub fn emit(&self, event: Event) -> bool {
        let sent = self.events.send(event).is_ok();
        (self.repaint)();
        sent
    }
}

/// Create a connected link and endpoint.
///
/// [`spawn_worker`] uses this for the real worker; UI tests use it to stand in
/// for the worker, reading commands from the endpoint and emitting events.
pub fn channel(repaint: Repaint) -> (WorkerLink, WorkerEndpoint) {
    let (command_tx, command_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    let link = WorkerLink {
        commands: command_tx,
        events: event_rx,
    };
    let endpoint = WorkerEndpoint {
        commands: command_rx,
        events: event_tx,
        repaint,
    };
    (link, endpoint)
}

/// Serve `endpoint` for `project` on the current thread, until the UI's link
/// is dropped.
pub fn run_worker(project: &Project, endpoint: &WorkerEndpoint) {
    let mut ids = ActivityIds::default();
    // Commands that arrived while a long activity was checking for its own
    // cancellation, kept in arrival order.
    let mut pending = VecDeque::new();
    while let Some(command) = pending.pop_front().or_else(|| endpoint.recv()) {
        handle(project, endpoint, &mut ids, &mut pending, command);
    }
    tracing::debug!(project = %project.name, "worker stopped: the UI closed its link");
}

/// Start the worker on its own named thread and return the UI's link.
///
/// The thread stops by itself when the link is dropped, so the app never has
/// to join it on exit.
pub fn spawn_worker(project: Project, repaint: Repaint) -> WorkerLink {
    let (link, endpoint) = channel(repaint);
    std::thread::Builder::new()
        .name("polywright-worker".to_string())
        .spawn(move || run_worker(&project, &endpoint))
        .expect("the OS refused to start PolyWright's worker thread");
    link
}

/// What the UI is told when the user cancels a scan.
pub const SCAN_CANCELLED: &str = "Scan cancelled";

fn handle(
    project: &Project,
    endpoint: &WorkerEndpoint,
    ids: &mut ActivityIds,
    pending: &mut VecDeque<Command>,
    command: Command,
) {
    match command {
        Command::LoadSummary => {
            let id = ids.allocate();
            endpoint.emit(Event::ActivityStarted {
                id,
                label: format!("Scanning {}", project.name),
                kind: ActivityKind::Background,
                cancellable: true,
            });
            let mut cancelled = || cancel_requested(endpoint, id, pending);
            let (result, outcome) = match project.summary_unless(&mut cancelled) {
                Ok(Some(summary)) => (Ok(summary), ActivityOutcome::Succeeded),
                Ok(None) => (Err(SCAN_CANCELLED.to_string()), ActivityOutcome::Cancelled),
                Err(e) => {
                    let message = e.to_string();
                    (Err(message.clone()), ActivityOutcome::Failed { message })
                }
            };
            endpoint.emit(Event::SummaryLoaded(result));
            endpoint.emit(Event::ActivityFinished { id, outcome });
        }
        Command::Cancel(id) => {
            tracing::debug!(id = id.0, "cancel ignored: nothing cancellable is running");
        }
    }
}

/// Take every command that arrived while `running` works: report whether one
/// cancels it, and keep the rest, in order, to handle once it finishes.
fn cancel_requested(
    endpoint: &WorkerEndpoint,
    running: ActivityId,
    pending: &mut VecDeque<Command>,
) -> bool {
    let mut cancel = false;
    while let Some(command) = endpoint.try_recv() {
        if command == Command::Cancel(running) {
            cancel = true;
        } else {
            pending.push_back(command);
        }
    }
    cancel
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use polywright_testkit::{TempProject, tracing_guard, wait_until};

    fn counting_repaint() -> (Repaint, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let repaint: Repaint = Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        (repaint, count)
    }

    fn noop() -> Repaint {
        Arc::new(|| {})
    }

    #[test]
    fn load_summary_reports_an_activity_around_the_result() {
        let _trace = tracing_guard();
        let temp = TempProject::named("demo").with_file("index.html", "");
        let project = Project::open(temp.path()).unwrap();
        let (repaint, repaints) = counting_repaint();
        let (link, endpoint) = channel(repaint);
        let WorkerLink { commands, events } = link;

        commands.send(Command::LoadSummary).unwrap();
        commands.send(Command::Cancel(ActivityId(42))).unwrap();
        drop(commands);
        run_worker(&project, &endpoint);

        let got: Vec<Event> = events.try_iter().collect();
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(
            got[0],
            Event::ActivityStarted {
                id: ActivityId(1),
                label: "Scanning demo".to_string(),
                kind: ActivityKind::Background,
                cancellable: true,
            }
        );
        assert_eq!(got[1], Event::SummaryLoaded(Ok(project.summary().unwrap())));
        assert_eq!(
            got[2],
            Event::ActivityFinished {
                id: ActivityId(1),
                outcome: ActivityOutcome::Succeeded,
            }
        );
        assert_eq!(repaints.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_failed_scan_finishes_its_activity_as_failed() {
        let temp = TempProject::new();
        let project = Project {
            root: temp.path().join("gone"),
            name: "gone".to_string(),
        };
        let (link, endpoint) = channel(noop());
        let mut ids = ActivityIds::default();
        let mut pending = VecDeque::new();
        handle(
            &project,
            &endpoint,
            &mut ids,
            &mut pending,
            Command::LoadSummary,
        );

        let got = link.drain();
        let message = project.summary().unwrap_err().to_string();
        assert!(message.ends_with("does not exist"), "{message}");
        assert_eq!(got[1], Event::SummaryLoaded(Err(message.clone())));
        assert_eq!(
            got[2],
            Event::ActivityFinished {
                id: ActivityId(1),
                outcome: ActivityOutcome::Failed { message },
            }
        );
    }

    #[test]
    fn the_link_reports_a_stopped_worker() {
        let (link, endpoint) = channel(noop());
        assert!(link.send(Command::LoadSummary));
        assert_eq!(endpoint.try_recv(), Some(Command::LoadSummary));
        assert_eq!(endpoint.try_recv(), None);
        drop(endpoint);
        assert!(!link.send(Command::LoadSummary));
    }

    #[test]
    fn the_endpoint_reports_a_closed_ui() {
        let (link, endpoint) = channel(noop());
        drop(link);
        assert!(!endpoint.emit(Event::SummaryLoaded(Err("x".to_string()))));
        assert_eq!(endpoint.recv(), None);
    }

    #[test]
    fn drain_returns_nothing_when_idle() {
        let (link, _endpoint) = channel(noop());
        assert!(link.drain().is_empty());
    }

    #[test]
    fn a_cancel_for_the_running_scan_stops_it() {
        let temp = TempProject::named("big").with_file("a", "");
        let project = Project::open(temp.path()).unwrap();
        let (link, endpoint) = channel(noop());
        let WorkerLink { commands, events } = link;

        commands.send(Command::LoadSummary).unwrap();
        commands.send(Command::Cancel(ActivityId(1))).unwrap();
        drop(commands);
        run_worker(&project, &endpoint);

        let got: Vec<Event> = events.try_iter().collect();
        assert_eq!(
            got[1..],
            [
                Event::SummaryLoaded(Err(SCAN_CANCELLED.to_string())),
                Event::ActivityFinished {
                    id: ActivityId(1),
                    outcome: ActivityOutcome::Cancelled,
                },
            ]
        );
    }

    #[test]
    fn commands_that_arrive_mid_scan_run_afterwards_in_order() {
        let temp = TempProject::named("queued").with_file("a", "");
        let project = Project::open(temp.path()).unwrap();
        let (link, endpoint) = channel(noop());
        let WorkerLink { commands, events } = link;

        commands.send(Command::LoadSummary).unwrap();
        commands.send(Command::LoadSummary).unwrap();
        drop(commands);
        run_worker(&project, &endpoint);

        let got: Vec<Event> = events.try_iter().collect();
        assert_eq!(got.len(), 6, "{got:?}");
        assert_eq!(
            got[5],
            Event::ActivityFinished {
                id: ActivityId(2),
                outcome: ActivityOutcome::Succeeded,
            }
        );
    }

    #[test]
    fn a_spawned_worker_answers_on_its_own_thread() {
        let temp = TempProject::named("spawned");
        let project = Project::open(temp.path()).unwrap();
        let link = spawn_worker(project, noop());
        assert!(link.send(Command::LoadSummary));
        let mut got = Vec::new();
        wait_until("the worker's three events", &mut || {
            got.extend(link.drain());
            got.len() == 3
        });
        assert_eq!(
            got[2],
            Event::ActivityFinished {
                id: ActivityId(1),
                outcome: ActivityOutcome::Succeeded,
            }
        );
    }
}
