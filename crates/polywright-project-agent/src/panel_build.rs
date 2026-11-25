//! Panels arranged by the panel builder: a small run that reads the
//! project and a request, and answers with one arrangement
//! ([`panel_spec::arrange`]), which is compiled and kept here.
//!
//! Three things start it, each somebody's ask: the Project Agent's
//! `set_panel` with a `request` ([`Service::set_panel_call`]), whose call
//! waits for the panel; a person asking for a panel ([`Asker::User`]),
//! who gets the task's card and the panel; and a person accepting a
//! structure that lists panels ([`Service::build_listed`]), which starts
//! one run for each, side by side, once its kinds are made. Nothing here
//! starts on its own.
//!
//! ```text
//! request ─▶ panel builder ─▶ arrangement ─▶ compile ─┬─ fits ─▶ kept, listed, said
//!                 ▲                                   │
//!                 └── once more, with `problems` ◀────┴─ doesn't fit
//!                                                        (twice: said in full, nothing changed)
//! ```
//!
//! # What the builder is given
//!
//! Its regions, in the order they are sent ([`Service::builder_context`]).
//! The first three never change and are seeded in its graph
//! ([`polywright_agents::panel_builder`]); the rest are made here from the
//! project as it is:
//!
//! | Region | Holds |
//! |---|---|
//! | `project` | the manifest |
//! | `kinds` | each kind with its items counted, and its pieces |
//! | `agents` | the agents with what each makes and reads, and the commands |
//! | `panels` | a line for each panel the project has |
//! | `current` | the arrangement being changed; on a second try, the answer that didn't fit |
//! | `request` | what was asked, in the asker's words |
//! | `problems` | on a second try, what compiling found |
//!
//! # When the answer doesn't fit
//!
//! What compiling finds is in the arrangement's own words. The first time,
//! the builder is started once more with it. The second time, or when its
//! run fails, the asker is told every problem as it stands and that the
//! panel was left as it was: the Project Agent as its call's result, a
//! person as a notice in the conversation they asked from. There is no
//! third try and nothing to press.

use std::sync::Arc;

use panel_spec::arrange::context::{
    agents_text, current_text, kinds_text, panels_text, problems_text,
};
use panel_spec::arrange::{self, ArrangeModel, Arrangement};
use polywright_agents::panel_builder::{AGENTS, CURRENT, KINDS, PANELS, PROBLEMS, REQUEST};
use polywright_backend::tools::{ProposedPanel, SetPanelArgs};
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::kind::KindId;
use polywright_core::panel_versions::ChangedBy;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{Event, NoticeLevel, PanelEvent, Subject};
use polywright_core::{ConversationId, TaskId};

use crate::service::Service;
use crate::tasks::{After, Caller, Launch};
use crate::turn::STOPPED;

/// The call a build a person asked for is kept under: no tool call waits
/// for it.
pub(crate) const USER_CALL: &str = "panel-build";

/// What `set_panel` is told when it is given both ways to make a panel.
pub(crate) const BOTH: &str = "Give set_panel either an arrangement (`id`, `title`, `layout`, \
    `areas`) or a `request` for the panel builder, not both. Nothing was made.";

/// What `set_panel` is told when it is given neither.
pub(crate) const NEITHER: &str = "set_panel needs an arrangement (`id`, `title`, `layout`, \
    `areas`) or a `request` saying what the panel is for. Nothing was made.";

/// Why a person's ask for a panel can't start with no conversation open.
pub(crate) const NO_CONVERSATION: &str = "Open a conversation before asking for a panel: its \
    progress shows there.";

/// Why a person's ask with no words can't start.
pub(crate) const NO_REQUEST: &str = "Say what the panel is for.";

/// The version summary of a panel the builder arranged, when its asker
/// gave none.
const BY_BUILDER: &str = "arranged by the panel builder";

/// The most characters of a request a task's title shows.
const TITLE_CHARS: usize = 60;

