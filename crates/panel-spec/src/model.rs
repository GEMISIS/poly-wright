//! What validation needs to know about the model, without owning it.
//!
//! [`ModelInfo`] is the one question-answering seam between a spec and the
//! store: which kinds exist and what they look like ([`KindInfo`]), which
//! items exist, and which panels already exist. The host implements it
//! over its registry (PolyWright's `polywright-context`); the
//! `test-support` feature has an in-memory `MemoryModel`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::shape::Shape;
use crate::slice::MutationKind;
use crate::suggest;

/// What edits a kind's items accept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditPolicy {
    /// Made by people and agents: every edit.
    #[default]
    Authored,
    /// Computed by a transform: no edits to fields or assets.
    Derived,
    /// Points at something outside the project: no edits to fields or
    /// assets.
    Referenced,
    /// Read-only: annotations only.
    Locked,
}

impl EditPolicy {
    /// Whether a mutation of `kind` is permitted on an item under this
    /// policy.
    pub fn permits(self, kind: MutationKind) -> bool {
        match self {
            EditPolicy::Authored => true,
            EditPolicy::Derived | EditPolicy::Referenced => !kind.edits_authored(),
            EditPolicy::Locked => kind == MutationKind::Annotate,
        }
    }

    /// The policy's name, as written.
    pub fn name(self) -> &'static str {
        match self {
            EditPolicy::Authored => "authored",
            EditPolicy::Derived => "derived",
            EditPolicy::Referenced => "referenced",
            EditPolicy::Locked => "locked",
        }
    }
}

/// One link (ref slot) of a kind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkInfo {
    /// The kind it points at, when it names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// An item a link's picker knows of: what it is, what it is called, and
/// whether the link takes it (its `where`, [`crate::schema::WHERE_MARK`]).
/// Why it doesn't is asked for by key, for a held item only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    /// The item, as `kind/id`.
    pub key: String,
    /// What it is called.
    pub label: String,
    /// Whether the link takes it. A picker offers only the ones it takes,
    /// and flags a held one it doesn't.
    pub takes: bool,
}

/// What a kind looks like, for validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KindInfo {
    /// Its record shape: field name → shape.
    pub record: Shape,
    /// Asset slot → the mime pattern its files have (`image/*`).
    #[serde(default)]
    pub parts: BTreeMap<String, String>,
    /// Link name → what it points at.
    #[serde(default)]
    pub links: BTreeMap<String, LinkInfo>,
    /// What edits its items accept.
    #[serde(default)]
    pub policy: EditPolicy,
}

/// What an agent reads and makes, by kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentKinds {
    /// The kinds it consumes.
    pub consumes: Vec<String>,
    /// The kinds it produces.
    pub produces: Vec<String>,
}

impl AgentKinds {
    /// Whether it reads or makes items of `kind`.
    pub fn handles(&self, kind: &str) -> bool {
        self.consumes
            .iter()
            .chain(&self.produces)
            .any(|own| own == kind)
    }
}

impl KindInfo {
    /// An authored kind with this record shape and no parts or links.
    pub fn new(record: Shape) -> Self {
        Self {
            record,
            parts: BTreeMap::new(),
            links: BTreeMap::new(),
            policy: EditPolicy::Authored,
        }
    }

    /// With asset slot `slot` of files matching `mime`.
    pub fn part(mut self, slot: &str, mime: &str) -> Self {
        self.parts.insert(slot.to_owned(), mime.to_owned());
        self
    }

    /// With link `name` to `target` (any kind when `None`).
    pub fn link(mut self, name: &str, target: Option<&str>) -> Self {
        self.links.insert(
            name.to_owned(),
            LinkInfo {
                target: target.map(str::to_owned),
            },
        );
        self
    }

    /// Under `policy`.
    pub fn policy(mut self, policy: EditPolicy) -> Self {
        self.policy = policy;
        self
    }
}

/// The questions a validator asks about the model.
pub trait ModelInfo {
    /// The kind `id`, when it exists.
    fn kind(&self, id: &str) -> Option<KindInfo>;

    /// Every kind id, for suggestions.
    fn kind_ids(&self) -> Vec<String>;

    /// The kind of the item `key`, when the item exists.
    fn item_kind(&self, key: &str) -> Option<String>;

    /// Every item key (or as many as are cheap to list), for suggestions.
    fn item_keys(&self) -> Vec<String>;

