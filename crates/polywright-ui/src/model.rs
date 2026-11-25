//! The shell's state, and the pure reducer that applies the worker's events
//! and the UI's own commands to it.
//!
//! Nothing here draws or does I/O, so every rule about what the user sees and
//! hears is unit-tested directly. The only sounds the shell makes are queued
//! here: [`Cue::Done`] when a task or an agent turn finishes and
//! [`Cue::Error`] when one fails. The shell plays them only while the window
//! is in the background and the user turned the chime on.

pub(crate) mod agent_pages;
pub(crate) mod agents;
pub(crate) mod alerts;
pub(crate) mod attachments;
pub(crate) mod browse;
pub(crate) mod bug_report;
pub(crate) mod conversation;
pub(crate) mod creation;
pub(crate) mod files;
pub(crate) mod ledger;
pub(crate) mod notices;
pub(crate) mod panel_versions;
pub(crate) mod panels;
pub(crate) mod proposals;
pub(crate) mod setup;
pub(crate) mod task_agents;
pub(crate) mod tasks;
pub(crate) mod workspace;

use polywright_audio::Cue;
use polywright_core::manifest::ProjectManifest;
use polywright_core::worker::PanelEvent;
use polywright_core::{Command, Event, ProjectSummary, Subject};

use crate::activity::Activities;
use crate::pace::Pace;
use agents::{Agents, Proposal, ProposalState, Step};
use alerts::Alert;
use bug_report::BugReport;
use conversation::Conversation;
use creation::Creation;
use files::Files;
use ledger::Ledger;
use notices::Notices;
use setup::{ProviderPending, SetupState};
use tasks::{DiffState, NeedsInput, TaskAction, Tasks};
use workspace::Workspace;

/// Where the project summary is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SummaryState {
    /// Asked for; the worker is reading the folder.
    Loading,
    /// Read.
    Loaded(ProjectSummary),
    /// It could not be read, for this reason.
    Failed(String),
}

/// What the shell knows.
pub(crate) struct Model {
    /// The project summary.
    pub(crate) summary: SummaryState,
    /// Work in flight and recently finished.
    pub(crate) activities: Activities,
    /// What PolyWright needs, and what is missing.
    pub(crate) setup: SetupState,
    /// The open conversation.
    pub(crate) conversation: Conversation,
    /// What a look through the project found, once it was said.
    pub(crate) found: Option<polywright_core::suggestion::Found>,
    /// The parts of the plan the Project Creator last asked about.
    pub(crate) plan: Option<polywright_core::plan::PlanParts>,
    /// Whether the project is being planned in an interview beside the
    /// Project Agent's conversation.
    pub(crate) planning: bool,
    /// Specialist tasks.
    pub(crate) tasks: Tasks,
    /// The decision ledger.
    pub(crate) ledger: Ledger,
    /// The generated workspace.
    pub(crate) workspace: Workspace,
    /// Notices outside any conversation.
    pub(crate) notices: Notices,
    /// What agents did over the last minute.
    pub(crate) pace: Pace,
    /// The project's own configuration; `None` until it is read, or when the
    /// project has no `.polywright/` yet.
    pub(crate) project_config: Option<ProjectManifest>,
    /// Setting the project up after the Project Creator's proposal.
    pub(crate) creation: Creation,
    /// The project's agents, proposed specialists and capability requests.
    pub(crate) agents: Agents,
    /// A bug report the Project Agent drafted or filed.
    pub(crate) bug_report: BugReport,
    /// The files open in the editor.
    pub(crate) files: Files,
    /// The file browser's folders.
    pub(crate) browse: browse::Browse,
    /// Panels, History's timeline and the outputs inbox.
    pub(crate) panels: panels::Panels,
    /// The panels' kept versions.
    pub(crate) panel_versions: panel_versions::PanelVersions,
    /// The project's panel proposals.
    pub(crate) proposals: proposals::Proposals,
    /// What the worker said about attachments.
    pub(crate) attachments: attachments::Attachments,
    /// The agents' pages the user opened.
    pub(crate) agent_pages: agent_pages::AgentPages,
    /// Whether a command could not be sent because the worker has stopped.
    pub(crate) worker_stopped: bool,
    /// Commands an event calls for, such as a fresh summary once
    /// `.polywright/` exists, which the shell sends with the frame's own.
    follow_ups: Vec<Command>,
    /// The cues events have queued since the shell last took them.
    cues: Vec<Cue>,
    /// What deserves a desktop notification, since the shell last took them.
    alerts: Vec<Alert>,
}

