//! The model as a panel spec's check sees it, with the agents its buttons
//! may start: the built-in ones and the project's own. A `ctl.invoke` that
//! names an agent there is none of is refused when the spec is checked,
//! not when the user presses it. For a panel designer's run, a document it
//! wrote under `docs/` in its copy of the project is a file of the
//! project too ([`KnownAgents::with_docs`]): it lands with the panel that
//! binds it.

use std::path::Path;

use panel_spec::model::{KindInfo, ModelInfo};
use polywright_core::store::{FsStateStore, StateStore};

use crate::service::Service;

/// `model`, knowing `agents`.
pub(crate) struct KnownAgents<'a> {
    /// The model asked everything else.
    model: &'a dyn ModelInfo,
    /// Every agent a button may start, by id.
    agents: Vec<String>,
    /// A run's copy of the project and the model read from it, asked about
    /// the documents under `docs/` the copy has
    /// ([`crate::run_docs::run_doc`]).
    docs: Option<(&'a Path, &'a dyn ModelInfo)>,
}

impl<'a> KnownAgents<'a> {
    /// `model` with `agents`.
    pub(crate) fn new(model: &'a dyn ModelInfo, agents: Vec<String>) -> Self {
        Self {
            model,
            agents,
            docs: None,
        }
    }

    /// With the documents under `docs/` in the run's copy at `copy`, as
    /// `docs` (the model read from the copy) has them.
    pub(crate) fn with_docs(mut self, copy: &'a Path, docs: &'a dyn ModelInfo) -> Self {
        self.docs = Some((copy, docs));
        self
    }

    /// The model to ask about the item `key`: the copy's, for a document
    /// the copy has, else the project's.
    fn about(&self, key: &str) -> &'a dyn ModelInfo {
        match self.docs {
            Some((copy, docs)) if crate::run_docs::run_doc(copy, key) => docs,
            _ => self.model,
        }
    }
}

impl ModelInfo for KnownAgents<'_> {
    fn kind(&self, id: &str) -> Option<KindInfo> {
        self.model.kind(id)
    }

    fn kind_ids(&self) -> Vec<String> {
        self.model.kind_ids()
    }

    fn item_kind(&self, key: &str) -> Option<String> {
        self.about(key).item_kind(key)
    }

    fn item_keys(&self) -> Vec<String> {
        self.model.item_keys()
    }

    fn panels(&self) -> Vec<(String, String)> {
        self.model.panels()
    }

    fn agents(&self) -> Option<Vec<String>> {
        Some(self.agents.clone())
    }

    fn item_part_mime(&self, key: &str, slot: &str) -> Option<String> {
        self.about(key).item_part_mime(key, slot)
    }

    fn agent_kinds(&self, id: &str) -> Option<panel_spec::AgentKinds> {
        self.model.agent_kinds(id)
    }

    fn file_part(&self, path: &str) -> Option<(String, String)> {
        self.model.file_part(path)
    }
}

/// The built-in agents' ids and those of the project's own agents in
/// `project`'s state (none when it can't be read).
pub(crate) fn agents_at(project: &Path) -> Vec<String> {
    let store = FsStateStore::new(project);
    let own = store.load_specialists().unwrap_or_default();
    let hooked = store.load_hookups().unwrap_or_default();
    let hooked = hooked.into_iter().map(|agent| agent.id);
    with_builtin(own.into_iter().map(|agent| agent.id).chain(hooked))
}

/// The built-in agents' ids, then `own`. A built-in whose models are picked
/// for each task (the media editor, which needs a file a button can't
/// name) is none a button may start.
fn with_builtin(own: impl Iterator<Item = String>) -> Vec<String> {
    let mut ids: Vec<String> = polywright_agents::catalog()
        .specialists
        .into_iter()
        .filter(|agent| !agent.models_per_task())
        .map(|agent| agent.id)
        .collect();
    ids.extend(own);
    ids
}

impl Service {
    /// Every agent a panel's button may start: the built-in ones and the
    /// project's own.
    pub(crate) fn button_agents(&self) -> Vec<String> {
        let own = self.project_specialists().into_iter();
        let hooked = self.hooked_agents().into_iter().map(|agent| agent.id);
        with_builtin(own.map(|agent| agent.id).chain(hooked))
    }
}

#[cfg(test)]
mod tests {
    use panel_spec::shape::Shape;

    use super::*;

    /// A model with one sprite kind, one frog, one panel, and no agents.
    struct Frog;

