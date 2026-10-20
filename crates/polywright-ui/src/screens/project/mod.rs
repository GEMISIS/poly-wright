//! One project's window: its state, its modes, and the layout of its
//! regions.
//!
//! ```text
//! ┌ toolbar ───────────────────────────────────────────────────────────┐
//! ├ nav ─────────┬ panel container ───────────────────┬ drawer ────────┤
//! │              │ header · body · ask bar            │ Project Agent  │
//! ├ status bar ──┴────────────────────────────────────┴────────────────┤
//! ```
//!
//! Each region is its own module with one entry function taking the
//! frame's [`Ctx`]: [`toolbar::show`], [`nav::show`], [`panel::show`],
//! [`drawer::docked`] / [`drawer::overlay`] and [`status_bar::show`]. The
//! drawer docks beside the content in a window at least
//! [`shell::DOCK_DRAWER_FROM`] wide, and floats over it in a narrower one.

pub(crate) mod drawer;
pub(crate) mod nav;
pub(crate) mod panel;
pub(crate) mod permission;
pub(crate) mod pipe;
pub(crate) mod status_bar;
pub(crate) mod toolbar;
pub(crate) mod web;

use std::time::SystemTime;

use eframe::egui::{self, Ui};
use polywright_audio::Cue;
use polywright_core::conversation::CreatorMode;
use polywright_core::{Command, Project, TaskId, WorkerLink};

use super::creator::{self, CreatorFlow, FlowOutcome};
use super::start::Busy;
use super::{ShellCtx, ShellRequest};
use crate::model::Model;
use crate::model::creation::step_now;
use crate::notify::{self, Notification};
use crate::prefs::Prefs;
use crate::theme::shell;
use crate::views::{DrawerTab, Out, Page, UiState, conflict, conversation};

/// How Recent starts the line of a project being set up in the background.
pub(crate) const SETTING_UP: &str = "Setting up";

/// Which part of its life the project window is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProjectMode {
    /// A new project's interview and generation.
    Creating(CreatorFlow),
    /// Setting up a folder that has no `.polywright/` yet.
    SettingUp(CreatorFlow),
    /// The normal project window.
    Workspace,
}

/// One open project: its service link, what the shell knows, and what the
/// window remembers.
pub(crate) struct ProjectScreen {
    /// The project.
    pub(crate) project: Project,
    /// The link to the project's service. Dropping it stops the service.
    worker: WorkerLink,
    /// Which part of its life the window is in.
    pub(crate) mode: ProjectMode,
    /// What the shell knows.
    pub(crate) model: Model,
    /// What the window remembers.
    pub(crate) ui_state: UiState,
    /// Commands to send at the end of the frame.
    pub(crate) outbox: Vec<Command>,
    /// The pipeui panels' views.
    pub(crate) pipes: pipe::PipeViews,
    /// Whether the first frame's requests were sent.
    started: bool,
    /// Whether the first setup report was checked for a missing
    /// `.polywright/`.
    setup_checked: bool,
}

/// Everything a region of the project window reads and changes this frame.
pub(crate) struct Ctx<'a> {
    /// The project.
    pub(crate) project: &'a Project,
    /// What the shell knows.
    pub(crate) model: &'a mut Model,
    /// What the window remembers.
    pub(crate) ui_state: &'a mut UiState,
    /// Commands to send at the end of the frame.
    pub(crate) outbox: &'a mut Vec<Command>,
    /// The pipeui panels' views.
    pub(crate) pipes: &'a mut pipe::PipeViews,
    /// The user's preferences.
    pub(crate) prefs: &'a mut Prefs,
    /// What the window asks the shell to do after the frame.
    pub(crate) requests: &'a mut Vec<ShellRequest>,
    /// egui's input time, in seconds.
    pub(crate) now: f64,
    /// The wall clock.
    pub(crate) wall: SystemTime,
}

impl Ctx<'_> {
    /// The key the project's preferences are kept under: its path.
    pub(crate) fn project_key(&self) -> String {
        self.project.root.display().to_string()
    }
}

