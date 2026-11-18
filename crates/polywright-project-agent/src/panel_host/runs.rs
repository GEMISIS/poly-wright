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
//! - **States.** Each run's button hears where it stands
//!   ([`super::actions`]): waiting while its approval is asked, running
//!   once its process starts, then done, failed (why: its time ran out,
//!   the last line it said on its error stream, its exit code) or stopped
//!   (the user stopped it, or denied it).
//! - **Gestures only.** Nothing here runs on its own: a run starts from a
//!   press, from the user's answer to its approval, or from the user's
//!   own ask in the conversation ([`super::chat_runs`]), which runs it as
//!   its panel's run behind the same approvals.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use panel_spec::slice::{Actor, Mutation, Origin};
use panel_spec::{ActionState, ErrorCode, PanelError, Where};
use polywright_context::Envelope;
use polywright_context::item::ItemKey;
use polywright_core::clock::Timestamp;
use polywright_core::command::{CommandSpec, RunStatus, outcome_words};
use polywright_core::kind::RUN;
use polywright_core::worker::{Event, NoticeLevel, PanelEvent, RunAsk, RunVerdict};
use polywright_core::{ActivityKind, ActivityOutcome, ConversationId};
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

/// How asking for a run went, each with the command's title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Started {
    /// It runs.
    Began(String),
    /// It waits for the user's approval.
    Asked(String),
    /// It was waiting or going already: nothing more started.
    Busy {
        /// The command's title.
        title: String,
        /// The panel whose run it is.
        panel: String,
        /// Whether it waits for the user's approval, rather than runs.
        waiting: bool,
    },
    /// It can't run, and why: nothing ran and nothing was recorded.
    Refused(String),
    /// Its process could not be started, and why: that is recorded as its
    /// run, failed, and as its command's last run.
    Failed(String),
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
    /// The commands waiting or going, by panel and command item: a press
    /// while one is starts nothing.
    busy: Mutex<BTreeSet<(String, String)>>,
    /// The runs the user asked for in a conversation, by number, with
    /// that conversation: told how each ends, once.
    pub(super) chats: Mutex<BTreeMap<u64, ConversationId>>,
    /// How long a run's start waits once its process started, before it
    /// is noted going (tests: a process that ends first).
    #[cfg(test)]
    pub(crate) pause: Mutex<std::time::Duration>,
    /// How long a run's start waits once it is among the runs going,
    /// before its button hears it running (tests: its end heard first).
    #[cfg(test)]
    pub(crate) noting: Mutex<std::time::Duration>,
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
            busy: Mutex::default(),
            chats: Mutex::default(),
            #[cfg(test)]
            pause: Mutex::default(),
            #[cfg(test)]
            noting: Mutex::default(),
        }
    }

    /// Stop every run going.
    pub(crate) fn stop_all(&self) {
        for (_, stop) in std::mem::take(&mut *lock(&self.going)).into_values() {
            stop.cancel();
        }
    }

    /// Note the `command` item `command` of the panel `panel` waiting or
    /// going: false when it already is.
    fn claim(&self, panel: &str, command: &str) -> bool {
        lock(&self.busy).insert((panel.to_owned(), command.to_owned()))
    }

    /// [`Runs::claim`] for a run asked for in a conversation: refused
    /// when the `command` item is waiting or going on any panel, so asking
    /// never runs a job twice at once, with where it is
    /// ([`Runs::standing`]).
    fn claim_alone(&self, panel: &str, command: &str) -> Result<(), (String, bool)> {
        let mut busy = lock(&self.busy);
        if let Some(standing) = self.standing_in(&busy, command) {
            return Err(standing);
        }
        busy.insert((panel.to_owned(), command.to_owned()));
        Ok(())
    }

    /// Where the `command` item `command` is waiting or going: its panel,
    /// and whether it waits for the user's approval rather than runs.
    pub(crate) fn standing(&self, command: &str) -> Option<(String, bool)> {
        self.standing_in(&lock(&self.busy), command)
    }

    /// [`Runs::standing`], with the busy commands `busy` held.
    fn standing_in(
        &self,
        busy: &BTreeSet<(String, String)>,
        command: &str,
    ) -> Option<(String, bool)> {
        let (panel, _) = busy.iter().find(|(_, going)| going == command)?;
        let waiting = lock(&self.waiting)
            .values()
            .any(|waits| waits.panel == *panel && waits.command == command);
        Some((panel.clone(), waiting))
    }

    /// The runs waiting for approval on panels among `gone`, by number,
    /// each with its panel.
    pub(super) fn waiting_on(&self, gone: &[String]) -> Vec<(u64, String)> {
        lock(&self.waiting)
            .iter()
            .filter(|(_, waits)| gone.contains(&waits.panel))
            .map(|(run, waits)| (*run, waits.panel.clone()))
            .collect()
    }

    /// The `command` item `command` of the panel `panel` is no longer
    /// waiting or going.
    fn free(&self, panel: &str, command: &str) {
        lock(&self.busy).remove(&(panel.to_owned(), command.to_owned()));
    }
}

