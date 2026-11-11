//! What `polywright chat` knows about the conversation, and what it prints.
//!
//! [`ChatState::apply`] folds each service event into the state and returns
//! the text to print for it; [`ChatState::plan`] turns a typed line into the
//! command to send and what to wait for. Neither does any I/O, so the whole
//! conversation logic is tested without a terminal or a service.
//!
//! # Waiting
//!
//! After a command, the session pumps events until [`ChatState::done`]:
//!
//! - A request (`/tasks`, `/apply`, ...) waits for its one reply.
//! - A message or an answer waits until the Project Agent has *settled*:
//!   its turn has finished and no task started in this session is still
//!   queued or running. A specialist's progress therefore streams by until
//!   the agent has its results and has said what they mean.
//! - While the project is being set up, a wait lasts until setting up is
//!   over ([`Event::CreationFinished`]), and while a model request's answer,
//!   web search or sign-in is under way, until it is done.
//! - Whatever the wait, it ends as soon as the user is needed: an open
//!   question, a task asking for approval, or a model request asking what
//!   to do ([`capability`](super::capability)).
//!
//! A refusal ([`Event::Refused`]) ends the wait for what it is about: a
//! refused answer reopens its question, a refused task command ends the wait
//! for that task's reply, a refused message ends the wait for its turn, a
//! refused settings command ends the wait for its report, and a refused
//! answer to a model request puts it back where it was. A notice in the
//! conversation ends the wait for the turn it refuses. Any other notice just
//! prints: one that only informs (such as the note PolyWright leaves at
//! startup) ends no wait, and a warning or an error ends only the wait for
//! a single reply other than the setup report, since some commands (such as
//! `/tasks`) are refused with a warning alone.
//!
//! Once a new project's setup is over, the session offers to keep going
//! with the Project Agent: a blank line, `/quit` or the end of the input
//! leaves.

use std::collections::{BTreeMap, BTreeSet};

use polywright_core::conversation::{
    Answer, Message, MessageContent, Question, Role, shown_summary,
};
use polywright_core::decision::{DecisionRecord, Door};
use polywright_core::setup::SetupReport;
use polywright_core::task::{ALLOW_ONCE, ALLOW_STEP, ALLOW_TASK, scope_covers};
use polywright_core::task::{TaskDisposition, TaskRecord};
use polywright_core::worker::NoticeLevel;
use polywright_core::{
    AnswerChoice, Command, ConversationId, Event, QuestionId, Secret, Subject, TaskAnswer, TaskId,
    TaskStatus,
};

use super::capability::{Act, KeyFor, Requests};
use super::creation::Creation;
use super::input::Scope;
use super::render;
use crate::headless::notice_prefix;
use crate::setup;

/// How many messages of an earlier conversation are shown when it opens.
pub const HISTORY_SHOWN: usize = 20;

/// What the session prints once the conversation is open.
pub const READY: &str = "Type a message and press Enter, or /help for the commands.\n";

/// `/help`.
pub const HELP: &str = "\
Type a message and press Enter. While a question is waiting, a plain message
answers it in your own words.
  /answer N|TEXT   answer the waiting question with option N, or in words
  /approve [NOTE]  let a task do what it asked to, once
  /approve WORD    answer a task's question with one of its listed words,
                   such as /approve keep; a bare /approve takes the first
  /approve step    ... and the same for the rest of the task's step
  /approve task    ... and the same for the rest of the task
  /approve all     let agents run commands without asking from now on
  /deny [NOTE]     refuse what a task asked to do
  /land [TASK]     land what a task that didn't land on its own changed
  /discard [TASK]  throw away what a task that didn't land changed
  /undo [TASK]     undo a landed task
  /tasks           list the tasks
  /decisions       list the decision ledger
  /keep            keep this project's state in .polywright/
  /stop            stop the Project Agent's turn
  /quit            leave (tasks keep running in Leviath)
When a task needs a model none of yours has, it prints as a numbered model
request. N picks one; without it, the latest one the command fits answers:
  /requests              list the open model requests
  /research [N] [key]    let PolyWright search the web for a model; this
                         installs web search tools for every agent (a one-way
                         door); key reads a Brave Search key from the next line
  /connect [N]           connect the provider it offers, with the key from the
                         next line when it takes one (/signin is the same)
  /script approve [N]    run the provider script found, which runs on this
                         machine (a one-way door), its key from the next line
  /script decline [N]    refuse that script
  /decline [N]           say no to what it asks
  /dismiss [N]           drop it; a task waiting on it doesn't run
Keys are read only from piped input, never the terminal, where they would be
echoed, and are never shown or kept.
While a new project is set up, each step prints as it moves on, and a summary
when setting up is over; then a blank line, /quit or the end of the input
leaves, and a message keeps going with the Project Agent.
A blank line shows anything that arrived while you were typing. /stop works
while PolyWright is busy, and in a terminal /quit does too; anything else
typed then waits its turn. Piped input is taken one line at a time.
";

/// What `/stop` says when there is no conversation to stop.
pub const NO_CONVERSATION: &str = "No conversation is open yet.\n";