/// Who asked for a panel, which decides who hears how it went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asker {
    /// The Project Agent's `set_panel`: its call waits for the result.
    Call,
    /// A person, from the workspace or the chat's `/panel`: they see the
    /// task's card, then the panel or a notice.
    User,
}

/// One ask for a panel, kept with the builder's task until it ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PanelBuild {
    /// What the panel is for, in the asker's words.
    pub(crate) request: String,
    /// The panel to change, by id; `None` for a new panel.
    pub(crate) panel: Option<String>,
    /// The id a new panel was promised, when its asker named one (a
    /// structure lists each panel by id): it takes that id, or the nearest
    /// one free, whatever the answer says.
    pub(crate) named: Option<String>,
    /// What the change is, for the panel's version; empty when not said.
    pub(crate) summary: String,
    /// Whether this is the second try, started with the first's problems.
    pub(crate) second: bool,
    /// Who asked.
    pub(crate) asker: Asker,
}

impl PanelBuild {
    /// A first try at `request`, for `asker`.
    pub(crate) fn new(request: &str, panel: Option<String>, asker: Asker) -> Self {
        Self {
            request: request.trim().to_owned(),
            panel: panel.filter(|panel| !panel.trim().is_empty()),
            named: None,
            summary: String::new(),
            second: false,
            asker,
        }
    }

    /// Its task's title: `Arrange <the request's first words>`.
    fn title(&self) -> String {
        let line = self.request.lines().next().unwrap_or_default();
        let mut words: String = line.chars().take(TITLE_CHARS).collect();
        if words.chars().count() < self.request.chars().count() {
            words.push_str("...");
        }
        match self.second {
            true => format!("Arrange {words} (second try)"),
            false => format!("Arrange {words}"),
        }
    }

    /// What is said of the panel when the build fails: it was left alone.
    fn left(&self) -> String {
        match &self.panel {
            Some(panel) => format!("The panel \"{panel}\" was left as it was."),
            None => "No panel was made.".to_owned(),
        }
    }
}

/// How a builder's answer turned out.
enum Built {
    /// It fits: kept as this arrangement, which replaced a panel or not.
    Kept(Box<Arrangement>, bool),
    /// It doesn't fit the project: the answer as text, and what is wrong.
    Unfit(String, String),
    /// It could not be checked or kept at all, and why.
    Failed(String),
}

impl Service {
    /// set_panel: keep the arrangement `args` writes, or start the panel
    /// builder on its `request`. A written arrangement has its result at
    /// once; a request's call waits (`None`) until the panel is made.
    pub(crate) fn set_panel_call(
        self: &Arc<Self>,
        conversation: &ConversationId,
        call: &str,
        args: &SetPanelArgs,
    ) -> Result<Option<String>, String> {
        let request = args.request.as_deref().map(str::trim).unwrap_or_default();
        match (request.is_empty(), args.areas.is_some()) {
            (false, true) => Err(BOTH.to_owned()),
            (true, false) => Err(NEITHER.to_owned()),
            (true, true) => {
                let (said, kept, changed) = self.set_panel(args)?;
                // The panel is kept: the conversation shows it.
                self.post_panel_made(conversation, &kept, changed);
                Ok(Some(said))
            }
            (false, false) => {
                let mut build = PanelBuild::new(request, args.panel.clone(), Asker::Call);
                build.summary = args.summary.trim().to_owned();
                self.build_panel(conversation, call, build).map(|_| None)
            }
        }
    }

    /// Start the panel builder on `build`, for `call` in the conversation
    /// `id`; or why it can't start, in words that say what to do.
    pub(crate) fn build_panel(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        build: PanelBuild,
    ) -> Result<TaskId, String> {
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        // Checking can take a while: a turn stopped meanwhile starts nothing.
        if build.asker == Asker::Call && self.stopped(id) {
            return Err(STOPPED.to_owned());
        }
        if let Some(panel) = build.panel.as_deref().filter(|id| !self.has_panel(id)) {
            let listed = self.panel_lines();
            return Err(format!(
                "There is no panel \"{panel}\" to change. The project's panels:\n{listed}"
            ));
        }
        let context = self.builder_context(&build, None)?;
        self.launch_build(id, call, build, context)
    }

