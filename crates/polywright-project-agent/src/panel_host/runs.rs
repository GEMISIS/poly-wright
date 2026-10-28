//! A panel's run button (`ctl.run`): a `command` item run behind the
//! project's approvals ([`crate::policy::panel_command`]), each run kept as
//! a `run` item through the store, shown as a cancellable activity.
//!
//! - **Approvals.** One-way categories (`external`, `spending`,
//!   `destructive`) always ask and can never be always allowed. Otherwise
//!   Autonomous runs at once; Balanced and Guide me ask before every run
//!   unless the user chose "Always allow" for this command in this panel,
//!   which is pinned to the command's template hash ([`super::approvals`]),
//!   so any change to what it runs asks again.
//! - **Records.** A run is a `run` item naming its command: `running`
//!   while it goes, then how it ended, its exit code, when, and the end of
//!   what it said. The panel shows it like any other item.
//! - **Gestures only.** Nothing here runs on its own: a run starts from a
//!   press, or from the user's answer to its approval.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use panel_spec::slice::{Actor, Mutation, Origin};
use panel_spec::{ErrorCode, PanelError, Where};
use polywright_context::Envelope;
use polywright_context::item::ItemKey;
use polywright_core::command::{CommandSpec, RunStatus, tail};
use polywright_core::kind::RUN;
use polywright_core::worker::{Event, PanelEvent, RunAsk, RunVerdict};
use polywright_core::{ActivityKind, ActivityOutcome};
use serde_json::{Map, json};

use super::approvals::Approvals;
use super::lock;
use super::runner::{self, Exit, Output, Stop};
use crate::policy::{self, Verdict};
use crate::service::{Service, Target};

/// A run waiting for the user's approval.
#[derive(Debug, Clone)]
pub(crate) struct Waiting {
    /// The panel.
    panel: String,
    /// The command item's key.
    command: String,
    /// What it runs.
    spec: CommandSpec,
    /// What its live preview shows, when it runs into one.
    preview: Option<String>,
}

/// The project's command runs.
#[derive(Debug)]
pub(crate) struct Runs {
    /// The project root.
    root: PathBuf,
    /// What the user always allowed.
    approvals: Approvals,
    /// The next run's number.
    next: AtomicU64,
    /// Runs waiting for approval, by number.
    waiting: Mutex<BTreeMap<u64, Waiting>>,
    /// Runs going, by number, with their panel.
    going: Mutex<BTreeMap<u64, (String, Arc<Stop>)>>,
    /// Runs the user stopped before their process started, by number.
    stopped: Mutex<BTreeSet<u64>>,
}

impl Runs {
    /// No runs yet, in the project at `root`.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            approvals: Approvals::new(root),
            next: AtomicU64::new(1),
            waiting: Mutex::default(),
            going: Mutex::default(),
            stopped: Mutex::default(),
        }
    }

    /// Stop every run going.
    pub(crate) fn stop_all(&self) {
        for (_, stop) in std::mem::take(&mut *lock(&self.going)).into_values() {
            stop.cancel();
        }
    }
}

/// A failure of the panel `panel`'s run, as it shows there.
fn run_error(panel: &str, message: impl Into<String>) -> PanelError {
    PanelError::new(ErrorCode::MutationNotPermitted, message)
        .at(Where::new().panel(panel).pack("ctl.run"))
}

impl Service {
    /// The user pressed the run button for the `command` item `command` on
    /// the panel `panel`: run it, or ask first.
    pub(crate) fn run_command(self: &Arc<Self>, panel: &str, command: &str) {
        self.run_command_into(panel, command, None);
    }

    /// The user pressed the run button of a live preview of `source` for
    /// the `command` item `command` on the panel `panel`: run it into a
    /// live view, or ask first.
    pub(crate) fn preview_command(self: &Arc<Self>, panel: &str, command: &str, source: &str) {
        self.run_command_into(panel, command, Some(source.to_owned()));
    }