/// What the first frame asks for after the summary: setup, the project's
/// configuration, the conversation (the Project Creator's interview for a
/// new project), tasks and what they landed, the ledger, the generated
/// workspace and the agents.
pub(crate) fn first_commands(creator: Option<CreatorMode>) -> [Command; 8] {
    let conversation = match creator {
        Some(mode) => Command::StartCreator(mode),
        None => Command::OpenConversation,
    };
    [
        Command::LoadSetup,
        Command::LoadProjectConfig,
        conversation,
        Command::LoadTasks,
        Command::LoadHistory,
        Command::LoadDecisions,
        Command::LoadWorkspace,
        Command::LoadAgents,
    ]
}

impl ProjectScreen {
    /// A window on `project` through `worker`, starting on the Project
    /// Creator when it is `new`, and restoring how it was left from `prefs`.
    pub(crate) fn new(project: Project, worker: WorkerLink, new: bool, prefs: &mut Prefs) -> Self {
        let key = project.root.display().to_string();
        let remembered = prefs.project(&key).clone();
        let mut ui_state = UiState {
            page: remembered
                .last_page
                .as_deref()
                .map(Page::from_key)
                .unwrap_or_default(),
            drawer_open: remembered.drawer_open,
            ..UiState::default()
        };
        ui_state.chat.show_reasoning = prefs.detail().reasoning_open();
        let mode = if new {
            ProjectMode::Creating(CreatorFlow::new_project())
        } else {
            ProjectMode::Workspace
        };
        Self {
            project,
            worker,
            mode,
            model: Model::default(),
            ui_state,
            outbox: Vec::new(),
            pipes: pipe::PipeViews::default(),
            started: false,
            setup_checked: false,
        }
    }

    /// The window title: `<Project> — PolyWright`.
    pub(crate) fn title(&self) -> String {
        format!("{} — {}", self.project.name, crate::APP_NAME)
    }

    /// Apply what the worker sent since the last frame, and on the first
    /// frame ask for everything.
    pub(crate) fn update(&mut self, now: f64) {
        for event in self.worker.drain() {
            self.model.apply(event, now);
        }
        self.outbox.extend(self.model.take_follow_ups());
        conversation::return_refused(&mut self.model.conversation, &mut self.ui_state);
        if !self.started {
            self.started = true;
            let creator =
                matches!(self.mode, ProjectMode::Creating(_)).then_some(CreatorMode::NewProject);
            tracing::info!(project = %self.project.name, "opening the project");
            self.outbox.push(Command::LoadSummary);
            self.outbox.extend(first_commands(creator));
        }
        self.model.activities.prune(now);
        self.check_setup();
        self.check_resumed();
    }

    /// Setting the project up was under way when PolyWright last closed,
    /// and its service picked it back up: show its progress, in the flow
    /// that started it.
    fn check_resumed(&mut self) {
        if let Some(mode) = self.model.creation.resumed.take()
            && self.mode == ProjectMode::Workspace
        {
            self.mode = match mode {
                CreatorMode::NewProject => ProjectMode::Creating(CreatorFlow::new_project()),
                CreatorMode::ExistingProject => {
                    ProjectMode::SettingUp(CreatorFlow::existing_folder())
                }
            };
        }
    }

    /// The project's name: its configuration's, once there is one, or its
    /// folder's.
    pub(crate) fn display_name(&self) -> String {
        match &self.model.project_config {
            Some(config) if !config.name.trim().is_empty() => config.name.clone(),
            _ => self.project.name.clone(),
        }
    }

    /// Whether the window may show something else while this project's
    /// service goes on in the background: its setting up is under way, or
    /// its interview has begun and not ended. Anything else closes, which
    /// stops its service.
    pub(crate) fn keeps_running(&self) -> bool {
        let creation = &self.model.creation;
        match &self.mode {
            ProjectMode::Creating(flow) | ProjectMode::SettingUp(flow) => {
                !creation.finished && (creation.under_way() || creator::begun(flow, &self.model))
            }
            ProjectMode::Workspace => creation.under_way(),
        }
    }

    /// Whether a project kept in the background is done: setting it up is
    /// over, and no agent is still at work, so its service can stop.
    pub(crate) fn settled(&self) -> bool {
        !self.keeps_running()
            && self.model.conversation.turn.is_none()
            && self.model.activities.agents_running() == 0
    }

    /// The window shows the project again, after it ran in the background:
    /// its progress while setting up runs, the project once it is over.
    pub(crate) fn reopened(&mut self) {
        if self.model.creation.finished {
            self.mode = ProjectMode::Workspace;
        }
    }