    /// A person asked for a panel ([`PanelCommand::Build`]): start the
    /// builder on their words, its task's card in the conversation they
    /// have open. Why it can't start is said as a notice.
    pub(crate) fn build_asked(self: &Arc<Self>, request: &str, panel: Option<String>) {
        let current = self.state().current.clone();
        let subject = Subject::Conversation(current.clone().unwrap_or_default());
        let started = match (current, request.trim()) {
            (None, _) => Err(NO_CONVERSATION.to_owned()),
            (Some(_), "") => Err(NO_REQUEST.to_owned()),
            (Some(id), request) => {
                let build = PanelBuild::new(request, panel, Asker::User);
                self.build_panel(&id, USER_CALL, build).map(drop)
            }
        };
        if let Err(why) = started {
            self.refuse_with(NoticeLevel::Warning, subject, why);
        }
    }

    /// The user accepted a structure that lists `panels`: start the
    /// builder on each, side by side, in the conversation `id` they
    /// accepted it in, each run's card and then its panel showing there.
    /// What the Project Agent is told of it: which are on their way, and
    /// for each that couldn't start, why.
    pub(crate) fn build_listed(
        self: &Arc<Self>,
        id: &ConversationId,
        panels: &[ProposedPanel],
    ) -> String {
        let (mut started, mut refused) = (Vec::new(), Vec::new());
        for panel in panels {
            let (panel_id, title) = (panel.id.trim(), panel.title.trim());
            let request = format!(
                "{}\n\nCall the panel \"{title}\", with the id `{panel_id}`.",
                panel.request.trim()
            );
            let mut build = PanelBuild::new(&request, None, Asker::User);
            build.named = Some(panel_id.to_owned());
            match self.build_panel(id, USER_CALL, build) {
                Ok(_) => started.push(panel_id),
                Err(why) => refused.push(format!("- {title} ({panel_id}): {why}")),
            }
        }
        let mut said = Vec::new();
        if !started.is_empty() {
            said.push(format!(
                "The panels {} are being arranged now by the panel builder, each on a task of \
                 its own. Each shows in this conversation when it is made, or says there what \
                 kept it from being made. Say they are on their way, and write none of them \
                 with set_panel in this turn.",
                started.join(", ")
            ));
        }
        if !refused.is_empty() {
            said.push(format!(
                "These panels could not be started, and nothing was made of them:\n{}\nTell \
                 the user which and why. Once that is settled, each can be asked for again \
                 with set_panel and a `request`.",
                refused.join("\n")
            ));
        }
        said.join("\n")
    }

    /// Whether the project has the panel `id`.
    fn has_panel(&self, id: &str) -> bool {
        self.panel_state(id).is_some()
    }

    /// The project as the builder is told of it: what an arrangement is
    /// compiled against, with each kind's items counted.
    pub(crate) fn counted_model(&self) -> Result<ArrangeModel, String> {
        let mut model = self.arrange_model()?;
        for kind in &mut model.kinds {
            let id = KindId::new(&kind.id).ok();
            let items = id.and_then(|id| self.store.load_items(&id).ok());
            kind.items = items.map(|items| items.len());
        }
        Ok(model)
    }

    /// The builder's `panels` region: a line for each panel the project
    /// has, the ones kept as arrangements with what they show, the others
    /// with what the workspace says of them.
    fn panel_lines(&self) -> String {
        let kept = self.arrangements();
        let views = self.store.load_workspace().map(|workspace| workspace.views);
        let others: Vec<String> = views
            .unwrap_or_default()
            .into_iter()
            .filter(|view| !kept.iter().any(|kept| kept.id == view.id))
            .map(|view| {
                let about = match view.description.trim().trim_end_matches('.') {
                    "" => String::new(),
                    about => format!(" {about}."),
                };
                format!(
                    "{}: {}.{about} Not written as an arrangement.",
                    view.id, view.title
                )
            })
            .collect();
        match (kept.is_empty(), others.is_empty()) {
            (_, true) => panels_text(&kept),
            (true, false) => others.join("\n"),
            (false, false) => format!("{}\n{}", panels_text(&kept), others.join("\n")),
        }
    }