/// How a run that ended as `exit` saying `errors` ([`polywright_core::command::error_lines`]) went:
/// as it exited, but failed when it exited 0 having said errors (live run
/// 13's Godot check said a dozen and exited 0).
pub(crate) fn judged(exit: &Exit, errors: &[String]) -> RunStatus {
    match (exit.status(), errors.is_empty()) {
        (RunStatus::Succeeded, false) => RunStatus::Failed,
        (status, _) => status,
    }
}

/// "Failed: 3 error lines".
pub(crate) fn said_errors(count: usize) -> String {
    match count {
        1 => "Failed: 1 error line".to_owned(),
        n => format!("Failed: {n} error lines"),
    }
}

/// Where a run that ended as `exit`, saying `stderr` and `errors`, leaves
/// its button: done, stopped, or failed with why (how many error lines it
/// said though it exited 0, its time ran out, the last line it said on its
/// error stream, or how it exited).
pub(crate) fn ended_state(exit: &Exit, stderr: &str, errors: &[String]) -> ActionState {
    let reason = match exit.status() {
        RunStatus::Succeeded if errors.is_empty() => return ActionState::Done,
        RunStatus::Succeeded => said_errors(errors.len()),
        RunStatus::Cancelled => return ActionState::Stopped,
        RunStatus::TimedOut => "It ran out of time.".to_owned(),
        _ => match stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
        {
            Some(line) => line.to_owned(),
            None => match exit.code {
                Some(code) => format!("It exited with code {code}."),
                None => "It was ended by a signal.".to_owned(),
            },
        },
    };
    ActionState::Failed { reason }
}