/// What the shell says when the worker has gone away.
pub(crate) const WORKER_STOPPED: &str = "PolyWright's background worker has stopped, so the \
    project cannot be read. Reopen the project to try again.";

impl Default for Model {
    fn default() -> Self {
        Self {
            summary: SummaryState::Loading,
            activities: Activities::default(),
            setup: SetupState::default(),
            conversation: Conversation::default(),
            found: None,
            plan: None,
            planning: false,
            tasks: Tasks::default(),
            ledger: Ledger::default(),
            workspace: Workspace::default(),
            notices: Notices::default(),
            pace: Pace::default(),
            project_config: None,
            creation: Creation::default(),
            agents: Agents::default(),
            bug_report: BugReport::default(),
            files: Files::default(),
            browse: browse::Browse::default(),
            panels: panels::Panels::default(),
            proposals: proposals::Proposals::default(),
            panel_versions: panel_versions::PanelVersions::default(),
            attachments: attachments::Attachments::default(),
            agent_pages: agent_pages::AgentPages::default(),
            worker_stopped: false,
            follow_ups: Vec::new(),
            cues: Vec::new(),
            alerts: Vec::new(),
        }
    }
}

impl Model {
    /// The conversation an event or command about `conversation` is for:
    /// the open proposal's own when it is that one
    /// ([`proposals::Proposals::talk`]), else the open conversation, which
    /// takes only what is about itself.
    fn talk(
        &mut self,
        conversation: &polywright_core::ConversationId,
    ) -> &mut conversation::Conversation {
        match self.proposals.talk(conversation) {
            Some(talk) => talk,
            None => &mut self.conversation,
        }
    }