    /// What the builder is given for `build`, each a region by name, in
    /// the order they are sent: the project, its kinds, its agents and
    /// commands, its panels, the arrangement being changed, the request,
    /// and, for a second try (`again`: the answer that didn't fit and what
    /// was wrong with it), the problems. A region with nothing is empty,
    /// and is not sent.
    pub(crate) fn builder_context(
        &self,
        build: &PanelBuild,
        again: Option<(&str, &str)>,
    ) -> Result<Vec<(String, String)>, String> {
        let model = self.counted_model()?;
        let kept = self.arrangements();
        let changed = build.panel.as_deref();
        let written = changed.and_then(|panel| kept.iter().find(|kept| kept.id == panel));
        let mut request = build.request.clone();
        if let (Some(panel), None) = (changed, written) {
            request.push_str(&format!(
                "\n\nThis replaces the panel \"{panel}\", which was not written as an \
                 arrangement (`panels` says what it is). Arrange it anew."
            ));
        }
        let (current, problems) = match again {
            Some((answer, problems)) => (answer.to_owned(), problems.to_owned()),
            None => (written.map(current_text).unwrap_or_default(), String::new()),
        };
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        let given = [
            ("project", project),
            (KINDS, kinds_text(&model)),
            (AGENTS, agents_text(&model)),
            (PANELS, self.panel_lines()),
            (CURRENT, current),
            (REQUEST, request),
            (PROBLEMS, problems),
        ];
        Ok(given
            .into_iter()
            .map(|(name, text)| (name.to_owned(), text))
            .collect())
    }

