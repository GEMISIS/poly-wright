//! Test doubles shared by the unit tests: a scripted service behind a real
//! core channel, played from the `wait` seam so no test starts a thread or
//! sleeps, plus builders for the events it sends.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::rc::Rc;
use std::sync::{Arc, mpsc};

use std::path::PathBuf;

use polywright_core::conversation::{Message, MessageContent, Question, QuestionOption, Role};
use polywright_core::decision::{AutonomyLevel, DecisionCategory, Door, Impact};
use polywright_core::setup::{BackendStatus, SetupReport};
use polywright_core::task::{TaskDisposition, TaskRecord};
use polywright_core::{Command, Event, MessageId, WorkerEndpoint, WorkerLink, channel};
use polywright_core::{QuestionId, TaskId, TaskStatus};

use crate::chat::keyboard::read_lines;
use crate::chat::{Keyboard, Typed};
use crate::headless::{LIVENESS_PROBE, ServiceRequest};

/// A keyboard that types its `lines` at the prompt, one per `next` and then
/// the end, and offers whatever is in `during` to `typed`. `during` is
/// shared, so a test's `wait` can type into it while the session waits.
pub(crate) struct Keys {
    pub(crate) lines: VecDeque<Typed>,
    pub(crate) during: Rc<RefCell<VecDeque<Typed>>>,
}

impl Keys {
    /// `text` typed at the prompt, split as the real reader splits stdin.
    pub(crate) fn typing(text: &'static [u8]) -> Self {
        Self {
            lines: typed_lines(text),
            during: Rc::default(),
        }
    }
}

impl Keyboard for Keys {
    fn next(&mut self) -> Option<Typed> {
        Some(self.lines.pop_front().unwrap_or(Typed::End))
    }

    fn typed(&mut self) -> Option<Typed> {
        self.during.borrow_mut().pop_front()
    }
}

/// What the real reader makes of `text`: its lines, then the end, a
/// failure, or nothing after `/quit`.
pub(crate) fn typed_lines(text: &'static [u8]) -> VecDeque<Typed> {
    let (sender, lines) = mpsc::channel();
    read_lines(&mut &text[..], &sender, &|| {});
    lines.try_iter().collect()
}

/// A typed line.
pub(crate) fn line(text: &str) -> Typed {
    Typed::Line(format!("{text}\n"))
}

/// What the fake does on a `wait` with no command left to answer.
pub(crate) enum Step {
    /// Emit these events, as the service would later.
    Emit(Vec<Event>),
    /// Stop: drop the endpoint, as a crashed service would.
    Stop,
}

/// How the fake answers a command.
type Respond = Box<dyn Fn(&Command) -> Vec<Event>>;

/// A service played from the `wait` seam.
///
/// Each `wait` answers every command sent since the last one with
/// `respond`; when there was none to answer, it plays the next [`Step`].
pub(crate) struct FakeService {
    endpoint: RefCell<Option<WorkerEndpoint>>,
    respond: Respond,
    steps: RefCell<VecDeque<Step>>,
    /// Every command received, without the liveness probes.
    pub(crate) commands: RefCell<Vec<Command>>,
    /// Every start request.
    pub(crate) requests: RefCell<Vec<ServiceRequest>>,
    /// How many times `wait` was called.
    pub(crate) waits: Cell<usize>,
    /// How many liveness probes arrived.
    pub(crate) probes: Cell<usize>,
}

impl FakeService {
    /// A service that answers with `respond`, then plays `steps`.
    pub(crate) fn new(
        respond: impl Fn(&Command) -> Vec<Event> + 'static,
        steps: Vec<Step>,
    ) -> Self {
        Self {
            endpoint: RefCell::new(None),
            respond: Box::new(respond),
            steps: RefCell::new(steps.into()),
            commands: RefCell::new(Vec::new()),
            requests: RefCell::new(Vec::new()),
            waits: Cell::new(0),
            probes: Cell::new(0),
        }
    }

    /// A service that never answers anything.
    pub(crate) fn silent(steps: Vec<Step>) -> Self {
        Self::new(|_| Vec::new(), steps)
    }

    /// Start: the link the command under test holds.
    pub(crate) fn start(&self, request: ServiceRequest) -> WorkerLink {
        self.requests.borrow_mut().push(request);
        self.link()
    }

    /// A fresh link, replacing any earlier endpoint.
    pub(crate) fn link(&self) -> WorkerLink {
        let (link, endpoint) = channel(Arc::new(|| {}));
        *self.endpoint.borrow_mut() = Some(endpoint);
        link
    }

    /// Emit `event` now, before the command under test waits.
    pub(crate) fn emit(&self, event: Event) {
        let endpoint = self.endpoint.borrow();
        endpoint.as_ref().expect("started").emit(event);
    }

    /// Stop now.
    pub(crate) fn stop(&self) {
        *self.endpoint.borrow_mut() = None;
    }