/// What `/stop` says during a wait, once it has asked for the stop.
pub const STOPPING: &str = "Stopping the Project Agent's turn.\n";
const NO_QUESTION: &str = "No question is waiting for an answer.\n";
const ANSWER_HOW: &str = "Answer with /answer N, or /answer followed by your own words.\n";
const NEEDS_OPTION: &str = "This question needs one of its numbered options: /answer N.\n";
const NO_TASK_INPUT: &str = "No task is waiting for /approve or /deny.\n";

/// What a line that should have been a key comes to, when it was not one.
pub const NO_KEY: &str = "That wasn't a key, so nothing was sent.\n";

/// What the session says once a new project is set up.
pub const SET_UP: &str = "The project is set up. Type a message to keep going with the \
     Project Agent, or press Enter to leave.\n";

/// What `/approve all` asks before letting agents run commands without
/// asking: the confirmation Settings asks for.
pub const CONFIRM_ALL: &str = "Run commands without asking? Agents won't stop to check with \
     you before running a command. If one is wrong, it runs anyway. Commands already waiting \
     are allowed too, the Project Agent still asks before anything that can't be undone, and \
     you can turn this off in Settings.\nType yes to turn it on; anything else leaves it off.\n";

/// What declining [`CONFIRM_ALL`] says.
pub const LEFT_OFF: &str = "Left off: agents still ask before running commands.\n";
const NO_FINISHED_TASK: &str = "No finished task is waiting for /land or /discard. \
     /tasks loads the list.\n";
const NO_LANDED_TASK: &str = "No landed task to /undo. /tasks loads the list.\n";
const STATE_READY: &str = "PolyWright now keeps this project's state in .polywright/ \
     (conversations and task records are git-ignored).\n";
const KEEP_HINT: &str = "  Type /keep to keep this project's state in .polywright/; \
     specialist tasks need it.\n";

/// How to land or discard task `id`, which didn't land: it names its
/// task, so it reads alone too.
fn land_hint(id: &TaskId) -> String {
    format!(
        "Task {} didn't land: /land brings in what it changed; /discard throws it away.\n",
        render::short_id(&id.0)
    )
}

/// A reply the session is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// [`Event::Setup`].
    Setup,
    /// [`Event::ConversationOpened`].
    Conversation,
    /// [`Event::Tasks`].
    Tasks,
    /// [`Event::Decisions`].
    Decisions,
    /// [`Event::ProjectStateReady`].
    StateReady,
    /// [`Event::TaskUpdated`] for this task.
    Task(TaskId),
}

/// What to wait for after sending a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    /// One reply.
    Reply(Reply),
    /// A turn of the Project Agent, then for it to settle.
    Turn,
    /// For the Project Agent to settle.
    Settle,
    /// The task's next update, then for the Project Agent to settle.
    Task(TaskId),
}

/// A command to send, and what to wait for after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The command.
    pub command: Command,
    /// What to wait for.
    pub wait: Wait,
}

/// What a typed line comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Leave the session.
    Quit,
    /// Print this, and send nothing.
    Say(String),
    /// Send this.
    Send(Request),
    /// Print `said`, send these, in order, then wait as `wait` says.
    SendAll {
        /// The line confirming what is sent.
        said: String,
        /// The commands.
        commands: Vec<Command>,
        /// What to wait for after the last.
        wait: Wait,
    },
}

impl Plan {
    fn send(command: Command, wait: Wait) -> Self {
        Self::Send(Request { command, wait })
    }
}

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
    fn offers(&self, id: &str) -> bool {
        self.options.iter().any(|option| option.id == id)
    }

    /// What the backend says the answer with word `id` covers, when that
    /// is narrower than the scope: "npm test" from "Allow npm test for
    /// this run" ([`scope_covers`]).
    fn reach(&self, id: &str) -> Option<&str> {
        let option = self.options.iter().find(|option| option.id == id);
        option.and_then(|option| scope_covers(&option.label))
    }
}

/// Everything the session knows.
#[derive(Debug, Default)]
pub struct ChatState {
    /// The open conversation.
    pub conversation: Option<ConversationId>,
    /// Whether it is the Project Creator's interview.
    pub creator: bool,
    setup: Option<SetupReport>,
    /// Unanswered questions, oldest first.
    questions: Vec<Question>,
    /// Every question seen, to name the option an answer chose.
    asked: BTreeMap<QuestionId, Question>,
    /// Tasks asking for input, oldest first.
    inputs: Vec<PendingInput>,
    tasks: BTreeMap<TaskId, TaskRecord>,
    /// How each task's finished line said it ended, so its status line
    /// does not say it again.
    finished: BTreeMap<TaskId, TaskStatus>,
    /// Tasks that reported in this session: only these hold a wait open.
    live: BTreeSet<TaskId>,
    /// Tasks whose agent was said, once.
    ran_as: BTreeSet<TaskId>,
    turn_running: bool,
    awaiting_turn: bool,
    awaiting: Option<Reply>,
    settling: bool,
    /// Reply text is being streamed on the current line.
    in_reply: bool,
    /// Reply text was streamed since the agent's last full message, which
    /// therefore repeats it.
    streamed: bool,
    /// The last thing printed did not end its line.
    line_open: bool,
    /// The last notice or refusal, so the other kind repeating it, as a
    /// service may send both for one refused command, is printed once.
    last_alert: Option<Alert>,
    /// `/approve all` asked for its confirmation: the next line answers it.
    confirming_all: bool,
    /// Setting the project up.
    creation: Creation,
    /// The open model requests.
    requests: Requests,
    /// A model request asked for a key: the next line is it.
    pending_key: Option<KeyFor>,
    /// Whether the input is a terminal, which keys are never read from.
    pub terminal: bool,
    /// The new project is set up: a blank line next leaves.
    leaving: bool,
}