    /// Run the `command` item `command` for the panel `panel`, into a live
    /// preview of `preview` when there is one, or ask first.
    fn run_command_into(self: &Arc<Self>, panel: &str, command: &str, preview: Option<String>) {
        let spec = match self.command_spec(command) {
            Ok(spec) => spec,
            Err(why) => return self.refused(panel, vec![run_error(panel, why)]),
        };
        let runs = &self.panels.runs;
        let run = runs.next.fetch_add(1, Ordering::SeqCst);
        let can_remember = !spec.category.is_one_way();
        let remembered = can_remember && runs.approvals.remembered(panel, spec.template_hash());
        match policy::panel_command(&self.preferences(), spec.category, remembered) {
            Verdict::Proceed => self.begin_run(panel, run, command, &spec, preview.as_deref()),
            Verdict::Ask(_) => {
                let ask = RunAsk {
                    run,
                    command: command.to_owned(),
                    title: spec.label(),
                    argv: spec.argv.clone(),
                    category: spec.category.as_str().to_owned(),
                    can_remember,
                };
                let waiting = Waiting {
                    panel: panel.to_owned(),
                    command: command.to_owned(),
                    spec,
                    preview,
                };
                lock(&runs.waiting).insert(run, waiting);
                self.emit(Event::Panel(PanelEvent::Approval {
                    panel: panel.to_owned(),
                    ask,
                }));
            }
        }
    }

    /// The user answered the approval of `run` on the panel `panel`.
    pub(crate) fn approve_run(self: &Arc<Self>, panel: &str, run: u64, verdict: RunVerdict) {
        let runs = &self.panels.runs;
        let waiting = {
            let mut waiting = lock(&runs.waiting);
            match waiting.get(&run) {
                Some(found) if found.panel == panel => waiting.remove(&run),
                _ => None,
            }
        };
        self.emit(Event::Panel(PanelEvent::ApprovalClosed {
            panel: panel.to_owned(),
            run,
        }));
        let Some(waiting) = waiting else {
            return;
        };
        if verdict == RunVerdict::Always {
            let remembered = match waiting.spec.category.is_one_way() {
                true => Err(format!(
                    "{} commands are one-way doors and can't be always allowed",
                    waiting.spec.category.as_str()
                )),
                false => runs
                    .approvals
                    .remember(panel, waiting.spec.template_hash())
                    .map_err(|error| format!("PolyWright couldn't remember that: {error}")),
            };
            if let Err(why) = remembered {
                self.refused(panel, vec![run_error(panel, why)]);
            }
        }
        if verdict != RunVerdict::Deny {
            let preview = waiting.preview.as_deref();
            self.begin_run(panel, run, &waiting.command, &waiting.spec, preview);
        }
    }

    /// The user stopped `run` on the panel `panel`, or a waiting one's
    /// approval goes away.
    pub(crate) fn cancel_run(&self, panel: &str, run: u64) {
        let runs = &self.panels.runs;
        if lock(&runs.waiting).remove(&run).is_some() {
            self.emit(Event::Panel(PanelEvent::ApprovalClosed {
                panel: panel.to_owned(),
                run,
            }));
        }
        let going = lock(&runs.going);
        match going.get(&run) {
            Some((owner, stop)) if owner == panel => stop.cancel(),
            Some(_) => {}
            // Not started yet: it stops as it starts.
            None => {
                lock(&runs.stopped).insert(run);
            }
        }
    }