    /// Existing panels as `(id, title)`, for spotting duplicates.
    fn panels(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// The agents a panel's buttons may start, by id, or `None` when the
    /// model doesn't know them (the buttons' agents go unchecked then).
    fn agents(&self) -> Option<Vec<String>> {
        None
    }

    /// Whether the item `key` exists.
    fn item_exists(&self, key: &str) -> bool {
        self.item_kind(key).is_some()
    }

    /// The type of the file in `slot` of the item `key` as it is now (a
    /// project file's `text/plain`), when the model knows it: a binding to
    /// that one file is checked against it, not against all its slot
    /// accepts.
    fn item_part_mime(&self, _key: &str, _slot: &str) -> Option<String> {
        None
    }

    /// What the agent `id` reads and makes: the kinds it consumes and
    /// those it produces, or `None` when the model doesn't know it.
    fn agent_kinds(&self, _id: &str) -> Option<AgentKinds> {
        None
    }

    /// The item part that holds the project file `path` (relative to the
    /// project), as the item's key and the part's slot, when an item's part
    /// does: a sprite sheet a character item owns, say.
    fn file_part(&self, _path: &str) -> Option<(String, String)> {
        None
    }

    /// Kind ids near `id`, nearest first.
    fn near_kinds(&self, id: &str) -> Vec<String> {
        suggest::near_owned(id, &self.kind_ids())
    }

    /// Item keys near `key`, nearest first.
    fn near_items(&self, key: &str) -> Vec<String> {
        suggest::near_owned(key, &self.item_keys())
    }
}

/// An in-memory [`ModelInfo`] for tests.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, Default)]
pub struct MemoryModel {
    /// Kind id → its info.
    pub kinds: BTreeMap<String, KindInfo>,
    /// Item key → its kind.
    pub items: BTreeMap<String, String>,
    /// Existing panels: id → title.
    pub panels: BTreeMap<String, String>,
    /// The agents, once any is added.
    pub agents: Option<Vec<String>>,
    /// Each item's file type, by item key and slot.
    pub item_parts: BTreeMap<(String, String), String>,
    /// What each agent reads and makes, by its id.
    pub agent_kinds: BTreeMap<String, AgentKinds>,
    /// The item part each project file is, by its path.
    pub file_parts: BTreeMap<String, (String, String)>,
}

#[cfg(any(test, feature = "test-support"))]
impl MemoryModel {
    /// An empty model.
    pub fn new() -> Self {
        Self::default()
    }

    /// With kind `id`.
    pub fn with_kind(mut self, id: &str, info: KindInfo) -> Self {
        self.kinds.insert(id.to_owned(), info);
        self
    }

    /// With item `key` (`kind/id`) of the kind before the slash.
    pub fn with_item(mut self, key: &str) -> Self {
        let kind = key.split_once('/').map_or(key, |(kind, _)| kind);
        self.items.insert(key.to_owned(), kind.to_owned());
        self
    }

    /// With an existing panel.
    pub fn with_panel(mut self, id: &str, title: &str) -> Self {
        self.panels.insert(id.to_owned(), title.to_owned());
        self
    }

    /// With the agent `id`: the model then knows its agents.
    pub fn with_agent(mut self, id: &str) -> Self {
        self.agents.get_or_insert_with(Vec::new).push(id.to_owned());
        self
    }

    /// With the agent `id`, which consumes and produces `kinds`.
    pub fn with_agent_kinds(mut self, id: &str, kinds: AgentKinds) -> Self {
        self.agent_kinds.insert(id.to_owned(), kinds);
        self.with_agent(id)
    }

    /// With the file in `slot` of the item `key` of type `mime`.
    pub fn with_item_part(mut self, key: &str, slot: &str, mime: &str) -> Self {
        self.item_parts
            .insert((key.to_owned(), slot.to_owned()), mime.to_owned());
        self
    }

    /// With the project file `path` held in `slot` of the item `key`.
    pub fn with_file_part(mut self, path: &str, key: &str, slot: &str) -> Self {
        self.file_parts
            .insert(path.to_owned(), (key.to_owned(), slot.to_owned()));
        self
    }
}

#[cfg(any(test, feature = "test-support"))]
impl ModelInfo for MemoryModel {
    fn kind(&self, id: &str) -> Option<KindInfo> {
        self.kinds.get(id).cloned()
    }

    fn kind_ids(&self) -> Vec<String> {
        self.kinds.keys().cloned().collect()
    }