/// A notice or a refusal, by its text.
#[derive(Debug, PartialEq, Eq)]
enum Alert {
    Notice(String),
    Refusal(String),
}

impl ChatState {
    /// Prepare to wait as `wait` says, after sending its command.
    pub fn expect(&mut self, wait: Wait) {
        self.awaiting = None;
        self.settling = true;
        match wait {
            Wait::Reply(reply) => {
                self.awaiting = Some(reply);
                self.settling = false;
            }
            Wait::Turn => self.awaiting_turn = true,
            Wait::Settle => {}
            Wait::Task(task) => self.awaiting = Some(Reply::Task(task)),
        }
    }

    /// Whether the wait [`ChatState::expect`] began is over.
    pub fn done(&self) -> bool {
        self.awaiting.is_none() && (!self.settling || self.settled())
    }

    /// Whether the Project Agent has nothing in hand, or needs the user.
    ///
    /// A task asking for approval does not hold up the Project Agent's own
    /// turn, which keeps streaming its reply: while that turn runs, the
    /// approval is printed on a line of its own and the wait goes on, so the
    /// rest of the reply is not cut up by prompts. Only the turn's own
    /// needs (its question, a model request) end the wait mid-turn.
    fn settled(&self) -> bool {
        self.turn_needs_user()
            || (!self.inputs.is_empty() && !self.turn_running)
            || !(self.turn_running
                || self.awaiting_turn
                || self.tasks_active()
                || self.creation.running()
                || self.requests.busy())
    }

    /// Whether the Project Agent's turn itself waits on the user: its own
    /// question, or a model request.
    fn turn_needs_user(&self) -> bool {
        !self.questions.is_empty() || self.requests.need_user()
    }

    /// Whether the project is being set up.
    pub fn setting_up(&self) -> bool {
        self.creation.running()
    }

    fn tasks_active(&self) -> bool {
        self.tasks.values().any(|task| {
            self.live.contains(&task.id)
                && matches!(
                    task.status,
                    TaskStatus::Queued | TaskStatus::Starting | TaskStatus::Running { .. }
                )
        })
    }