    /// Apply one event from the worker, received at `now`, queueing any cue
    /// it deserves.
    pub(crate) fn apply(&mut self, event: Event, now: f64) {
        match event {
            Event::Refused { subject, message } => self.refused(subject, message),
            Event::ActivityStarted {
                id,
                label,
                kind,
                cancellable,
            } => self.activities.start(id, label, kind, cancellable, now),
            Event::ActivityUpdated { id, detail } => self.activities.update(id, detail),
            Event::ActivityDoing { id, task, doing } => {
                if let Some(task) = task {
                    self.tasks.doing_now(task, doing.clone());
                }
                self.activities.doing(id, doing);
            }
            Event::Actions(count) => self.pace.add(count, now),
            Event::ActivityFinished { id, outcome } => {
                if let Some(cue) = self.activities.finish(id, outcome, now) {
                    self.cues.push(cue);
                }
            }
            Event::SummaryLoaded(Ok(summary)) => self.summary = SummaryState::Loaded(summary),
            Event::SummaryLoaded(Err(message)) => self.summary = SummaryState::Failed(message),
            Event::Setup(report) => self.setup.loaded(report),
            Event::Found(found) => self.found = Some(found),
            Event::Plan(parts) => self.plan = Some(parts),
            Event::Planning(planning) => self.planning = planning,
            Event::MediaLimits {
                limits,
                web_research,
            } => {
                self.setup.media_limits = Some(setup::MediaLimits {
                    rows: limits,
                    web_research,
                });
            }
            Event::AgentBlueprints { rows, installed } => {
                self.setup.agents.arrived(rows, installed.as_deref());
            }
            Event::ProjectStateReady => {
                self.setup.state_ready();
                // The Overview says whether .polywright/ exists.
                self.follow_ups.push(Command::LoadSummary);
            }
            Event::ConversationOpened {
                conversation,
                messages,
                kind,
            } => {
                self.conversation.opened(conversation, messages, kind);
                self.agents.reanchor(self.conversation.messages.len());
            }
            Event::CreationProgress(progress) => self.creation.progressed(progress),
            Event::CreationDoing { step, doing } => self.creation.doing_now(step, doing),
            Event::CreationResumed {
                mode,
                steps,
                finished,
                spend,
            } => {
                self.creation.resumed(mode, steps, finished);
                self.creation.spend = spend;
            }
            Event::CreationPaused(why) => {
                self.creation.paused = true;
                self.creation.pause = why;
                // Out of sight, it would wait unseen: nothing carries
                // it on but the user.
                self.alerts.push(Alert::SetupPaused(why));
            }
            Event::SetupSpent(spend) => self.creation.spend = spend,
            Event::CallsSpent(ledger) => self.tasks.calls = ledger,
            Event::CallSpent { what, spent } => self.tasks.calls.set(&what, spent),
            Event::CreationFinished { .. } => {
                self.creation.finished = true;
                self.creation.paused = false;
                self.alerts.push(alerts::setup_finished(&self.creation));
            }
            Event::MessageAdded {
                conversation,
                message,
            } => self.talk(&conversation).added(&conversation, message),
            Event::TurnStarted { conversation, turn } => {
                self.talk(&conversation).turn_started(&conversation, turn);
            }
            Event::ReplyDelta {
                conversation,
                turn,
                text,
            } => self
                .talk(&conversation)
                .reply_delta(&conversation, turn, &text),
            Event::ThinkingDelta {
                conversation,
                turn,
                text,
            } => self
                .talk(&conversation)
                .thinking_delta(&conversation, turn, &text),
            Event::TurnFinished { conversation, turn } => {
                self.talk(&conversation).turn_finished(&conversation, &turn);
            }
            Event::TaskUpdated(record) => {
                // Setting up reports its own end; its tasks are part of it.
                let alert = alerts::task_changed(self.tasks.get(&record.id), &record)
                    .filter(|_| !self.creation.under_way());
                self.alerts.extend(alert);
                if let Some(cue) = self.tasks.updated(*record) {
                    self.cues.push(cue);
                }
            }
            Event::Tasks(records) => self.tasks.loaded(records),
            Event::Chains(chains) => self.tasks.chains = chains,
            Event::TaskAgents { task, tree } => self.tasks.agents.tree_arrived(task, tree),
            Event::AgentDetail { task, run, detail } => {
                self.tasks.agents.detail_arrived(task, run, detail);
            }
            Event::History(records) => self.tasks.landed(records),
            Event::TaskMessaged {
                task,
                text,
                delivery,
            } => self.tasks.messaged(task, text, delivery),
            Event::TaskTakesMessages { task, accepts } => {
                self.tasks.takes_messages(task, accepts);
            }
            Event::TaskNeedsInput {
                task,
                interaction,
                prompt,
                door,
                options,
                call,
            } => {
                let known = self.tasks.needs_input.get(&task);
                if known.is_none_or(|old| old.interaction != interaction) {
                    self.alerts.push(Alert::TaskNeedsYou {
                        task: task.clone(),
                        title: self.tasks.get(&task).map(|record| record.title.clone()),
                        asks: alerts::first_line(&prompt),
                    });
                }
                self.tasks.needs(
                    task,
                    NeedsInput {
                        interaction,
                        prompt,
                        door,
                        options,
                        call,
                    },
                );
            }
            Event::TaskInputSettled { task, interaction } => {
                self.tasks.input_settled(&task, &interaction);
            }
            Event::Diff { task, diff } => self.tasks.diff(task, diff),
            Event::Decisions(records) => self.ledger.loaded(records),
            Event::DecisionRecorded(record) => self.ledger.recorded(record),
            Event::Workspace(manifest) => {
                self.panel_versions.workspace_changed();
                self.workspace.loaded(manifest);
            }
            Event::Undecided(kinds) => self.workspace.undecided(kinds),
            Event::PanelVersions { panel, versions } => {
                self.panel_versions.listed(panel, versions);
            }
            Event::PanelVersionPreview { panel, seq, diff } => {
                self.panel_versions.previewed(panel, seq, diff.as_deref());
            }
            Event::Proposal(event) => self.proposals.apply(event),
            Event::Panel(event) => {
                // What names a file's owner may have changed.
                let owners = matches!(event, PanelEvent::Model(_) | PanelEvent::Listed(_));
                self.panels.apply(event);
                if owners {
                    self.files.owners_again(&self.panels);
                }
            }
            Event::Timeline(entries) => self.panels.timeline = Some(entries),
            Event::Inbox(entries) => self.panels.inbox = Some(entries),
            Event::Browse(event) => self.browse.apply(event, &mut self.alerts),
            Event::AgentPage(event) => self.agent_pages.apply(event),
            Event::AttachmentStaged { id, attachment } => self.attachments.staged(id, attachment),
            Event::AttachmentPicture { sha256, picture } => {
                self.attachments.picture(sha256, picture);
            }
            Event::ProjectConfig(config) => self.project_config = config,
            Event::Notice { level, text } => {
                self.notices.push(level, text);
                self.tasks.notice();
            }
            Event::Agents(list) => self.agents.listed(list),
            Event::SpecialistAccepted { proposal } => self.agents.accepted(&proposal),
            Event::SpecialistProposed {
                proposal,
                specialist,
                issues,
            } => self.agents.proposed(Proposal {
                id: proposal,
                specialist,
                issues,
                after: self.conversation.messages.len(),
                state: ProposalState::Open,
                refusal: None,
            }),
            Event::CapabilityNeeded {
                request,
                for_what,
                needs,
                status,
                ..
            } => {
                let after = self.conversation.messages.len();
                self.agents.needed(request, for_what, needs, status, after);
            }
            Event::ScoutStarted { request } => {
                self.agents.stepped(&request, Step::Scouting { since: now });
            }
            Event::ScoutFinished {
                request, finding, ..
            } => {
                let step = finding.map_or(Step::NothingFound, Step::Found);
                self.agents.stepped(&request, step);
            }
            Event::OpenInBrowser { url } => self.agents.open_url(url),
            Event::ProviderDone { provider, note } => self.setup.provider_done(&provider, note),
            Event::CapabilitySignIn { request, url, code } => {
                self.agents.sign_in(&request, url, code);
            }
            Event::CapabilityResolved { request, route } => {
                self.agents.stepped(&request, Step::Connected(route));
            }
            Event::BugReportDraft(draft) => self.bug_report.drafted(draft),
            Event::BugReportFiled { url } => self.bug_report.filed(url),
            Event::Integrations { github_mcp } => self.bug_report.github_mcp = github_mcp,
            Event::FileOpened { path, content } => self.files.opened(&path, content),
            Event::FileChanged { path, content, by } => {
                self.files.changed(&path, content, by, now);
            }
            Event::FileSaved { path, text } => self.files.saved(&path, text, now),
            Event::FileCompared { path, diff } => self.files.compared(&path, &diff),
            Event::FileOwner { path, part } => self.files.owner(&path, part, &self.panels),
            Event::FileMedia {
                path,
                read,
                ask,
                media,
            } => self.files.media_read((path, read, ask, media)),
        }
    }

