//! The service's side of the smoke test: the project as a smoke run's
//! world, and a built panel refused when it doesn't work.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pipeui_core::host::AssetReader;
use polywright_core::panel::PanelFile;
use polywright_core::pipe_status::AgentState;
use polywright_core::store::ItemStore;

use super::{ReadFile, Smoke, World, refusal, smoke_document};
use crate::service::Service;

/// Reads a project file from `work` (a task's workspace) when it has it,
/// else from the project at `root`.
pub(crate) fn reader(work: Option<PathBuf>, root: PathBuf) -> ReadFile {
    Arc::new(move |path: &str| {
        let from = |dir: &Path| std::fs::read(dir.join(path)).ok();
        let read = work.as_deref().and_then(from).or_else(|| from(&root));
        read.map(Arc::from)
    })
}

impl Service {
    /// The project's agents and how each stands: its own and the built-in
    /// ones ready, those the accepted proposal is designing being set up,
    /// those whose design failed failed.
    pub(crate) fn known_agents(&self) -> BTreeMap<String, AgentState> {
        let mut agents: BTreeMap<String, AgentState> = BTreeMap::new();
        {
            let state = self.state();
            for agent in state.failed_agents.keys() {
                agents.insert(agent.clone(), AgentState::Failed);
            }
            for agent in state.starting_agents.keys() {
                agents.insert(agent.clone(), AgentState::BeingSetUp);
            }
        }
        let ready = self
            .catalog
            .specialists
            .iter()
            .map(|known| known.id.clone())
            .chain(self.project_specialists().into_iter().map(|known| known.id));
        for agent in ready {
            agents.insert(agent, AgentState::Ready);
        }
        agents
    }

    /// The project as a smoke run's world: its kinds, its items (samples
    /// for a kind with none), its agents, and its files, read from `work`
    /// first when it is a task's workspace.
    pub(crate) fn smoke_world(&self, work: Option<&Path>) -> World {
        let kinds = self.kinds().map(|(kinds, _)| kinds).unwrap_or_default();
        let root = self.project.root.clone();
        let read = reader(work.map(Path::to_path_buf), root.clone());
        let store: &dyn ItemStore = self.store.as_ref();
        let dirs: Vec<&Path> = work.into_iter().chain([root.as_path()]).collect();
        World::of_project(store, &root, &kinds, Some(self.known_agents()), read).with_docs(&dirs)
    }

    /// Use `panel`, built in the workspace at `work`, its assets read
    /// through `assets`: what it showed, or its id and why it is refused
    /// when it doesn't work.
    pub(crate) fn smoke_fit(
        &self,
        panel: &PanelFile,
        assets: &dyn AssetReader,
        work: &Path,
    ) -> Result<Smoke, (String, String)> {
        let world = self.smoke_world(Some(work));
        let runner = Arc::clone(&self.pipeui.transforms);
        let smoke = smoke_document(&panel.doc, assets, runner.as_ref(), &world);
        match smoke.report.is_ok() {
            true => Ok(smoke),
            false => Err((panel.id.clone(), refusal(&smoke.report))),
        }
    }
}