    /// Fold `event` into the state and return what to print for it.
    pub fn apply(&mut self, event: Event) -> String {
        match event {
            Event::Refused { subject, message } => self.refused(subject, message),
            Event::Setup(report) => self.setup(report),
            Event::ProjectStateReady => {
                self.take_reply(&Reply::StateReady);
                self.block(STATE_READY.to_string())
            }
            Event::ConversationOpened {
                conversation,
                messages,
                kind,
            } => self.opened(conversation, messages, kind.is_creator()),
            Event::MessageAdded { message, .. } => self.message(message, true),
            Event::TurnStarted { .. } => {
                self.turn_running = true;
                self.awaiting_turn = false;
                self.streamed = false;
                String::new()
            }
            Event::ReplyDelta { text, .. } => self.delta(&text),
            Event::TurnFinished { .. } => {
                // Also ends the wait for a turn, even one whose start was
                // not announced, such as a continued one.
                self.turn_running = false;
                self.awaiting_turn = false;
                self.end_line()
            }
            Event::TaskUpdated(record) => self.task_updated(*record),
            Event::Tasks(records) => self.tasks_listed(records),
            Event::TaskMessaged {
                task,
                text,
                delivery,
            } => self.block(format!(
                "task {} told: {text} ({})
",
                render::short_id(&task.0),
                delivery.words().to_lowercase()
            )),
            Event::TaskNeedsInput {
                task,
                interaction,
                prompt,
                door,
                options,
            } => self.needs_input(
                PendingInput {
                    task,
                    interaction,
                    options,
                },
                &prompt,
                door,
            ),
            Event::TaskInputSettled { interaction, .. } => {
                self.inputs
                    .retain(|pending| pending.interaction != interaction);
                String::new()
            }
            Event::Decisions(records) => self.decisions_listed(&records),
            Event::Notice { level, text } => self.notice(level, &text),
            Event::CreationProgress(progress) => {
                let text = self.creation.progressed(progress);
                self.block(text)
            }
            Event::CreationDoing { step, doing } => {
                let text = self.creation.doing(step, &doing);
                self.block(text)
            }
            Event::CreationResumed {
                steps,
                finished,
                spend,
                ..
            } => {
                let text = self.creation.resumed(steps, finished, spend);
                self.block(text)
            }
            Event::SetupSpent(spend) => {
                let text = self.creation.spent(spend);
                self.block(text)
            }
            Event::CreationFinished { conversation, made } => self.set_up(conversation, &made),
            Event::CapabilityNeeded {
                request,
                for_what,
                needs,
                status,
            } => {
                let text = self.requests.needed(request, for_what, needs, status);
                self.block(text)
            }
            Event::ScoutStarted { request } => {
                let text = self.requests.scout_started(&request);
                self.block(text)
            }
            Event::ScoutFinished {
                request,
                finding,
                unconnected,
            } => {
                let text = self.requests.scout_finished(&request, finding, unconnected);
                self.block(text)
            }
            Event::OpenInBrowser { url } => {
                self.block(format!("Finish signing in in your browser: {url}\n"))
            }
            Event::CapabilitySignIn { request, url, code } => {
                let text = self.requests.sign_in(&request, &url, code.as_deref());
                self.block(text)
            }
            Event::CapabilityResolved { request, route } => {
                let text = self.requests.resolved(&request, &route);
                self.block(text)
            }
            Event::ActivityUpdated { .. }
            | Event::ActivityDoing { .. }
            | Event::CallsSpent(_)
            | Event::CallSpent { .. }
            | Event::Actions(_)
            | Event::ThinkingDelta { .. }
            | Event::Diff { .. }
            | Event::History(_)
            | Event::DecisionRecorded(_)
            | Event::Workspace(_)
            | Event::PanelVersions { .. }
            | Event::PanelVersionPreview { .. }
            | Event::Browse(_)
            | Event::AgentPage(_)
            | Event::AttachmentStaged { .. }
            | Event::AttachmentPicture { .. }
            | Event::Panel(_)
            | Event::Timeline(_)
            | Event::Inbox(_)
            | Event::ProjectConfig(_)
            | Event::ActivityStarted { .. }
            | Event::ActivityFinished { .. }
            | Event::SummaryLoaded(_)
            | Event::Agents(_)
            | Event::SpecialistProposed { .. }
            | Event::BugReportDraft(_)
            | Event::BugReportFiled { .. }
            | Event::Integrations { .. }
            | Event::AgentBlueprints { .. }
            | Event::MediaLimits { .. }
            | Event::TaskTakesMessages { .. }
            | Event::TaskAgents { .. }
            | Event::AgentDetail { .. }
            | Event::FileOpened { .. }
            | Event::FileChanged { .. }
            | Event::FileSaved { .. }
            | Event::FileCompared { .. }
            | Event::ProviderDone { .. } => String::new(),
        }
    }

    /// Clear the reply being waited for if it is `reply`; say whether it was.
    fn take_reply(&mut self, reply: &Reply) -> bool {
        let matched = self.awaiting.as_ref() == Some(reply);
        if matched {
            self.awaiting = None;
        }
        matched
    }

    /// Setting the project up is over: sum it up, with what it `made`, and
    /// talk to the Project Agent in `conversation` from now on. After a new
    /// project's interview, offer to leave.
    fn set_up(&mut self, conversation: ConversationId, made: &[String]) -> String {
        let mut text = self.creation.finished(made);
        self.conversation = Some(conversation);
        if std::mem::take(&mut self.creator) {
            self.leaving = true;
            text.push_str(SET_UP);
        }
        self.block(text)
    }

    /// `text` on lines of its own, ending any streamed line first.
    fn block(&mut self, text: String) -> String {
        if text.is_empty() {
            return text;
        }
        let mut out = self.end_line();
        out.push_str(&text);
        out
    }

    /// A newline if the last thing printed did not end its line.
    fn end_line(&mut self) -> String {
        let out = if self.line_open { "\n" } else { "" };
        self.line_open = false;
        self.in_reply = false;
        out.to_string()
    }

    /// The report in full when it was asked for or has changed; just the
    /// Leviath line when only that changed, as when the service has checked
    /// Leviath after its first, quick report.
    fn setup(&mut self, report: SetupReport) -> String {
        let wanted = self.take_reply(&Reply::Setup);
        let previous = self.setup.replace(report.clone());
        match previous {
            Some(previous) if !wanted && previous == report => String::new(),
            Some(previous)
                if !wanted
                    && SetupReport {
                        backend: report.backend.clone(),
                        ..previous.clone()
                    } == report =>
            {
                self.block(format!(
                    "Leviath: {}\n",
                    setup::backend_text(&report.backend)
                ))
            }
            _ => {
                let keep = if report.project_state { "" } else { KEEP_HINT };
                self.block(format!("Setup:\n{}{keep}", setup::lines(&report)))
            }
        }
    }