/// What a run of `ended` that ended `status`, leaving its button in
/// `state`, having said `errors`, comes to in a line ([`outcome_words`]):
/// why it failed is its first error line, else why its button says: a
/// line the program printed as it printed it, and PolyWright's own
/// sentence ("It exited with code 2.") in lower case after the title.
fn said_of(ended: &Ended, status: RunStatus, state: &ActionState, errors: &[String]) -> String {
    let why = match (errors.first(), state) {
        (Some(first), _) => first.clone(),
        (None, ActionState::Failed { reason }) => match reason.strip_prefix("It ") {
            Some(rest) => format!("it {rest}"),
            None => reason.clone(),
        },
        (None, _) => String::new(),
    };
    outcome_words(&ended.spec, status, ended.started.elapsed(), &why)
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
    /// preview of `preview` when there is one, or ask first; nothing when
    /// it is waiting or going already (a double press).
    fn run_command_into(self: &Arc<Self>, panel: &str, command: &str, preview: Option<String>) {
        let _started = self.start_run(panel, command, preview, None);
    }

    /// Run the `command` item `command` as a run of the panel `panel`, or
    /// ask first: for a press (`chat` is `None`), whose refusals show on
    /// the panel, or for the user's ask in the conversation `chat`, whose
    /// refusals are its answer, which never reuses what "Always allow"
    /// remembered for the panel's button (that was said of a press) and
    /// starts nothing while the command is busy on any panel.
    pub(super) fn start_run(
        self: &Arc<Self>,
        panel: &str,
        command: &str,
        preview: Option<String>,
        chat: Option<&ConversationId>,
    ) -> Started {
        let refuse = |why: String| {
            if chat.is_none() {
                self.refused(panel, vec![run_error(panel, why.clone())]);
            }
            Started::Refused(why)
        };
        let spec = match self.command_spec(command) {
            Ok(spec) => spec,
            Err(why) => return refuse(why),
        };
        // A press is a moment to look again whether its program is there;
        // one that isn't is never asked about or started.
        self.check_agents(Some(&[command.to_owned()]));
        if let Some(why) = self.panels.availability.blocked().get(command) {
            return refuse(format!("“{}” can't run: {why}", spec.label()));
        }
        let runs = &self.panels.runs;
        let claimed = match chat {
            None => match runs.claim(panel, command) {
                true => Ok(()),
                false => Err((panel.to_owned(), false)),
            },
            Some(_) => runs.claim_alone(panel, command),
        };
        if let Err((panel, waiting)) = claimed {
            if chat.is_none() {
                self.emit(Event::Notice {
                    level: NoticeLevel::Info,
                    text: format!("“{}” is already running.", spec.label()),
                });
            }
            let title = spec.label();
            return Started::Busy {
                title,
                panel,
                waiting,
            };
        }
        let run = runs.next.fetch_add(1, Ordering::SeqCst);
        if let Some(id) = chat {
            lock(&runs.chats).insert(run, id.clone());
        }
        let can_remember = !spec.category.is_one_way();
        let hash = spec.template_hash(&runs.root);
        let remembered = can_remember && chat.is_none() && runs.approvals.remembered(panel, hash);
        match policy::panel_command(&self.preferences(), spec.category, remembered) {
            Verdict::Proceed => {
                let answering = chat.is_some();
                match self.begin_run(panel, run, command, &spec, (preview.as_deref(), answering)) {
                    Ok(()) => Started::Began(spec.label()),
                    Err(not) => not,
                }
            }
            Verdict::Ask(_) => {
                let ask = RunAsk {
                    run,
                    command: command.to_owned(),
                    title: spec.label(),
                    argv: spec.argv.clone(),
                    before: spec.before.clone(),
                    cwd: spec.cwd.clone(),
                    env: spec.env.clone(),
                    timeout_s: spec.timeout_s,
                    scripts: spec.scripts(&runs.root),
                    category: spec.category.as_str().to_owned(),
                    can_remember,
                    asked_in: chat.cloned(),
                    panel_title: self.panel_title(panel),
                };
                let waiting = Waiting {
                    panel: panel.to_owned(),
                    command: command.to_owned(),
                    spec,
                    preview,
                };
                let title = waiting.spec.label();
                lock(&runs.waiting).insert(run, waiting);
                self.emit(Event::Panel(PanelEvent::Approval {
                    panel: panel.to_owned(),
                    ask,
                }));
                self.run_changed(panel, command, run, &title, ActionState::Waiting);
                Started::Asked(title)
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
                    .remember(panel, waiting.spec.template_hash(&runs.root))
                    .map_err(|error| format!("PolyWright couldn't remember that: {error}")),
            };
            if let Err(why) = remembered {
                self.refused(panel, vec![run_error(panel, why)]);
            }
        }
        match verdict {
            RunVerdict::Deny => {
                runs.free(panel, &waiting.command);
                let title = waiting.spec.label();
                self.run_changed(panel, &waiting.command, run, &title, ActionState::Stopped);
                self.never_ran(run, &waiting.spec);
            }
            _ => {
                let preview = (waiting.preview.as_deref(), false);
                let _started = self.begin_run(panel, run, &waiting.command, &waiting.spec, preview);
            }
        }
    }

    /// The user stopped `run` on the panel `panel`, or a waiting one's
    /// approval goes away.
    pub(crate) fn cancel_run(&self, panel: &str, run: u64) {
        let runs = &self.panels.runs;
        let waited = lock(&runs.waiting).remove(&run);
        if let Some(waiting) = waited {
            runs.free(&waiting.panel, &waiting.command);
            let title = waiting.spec.label();
            let stopped = ActionState::Stopped;
            self.run_changed(&waiting.panel, &waiting.command, run, &title, stopped);
            self.never_ran(run, &waiting.spec);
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
    pub(super) fn command_spec(&self, key: &str) -> Result<CommandSpec, String> {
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
    /// preview of `preview` when there is one. Why it could not start, when
    /// it could not ([`Started::Refused`] or [`Started::Failed`]), said
    /// where [`Service::not_begun`] says: by the caller alone when
    /// `answering`.
    fn begin_run(
        self: &Arc<Self>,
        panel: &str,
        run: u64,
        command: &str,
        spec: &CommandSpec,
        (preview, answering): (Option<&str>, bool),
    ) -> Result<(), Started> {
        let origin = Origin::Panel {
            id: panel.to_owned(),
        };
        let title = spec.label();
        let mut fields = Map::new();
        fields.insert("title".to_owned(), json!(title));
        fields.insert("status".to_owned(), json!(RunStatus::Running.as_str()));
        fields.insert("started".to_owned(), json!(Timestamp::now().to_rfc3339()));
        fields.insert("command".to_owned(), json!(command));
        let name = command.rsplit('/').next().unwrap_or("run");
        let create = Mutation::CreateItem {
            kind: RUN.to_owned(),
            id: Some(format!("{name}-{}-{run}", Timestamp::now().unix_millis())),
            fields,
        };
        // Every run is a run of its own, however alike.
        let envelope = Envelope::new(create, Actor::User, origin.clone())
            .on_duplicate(polywright_context::store::OnDuplicate::CreateAnyway);
        let item = match self.model().apply(envelope) {
            Ok(applied) => applied.created.unwrap_or_default(),
            Err(refusal) => {
                self.panels.runs.free(panel, command);
                let error = refusal.panel_error();
                let why = error.message.clone();
                let failed = ActionState::Failed {
                    reason: why.clone(),
                };
                self.run_changed(panel, command, run, &title, failed);
                let zero = std::time::Duration::ZERO;
                let said = outcome_words(spec, RunStatus::Failed, zero, &why);
                self.not_begun(panel, run, answering, error, (&title, &said));
                return Err(Started::Refused(why));
            }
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
            command: command.to_owned(),
            item: item.clone(),
            title,
            activity,
            spec: spec.clone(),
            started: std::time::Instant::now(),
        };
        let (heard_by, owner, item_of) = (weak.clone(), panel.to_owned(), command.to_owned());
        let hear: runner::Hear = Box::new(move |heard| {
            let _service = heard_by
                .upgrade()
                .inspect(|service| service.run_heard(&owner, &item_of, run, heard));
        });
        let done: runner::Done = Box::new(move |exit, output| {
            // A service gone has no one to tell.
            let _service = weak
                .upgrade()
                .inspect(|service| service.end_run(&ended, &exit, &output));
        });
        let root = self.panels.runs.root.clone();
        let apps = self.surroundings.apps.clone();
        let launched = match preview {
            Some(source) => self.open_preview(panel, source, run).map(|env| {
                let mut spec = spec.clone();
                spec.env.extend(env);
                spec
            }),
            None => Ok(spec.clone()),
        };
        let runs = &self.panels.runs;
        // Held from before the process starts until it is among the runs
        // going, so a process that ends at once is never put there after
        // its end. Its button may still hear it ended before it hears it
        // running; a run that ended never goes back to running
        // ([`super::actions`]).
        let mut going = lock(&runs.going);
        let jobs = &self.panels.jobs;
        let started =
            launched.and_then(|spec| runner::start(&root, &apps, &spec, jobs, hear, done));
        #[cfg(test)]
        std::thread::sleep(*lock(&runs.pause));
        match started {
            Ok(stop) => {
                // Stopped before it started: by the user, or with the host,
                // whose stop may have looked at the runs going before this
                // one was among them.
                if lock(&runs.stopped).remove(&run) || self.panels.stopped() {
                    stop.cancel();
                }
                going.insert(run, (panel.to_owned(), stop));
                drop(going);
                #[cfg(test)]
                std::thread::sleep(*lock(&runs.noting));
                self.run_changed(panel, command, run, &spec.label(), ActionState::Running);
                Ok(())
            }
            Err(why) => {
                drop(going);
                runs.free(panel, command);
                self.close_preview(run);
                let zero = std::time::Duration::ZERO;
                let ran = Ran {
                    command,
                    item: &item,
                    status: RunStatus::Failed,
                    exit: None,
                    errors: vec![why.clone()],
                    said: outcome_words(spec, RunStatus::Failed, zero, &why),
                };
                let said = Output {
                    stderr: why.clone(),
                    log: why.clone(),
                    ..Output::default()
                };
                self.record_run(&origin, &ran, &said);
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
                let failed = ActionState::Failed {
                    reason: why.clone(),
                };
                self.run_ended(panel, command, run, &spec.label(), failed, &ran.said);
                let error = run_error(panel, why.clone());
                self.not_begun(panel, run, answering, error, (&spec.label(), &ran.said));
                Err(Started::Failed(why))
            }
        }
    }

    /// A run ended as `exit`, saying `output`: record it in its item, end
    /// its activity.
    fn end_run(&self, ended: &Ended, exit: &Exit, output: &Output) {
        lock(&self.panels.runs.going).remove(&ended.run);
        self.panels.runs.free(&ended.panel, &ended.command);
        self.close_preview(ended.run);
        let origin = Origin::Panel {
            id: ended.panel.clone(),
        };
        let stderr = &output.stderr;
        let errors = output.errors.clone();
        let state = ended_state(exit, stderr, &errors);
        let status = judged(exit, &errors);
        let run = Ran {
            command: &ended.command,
            item: &ended.item,
            status,
            exit: exit.code,
            errors: errors.clone(),
            said: said_of(ended, status, &state, &errors),
        };
        self.record_run(&origin, &run, output);
        // What it made may be the program another command runs (a build's
        // `./build/game`): each is looked at again, nothing runs.
        let commands: Vec<String> = self
            .command_items()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        self.check_agents(Some(&commands));
        let outcome = match (exit.success, errors.len()) {
            (true, 1..) => ActivityOutcome::Failed {
                message: said_errors(errors.len()),
            },
            _ => runner::outcome(exit),
        };
        self.finish_activity(ended.activity, outcome);
        self.emit(Event::Panel(PanelEvent::Running {
            panel: ended.panel.clone(),
            run: ended.run,
            title: ended.title.clone(),
            going: false,
        }));
        let (panel, title) = (&ended.panel, &ended.title);
        self.run_ended(panel, &ended.command, ended.run, title, state, &run.said);
        self.tell_chat(ended.run, title, status, &run.said);
    }

    /// Record how `run` ended, having said `said`: in its item (the end of
    /// each stream), and as its command's `last_run` (how it ended, its
    /// exit code, when, its error lines and its log, the same the card
    /// showed as it went), which the command's card shows, after a restart
    /// too (live run 13's card said "Never run" over a run whose errors
    /// were kept only in its item).
    fn record_run(&self, origin: &Origin, run: &Ran<'_>, said: &Output) {
        let (stdout, stderr) = (&said.stdout, &said.stderr);
        let ended = Timestamp::now().to_rfc3339();
        let mut set = vec![
            ("/status", json!(run.status.as_str())),
            ("/stdout", json!(stdout)),
            ("/stderr", json!(stderr)),
        ];
        if let Some(code) = run.exit {
            set.push(("/exit", json!(code)));
        }
        // When it ended goes last: a record with an end is a whole one.
        set.push(("/ended", json!(ended)));
        let mut changes: Vec<(&str, String, serde_json::Value)> = set
            .into_iter()
            .map(|(path, value)| (run.item, path.to_owned(), value))
            .collect();
        let mut last = json!({
            "run": run.item,
            "status": run.status.as_str(),
            "ended": ended,
            "errors": run.errors,
            "log": said.log,
            "said": run.said,
        });
        if let Some(code) = run.exit {
            last["exit"] = json!(code);
        }
        changes.push((run.command, "/last_run".to_owned(), last));
        let changes = changes.into_iter().map(|(item, path, value)| {
            let change = Mutation::SetField {
                item: item.to_owned(),
                path,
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
        tracing::debug!(?refused, item = %run.item, "a run's record");
    }

    /// Say why `run` of the panel `panel` didn't begin, `said` (its
    /// title and what its button says): a press's on the panel, as
    /// `error`; a run asked for in a conversation never there, but in
    /// that conversation, unless the tool that asked for it is
    /// `answering` with why, which tells it once.
    fn not_begun(
        &self,
        panel: &str,
        run: u64,
        answering: bool,
        error: PanelError,
        (title, said): (&str, &str),
    ) {
        let asked = lock(&self.panels.runs.chats).contains_key(&run);
        match (asked, answering) {
            (false, _) => self.refused(panel, vec![error]),
            (true, true) => {
                lock(&self.panels.runs.chats).remove(&run);
            }
            (true, false) => self.tell_chat(run, title, RunStatus::Failed, said),
        }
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

/// How a run ended, as its record needs it.
struct Ran<'a> {
    /// The `command` item it ran.
    command: &'a str,
    /// Its `run` item's key.
    item: &'a str,
    /// How it ended.
    status: RunStatus,
    /// Its exit code, when it exited.
    exit: Option<i32>,
    /// The error lines it said ([`polywright_core::command::error_lines`]).
    errors: Vec<String>,
    /// What happened, in a line ([`outcome_words`]).
    said: String,
}

/// A run that started, as its end needs it.
struct Ended {
    /// The panel.
    panel: String,
    /// The run.
    run: u64,
    /// The `command` item it runs.
    command: String,
    /// Its `run` item's key.
    item: String,
    /// What it is called.
    title: String,
    /// Its activity.
    activity: polywright_core::ActivityId,
    /// What it runs, and what in its output means it failed
    /// ([`CommandSpec::fails_on`]).
    spec: CommandSpec,
    /// When it started, to say how long it took.
    started: std::time::Instant,
}

#[cfg(test)]
mod tests;
