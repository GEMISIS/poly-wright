//! The model as a panel spec's check sees it, with the agents its buttons
//! may start: the built-in ones and the project's own. A `ctl.invoke` that
//! names an agent there is none of is refused when the spec is checked,
//! not when the user presses it.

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
}

impl<'a> KnownAgents<'a> {
    /// `model` with `agents`.
    pub(crate) fn new(model: &'a dyn ModelInfo, agents: Vec<String>) -> Self {
        Self { model, agents }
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
        self.model.item_kind(key)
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
        self.model.item_part_mime(key, slot)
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
    let own = FsStateStore::new(project)
        .load_specialists()
        .unwrap_or_default();
    with_builtin(own.into_iter().map(|agent| agent.id))
}

/// The built-in agents' ids, then `own`.
fn with_builtin(own: impl Iterator<Item = String>) -> Vec<String> {
    let mut ids: Vec<String> = polywright_agents::catalog()
        .specialists
        .into_iter()
        .map(|agent| agent.id)
        .collect();
    ids.extend(own);
    ids
}

impl Service {
    /// Every agent a panel's button may start: the built-in ones and the
    /// project's own.
    pub(crate) fn button_agents(&self) -> Vec<String> {
        with_builtin(self.project_specialists().into_iter().map(|agent| agent.id))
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
}