    /// Print a refusal, and end the wait for what it is about.
    fn refused(&mut self, subject: Subject, message: String) -> String {
        match subject {
            Subject::Settings => {
                self.take_reply(&Reply::Setup);
                self.take_reply(&Reply::StateReady);
            }
            Subject::Task(task) => {
                self.take_reply(&Reply::Task(task));
            }
            Subject::Question(question) => {
                self.awaiting_turn = false;
                self.reopen(&question);
            }
            Subject::Conversation(_) => self.awaiting_turn = false,
            Subject::Capability(request) => self.requests.refused(&request),
            Subject::Decision(_)
            | Subject::View(_)
            | Subject::Activity(_)
            | Subject::Specialist(_)
            | Subject::BugReport
            | Subject::File(_)
            | Subject::Provider(_) => {}
        }
        let repeat = Some(Alert::Notice(message.clone()));
        if self.last_alert.replace(Alert::Refusal(message.clone())) == repeat {
            return String::new();
        }
        self.block(format!("refused: {message}\n"))
    }

    /// Wait for an answer to `question` again, after its answer was refused.
    fn reopen(&mut self, question: &QuestionId) {
        let open = self.questions.iter().any(|open| &open.id == question);
        match self.asked.get(question) {
            Some(asked) if !open => self.questions.push(asked.clone()),
            _ => {}
        }
    }

    /// The command for a `/stop` typed while waiting, and what to print for
    /// it. Unlike a `/stop` at the prompt, it leaves the wait as it is: the
    /// turn's end is still what it waits for.
    pub fn stop_now(&mut self) -> (Option<Command>, String) {
        match self.stop_command() {
            Some(command) => (Some(command), self.block(STOPPING.to_string())),
            None => (None, NO_CONVERSATION.to_string()),
        }
    }

    /// `StopTurn` for the open conversation, if there is one.
    fn stop_command(&self) -> Option<Command> {
        self.conversation.clone().map(Command::StopTurn)
    }

    fn opened(
        &mut self,
        conversation: ConversationId,
        messages: Vec<Message>,
        creator: bool,
    ) -> String {
        self.conversation = Some(conversation);
        self.creator = creator;
        self.questions.clear();
        let title = if creator {
            "The Project Creator's interview"
        } else {
            "Conversation with the Project Agent"
        };
        let mut text = self.block(format!("{title}\n"));
        let hidden = messages.len().saturating_sub(HISTORY_SHOWN);
        if hidden > 0 {
            text.push_str(&format!("  ({hidden} earlier messages not shown)\n"));
        }
        for (index, message) in messages.into_iter().enumerate() {
            let line = self.message(message, false);
            if index >= hidden {
                text.push_str(&line);
            }
        }
        // Replaying history waits for nothing.
        self.awaiting_turn = false;
        self.streamed = false;
        self.take_reply(&Reply::Conversation);
        text.push_str(READY);
        text
    }

    /// What to print for `message`; `live` is false while replaying history,
    /// when the user's own messages are shown too.
    fn message(&mut self, message: Message, live: bool) -> String {
        match message.content {
            MessageContent::Text { text } => match message.role {
                Role::User if live => String::new(),
                Role::User => self.block(format!("you: {text}\n")),
                Role::Agent if self.streamed => {
                    self.streamed = false;
                    self.end_line()
                }
                Role::Agent => self.block(format!("agent: {text}\n")),
                Role::System => self.block(format!("polywright: {text}\n")),
            },
            MessageContent::Question(question) => {
                let text = render::question(&question);
                self.asked.insert(question.id.clone(), question.clone());
                self.questions.push(question);
                self.block(text)
            }
            MessageContent::Answer { question, answer } => {
                self.questions.retain(|open| open.id != question);
                let chosen = self.answer_label(&question, &answer);
                self.block(format!("you answered: {chosen}\n"))
            }
            MessageContent::Assumption { text, .. } => self.block(format!("assumed: {text}\n")),
            MessageContent::TaskStarted {
                task,
                specialist,
                title,
            } => self.block(format!(
                "task {} started: {specialist}: {title}\n",
                render::short_id(&task.0)
            )),
            // A finished task's card is its whole say: no turn follows it,
            // and the Project Agent reads its result when the user next
            // writes.
            // An agent's JSON answer reads as its line; the terminal leaves
            // out the Details behind it.
            MessageContent::TaskFinished {
                task,
                status,
                summary,
                ..
            } => {
                let more = finished_line(&status, &shown_summary(&summary).0);
                let said = self.tasks.get(&task).map(|known| &known.status) == Some(&status);
                self.finished.insert(task.clone(), status.clone());
                match (said, more) {
                    // Its status line said all of it already.
                    (true, None) => String::new(),
                    (_, more) => self.block(format!(
                        "task {} finished, {}\n",
                        render::short_id(&task.0),
                        more.unwrap_or_else(|| render::status(&status))
                    )),
                }
            }
            MessageContent::Notice { text, .. } => {
                self.end_waits();
                self.block(format!("notice: {text}\n"))
            }
        }
    }

    fn answer_label(&self, question: &QuestionId, answer: &Answer) -> String {
        match answer {
            Answer::Text(text) => text.clone(),
            Answer::Option(index) => {
                let asked = self.asked.get(question);
                match asked.and_then(|asked| asked.options.get(*index)) {
                    Some(option) => option.label.clone(),
                    None => format!("option {}", index + 1),
                }
            }
        }
    }