    /// The `wait` seam.
    pub(crate) fn wait(&self) {
        self.waits.set(self.waits.get() + 1);
        let mut answered = false;
        let endpoint = self.endpoint.borrow();
        if let Some(endpoint) = endpoint.as_ref() {
            while let Some(command) = endpoint.try_recv() {
                if command == polywright_core::Command::Cancel(LIVENESS_PROBE) {
                    self.probes.set(self.probes.get() + 1);
                    continue;
                }
                let mut events = (self.respond)(&command);
                // Every session reads the tasks, the inbox and the
                // workspace as it opens: those the test says nothing of are
                // empty.
                if events.is_empty() {
                    events.extend(opening_read(&command));
                }
                for event in events {
                    endpoint.emit(event);
                    answered = true;
                }
                self.commands.borrow_mut().push(command);
            }
        }
        drop(endpoint);
        if answered {
            return;
        }
        match self.steps.borrow_mut().pop_front() {
            Some(Step::Emit(events)) => {
                for event in events {
                    self.emit(event);
                }
            }
            Some(Step::Stop) => self.stop(),
            None => panic!("the fake service has nothing left to say"),
        }
    }
}

/// The empty answer to a read every chat session makes as it opens, for a
/// test that says nothing of it.
fn opening_read(command: &Command) -> Option<Event> {
    match command {
        Command::LoadTasks => Some(Event::Tasks(Vec::new())),
        Command::LoadInbox => Some(Event::Inbox(Vec::new())),
        Command::ReadWorkspace => Some(Event::Workspace(Default::default())),
        _ => None,
    }
}

/// A report with everything ready.
pub(crate) fn ready_report() -> SetupReport {
    SetupReport {
        backend: BackendStatus::Ready {
            version: "lev 0.6.4".to_string(),
        },
        model_override: Some("openai/gpt-4.1".to_string()),
        project_state: true,
        git_repo: true,
        show_version_control: true,
        git_note: None,
        autonomy: AutonomyLevel::Balanced,
        autonomy_from_project: false,
        default_autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        panel_storage: Default::default(),
        commit_landed: false,
        connected: true,
        providers: Vec::new(),
        default_provider: "openrouter".to_string(),
        specialists: Vec::new(),
    }
}

/// A report with nothing ready.
pub(crate) fn bare_report() -> SetupReport {
    SetupReport {
        backend: BackendStatus::NotInstalled {
            hint: "install Leviath".to_string(),
        },
        model_override: None,
        project_state: false,
        git_repo: false,
        show_version_control: true,
        git_note: None,
        autonomy: AutonomyLevel::Balanced,
        autonomy_from_project: false,
        default_autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        panel_storage: Default::default(),
        commit_landed: false,
        connected: false,
        providers: Vec::new(),
        default_provider: "openrouter".to_string(),
        specialists: Vec::new(),
    }
}

/// A message from `role` at a fixed time.
pub(crate) fn message(role: Role, content: MessageContent) -> Message {
    Message {
        id: MessageId("msg_1".to_string()),
        role,
        author: None,
        panel: None,
        attachments: Vec::new(),
        file: None,
        // chrono is not a dependency here; serde knows the field's type.
        at: serde_json::from_value(serde_json::json!("2026-10-18T09:00:00Z")).unwrap(),
        content,
    }
}

/// A text message from `role`.
pub(crate) fn text(role: Role, text: &str) -> Message {
    message(
        role,
        MessageContent::Text {
            text: text.to_string(),
        },
    )
}

/// A writer that refuses every write, like a closed pipe.
pub(crate) struct ClosedPipe;