    /// The `command` item `key`'s declaration.
    fn command_spec(&self, key: &str) -> Result<CommandSpec, String> {
        let parsed = ItemKey::parse(key).map_err(|error| error.to_string())?;
        let record = self
            .model()
            .backend()
            .load_item(&parsed)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("There is no command {key}."))?;
        if record.kind.as_str() != polywright_core::kind::COMMAND {
            return Err(format!("{key} isn't a command."));
        }
        CommandSpec::from_fields(&record.fields)
    }

    /// Run `spec` (the command `command`) as `run` of the panel `panel`:
    /// a `run` item, an activity, and the process, launched into a live
    /// preview of `preview` when there is one.
    fn begin_run(
        self: &Arc<Self>,
        panel: &str,
        run: u64,
        command: &str,
        spec: &CommandSpec,
        preview: Option<&str>,
    ) {
        let origin = Origin::Panel {
            id: panel.to_owned(),
        };
        let title = spec.label();
        let mut fields = Map::new();
        fields.insert("title".to_owned(), json!(title));
        fields.insert("status".to_owned(), json!(RunStatus::Running.as_str()));
        fields.insert("started".to_owned(), json!(Utc::now().to_rfc3339()));
        fields.insert("command".to_owned(), json!(command));
        let name = command.rsplit('/').next().unwrap_or("run");
        let create = Mutation::CreateItem {
            kind: RUN.to_owned(),
            id: Some(format!("{name}-{}-{run}", Utc::now().timestamp_millis())),
            fields,
        };
        // Every run is a run of its own, however alike.
        let envelope = Envelope::new(create, Actor::User, origin.clone())
            .on_duplicate(polywright_context::store::OnDuplicate::CreateAnyway);
        let item = match self.model().apply(envelope) {
            Ok(applied) => applied.created.unwrap_or_default(),
            Err(refusal) => return self.refused(panel, vec![refusal.panel_error()]),
        };
        let activity = self.announce(title.clone(), ActivityKind::Background, true);
        self.state()
            .targets
            .insert(activity, Target::PanelRun(panel.to_owned(), run));
        self.emit(Event::Panel(PanelEvent::Running {
            panel: panel.to_owned(),
            run,
            title: title.clone(),
            going: true,
        }));
        let weak = Arc::downgrade(self);
        let ended = Ended {
            panel: panel.to_owned(),
            run,
            item: item.clone(),
            title,
            activity,
        };
        let done: runner::Done = Box::new(move |exit, output| {
            // A service gone has no one to tell.
            let _service = weak
                .upgrade()
                .inspect(|service| service.end_run(&ended, &exit, &output));
        });
        let root = self.panels.runs.root.clone();
        let launched = match preview {
            Some(source) => self.open_preview(panel, source, run).map(|env| {
                let mut spec = spec.clone();
                spec.env.extend(env);
                spec
            }),
            None => Ok(spec.clone()),
        };
        match launched.and_then(|spec| runner::start(&root, &spec, &self.panels.jobs, done)) {
            Ok(stop) => {
                let runs = &self.panels.runs;
                let mut going = lock(&runs.going);
                // Stopped before it started: by the user, or with the host,
                // whose stop may have looked at the runs going before this
                // one was among them.
                if lock(&runs.stopped).remove(&run) || self.panels.stopped() {
                    stop.cancel();
                }
                going.insert(run, (panel.to_owned(), stop));
            }
            Err(why) => {
                self.close_preview(run);
                self.record_run(&origin, &item, RunStatus::Failed, None, "", &why);
                self.finish_activity(
                    activity,
                    ActivityOutcome::Failed {
                        message: why.clone(),
                    },
                );
                self.emit(Event::Panel(PanelEvent::Running {
                    panel: panel.to_owned(),
                    run,
                    title: spec.label(),
                    going: false,
                }));
                self.refused(panel, vec![run_error(panel, why)]);
            }
        }
    }

    /// A run ended as `exit`, saying `output`: record it in its item, end
    /// its activity.
    fn end_run(&self, ended: &Ended, exit: &Exit, output: &Output) {
        lock(&self.panels.runs.going).remove(&ended.run);
        self.close_preview(ended.run);
        let origin = Origin::Panel {
            id: ended.panel.clone(),
        };
        let (out, err) = (&output.stdout, &output.stderr);
        self.record_run(&origin, &ended.item, exit.status(), exit.code, out, err);
        self.finish_activity(ended.activity, runner::outcome(exit));
        self.emit(Event::Panel(PanelEvent::Running {
            panel: ended.panel.clone(),
            run: ended.run,
            title: ended.title.clone(),
            going: false,
        }));
    }

    /// Record how the run `item` ended.
    fn record_run(
        &self,
        origin: &Origin,
        item: &str,
        status: RunStatus,
        exit: Option<i32>,
        stdout: &str,
        stderr: &str,
    ) {
        let mut set = vec![
            ("/status", json!(status.as_str())),
            ("/stdout", json!(tail(stdout))),
            ("/stderr", json!(tail(stderr))),
        ];
        if let Some(code) = exit {
            set.push(("/exit", json!(code)));
        }
        // When it ended goes last: a record with an end is a whole one.
        set.push(("/ended", json!(Utc::now().to_rfc3339())));
        let changes = set.into_iter().map(|(path, value)| {
            let change = Mutation::SetField {
                item: item.to_owned(),
                path: path.to_owned(),
                value,
            };
            Envelope::new(change, Actor::User, origin.clone())
        });
        let refused: Vec<polywright_context::Refusal> = self
            .model()
            .apply_all(changes.collect())
            .into_iter()
            .filter_map(Result::err)
            .collect();
        tracing::debug!(?refused, %item, "a run's record");
    }

    /// End the activity `activity` as `outcome`.
    fn finish_activity(&self, activity: polywright_core::ActivityId, outcome: ActivityOutcome) {
        self.state().targets.remove(&activity);
        self.emit(Event::ActivityFinished {
            id: activity,
            outcome,
        });
    }
}

/// A run that started, as its end needs it.
struct Ended {
    /// The panel.
    panel: String,
    /// The run.
    run: u64,
    /// Its `run` item's key.
    item: String,
    /// What it is called.
    title: String,
    /// Its activity.
    activity: polywright_core::ActivityId,
}

#[cfg(test)]
mod tests;