    fn delta(&mut self, text: &str) -> String {
        let mut out = String::new();
        if !self.in_reply {
            out = self.end_line();
            out.push_str("agent: ");
            self.in_reply = true;
        }
        out.push_str(text);
        self.streamed = true;
        self.line_open = !text.ends_with('\n');
        out
    }

    fn task_updated(&mut self, record: TaskRecord) -> String {
        let id = record.id.clone();
        self.take_reply(&Reply::Task(id.clone()));
        self.live.insert(id.clone());
        // A task waits on the user for as long as any request of its is
        // open: one that no longer needs attention has none left.
        if !matches!(record.status, TaskStatus::NeedsAttention { .. }) {
            self.inputs.retain(|input| input.task != id);
        }
        // Running again, it may end the same way again, and that is said.
        if !record.status.is_terminal() {
            self.finished.remove(&id);
        }
        let changed = self.tasks.get(&id).is_none_or(|previous| {
            previous.status != record.status || previous.disposition != record.disposition
        });
        // One line per request: the request itself was printed, with how
        // to answer it, so its "needs attention" says nothing new; nor
        // does a status its finished line already gave.
        let asked = matches!(record.status, TaskStatus::NeedsAttention { .. })
            && self.inputs.iter().any(|input| input.task == id);
        let finished = self.finished.get(&id) == Some(&record.status)
            && record.disposition == TaskDisposition::Pending;
        let mut text = String::new();
        // Which agent it runs as, said once, when it becomes known.
        if let Some(line) = render::runs_as(&record).filter(|_| self.ran_as.insert(id.clone())) {
            text.push_str(&line);
        }
        if changed {
            if !(asked || finished) {
                text.push_str(&render::task(&record));
            }
            if waits_to_land(&record) {
                // Under its task's line, or alone: it names its task.
                let indent = if text.is_empty() { "" } else { "  " };
                text.push_str(&format!("{indent}{}", land_hint(&id)));
            }
            if !text.is_empty() {
                text = self.block(text);
            }
        }
        self.tasks.insert(id, record);
        text
    }

    fn tasks_listed(&mut self, records: Vec<TaskRecord>) -> String {
        for record in records {
            // The listing says each task's agent already.
            if record.runs_as.is_some() {
                self.ran_as.insert(record.id.clone());
            }
            self.tasks.insert(record.id.clone(), record);
        }
        if self.take_reply(&Reply::Tasks) {
            let listed: Vec<&TaskRecord> = self.tasks.values().collect();
            let text = render::tasks(&listed);
            self.block(text)
        } else {
            String::new()
        }
    }

    /// A task's request, printed once and kept by its id until it is
    /// answered or settled: shown again (the next of a task's requests,
    /// say), it is neither kept twice nor printed again.
    fn needs_input(&mut self, pending: PendingInput, prompt: &str, door: Door) -> String {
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
        // Each scope with what the backend says it covers, so the user sees
        // exactly what "step" or "task" allows: for a compound command it
        // may be only part of the line.
        let mut wider: Vec<String> = [(ALLOW_STEP, "/approve step"), (ALLOW_TASK, "/approve task")]
            .iter()
            .filter(|(id, _)| pending.offers(id))
            .map(|(id, command)| match pending.reach(id) {
                Some(reach) => format!("{command} (covers: {reach})"),
                None => (*command).to_string(),
            })
            .collect();
        let tool = pending.offers(ALLOW_ONCE);
        if tool {
            wider.push("/approve all".to_string());
        }
        let more = if wider.is_empty() {
            String::new()
        } else {
            format!("\n  For longer: {}.", wider.join(", "))
        };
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
        let text = format!(
            "task {} needs your input{door}: {prompt}\n  {how}{more}\n",
            render::short_id(&pending.task.0),
        );
        self.inputs.push(pending);
        self.block(text)
    }

    fn decisions_listed(&mut self, records: &[DecisionRecord]) -> String {
        if self.take_reply(&Reply::Decisions) {
            self.block(render::decisions(records))
        } else {
            String::new()
        }
    }

    /// A notice, unless it only repeats the refusal just printed. A warning
    /// or an error ends the wait for a single reply other than the setup
    /// report, as it may be all a refused command gets; a note ends none.
    fn notice(&mut self, level: NoticeLevel, text: &str) -> String {
        if level != NoticeLevel::Info && self.awaiting != Some(Reply::Setup) {
            self.awaiting = None;
        }
        let alert = Alert::Notice(text.to_string());
        if self.last_alert.replace(alert) == Some(Alert::Refusal(text.to_string())) {
            return String::new();
        }
        self.block(format!("{}: {text}\n", notice_prefix(level)))
    }

    /// A notice in the conversation is how the service refuses a message:
    /// stop waiting for it.
    fn end_waits(&mut self) {
        self.awaiting = None;
        self.awaiting_turn = false;
    }