    /// A command was refused: clear exactly the pending state shown for
    /// what it was about, and keep the reason to show in its place. A
    /// refusal answers something the user just did, so it is silent.
    fn refused(&mut self, subject: Subject, message: String) {
        match subject {
            Subject::Task(task) | Subject::Conflict { task, .. } => {
                self.tasks.refused(task, message)
            }
            Subject::Question(question) => self.conversation.answer_refused(question, message),
            Subject::Decision(decision) => self.conversation.change_refused(decision, message),
            Subject::View(view) => self.workspace.refused(view, message),
            Subject::Activity(id) => self.activities.cancel_refused(id, message),
            Subject::Settings if self.agents_refused() => self.agents.refused(message),
            Subject::Settings => self.setup.refused(message),
            Subject::Conversation(conversation) => {
                self.conversation.refused(&conversation, message);
            }
            Subject::Capability(request) => self.agents.request_refused(&request, message),
            Subject::Specialist(proposal) => self.agents.proposal_refused(&proposal, message),
            Subject::BugReport => self.bug_report.refused(message),
            Subject::File(path) => self.files.refused(&path, message),
            Subject::Provider(provider) => self.setup.provider_refused(&provider, message),
            // A setup agent's Try again was refused under the settings
            // before it had a subject of its own: shown where it was.
            Subject::SetupAgent(_) => self.setup.refused(message),
            // The warning that comes with it is what the Inbox shows; the
            // next inbox read puts the entry where it stands.
            Subject::InboxEntry(_) => {}
        }
    }

