//! Scripts several scenes share: answering the app's first requests the way
//! the real project service does.

use polywright_core::conversation::{ConversationKind, Message};
use polywright_core::decision::DecisionRecord;
use polywright_core::manifest::ProjectManifest;
use polywright_core::project_dir::Listing;
use polywright_core::setup::SetupReport;
use polywright_core::task::TaskRecord;
use polywright_core::worker::BrowseEvent;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Entry, EntryKind, Event, ProjectSummary};

use crate::fixtures::conv;
use crate::stage::{ROOT, Stage};

/// What the project service answers the first frame with.
pub struct Startup {
    pub report: SetupReport,
    pub messages: Vec<Message>,
    pub tasks: Vec<TaskRecord>,
    pub decisions: Vec<DecisionRecord>,
    pub workspace: WorkspaceManifest,
    pub config: Option<ProjectManifest>,
}

impl Default for Startup {
    fn default() -> Self {
        Self {
            report: crate::fixtures::ready_report(),
            messages: Vec::new(),
            tasks: Vec::new(),
            decisions: Vec::new(),
            workspace: WorkspaceManifest::default(),
            config: Some(crate::fixtures::config()),
        }
    }
}

fn entry(name: &str, kind: EntryKind) -> Entry {
    Entry {
        name: name.to_string(),
        kind,
    }
}

/// The project folder's top level.
pub fn summary() -> ProjectSummary {
    ProjectSummary {
        name: "Northstar".to_string(),
        root: ROOT.into(),
        polywright_dir: true,
        entries: vec![
            entry(".polywright", EntryKind::Dir),
            entry("src", EntryKind::Dir),
            entry("src-tauri", EntryKind::Dir),
            entry("package.json", EntryKind::File),
            entry("README.md", EntryKind::File),
            entry("tsconfig.json", EntryKind::File),
        ],
        truncated: false,
    }
}

/// Northstar's folder `dir` as the file browser lists it: folders first,
/// then files, by name ignoring case.
pub fn listed(dir: &str) -> Event {
    let (dirs, files): (&[&str], &[&str]) = match dir {
        "" => (
            &[".git", ".polywright", "node_modules", "src", "src-tauri"],
            &[
                ".gitignore",
                "package.json",
                "README.md",
                "tsconfig.json",
                "vite.config.ts",
            ],
        ),
        "src" => (
            &["components", "hooks", "styles"],
            &["App.tsx", "main.tsx", "types.ts"],
        ),
        "src/components" => (&[], &["PlanCard.tsx", "PlanList.tsx", "QuickAdd.tsx"]),
        "src/hooks" => (&[], &["usePlans.ts", "useSync.ts"]),
        _ => (&[], &[]),
    };
    let entries: Vec<Entry> = dirs
        .iter()
        .map(|name| entry(name, EntryKind::Dir))
        .chain(files.iter().map(|name| entry(name, EntryKind::File)))
        .collect();
    let total = entries.len();
    Event::Browse(BrowseEvent::Listed {
        dir: dir.to_owned(),
        listing: Ok(Listing { entries, total }),
    })
}

/// Answer every first-frame request with `startup`.
pub fn answer(stage: &mut Stage, startup: Startup) {
    stage.drain_commands();
    stage.emit(Event::SummaryLoaded(Ok(summary())));
    stage.emit(Event::Setup(startup.report));
    stage.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: startup.messages,
        kind: ConversationKind::ProjectAgent,
    });
    stage.emit(Event::ProjectConfig(startup.config));
    stage.emit(Event::Tasks(startup.tasks));
    stage.emit(Event::Decisions(startup.decisions));
    // The panels, checked against Northstar's model (or the scene's own).
    let views = startup.workspace.views.clone();
    stage.emit(Event::Workspace(startup.workspace));
    if !views.is_empty() {
        if stage.model().is_none() {
            stage.use_model(crate::studio::model());
        }
        super::kit::list(stage, &views);
    }
    stage.emit(listed(""));
    stage.settle();
    stage.drain_commands();
}