    /// How setting the project up stands, as its Recent card says it while
    /// it runs in the background.
    pub(crate) fn busy(&self) -> Busy {
        let creation = &self.model.creation;
        let now = match creation.current().filter(|_| creation.under_way()) {
            Some(step) => step_now(step),
            None if creation.under_way() || creation.finished => "Finishing",
            None => "Interview",
        };
        Busy {
            text: format!("{SETTING_UP} · {now}"),
            fraction: creation.fraction(),
        }
    }

    /// What deserves a desktop notification since the last call, worded
    /// with the project's name.
    pub(crate) fn notifications(&mut self) -> Vec<Notification> {
        let name = self.display_name();
        let root = &self.project.root;
        self.model
            .take_alerts()
            .iter()
            .map(|alert| notify::notification(alert, &name, root))
            .collect()
    }

    /// Open the drawer's Tasks tab on `task`, as a notification about it
    /// asks.
    pub(crate) fn show_task(&mut self, task: TaskId) {
        self.ui_state.drawer_open = true;
        self.ui_state.drawer_tab = DrawerTab::Tasks;
        self.ui_state.chat.task = Some(task);
    }

    /// Whether the window should come forward for a request that arrived
    /// since the last call: once per new request, and never while the user
    /// lets agents run commands without asking.
    pub(crate) fn wants_attention(&mut self) -> bool {
        let arrived = self.model.tasks.take_arrived();
        let unattended = self
            .model
            .setup
            .report
            .as_ref()
            .is_some_and(|report| report.run_without_asking);
        arrived && !unattended
    }

    /// Move between modes as setup reports come in: a folder without
    /// `.polywright/` is set up first, once, with the Project Creator
    /// reading the existing code; skipping the interview opens the workspace
    /// as soon as the basic configuration is saved.
    fn check_setup(&mut self) {
        let Some(report) = &self.model.setup.report else {
            return;
        };
        let state = report.project_state;
        if !self.setup_checked {
            self.setup_checked = true;
            if !state && self.mode == ProjectMode::Workspace {
                self.mode = ProjectMode::SettingUp(CreatorFlow::existing_folder());
                self.outbox
                    .push(Command::StartCreator(CreatorMode::ExistingProject));
            }
        }
        let skipped = self.ui_state.skip_setup;
        if state && skipped && matches!(self.mode, ProjectMode::SettingUp(_)) {
            self.mode = ProjectMode::Workspace;
        }
    }