    /// What to do with a typed line.
    pub fn plan(&mut self, input: super::input::Input) -> Plan {
        use super::input::Input;
        if std::mem::take(&mut self.confirming_all) {
            return self.confirmed_all(&input);
        }
        if let Some(key_for) = self.pending_key.take() {
            return self.key_plan(key_for, input);
        }
        if std::mem::take(&mut self.leaving) && input == Input::Empty {
            return Plan::Quit;
        }
        let terminal = self.terminal;
        match input {
            Input::Empty => Plan::Say(String::new()),
            Input::Usage(usage) => Plan::Say(usage.to_string()),
            Input::Requests => Plan::Say(self.requests.list()),
            Input::Research { request, brave_key } => {
                let act = self.requests.research(request, brave_key, terminal);
                self.act(act)
            }
            Input::Connect(request) => {
                let act = self.requests.connect(request, terminal);
                self.act(act)
            }
            Input::Script { request, approve } => {
                let act = self.requests.script(request, approve, terminal);
                self.act(act)
            }
            Input::Decline(request) => {
                let act = self.requests.decline(request);
                self.act(act)
            }
            Input::Dismiss(request) => {
                let act = self.requests.dismiss(request);
                self.act(act)
            }
            Input::Quit => Plan::Quit,
            Input::Help => Plan::Say(HELP.to_string()),
            Input::Unknown(name) => {
                Plan::Say(format!("There is no /{name} command; /help lists them.\n"))
            }
            Input::Message(text) => self.message_plan(text),
            Input::Answer(arg) => self.answer_plan(&arg),
            Input::Approve(note) => self.task_input_plan(TaskAnswer::Allow { note }),
            Input::ApproveFor(Scope::Step) => self.scoped_plan(ALLOW_STEP, "the rest of the step"),
            Input::ApproveFor(Scope::Task) => self.scoped_plan(ALLOW_TASK, "the rest of the task"),
            Input::ApproveFor(Scope::All) => {
                self.confirming_all = true;
                Plan::Say(CONFIRM_ALL.to_string())
            }
            Input::Deny(note) => self.task_input_plan(TaskAnswer::Deny { note }),
            Input::Land(task) => self.finished_task_plan(task.as_deref(), Settle::Land),
            Input::Discard(task) => self.finished_task_plan(task.as_deref(), Settle::Discard),
            Input::Undo(task) => self.finished_task_plan(task.as_deref(), Settle::Undo),
            Input::Tasks => Plan::send(Command::LoadTasks, Wait::Reply(Reply::Tasks)),
            Input::Decisions => Plan::send(Command::LoadDecisions, Wait::Reply(Reply::Decisions)),
            Input::Keep => Plan::send(Command::InitProjectState, Wait::Reply(Reply::StateReady)),
            Input::Stop => match self.stop_command() {
                Some(command) => Plan::send(command, Wait::Settle),
                None => Plan::Say(NO_CONVERSATION.to_string()),
            },
        }
    }

    /// What a model request's answer comes to: its commands are sent, and
    /// the session waits for the service to take them up.
    fn act(&mut self, act: Act) -> Plan {
        match act {
            Act::Say(text) => Plan::Say(text),
            Act::Send(commands, said) => Plan::SendAll {
                said,
                commands,
                wait: Wait::Settle,
            },
            Act::Key(key_for, ask) => {
                self.pending_key = Some(key_for);
                Plan::Say(ask)
            }
        }
    }

    /// The line after a model request asked for a key: the key, wrapped as
    /// a [`Secret`] at once. Anything but a plain line sends nothing.
    fn key_plan(&mut self, key_for: KeyFor, input: super::input::Input) -> Plan {
        match input {
            super::input::Input::Message(key) => {
                let act = self.requests.keyed(key_for, Secret::new(key));
                self.act(act)
            }
            _ => Plan::Say(NO_KEY.to_string()),
        }
    }

    /// A message, or the answer to a waiting question in the user's words.
    fn message_plan(&mut self, text: String) -> Plan {
        let Some(conversation) = self.conversation.clone() else {
            return Plan::Say(NO_CONVERSATION.to_string());
        };
        match self.questions.last() {
            None => Plan::send(
                Command::SendMessage {
                    conversation,
                    text,
                    panel: None,
                    attachments: Vec::new(),
                },
                Wait::Turn,
            ),
            Some(question) if question.allow_free_text => {
                let question = question.id.clone();
                self.answer(conversation, question, Answer::Text(text))
            }
            Some(_) => Plan::Say(NEEDS_OPTION.to_string()),
        }
    }