impl Write for ClosedPipe {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A writer that keeps everything until it is asked to write `needle`.
pub(crate) struct FailOn {
    pub(crate) needle: &'static str,
    pub(crate) written: Vec<u8>,
}

impl Write for FailOn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if String::from_utf8_lossy(buf).contains(self.needle) {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A question with `options` (label, description) and the second one
/// recommended.
pub(crate) fn question_with(options: &[(&str, &str)], free_text: bool, door: Door) -> Question {
    Question {
        id: QuestionId("q_1".to_string()),
        prompt: "Where should todos be kept?".to_string(),
        options: options
            .iter()
            .map(|(label, description)| QuestionOption {
                label: (*label).to_string(),
                description: (*description).to_string(),
            })
            .collect(),
        recommended: Some(1),
        allow_free_text: free_text,
        long_answer: false,
        door,
        category: DecisionCategory::Product,
        impact: Impact::High,
    }
}

pub(crate) fn record(id: &str, status: TaskStatus, disposition: TaskDisposition) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Add due dates".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::from("/work/todo-web/.polywright/worktrees/x"),
        branch: None,
        base: None,
        created_at: serde_json::from_value(serde_json::json!("2026-10-18T09:00:00Z")).unwrap(),
        status,
        run_id: None,
        result: None,
        disposition,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// An agent the agent creator designed: `name`, which changes files, with
/// a plan stage and a build stage that each name a model, and one kind it
/// produces.
pub(crate) fn specialist(id: &str, name: &str) -> polywright_core::specialist::ProjectSpecialist {
    let graph = serde_json::json!({
        "entry": "plan",
        "stages": [
            {"name": "plan", "tools": ["read_file"], "model": {"models": [{"model": "muse-spark-1.3"}]}},
            {"name": "build", "tools": ["write_file"], "model": {"models": [{"model": "coder-2"}]}},
        ],
    });
    polywright_core::specialist::ProjectSpecialist {
        schema: polywright_core::specialist::SPECIALIST_SCHEMA,
        id: id.to_string(),
        name: name.to_string(),
        description: format!("{name} works on the game."),
        read_only: false,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: serde_json::from_value(serde_json::json!([{"kind": "level"}])).unwrap(),
        regions: Vec::new(),
        route: None,
        model_reason: String::new(),
        graph,
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: serde_json::from_value(serde_json::json!("2026-10-18T09:00:00Z")).unwrap(),
    }
}

/// The Agents list's row for agent `id`.
pub(crate) fn agent(id: &str, built_in: bool) -> polywright_core::specialist::AgentSummary {
    polywright_core::specialist::AgentSummary {
        models_note: None,
        id: id.to_string(),
        name: id.to_string(),
        description: String::new(),
        built_in,
        read_only: false,
        needs: Vec::new(),
        route: None,
        status: None,
        stages: Vec::new(),
        installed: None,
    }
}

/// An inbox entry `id` that deletes `note/a`, from `run_1`, going to
/// `target`, with `diff`.
pub(crate) fn inbox_entry(
    id: &str,
    target: Option<&str>,
    diff: &str,
) -> polywright_core::inbox::InboxEntry {
    use panel_spec::slice::{Actor, Mutation, Origin};
    let change = Mutation::DeleteItem {
        item: "note/a".to_owned(),
    };
    polywright_core::inbox::InboxEntry {
        id: id.to_owned(),
        run: "run_1".to_owned(),
        proposal: polywright_core::inbox::Envelope::new(change, Actor::User, Origin::System),
        target: target.map(str::to_owned),
        diff: diff.to_owned(),
        created: chrono::Utc::now(),
    }
}

/// The Project Agent's draft of a bug report titled `title`, naming the
/// run of `task_1` and proposing the conversation.
pub(crate) fn bug_draft(title: &str) -> polywright_core::diagnostics::BugDraft {
    polywright_core::diagnostics::BugDraft {
        title: title.to_string(),
        description: "It stops.\nEvery time.".to_string(),
        include_conversation: true,
        runs: vec![TaskId("task_1".to_string())],
    }
}

/// The Agents step's news: `state`, offering to design `retries` (by id
/// and name) again.
pub(crate) fn agents_step(
    state: polywright_core::StepState,
    retries: &[(&str, &str)],
) -> polywright_core::CreationProgress {
    polywright_core::CreationProgress {
        retries: retries
            .iter()
            .map(|(id, name)| polywright_core::creation::StepRetry {
                id: (*id).to_string(),
                name: (*name).to_string(),
                awaiting: false,
            })
            .collect(),
        ..polywright_core::CreationProgress::new(polywright_core::CreationStep::Agents, state, None)
    }
}

/// Task `id` ("Add due dates"), its landing waiting on the user for each
/// of `files` (path, the resolver's reason), with a diff to compare;
/// `undoing` when the conflicts come from undoing it.
pub(crate) fn conflicted(id: &str, files: &[(&str, &str)], undoing: bool) -> TaskRecord {
    let conflicts = files
        .iter()
        .map(|(path, why)| polywright_core::task::OpenConflict {
            path: (*path).to_string(),
            binary: false,
            unresolved: Some((*why).to_string()),
            compare: "@@ -1 +1 @@\n-mine\n+theirs\n".to_string(),
            theirs: None,
            ours: None,
        })
        .collect();
    TaskRecord {
        landing: Some(polywright_core::task::TaskLanding {
            conflicts,
            undoing,
            ..Default::default()
        }),
        ..record(id, TaskStatus::Succeeded, TaskDisposition::NeedsYou)
    }
}

/// A workspace holding the panel `id` (titled `title`, for `description`),
/// accepted or proposed.
pub(crate) fn workspace_with(
    views: &[(&str, &str, &str, bool)],
) -> polywright_core::workspace::WorkspaceManifest {
    polywright_core::workspace::WorkspaceManifest {
        views: views
            .iter()
            .map(
                |(id, title, description, accepted)| polywright_core::workspace::ViewSpec {
                    id: (*id).to_string(),
                    title: (*title).to_string(),
                    description: (*description).to_string(),
                    doc: serde_json::Value::Null,
                    accepted: *accepted,
                    storage: Default::default(),
                    error: None,
                },
            )
            .collect(),
    }
}