    /// Whether a refusal about settings answers listing or removing
    /// agents, which the worker refuses under [`Subject::Settings`]: it does
    /// when they wait on the worker and no settings change does.
    fn agents_refused(&self) -> bool {
        let setup = &self.setup;
        let setup_busy = setup.saving || setup.initializing_state || setup.initializing_git;
        self.agents.waiting() && !setup_busy
    }

    /// The commands events have called for since the last call.
    pub(crate) fn take_follow_ups(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.follow_ups)
    }

    /// The cues events have queued since the last call, each once, in the
    /// order first queued: a task's record and its activity both report one
    /// finish, and it chimes once.
    pub(crate) fn take_cues(&mut self) -> Vec<Cue> {
        let mut seen = Vec::with_capacity(self.cues.len());
        for cue in self.cues.drain(..) {
            if !seen.contains(&cue) {
                seen.push(cue);
            }
        }
        seen
    }

    /// What deserves a desktop notification since the last call.
    pub(crate) fn take_alerts(&mut self) -> Vec<Alert> {
        std::mem::take(&mut self.alerts)
    }

    /// Note `alert` for the shell, as the window found it.
    pub(crate) fn alert(&mut self, alert: Alert) {
        self.alerts.push(alert);
    }

    /// Show the pending state of `command` at once, before the worker
    /// answers, and drop any refusal it tries again after.
    pub(crate) fn sent(&mut self, command: &Command) {
        self.retrying(command);
        self.pending(command);
        self.agents.retrying(command);
        self.agents.pending(command);
        crate::views::conversation::start::sent(&mut self.found, command);
    }

    /// Drop the refusal about what `command` is about: the user is trying
    /// again.
    fn retrying(&mut self, command: &Command) {
        match command {
            Command::SetAutonomy(_)
            | Command::SetRunWithoutAsking(_)
            | Command::SetPanelStorage(_)
            | Command::SetCommitLanded(_)
            | Command::SetProjectAutonomy(_)
            | Command::SetModel { .. }
            | Command::InitProjectState
            | Command::SaveProjectConfig(_)
            | Command::InitGit
            | Command::FindModel(_)
            | Command::CorrectMediaLimit { .. }
            | Command::ForgetSeenLimit { .. }
            => self.setup.clear_refusal(),
            Command::SendMessage { .. }
            | Command::AskAboutFile { .. }
            | Command::StopTurn(_)
            | Command::NewConversation
            | Command::ShowConversation(_)
            | Command::StartCreator(_) => self.conversation.refusal = None,
            Command::AnswerQuestion { question, .. } | Command::AcceptPlan { question, .. } => {
                self.conversation.answer_refusals.remove(question);
            }
            Command::ChangeAssumption { decision, .. } => {
                self.conversation.change_refusals.remove(decision);
            }
            Command::AnswerTask { task, .. }
            | Command::CancelTask(task)
            | Command::StopTask(task)
            | Command::MessageTask { task, .. }
            | Command::LoadDiff(task)
            | Command::LandTask(task)
            | Command::UndoTask(task)
            | Command::ResolveConflict { task, .. }
            | Command::StopAgent { task, .. } => {
                self.tasks.refusals.remove(task);
            }
            Command::AcceptView(view)
            | Command::RemoveView(view)
            | Command::RenameView { view, .. }
            | Command::MoveView { view, .. }
            | Command::MovePanel { view, .. }
            | Command::RestorePanelVersion { panel: view, .. } => {
                self.workspace.refusals.remove(view);
            }
            Command::LoadSummary
            | Command::Cancel(_)
            | Command::LoadSetup
            | Command::CheckSetup
            | Command::LoadProjectConfig
            | Command::OpenConversation
            | Command::LoadTasks
            | Command::LoadAgentDetail { .. }
            | Command::LoadHistory
            | Command::LoadDecisions
            | Command::LoadWorkspace
            | Command::ReadWorkspace
            | Command::LoadAgents
            | Command::AcceptSpecialist(_)
            | Command::DeclineSpecialist(_)
            | Command::RetrySetupAgent(_)
            | Command::DecideKind(_)
            | Command::ContinueSetup
            | Command::LoadSuggestions
            | Command::LookDeeper
            | Command::RemoveSpecialist(_)
            | Command::ConnectProvider { .. }
            | Command::AllowWebResearch { .. }
            | Command::ApproveScript { .. }
            | Command::DismissCapability(_)
            | Command::LoadPanelVersions(_)
            | Command::LoadPanelVersion { .. }
            | Command::LoadTimeline
            | Command::UndoEntry { .. }
            | Command::LoadInbox
            | Command::InboxAccept(_)
            | Command::InboxReject(_)
            | Command::InboxRetarget { .. }
            // A provider command's own pending state clears its note.
            | Command::StoreProviderKey { .. }
            | Command::ForgetKey(_)
            | Command::SignIn(_)
            | Command::SignOut(_)
            | Command::SetDefaultProvider(_)
            | Command::LetSpecialistsUse(_)
            | Command::CheckAgentBlueprints
            | Command::LoadMediaLimits
            | Command::InstallAgentBlueprint { .. } => {}
            Command::FileBugReport { .. } => self.bug_report.refusal = None,
            // A file's own pending state clears its refusal.
            Command::OpenFile(_)
            | Command::CloseFile(_)
            | Command::SaveFile { .. }
            | Command::CompareFile { .. }
            | Command::StageAttachment { .. }
            | Command::LoadAttachmentPicture { .. }
            | Command::LoadFileMedia { .. }
            | Command::Panel(_)
            | Command::Proposal(_)
            | Command::Browse(_)
            | Command::AgentPage(_) => {}
        }
    }

    /// Show the pending state of `command`.
    fn pending(&mut self, command: &Command) {
        match command {
            Command::LoadSummary => self.summary = SummaryState::Loading,
            Command::Cancel(id) => {
                self.activities.request_cancel(*id);
            }
            Command::LoadSetup | Command::CheckSetup => self.setup.loading = true,
            Command::InitProjectState => self.setup.initializing_state = true,
            Command::InitGit => self.setup.initializing_git = true,
            Command::StoreProviderKey { provider, .. } => {
                self.setup.wait_on(provider, ProviderPending::SavingKey);
            }
            Command::SignIn(provider) => self.setup.wait_on(provider, ProviderPending::SigningIn),
            Command::ForgetKey(provider) | Command::SignOut(provider) => {
                self.setup.wait_on(provider, ProviderPending::Forgetting);
            }
            Command::SetDefaultProvider(provider) => {
                self.setup.wait_on(provider, ProviderPending::MakingDefault);
            }
            Command::LetSpecialistsUse(provider) => {
                self.setup.wait_on(provider, ProviderPending::Preferring);
            }
            Command::CheckAgentBlueprints => self.setup.agents.checking = true,
            Command::InstallAgentBlueprint { name, .. } => {
                self.setup.agents.installing.insert(name.clone());
            }
            Command::SetAutonomy(_)
            | Command::SetRunWithoutAsking(_)
            | Command::SetPanelStorage(_)
            | Command::SetCommitLanded(_)
            | Command::SetProjectAutonomy(_)
            | Command::SetModel { .. }
            | Command::SaveProjectConfig(_) => {
                self.setup.saving = true;
            }
            Command::OpenConversation
            | Command::NewConversation
            | Command::ShowConversation(_)
            | Command::StartCreator(_) => {
                self.conversation.opening = true;
            }
            // Accepting a plan is answering its question with "yes".
            Command::AcceptPlan { question, .. } => {
                let yes = polywright_core::conversation::Answer::Option(0);
                self.conversation.answering.insert(question.clone(), yes);
            }
            Command::SendMessage {
                conversation, text, ..
            } => self.talk(conversation).outgoing.push(text.clone()),
            Command::AskAboutFile { text, .. } => {
                self.conversation.outgoing.push(text.clone());
            }
            Command::AnswerQuestion {
                question, answer, ..
            } => {
                self.conversation
                    .answering
                    .insert(question.clone(), answer.clone());
            }
            Command::ChangeAssumption { decision, .. } => {
                self.conversation.changing.insert(decision.clone());
            }
            Command::StopTurn(conversation) => self.talk(conversation).stopping = true,
            Command::AnswerTask { task, .. } => {
                self.tasks.answering.insert(task.clone());
            }
            Command::CancelTask(task) | Command::StopTask(task) => {
                self.tasks.cancelling.insert(task.clone());
            }
            Command::MessageTask { task, text } => self.tasks.sending(task, text),
            Command::LoadTasks => self.tasks.loading = true,
            Command::LoadAgentDetail { task, run } => self.tasks.agents.asked(task, run),
            Command::StopAgent { task, run } => self.tasks.agents.stop_sent(task, run),
            Command::LoadHistory => self.tasks.history_loading = true,
            Command::LoadTimeline
            | Command::UndoEntry { .. }
            | Command::LoadInbox
            | Command::InboxAccept(_)
            | Command::InboxReject(_)
            | Command::InboxRetarget { .. } => {}
            Command::LoadDiff(task) => {
                self.tasks.diffs.insert(task.clone(), DiffState::Loading);
            }
            Command::LandTask(task) => {
                self.tasks.acting.insert(task.clone(), TaskAction::Land);
            }
            Command::UndoTask(task) => {
                self.tasks.acting.insert(task.clone(), TaskAction::Undo);
            }
            Command::ResolveConflict { task, .. } => {
                self.tasks.acting.insert(task.clone(), TaskAction::Resolve);
            }
            Command::LoadDecisions => self.ledger.loading = true,
            Command::LoadWorkspace => self.workspace.loading = true,
            Command::RetrySetupAgent(agent) => self.creation.retrying(agent),
            Command::ContinueSetup => self.creation.continuing(),
            // The agents' own pending states are in `Agents::pending`.
            Command::LoadSuggestions
            | Command::LookDeeper
            | Command::LoadProjectConfig
            | Command::LoadAgents
            | Command::AcceptSpecialist(_)
            | Command::DeclineSpecialist(_)
            | Command::RemoveSpecialist(_)
            | Command::ConnectProvider { .. }
            | Command::AllowWebResearch { .. }
            | Command::ApproveScript { .. }
            | Command::DismissCapability(_)
            | Command::FindModel(_)
            | Command::LoadMediaLimits
            | Command::CorrectMediaLimit { .. }
            | Command::ForgetSeenLimit { .. }
            | Command::LoadPanelVersions(_)
            | Command::LoadPanelVersion { .. }
            | Command::ReadWorkspace => {}
            Command::DecideKind(kind) => {
                self.workspace.deciding.insert(kind.clone());
            }
            Command::FileBugReport { .. } => self.bug_report.filing = true,
            Command::AcceptView(view)
            | Command::RemoveView(view)
            | Command::RenameView { view, .. }
            | Command::MoveView { view, .. }
            | Command::MovePanel { view, .. }
            | Command::RestorePanelVersion { panel: view, .. } => {
                self.workspace.pending.insert(view.clone());
            }
            Command::OpenFile(path) => self.files.opening(path),
            Command::CloseFile(path) => self.files.closed(path),
            Command::SaveFile { path, text, .. } => self.files.saving(path, text),
            Command::CompareFile { path, .. } => self.files.comparing(path),
            Command::Panel(command) => self.panels.sent(command),
            Command::StageAttachment { .. }
            | Command::LoadFileMedia { .. }
            | Command::Proposal(_) => {}
            Command::LoadAttachmentPicture { sha256, .. } => self.attachments.asked(sha256),
            Command::Browse(command) => self.browse.sent(command),
            Command::AgentPage(command) => self.agent_pages.sent(command),
        }
    }

    /// The worker has stopped and will never answer what was sent: undo
    /// every pending state, so nothing waits forever, and say so.
    pub(crate) fn send_failed(&mut self) {
        self.worker_stopped = true;
        if self.summary == SummaryState::Loading {
            self.summary = SummaryState::Failed(WORKER_STOPPED.to_string());
        }
        self.activities.cancels_failed();
        self.setup.worker_stopped();
        self.conversation.worker_stopped();
        self.tasks.worker_stopped();
        self.tasks.agents.worker_stopped(WORKER_STOPPED);
        self.ledger.loading = false;
        self.workspace.worker_stopped();
        self.agents.worker_stopped();
        self.agent_pages.worker_stopped(WORKER_STOPPED);
        self.bug_report.filing = false;
        self.files.worker_stopped(WORKER_STOPPED);
        self.browse.worker_stopped();
        self.panels.answering.clear();
        self.panels.updating.clear();
    }
}

#[cfg(test)]
mod tests;