    fn answer_plan(&mut self, arg: &str) -> Plan {
        let Some(conversation) = self.conversation.clone() else {
            return Plan::Say(NO_CONVERSATION.to_string());
        };
        let Some(question) = self.questions.last() else {
            return Plan::Say(NO_QUESTION.to_string());
        };
        let (id, count, free_text) = (
            question.id.clone(),
            question.options.len(),
            question.allow_free_text,
        );
        let arg = arg.trim();
        if arg.is_empty() {
            return Plan::Say(ANSWER_HOW.to_string());
        }
        let answer = match arg.parse::<usize>() {
            Ok(number) if (1..=count).contains(&number) => Answer::Option(number - 1),
            Ok(number) if count > 0 => {
                return Plan::Say(format!(
                    "There is no option {number}: choose 1 to {count}.\n"
                ));
            }
            _ if free_text => Answer::Text(arg.to_string()),
            _ => return Plan::Say(NEEDS_OPTION.to_string()),
        };
        self.answer(conversation, id, answer)
    }

    /// Answer `question`, which is then no longer waiting.
    fn answer(
        &mut self,
        conversation: ConversationId,
        question: QuestionId,
        answer: Answer,
    ) -> Plan {
        self.questions.retain(|open| open.id != question);
        Plan::send(
            Command::AnswerQuestion {
                conversation,
                question,
                answer,
            },
            Wait::Turn,
        )
    }

    fn task_input_plan(&mut self, answer: TaskAnswer) -> Plan {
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
    /// when it offers that.
    fn scoped_plan(&mut self, id: &str, reach: &str) -> Plan {
        match self.inputs.last() {
            Some(pending) if pending.offers(id) => self.task_input_plan(TaskAnswer::option(id)),
            Some(_) => Plan::Say(format!(
                "This request can't be allowed for {reach}; /approve allows it once.\n"
            )),
            None => Plan::Say(NO_TASK_INPUT.to_string()),
        }
    }

    /// The line after `/approve all`: `yes` lets agents run commands without
    /// asking, which allows the commands already waiting too, so they no
    /// longer wait here; anything else leaves the setting off.
    fn confirmed_all(&mut self, input: &super::input::Input) -> Plan {
        let yes = matches!(input, super::input::Input::Message(text)
            if ["yes", "y"].contains(&text.to_lowercase().as_str()));
        if !yes {
            return Plan::Say(LEFT_OFF.to_string());
        }
        self.inputs.retain(|pending| !pending.offers(ALLOW_ONCE));
        Plan::send(
            Command::SetRunWithoutAsking(true),
            Wait::Reply(Reply::Setup),
        )
    }

    /// `/land`, `/discard` or `/undo`: the task named (by its id or the end
    /// of it), or else the latest one it applies to: a finished task that
    /// did not land, or for `/undo` a landed one.
    fn finished_task_plan(&self, named: Option<&str>, settle: Settle) -> Plan {
        let mut fits = self.tasks.values().filter(|task| match settle {
            Settle::Undo => task.disposition == TaskDisposition::Landed,
            Settle::Land | Settle::Discard => {
                task.status.is_terminal() && task.disposition == TaskDisposition::Pending
            }
        });
        let chosen = match named {
            Some(named) => {
                let named = named.trim_start_matches('#');
                fits.find(|task| task.id.0.ends_with(named))
            }
            None => fits.next_back(),
        };
        match (chosen, settle) {
            (Some(task), _) => {
                let id = task.id.clone();
                let command = match settle {
                    Settle::Land => Command::LandTask(id.clone()),
                    Settle::Discard => Command::StopTask(id.clone()),
                    Settle::Undo => Command::UndoTask(id.clone()),
                };
                Plan::send(command, Wait::Reply(Reply::Task(id)))
            }
            (None, Settle::Undo) => Plan::Say(NO_LANDED_TASK.to_string()),
            (None, _) => Plan::Say(NO_FINISHED_TASK.to_string()),
        }
    }
}

/// What `/land`, `/discard` and `/undo` do with a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settle {
    /// Land what it changed.
    Land,
    /// Throw what it changed away.
    Discard,
    /// Undo its landing.
    Undo,
}

/// Whether `record` ended without its changes landing on their own: it
/// failed, or its landing went wrong.
fn waits_to_land(record: &TaskRecord) -> bool {
    let problem = record
        .landing
        .as_ref()
        .is_some_and(|landing| landing.problem.is_some());
    // A failed task has something to land or discard when it changed
    // files, or when what it changed could not be read (no result, or one
    // with problems collecting it): never when it surely changed nothing.
    let changed = record
        .result
        .as_ref()
        .is_none_or(|result| !result.changed_files.is_empty() || !result.notes.is_empty());
    let failed = matches!(record.status, TaskStatus::Failed { .. });
    record.disposition == TaskDisposition::Pending && (problem || (failed && changed))
}

/// How a finished task ended with what its summary adds, or `None` when
/// the summary adds nothing to its status: empty, or the failure's own
/// message again (a failed task's summary is often just that). A summary
/// that says the message and more stands for it.
fn finished_line(status: &TaskStatus, summary: &str) -> Option<String> {
    let said = render::status(status);
    let summary = summary.trim();
    if summary.is_empty() || said.contains(summary) {
        return None;
    }
    Some(match status {
        TaskStatus::Failed { message }
            if !message.trim().is_empty() && summary.contains(message.trim()) =>
        {
            format!("failed: {summary}")
        }
        _ => format!("{said}: {summary}"),
    })
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