    fn item_kind(&self, key: &str) -> Option<String> {
        self.items.get(key).cloned()
    }

    fn item_keys(&self) -> Vec<String> {
        self.items.keys().cloned().collect()
    }

    fn panels(&self) -> Vec<(String, String)> {
        self.panels
            .iter()
            .map(|(id, title)| (id.clone(), title.clone()))
            .collect()
    }

    fn agents(&self) -> Option<Vec<String>> {
        self.agents.clone()
    }

    fn item_part_mime(&self, key: &str, slot: &str) -> Option<String> {
        self.item_parts
            .get(&(key.to_owned(), slot.to_owned()))
            .cloned()
    }

    fn agent_kinds(&self, id: &str) -> Option<AgentKinds> {
        self.agent_kinds.get(id).cloned()
    }

    fn file_part(&self, path: &str) -> Option<(String, String)> {
        self.file_parts.get(path).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model that only answers the required questions.
    struct Bare;

    impl ModelInfo for Bare {
        fn kind(&self, _: &str) -> Option<KindInfo> {
            None
        }
        fn kind_ids(&self) -> Vec<String> {
            vec!["sprite".into()]
        }
        fn item_kind(&self, _: &str) -> Option<String> {
            None
        }
        fn item_keys(&self) -> Vec<String> {
            vec!["sprite/hero".into()]
        }
    }

    #[test]
    fn policies_permit_what_they_say() {
        assert!(EditPolicy::Authored.permits(MutationKind::SetField));
        assert!(!EditPolicy::Derived.permits(MutationKind::SetField));
        assert!(EditPolicy::Referenced.permits(MutationKind::AddLink));
        assert!(!EditPolicy::Locked.permits(MutationKind::AddLink));
        assert!(EditPolicy::Locked.permits(MutationKind::Annotate));
        let names: Vec<&str> = [
            EditPolicy::Authored,
            EditPolicy::Derived,
            EditPolicy::Referenced,
            EditPolicy::Locked,
        ]
        .map(EditPolicy::name)
        .to_vec();
        assert_eq!(names, ["authored", "derived", "referenced", "locked"]);
    }

    #[test]
    fn provided_methods_and_the_memory_model() {
        assert_eq!(Bare.panels(), vec![]);
        assert_eq!(Bare.agents(), None);
        assert_eq!(Bare.item_part_mime("sprite/hero", "sheet"), None);
        assert_eq!(Bare.agent_kinds("painter"), None);
        assert_eq!(Bare.file_part("art/hero.png"), None);
        assert!(!Bare.item_exists("sprite/hero"));
        assert_eq!(Bare.near_kinds("sprit"), vec!["sprite"]);
        assert_eq!(Bare.near_items("sprite/hro"), vec!["sprite/hero"]);
        assert_eq!(Bare.kind("x"), None);
        assert_eq!(Bare.item_kind("x"), None);

        let model = MemoryModel::new()
            .with_kind(
                "sprite",
                KindInfo::new(Shape::any_record())
                    .part("sheet", "image/*")
                    .link("frames", Some("frame"))
                    .policy(EditPolicy::Derived),
            )
            .with_item("sprite/hero")
            .with_item("loose")
            .with_panel("p", "P")
            .with_file_part("art/hero.png", "sprite/hero", "sheet");
        assert_eq!(
            model.file_part("art/hero.png"),
            Some(("sprite/hero".to_owned(), "sheet".to_owned()))
        );
        let sprite = model.kind("sprite").unwrap();
        assert_eq!(sprite.parts["sheet"], "image/*");
        assert_eq!(sprite.links["frames"].target.as_deref(), Some("frame"));
        assert_eq!(sprite.policy, EditPolicy::Derived);
        assert_eq!(model.kind_ids(), vec!["sprite"]);
        assert_eq!(model.item_kind("sprite/hero").as_deref(), Some("sprite"));
        assert_eq!(model.item_kind("loose").as_deref(), Some("loose"));
        assert!(model.item_exists("sprite/hero"));
        assert_eq!(model.item_keys(), vec!["loose", "sprite/hero"]);
        assert_eq!(model.panels(), vec![("p".to_owned(), "P".to_owned())]);
        assert_eq!(model.agents(), None);
        let model = model.with_agent("artist").with_agent("coder");
        assert_eq!(model.agents().unwrap(), ["artist", "coder"]);
    }
}