    /// Start the builder's task for `build` with `context`.
    fn launch_build(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        build: PanelBuild,
        context: Vec<(String, String)>,
    ) -> Result<TaskId, String> {
        let definition = self.catalog.panel_builder.clone();
        let task = build.request.clone();
        let args = crate::setup_flow::setup_args(&definition.id, &build.title(), task);
        self.launch_task(Launch {
            args,
            definition,
            conversation: id.clone(),
            caller: Some(Caller {
                conversation: id.clone(),
                call: call.to_owned(),
                after: After::PanelBuild(Box::new(build)),
            }),
            scout: None,
            context,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
    }

    /// The builder's task `record` ended, for `build`: keep the panel it
    /// arranged, send an arrangement that doesn't fit back once, or tell
    /// the asker what kept the panel from being made.
    pub(crate) fn panel_built(
        self: &Arc<Self>,
        caller: &Caller,
        build: &PanelBuild,
        (record, stopped): (&TaskRecord, bool),
    ) {
        let answer = record
            .result
            .as_ref()
            .filter(|_| record.status == TaskStatus::Succeeded)
            .map(|result| result.summary.trim().to_owned());
        let Some(answer) = answer else {
            let why = match stopped {
                true => "the panel builder was stopped before it answered.".to_owned(),
                false => format!(
                    "the panel builder's run did not finish ({}).",
                    crate::context::status_label(&record.status)
                ),
            };
            return self.build_failed(caller, build, &why);
        };
        match self.keep_built(build, &answer) {
            Built::Kept(arrangement, had) => self.build_done(caller, build, &arrangement, had),
            Built::Failed(why) => self.build_failed(caller, build, &why),
            Built::Unfit(_, problems) if build.second => {
                let why = format!(
                    "its arrangement still doesn't fit the project after two tries:\n{problems}"
                );
                self.build_failed(caller, build, &why);
            }
            Built::Unfit(answer, problems) => {
                let again = PanelBuild {
                    second: true,
                    ..build.clone()
                };
                let started = self
                    .builder_context(&again, Some((&answer, &problems)))
                    .and_then(|context| {
                        self.launch_build(&caller.conversation, &caller.call, again, context)
                    });
                if let Err(why) = started {
                    let why = format!(
                        "its arrangement doesn't fit the project:\n{problems}\nand the panel \
                         builder couldn't be started again: {why}"
                    );
                    self.build_failed(caller, build, &why);
                }
            }
        }
    }

    /// Read the builder's `answer` as an arrangement, give it the id it
    /// must have, compile it against the project and keep it.
    fn keep_built(&self, build: &PanelBuild, answer: &str) -> Built {
        let mut arrangement: Arrangement = match serde_json::from_str(answer) {
            Ok(arrangement) => arrangement,
            Err(error) => {
                let problem = format!("- The answer doesn't read as an arrangement: {error}");
                return Built::Unfit(answer.to_owned(), problem);
            }
        };
        // A changed panel keeps its id whatever the answer says, and a
        // new one never takes a panel's place: it has the id it was
        // promised, else the answer's, or the nearest one free.
        arrangement.id = match (&build.panel, &build.named) {
            (Some(panel), _) => panel.clone(),
            (None, Some(named)) => self.free_id(named),
            (None, None) => self.free_id(&arrangement.id),
        };
        let model = match self.arrange_model() {
            Ok(model) => model,
            Err(why) => return Built::Failed(why),
        };
        if let Err(problems) = arrange::compile(&arrangement, &model) {
            return Built::Unfit(current_text(&arrangement), problems_text(&problems));
        }
        let had = self.has_panel(&arrangement.id);
        let summary = match build.summary.as_str() {
            "" => BY_BUILDER,
            summary => summary,
        };
        match self.save_arrangement(&arrangement, ChangedBy::Agent, summary) {
            Ok(()) => Built::Kept(Box::new(arrangement), had),
            Err(why) => Built::Failed(why),
        }
    }

    /// `id`, or `id-2`, `id-3` and so on: the first no panel has.
    fn free_id(&self, id: &str) -> String {
        if !self.has_panel(id) {
            return id.to_owned();
        }
        let base: String = id.chars().take(TITLE_CHARS).collect();
        let mut tries = (2..).map(|n| format!("{base}-{n}"));
        let free = tries.find(|id| !self.has_panel(id));
        free.unwrap_or_default()
    }

    /// The build made or changed the panel `arrangement`: tell its asker.
    fn build_done(
        self: &Arc<Self>,
        caller: &Caller,
        build: &PanelBuild,
        arrangement: &Arrangement,
        had: bool,
    ) {
        let (id, title) = (&arrangement.id, &arrangement.title);
        self.post_panel_made(&caller.conversation, arrangement, had);
        let about = arrangement.description.as_deref().unwrap_or_default();
        let said = match had {
            true => format!(
                "Changed the panel \"{id}\", \"{title}\". {about}\nThe version before is kept, \
                 so restore_panel puts it back."
            ),
            false => format!("Made the panel \"{id}\", \"{title}\". {about}"),
        };
        match build.asker {
            Asker::Call => {
                let said = said.trim().to_owned();
                self.complete(&caller.conversation, &caller.call, said, false);
            }
            Asker::User => {
                let panel = id.clone();
                self.emit(Event::Panel(PanelEvent::Built { panel }));
            }
        }
    }

    /// The build made nothing, for `why`: tell its asker all of it, and
    /// that the panel is as it was. The Project Agent hears it as its
    /// call's result; a person reads it where they asked.
    fn build_failed(self: &Arc<Self>, caller: &Caller, build: &PanelBuild, why: &str) {
        let left = build.left();
        if build.asker == Asker::Call {
            let said = format!("The panel couldn't be arranged: {why}\n{left}");
            return self.complete(&caller.conversation, &caller.call, said, true);
        }
        let text = format!(
            "The panel you asked for (\"{}\") couldn't be arranged: {why}\n{left}",
            build.request
        );
        let id = &caller.conversation;
        let mut state = self.state();
        let conversation = crate::turn::conversation(&mut state, id);
        let notice = MessageContent::Notice {
            text,
            tone: NoticeTone::Warning,
        };
        self.post(id, conversation, Role::System, notice);
    }
}

#[cfg(test)]
mod tests;