    /// Draw the window.
    pub(crate) fn show(&mut self, ui: &mut Ui, shell: &mut ShellCtx<'_>) {
        self.ui_state.watch = shell.prefs.agents;
        self.open_landed_panel(ui.ctx());
        let pictures = self.model.take_pictures();
        crate::pictures::before(ui.ctx(), &self.project.root, pictures);
        web::before(ui.ctx(), self, shell.prefs);
        self.pipes.sync(ui.ctx(), &mut self.model.pipes);
        let mut ctx = Ctx {
            project: &self.project,
            model: &mut self.model,
            ui_state: &mut self.ui_state,
            outbox: &mut self.outbox,
            pipes: &mut self.pipes,
            prefs: shell.prefs,
            requests: shell.requests,
            now: shell.now,
            wall: shell.wall,
        };
        let outcome = match &mut self.mode {
            ProjectMode::Creating(flow) | ProjectMode::SettingUp(flow) => {
                creator::show(ui, flow, &mut ctx)
            }
            ProjectMode::Workspace => {
                workspace(ui, &mut ctx);
                None
            }
        };
        // An agent's request for the user's OK, over whichever mode; and a
        // file only the user can decide how to land.
        permission::show(ui, &mut ctx);
        let mut out = Out {
            outbox: &mut *ctx.outbox,
        };
        conflict::show(ui, &ctx.model.tasks, ctx.ui_state, &mut out);
        web::after(ui.ctx(), &mut ctx);
        ctx.pipes.visibility(ui.ctx(), ctx.now, ctx.outbox);
        crate::views::editor::after_frame(ui.ctx(), &mut ctx);
        for url in ctx.model.agents.take_urls() {
            // A sign-in the worker started finishes in the browser.
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        if let Some(section) = ctx.ui_state.open_settings.take() {
            *shell.settings = Some(section);
        }
        remember(&mut ctx);
        if outcome == Some(FlowOutcome::OpenWorkspace) {
            self.mode = ProjectMode::Workspace;
        }
    }

    /// Open the panel the user asked for that just landed, in the
    /// workspace, unless they are in the middle of something: typing, or
    /// renaming a panel. Then the nav's "New" and the chat card's "Open
    /// panel" lead to it instead.
    fn open_landed_panel(&mut self, ctx: &egui::Context) {
        let Some(view) = self.model.take_open_panel() else {
            return;
        };
        let busy = ctx.egui_wants_keyboard_input() || self.ui_state.renaming.is_some();
        if self.mode == ProjectMode::Workspace && !busy {
            self.ui_state.page = Page::Panel(view);
        }
    }

    /// Send the frame's commands, showing their pending state at once, or
    /// undoing it if the worker has stopped; then write the edits made in
    /// generated panels.
    pub(crate) fn finish_frame(&mut self) {
        conversation::flush_unsent(&self.model, &mut self.ui_state, &mut self.outbox);
        for edit in std::mem::take(&mut self.ui_state.edits) {
            let file = edit.file.clone();
            let written = self.model.workspace.apply_edit(
                &edit.view,
                file.as_deref(),
                &edit.path,
                edit.value,
            );
            if let (Some(path), Some(text)) = (file, written) {
                self.outbox.push(Command::SavePanelState {
                    view: edit.view,
                    path,
                    text,
                });
            }
        }
        for command in std::mem::take(&mut self.outbox) {
            self.model.sent(&command);
            if !self.worker.send(command.clone()) {
                tracing::warn!(?command, "the project service has stopped");
                self.model.send_failed();
            }
        }
        for (view, task) in std::mem::take(&mut self.ui_state.preview_changes) {
            match task {
                Some(task) => self.model.workspace.preview(&view, &task),
                None => self.model.workspace.back_to_current(&view),
            }
        }
        for view in std::mem::take(&mut self.ui_state.dismissed_pills) {
            self.model.workspace.dismiss(&view);
        }
    }

    /// The panels the View menu lists: the pipeui panels first, then the
    /// generated panels no pipeui panel replaces.
    pub(crate) fn panel_items(&self) -> Vec<crate::menu::PanelItem> {
        let pipes = &self.model.pipes;
        let item = |id: &str, title: &str| crate::menu::PanelItem {
            id: id.to_owned(),
            title: title.to_owned(),
        };
        let views = &self.model.workspace.views;
        let older = views
            .iter()
            .filter(|view| pipes.get(&view.spec.id).is_none());
        pipes
            .panels
            .iter()
            .map(|panel| item(&panel.id, &panel.title))
            .chain(older.map(|view| item(&view.spec.id, &view.spec.title)))
            .collect()
    }

    /// The cues the frame's events queued.
    pub(crate) fn take_cues(&mut self) -> Vec<Cue> {
        self.model.take_cues()
    }

    /// Seconds until a lingering activity should disappear, if one is.
    pub(crate) fn next_expiry(&self, now: f64) -> Option<f64> {
        self.model.activities.next_expiry(now)
    }
}

/// Lay out the workspace's regions.
fn workspace(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    toolbar::show(ui, ctx);
    status_bar::show(ui, ctx);
    if !ctx.ui_state.nav_hidden {
        nav::show(ui, ctx);
    }
    let docked = ui.ctx().content_rect().width() >= shell::DOCK_DRAWER_FROM;
    if docked {
        drawer::docked(ui, ctx);
    }
    panel::show(ui, ctx);
    if !docked {
        drawer::overlay(ui, ctx);
    }
}

/// Keep how the window is left in the preferences: the page and whether
/// the drawer is open. The drawer's and the nav's widths are kept as they
/// are dragged.
fn remember(ctx: &mut Ctx<'_>) {
    let key = ctx.project_key();
    let page = ctx.ui_state.page.key();
    let open = ctx.ui_state.drawer_open;
    let remembered = ctx.prefs.project(&key);
    remembered.last_page = Some(page);
    remembered.drawer_open = open;
}

#[cfg(test)]
mod tests;