    impl ModelInfo for Frog {
        fn kind(&self, id: &str) -> Option<KindInfo> {
            (id == "sprite").then(|| KindInfo::new(Shape::any_record()))
        }
        fn kind_ids(&self) -> Vec<String> {
            vec!["sprite".to_owned()]
        }
        fn item_kind(&self, key: &str) -> Option<String> {
            (key == "sprite/frog").then(|| "sprite".to_owned())
        }
        fn item_keys(&self) -> Vec<String> {
            vec!["sprite/frog".to_owned()]
        }
        fn panels(&self) -> Vec<(String, String)> {
            vec![("p".to_owned(), "P".to_owned())]
        }
        fn item_part_mime(&self, key: &str, _slot: &str) -> Option<String> {
            (key == "sprite/frog").then(|| "image/png".to_owned())
        }
        fn agent_kinds(&self, id: &str) -> Option<panel_spec::AgentKinds> {
            (id == "artist").then(panel_spec::AgentKinds::default)
        }
        fn file_part(&self, path: &str) -> Option<(String, String)> {
            (path == "art/frog.png").then(|| ("sprite/frog".to_owned(), "sheet".to_owned()))
        }
    }

    #[test]
    fn it_answers_as_its_model_and_knows_the_agents() {
        assert!(Frog.kind("tile").is_none() && Frog.item_kind("x/y").is_none());
        let known = KnownAgents::new(&Frog, vec!["artist".to_owned()]);
        assert!(known.kind("sprite").is_some());
        assert_eq!(known.kind_ids(), ["sprite"]);
        assert_eq!(known.item_kind("sprite/frog").as_deref(), Some("sprite"));
        assert_eq!(known.item_keys(), ["sprite/frog"]);
        assert_eq!(known.panels(), [("p".to_owned(), "P".to_owned())]);
        assert_eq!(known.agents().unwrap(), ["artist"]);
        assert_eq!(
            known.item_part_mime("sprite/frog", "sheet").as_deref(),
            Some("image/png")
        );
        assert!(known.agent_kinds("artist").is_some());
        assert_eq!(
            known.file_part("art/frog.png"),
            Some(("sprite/frog".to_owned(), "sheet".to_owned()))
        );
        assert!(Frog.item_part_mime("x/y", "s").is_none() && Frog.agent_kinds("x").is_none());
    }

    #[test]
    fn a_project_without_state_has_only_the_built_in_agents() {
        let dir = tempfile::tempdir().unwrap();
        let ids = agents_at(dir.path());
        assert!(ids.iter().any(|id| id == "coder"), "{ids:?}");
        assert_eq!(ids, with_builtin(std::iter::empty()));
    }

    #[test]
    fn a_hooked_up_agent_saved_in_the_project_is_one_a_button_may_start() {
        let dir = tempfile::tempdir().unwrap();
        let kind = polywright_core::kind::KindId::new("shot").unwrap();
        let hookup = polywright_core::hookup::Hookup::new(
            "frame-artist",
            "Frame artist",
            "polywright-make-image",
            kind,
        );
        let agents = dir.path().join(".polywright/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(agents.join("frame-artist.toml"), hookup.to_toml()).unwrap();
        let ids = agents_at(dir.path());
        assert_eq!(ids.last().map(String::as_str), Some("frame-artist"));
    }

    #[test]
    fn a_document_in_the_run_s_copy_is_a_file_of_the_project() {
        let copy = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(copy.path().join("docs")).unwrap();
        std::fs::write(copy.path().join("docs/map.md"), "# Map\n").unwrap();
        std::fs::write(copy.path().join("notes.md"), "# Notes\n").unwrap();
        let docs = crate::context_mcp::core_view(copy.path());
        let known = KnownAgents::new(&Frog, Vec::new()).with_docs(copy.path(), &docs);
        assert_eq!(known.item_kind("file/docs/map.md").as_deref(), Some("file"));
        assert!(
            known
                .item_part_mime("file/docs/map.md", "content")
                .is_some()
        );
        // Anything else is the project's to answer.
        assert_eq!(known.item_kind("sprite/frog").as_deref(), Some("sprite"));
        for key in [
            "file/docs/other.md",
            "file/notes.md",
            "docs/map.md",
            "file/docs/../notes.md",
        ] {
            assert!(!crate::run_docs::run_doc(copy.path(), key), "{key}");
            assert_eq!(known.item_kind(key), None, "{key}");
        }
    }
}
