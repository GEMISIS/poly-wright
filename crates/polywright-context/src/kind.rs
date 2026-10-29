//! Kinds: what a piece of a project *is*.
//!
//! A mime type says how a piece of data is formatted, and Leviath owns
//! those (`leviath_core::mime`). A kind says what the data means: a
//! character, a shot, a level, a panel. Each kind has:
//!
//! - **fields**: typed values, described by a JSON Schema in the subset
//!   panels check ([`panel_spec::schema`]);
//! - **parts**: named slots for files, each restricted by mime patterns
//!   (`frame` takes `image/*`), holding one file or many;
//! - **refs**: named links to items of other kinds (`characters` to
//!   `character`, many);
//! - a **layout**: where its files go in the project when one is made.
//!
//! Every project has the [core kinds](core_kinds), which ship in code and
//! describe what PolyWright itself keeps: files, panels, agents, tasks,
//! decisions, conversations. A project adds its own in
//! `.polywright/kinds/<id>.yaml`. A project kind may extend one core kind:
//! it inherits that kind's parts, refs and layout, and may narrow them (a
//! `level` extends `file`, taking only its own mime type in `content`).
//! [`KindCatalog`] puts the two together and checks the project's kinds
//! against the core ones and each other.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use leviath_core::mime::registry::{MimeRow, RegistryError};
use leviath_core::mime::{MimeRegistry, MimeType, parse_pattern};
use panel_spec::model::EditPolicy;
use panel_spec::path::{ProjectPath, is_node_id};
use panel_spec::schema::{self, FieldError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use animation::{AnimationSpec, AnimationState, AnimationStorage};

/// The core kind of any project file, in any format.
pub const FILE: &str = "file";
/// The core kind of a named group of other items.
pub const COLLECTION: &str = "collection";
/// The core kind of a panel in the project's workspace.
pub const PANEL: &str = "panel";
/// The core kind of an agent the project can dispatch.
pub const AGENT: &str = "agent";
/// The core kind of a piece of work handed to an agent.
pub const TASK: &str = "task";
/// The core kind of an entry in the decision ledger.
pub const DECISION: &str = "decision";
/// The core kind of a conversation with the Project Agent.
pub const CONVERSATION: &str = "conversation";
/// The core kind of something added to a conversation, before it is kept.
pub const ATTACHMENT: &str = "attachment";
/// The core kind of a command a panel can run.
pub const COMMAND: &str = "command";
/// The core kind of one run of a command.
pub const RUN: &str = "run";

/// Every core kind's id, in the order [`core_kinds`] lists them.
pub const CORE_KINDS: [&str; 10] = [
    FILE,
    COLLECTION,
    PANEL,
    AGENT,
    TASK,
    DECISION,
    CONVERSATION,
    ATTACHMENT,
    COMMAND,
    RUN,
];

/// The source name a project's own mime rows are layered under, as a
/// blueprint's are layered under `blueprint`.
pub const PROJECT_MIME_SOURCE: &str = "project";

/// The source name Leviath's own mime rows are layered under
/// ([`leviath_registry`]).
pub const LEVIATH_MIME_SOURCE: &str = "leviath";

/// The file pattern a [`Layout`] uses when it names none: the item's id,
/// the slot and the file's extension, such as `mira-sheet.png`.
pub const DEFAULT_LAYOUT_FILE: &str = "{id}-{slot}.{ext}";

/// A kind's id: 1-64 lowercase ASCII letters, digits, `-` and `_`,
/// starting with a letter, so it is safe as a folder name everywhere.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KindId(String);

impl KindId {
    /// `id`, when it can name a kind; the message says why not.
    pub fn new(id: &str) -> Result<Self, String> {
        if is_node_id(id) {
            Ok(Self(id.to_owned()))
        } else {
            Err(format!(
                "{id:?} can't name a kind: use 1-64 lowercase letters, digits, \"-\" and \"_\", \
                 starting with a letter"
            ))
        }
    }

    /// The id as written.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for KindId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Borrow<str> for KindId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for KindId {
    type Error = String;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::new(&id)
    }
}

impl From<KindId> for String {
    fn from(id: KindId) -> Self {
        id.0
    }
}

/// What a kind is: the definition a project kind's file holds, or a core
/// kind's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KindDef {
    /// Its id, which also names its file and its items' folder.
    pub id: KindId,
    /// The name people see, such as `Character`.
    pub name: String,
    /// What it is, in a sentence, shown to agents choosing what to make.
    #[serde(default)]
    pub description: String,
    /// The core kind it extends, if any: it inherits that kind's parts,
    /// refs and layout, and its items must fit that kind's fields too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<KindId>,
    /// Its fields, as a JSON Schema in the subset panel-spec checks. `None`
    /// puts no constraint on them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Value>,
    /// The named slots its files go in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartSlot>,
    /// The named links its items have to other items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<RefDef>,
    /// Where its items' files go when one is made; `None` leaves that to
    /// whoever makes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    /// The fields whose values together say which item it is: two items of
    /// the kind with the same values are the same thing, and the second is
    /// refused as a duplicate. Empty leaves it to names and fingerprints.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identity: Vec<String>,
    /// What edits its items take: authored items any, derived and
    /// referenced ones none to their fields or files, locked ones only
    /// notes.
    #[serde(default, skip_serializing_if = "is_authored")]
    pub policy: EditPolicy,
    /// Whether it is an agent's own working kind, which agents settle
    /// questions about (duplicates) without asking the user.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub internal: bool,
}

/// Whether `policy` is the default, which a kind's file leaves out.
fn is_authored(policy: &EditPolicy) -> bool {
    *policy == EditPolicy::Authored
}

/// One named slot for an item's files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartSlot {
    /// Its name, unique within the kind, such as `frame`.
    pub name: String,
    /// The mime patterns its files may have: exact (`image/png`), a family
    /// (`image/*`) or anything (`*/*`), matched as Leviath matches them.
    pub accepts: Vec<String>,
    /// Whether it holds any number of files rather than at most one.
    #[serde(default)]
    pub many: bool,
    /// What goes in it.
    #[serde(default)]
    pub description: String,
    /// What its media is for when a model makes it, such as `music` for a
    /// track's clip: the model must serve it, not only put out the type.
    /// `None` leaves it to the agent that makes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// What a picture in it must look like; `None` keeps pictures as they
    /// come.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageSpec>,
    /// The named animation states its picture has, such as idle and walk;
    /// `None` for a still picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<AnimationSpec>,
}

/// The largest side, in pixels, an [`ImageSpec`] asks for.
pub const MAX_IMAGE_SIDE: u32 = 4096;

/// What a picture kept in a slot must look like, such as a game sprite:
/// `image: { size: 64x64, alpha: true, pixel_art: true }`. A model
/// draws its own size on its own background, so what lands is cut out,
/// trimmed and scaled to this.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSpec {
    /// The size it is kept at, `<width>x<height>` in pixels, such as
    /// `64x64`. Left out keeps whatever size it is cut down to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// Whether its background is transparent, so the picture is cut out of
    /// the plain background it was drawn on.
    #[serde(default)]
    pub alpha: bool,
    /// Whether it is pixel art, so it is scaled with hard edges rather than
    /// smoothed.
    #[serde(default)]
    pub pixel_art: bool,
}

impl ImageSpec {
    /// The width and height `size` names; `None` when it names none.
    #[must_use]
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        let (width, height) = self.size.as_deref()?.split_once(['x', 'X'])?;
        let side = |text: &str| {
            text.trim()
                .parse::<u32>()
                .ok()
                .filter(|side| (1..=MAX_IMAGE_SIDE).contains(side))
        };
        Some((side(width)?, side(height)?))
    }

    /// `Err` saying what is wrong with `size`, when one is given and is
    /// not `<width>x<height>`.
    fn check(&self, slot: &str) -> Result<(), String> {
        match (&self.size, self.dimensions()) {
            (Some(size), None) => Err(format!(
                "its part {slot:?} has the image size {size:?}: write it as <width>x<height> \
                 in pixels, such as \"64x64\", each side 1 to {MAX_IMAGE_SIDE}"
            )),
            _ => Ok(()),
        }
    }

    /// The spec in words, such as "64x64 pixels, pixel art, transparent
    /// background".
    #[must_use]
    pub fn describe(&self) -> String {
        let mut words = Vec::new();
        if let Some(size) = &self.size {
            words.push(format!("{size} pixels"));
        }
        if self.pixel_art {
            words.push("pixel art".to_string());
        }
        if self.alpha {
            words.push("transparent background".to_string());
        }
        words.join(", ")
    }
}

/// One named link from an item to other items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefDef {
    /// Its name, unique within the kind, such as `characters`.
    pub name: String,
    /// The kind it links to; an item of a kind that extends it fits too.
    /// `None` links to items of any kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<KindId>,
    /// Whether it links to any number of items rather than at most one.
    #[serde(default)]
    pub many: bool,
    /// What it links to.
    #[serde(default)]
    pub description: String,
}

/// Where a kind's files go in the project: a folder, and a file name
/// pattern within it, for the items PolyWright makes.
///
/// A layout may also adopt items already on disk, as they are (see
/// [`adopt`]): `discover` is a glob, relative to the project root, whose
/// every match is one item, and `parts` says which of the item's files
/// fill each slot, as globs relative to the item's folder. The item store
/// reads such items in place; new ones still go where `folder` and `file`
/// say.
///
/// ```yaml
/// layout:
///   folder: crates
///   file: "{id}/{slot}.{ext}"
///   discover: crates/*/Cargo.toml
///   parts: { manifest: Cargo.toml, source: "src/**/*.rs" }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    /// The folder, relative to the project root, such as `art/characters`.
    pub folder: String,
    /// The file name within it, which may reach into subfolders. `{id}` is
    /// the item's id and must appear; `{slot}` is the part's slot, `{n}` its
    /// place in a slot that holds many (from 1), and `{ext}` the file's
    /// extension. [`DEFAULT_LAYOUT_FILE`] when none is given.
    #[serde(default = "default_layout_file")]
    pub file: String,
    /// The glob whose every match is an item already on disk, such as
    /// `crates/*/Cargo.toml` (each crate's folder is an item, named after
    /// the folder) or `levels/*.json` (each file is an item, named after
    /// the file); `None` adopts nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discover: Option<String>,
    /// For an adopting layout, each slot's files as a glob relative to the
    /// item's folder, such as `src/**/*.rs`; `{id}` is the item's id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, String>,
}

fn default_layout_file() -> String {
    DEFAULT_LAYOUT_FILE.to_owned()
}

impl Layout {
    /// A layout that keeps new items' files in `folder`, named by `file`,
    /// and adopts nothing.
    pub fn new(folder: &str, file: &str) -> Self {
        Self {
            folder: folder.to_owned(),
            file: file.to_owned(),
            discover: None,
            parts: BTreeMap::new(),
        }
    }

    /// The project file for part `n` of `slot` of the item `id`, with the
    /// extension `ext`; the message says why the result is not a project
    /// path. An adopting layout puts a new item's part in the item's own
    /// folder, when it knows where that is ([`Layout::item_dir`]), at a
    /// path its slot's glob matches, so the item store finds it there: one
    /// named file as it is (`manifest = "Cargo.toml"`), and a glob filled
    /// in (`src/**/*.rs` is `src/<id>.rs`, `{id}.*` is `<id>.<ext>`).
    /// Each `n` has a path of its own: a file pattern without `{n}` names
    /// the second file `<name>-2.<ext>`, as an adopting layout does.
    pub fn path_for(
        &self,
        id: &str,
        slot: &str,
        n: usize,
        ext: &str,
    ) -> Result<ProjectPath, String> {
        let named = self
            .parts
            .get(slot)
            .map(|glob| glob.replace("{id}", id))
            .and_then(|glob| adopt::fill(&glob, &adopt::numbered(id, n), ext))
            .zip(self.item_dir(id));
        if let Some((name, dir)) = named {
            return ProjectPath::new(&format!("{dir}/{name}"));
        }
        let mut file = self
            .file
            .replace("{id}", id)
            .replace("{slot}", slot)
            .replace("{n}", &n.to_string())
            .replace("{ext}", ext);
        // A pattern that numbers nothing still gives each file of a slot
        // that holds many its own name: the second is `<name>-2.<ext>`.
        if n > 1 && !self.file.contains("{n}") {
            let (dir, name) = match file.rsplit_once('/') {
                Some((dir, name)) => (format!("{dir}/"), name),
                None => (String::new(), file.as_str()),
            };
            let name = match name.rsplit_once('.') {
                Some((stem, ext)) if !stem.is_empty() => format!("{stem}-{n}.{ext}"),
                _ => format!("{name}-{n}"),
            };
            file = format!("{dir}{name}");
        }
        ProjectPath::new(&format!("{}/{file}", self.folder))
    }

    /// Whether the layout can place files: a folder in the project, and a
    /// file pattern that names the item and uses no other placeholders.
    pub fn check(&self) -> Result<(), String> {
        if !self.file.contains("{id}") {
            return Err(format!(
                "its layout's file {:?} must contain {{id}}, so each item's files are its own",
                self.file
            ));
        }
        let bare = self.path_for("x", "x", 1, "x")?;
        if bare.as_str().contains(['{', '}']) {
            return Err(format!(
                "its layout's file {:?} uses a placeholder other than {{id}}, {{slot}}, {{n}} \
                 and {{ext}}",
                self.file
            ));
        }
        adopt::check(self)
    }
}

/// A kind an agent takes in or hands back: the kind, and the one slot of
/// it that is meant, when only one is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KindRef {
    /// The kind.
    pub kind: KindId,
    /// The slot, such as `frame`; `None` means every slot of the kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
}

impl KindRef {
    /// The slots of its kind in `catalog` it names: the one it names, or
    /// every one. Empty when the catalog has no such kind or slot.
    pub fn slots<'a>(&self, catalog: &'a KindCatalog) -> Vec<&'a PartSlot> {
        let parts = catalog
            .get(self.kind.as_str())
            .map(|kind| kind.parts.as_slice())
            .unwrap_or_default();
        parts
            .iter()
            .filter(|slot| self.slot.as_ref().is_none_or(|name| *name == slot.name))
            .collect()
    }

    /// The slot of [`KindRef::slots`] a file of type `mime` fills: the first
    /// that takes it.
    pub fn slot_for<'a>(&self, catalog: &'a KindCatalog, mime: &MimeType) -> Option<&'a PartSlot> {
        self.slots(catalog)
            .into_iter()
            .find(|slot| mime.matches_any(&slot.accepts))
    }
}

impl fmt::Display for KindRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.slot {
            Some(slot) => write!(f, "{}.{slot}", self.kind),
            None => write!(f, "{}", self.kind),
        }
    }
}

/// Why a project kind was left out of the catalog.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the kind {kind:?} can't be used: {message}")]
pub struct KindProblem {
    /// The kind's id.
    pub kind: String,
    /// What is wrong with it.
    pub message: String,
}

/// The core kinds PolyWright keeps itself, which panels read as items
/// (its panels, agents, tasks, decisions and conversations): read-only
/// ([`EditPolicy::Locked`]) as items, each changed PolyWright's own way.
pub const KEPT_BY_POLYWRIGHT: [&str; 5] = [PANEL, AGENT, TASK, DECISION, CONVERSATION];

/// The core kinds every project has, in the order of [`CORE_KINDS`].
pub fn core_kinds() -> Vec<KindDef> {
    let mut kinds = core_defs();
    for kind in &mut kinds {
        if KEPT_BY_POLYWRIGHT.contains(&kind.id.as_str()) {
            kind.policy = EditPolicy::Locked;
        }
    }
    kinds
}

/// [`core_kinds`] as each is defined, every one authored.
fn core_defs() -> Vec<KindDef> {
    let string = || json!({"type": "string"});
    vec![
        core(
            FILE,
            "File",
            "A file in the project, in any format: file/<its path>, such as file/src/main.rs. \
             Its content is typed by what it holds (a script is text, a .png a picture).",
            Some(json!({"type": "object", "properties": {
                "path": string(),
                "name": string(),
                "size": {"type": "integer"},
                "text": string(),
                "truncated": {"type": "boolean"},
            }})),
            vec![slot("content", &["*/*"], false, "The file itself.")],
            vec![],
        ),
        core(
            COLLECTION,
            "Collection",
            "A named group of other items, of any kinds.",
            Some(json!({"type": "object", "properties": {"title": string()}})),
            vec![],
            vec![link("members", None, true, "The items it groups.")],
        ),
        KindDef {
            layout: Some(Layout::new(".polywright/panels", "{id}.yaml")),
            ..core(
                PANEL,
                "Panel",
                "A panel in the project's workspace: a spec of views bound to the model.",
                Some(json!({"type": "object", "properties": {
                    "title": string(),
                    "description": string(),
                    "accepted": {"type": "boolean"},
                    "storage": {"enum": ["committed", "local"]},
                    "error": string(),
                }})),
                vec![slot(
                    "doc",
                    &["application/yaml"],
                    false,
                    "The panel's spec.",
                )],
                vec![],
            )
        },
        KindDef {
            layout: Some(Layout::new(".polywright/agents", "{id}.toml")),
            ..core(
                AGENT,
                "Agent",
                "An agent the project can dispatch: a Leviath graph designed for it.",
                Some(json!({"type": "object", "properties": {
                    "name": string(),
                    "description": string(),
                    "read_only": {"type": "boolean"},
                    "model_reason": string(),
                    "needs": {"type": "array"},
                    "consumes": {"type": "array"},
                    "produces": {"type": "array"},
                }})),
                vec![slot(
                    "definition",
                    &["application/toml"],
                    false,
                    "The agent's file, its graph included.",
                )],
                vec![],
            )
        },
        core(
            TASK,
            "Task",
            "A piece of work handed to an agent, and where it stands.",
            Some(json!({"type": "object", "properties": {
                "title": string(),
                "instructions": string(),
                "status": {"enum": ["queued", "starting", "running", "needs_attention",
                                    "succeeded", "failed", "cancelled"]},
                "status_detail": string(),
                "disposition": string(),
            }})),
            vec![],
            vec![
                link("agent", Some(AGENT), false, "The agent doing it."),
                link(
                    "conversation",
                    Some(CONVERSATION),
                    false,
                    "The conversation that started it.",
                ),
                link(
                    "resolves",
                    Some(TASK),
                    false,
                    "The task whose conflicts it settles.",
                ),
            ],
        ),
        core(
            DECISION,
            "Decision",
            "Something decided about the project, and why.",
            Some(json!({"type": "object", "properties": {
                "summary": string(),
                "choice": string(),
                "rationale": string(),
                "door": string(),
                "category": string(),
                "impact": string(),
                "decided_by": string(),
                "status": string(),
                "revert": string(),
            }})),
            vec![],
            vec![
                link(
                    "conversation",
                    Some(CONVERSATION),
                    false,
                    "Where it came from.",
                ),
                link("task", Some(TASK), false, "The task it belongs to."),
            ],
        ),
        core(
            CONVERSATION,
            "Conversation",
            "A conversation with the Project Agent or the Project Creator.",
            Some(json!({"type": "object", "properties": {
                "kind": {"enum": ["project_agent", "creator"]},
                "mode": string(),
                "messages": {"type": "integer", "minimum": 0},
            }})),
            vec![],
            vec![],
        ),
        core(
            ATTACHMENT,
            "Attachment",
            "Something added to a conversation, such as a picture or a clip, until it is kept \
             as part of the project.",
            Some(json!({"type": "object", "properties": {"name": string()}})),
            vec![slot("content", &["*/*"], false, "What was added.")],
            vec![link(
                "conversation",
                Some(CONVERSATION),
                false,
                "The conversation it was added to.",
            )],
        ),
        core(
            COMMAND,
            "Command",
            "Something a panel can run on the user's say: a program and its arguments, never \
             a shell.",
            Some(
                json!({"type": "object", "required": ["argv"], "properties": {
                    "title": string(),
                    "argv": {"type": "array", "items": {"type": "string"}},
                    "cwd": string(),
                    "env": {"type": "object"},
                    "params": {"type": "object"},
                    "category": {"enum": ["check", "make", "edit", "run", "external", "spending",
                                          "destructive"]},
                    "timeout_s": {"type": "integer", "minimum": 1},
                }}),
            ),
            vec![],
            vec![],
        ),
        core(
            RUN,
            "Run",
            "One run of a command, which its `command` field names: when it ran, how it ended, \
             and what it said.",
            Some(json!({"type": "object", "properties": {
                "title": string(),
                "command": string(),
                "status": {"enum": ["waiting", "running", "succeeded", "failed", "cancelled",
                                    "timed_out"]},
                "exit": {"type": "integer"},
                "started": string(),
                "ended": string(),
                "stdout": string(),
                "stderr": string(),
                "log": string(),
            }})),
            vec![],
            vec![],
        ),
    ]
}

/// A core kind with no layout.
fn core(
    id: &str,
    name: &str,
    description: &str,
    fields: Option<Value>,
    parts: Vec<PartSlot>,
    refs: Vec<RefDef>,
) -> KindDef {
    KindDef {
        description: description.to_owned(),
        fields,
        parts,
        refs,
        ..KindDef::new(KindId(id.to_owned()), name)
    }
}

/// A core kind's slot.
fn slot(name: &str, accepts: &[&str], many: bool, description: &str) -> PartSlot {
    PartSlot {
        name: name.to_owned(),
        accepts: accepts.iter().map(|p| (*p).to_owned()).collect(),
        many,
        description: description.to_owned(),
        purpose: None,
        image: None,
        animation: None,
    }
}

/// A core kind's ref.
fn link(name: &str, kind: Option<&str>, many: bool, description: &str) -> RefDef {
    RefDef {
        name: name.to_owned(),
        kind: kind.map(|id| KindId(id.to_owned())),
        many,
        description: description.to_owned(),
    }
}

/// Whether every type `narrow` matches is one `wide` matches too. Both are
/// valid patterns.
fn pattern_within(narrow: &str, wide: &str) -> bool {
    let narrow = narrow.to_ascii_lowercase();
    let wide = wide.to_ascii_lowercase();
    match narrow.split_once('/') {
        Some(("*", _)) => wide == "*/*",
        Some((family, "*")) => wide == "*/*" || wide == format!("{family}/*"),
        _ => MimeType::parse(&narrow).is_ok_and(|mime| mime.matches(&wide)),
    }
}

/// `Err` naming the first of `names` that appears twice.
fn unique(what: &str, names: &[&str]) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    match names.iter().find(|name| !seen.insert(**name)) {
        Some(name) => Err(format!("it has two {what} named {name:?}")),
        None => Ok(()),
    }
}

impl PartSlot {
    /// Whether the slot has a usable name and well-formed patterns.
    fn check(&self) -> Result<(), String> {
        if !is_node_id(&self.name) {
            return Err(format!(
                "its part {:?} needs a name of lowercase letters, digits, \"-\" and \"_\"",
                self.name
            ));
        }
        if self.accepts.is_empty() {
            return Err(format!("its part {:?} accepts no mime types", self.name));
        }
        let bad = self
            .accepts
            .iter()
            .find_map(|pattern| parse_pattern(pattern).err().map(|why| (pattern, why)));
        match bad {
            Some((pattern, why)) => Err(format!(
                "its part {:?}: {pattern:?} is not a mime pattern ({why}): use type/subtype, \
                 type/* or */*",
                self.name
            )),
            None => {
                if let Some(image) = &self.image {
                    image.check(&self.name)?;
                }
                match &self.animation {
                    Some(animation) => animation.check(&self.name, &self.accepts),
                    None => Ok(()),
                }
            }
        }
    }

    /// Whether this slot only narrows `base`, the slot of the same name it
    /// replaces: it holds many only if `base` does, and every pattern it
    /// accepts is within one `base` accepts.
    fn narrows(&self, base: &PartSlot) -> Result<(), String> {
        if self.many && !base.many {
            return Err(format!(
                "its part {:?} holds many files, where the kind it extends holds one",
                self.name
            ));
        }
        let wider = self
            .accepts
            .iter()
            .find(|p| !base.accepts.iter().any(|wide| pattern_within(p, wide)));
        match wider {
            Some(pattern) => Err(format!(
                "its part {:?} accepts {pattern}, which the kind it extends does not",
                self.name
            )),
            None => Ok(()),
        }
    }
}

impl KindDef {
    /// The checks a kind passes on its own: a name, a valid fields schema,
    /// well-formed and uniquely named parts and refs, and a usable layout.
    fn check_alone(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("it has no name".to_owned());
        }
        if let Some(fields) = &self.fields {
            schema::check(fields).map_err(|e| schema_problem(&e))?;
        }
        for slot in &self.parts {
            slot.check()?;
        }
        if let Some(bad) = self.refs.iter().find(|r| !is_node_id(&r.name)) {
            return Err(format!(
                "its ref {:?} needs a name of lowercase letters, digits, \"-\" and \"_\"",
                bad.name
            ));
        }
        let slots: Vec<&str> = self.parts.iter().map(|s| s.name.as_str()).collect();
        unique("parts", &slots)?;
        let refs: Vec<&str> = self.refs.iter().map(|r| r.name.as_str()).collect();
        unique("refs", &refs)?;
        self.check_identity()?;
        match &self.layout {
            Some(layout) => layout.check(),
            None => Ok(()),
        }
    }
}

impl KindDef {
    /// The kind `id` called `name`, with nothing else: no fields, parts,
    /// refs or layout, and authored items.
    pub fn new(id: KindId, name: &str) -> Self {
        Self {
            id,
            name: name.to_owned(),
            description: String::new(),
            extends: None,
            fields: None,
            parts: Vec::new(),
            refs: Vec::new(),
            layout: None,
            identity: Vec::new(),
            policy: EditPolicy::Authored,
            internal: false,
        }
    }

    /// Whether every identity field is one of its fields, named once.
    fn check_identity(&self) -> Result<(), String> {
        let names: Vec<&str> = self.identity.iter().map(String::as_str).collect();
        unique("identity fields", &names)?;
        let properties = self
            .fields
            .as_ref()
            .and_then(|fields| fields.get("properties"))
            .and_then(Value::as_object);
        let missing = names
            .iter()
            .find(|name| properties.is_none_or(|props| !props.contains_key(**name)));
        match missing {
            Some(name) => Err(format!(
                "its identity names {name:?}, which is not one of its fields"
            )),
            None => Ok(()),
        }
    }

    /// The values of its identity fields in `fields`, in order; `None` when
    /// it has none, or `fields` lacks one (a partial identity says nothing).
    pub fn identity_of(&self, fields: &serde_json::Map<String, Value>) -> Option<Vec<Value>> {
        if self.identity.is_empty() {
            return None;
        }
        self.identity
            .iter()
            .map(|name| fields.get(name).filter(|value| !value.is_null()).cloned())
            .collect()
    }
}

/// A fields schema's problem, as a sentence.
fn schema_problem(error: &FieldError) -> String {
    format!(
        "its fields schema is not one PolyWright reads, at {:?}: {}",
        error.pointer, error.message
    )
}

/// The core kinds and a project's own, checked and resolved: a project
/// kind is listed with what it inherits merged in.
#[derive(Debug, Clone, PartialEq)]
pub struct KindCatalog {
    /// Every kind, resolved, by id.
    kinds: BTreeMap<KindId, KindDef>,
}

impl Default for KindCatalog {
    fn default() -> Self {
        Self::core()
    }
}

impl KindCatalog {
    /// The core kinds alone.
    pub fn core() -> Self {
        Self {
            kinds: core_kinds()
                .into_iter()
                .map(|kind| (kind.id.clone(), kind))
                .collect(),
        }
    }

    /// The core kinds and `project`'s, each project kind checked: its own
    /// definition, that it does not take a core kind's id or another
    /// project kind's, that it extends a core kind and only narrows what it
    /// inherits, and that its refs name kinds the catalog has. A kind that
    /// fails is left out, with why, and so is one whose refs name a kind
    /// that was left out. Extending only core kinds, which extend nothing,
    /// is what keeps inheritance free of cycles; refs may form cycles (a
    /// shot names its characters, a character its shots).
    pub fn with_project(project: Vec<KindDef>) -> (Self, Vec<KindProblem>) {
        let mut catalog = Self::core();
        let mut problems = Vec::new();
        let mut pending: Vec<KindDef> = Vec::new();
        for kind in project {
            let taken = catalog.kinds.contains_key(&kind.id)
                || pending.iter().any(|other| other.id == kind.id);
            let checked = match taken {
                true => Err("another kind has its id".to_owned()),
                false => kind.check_alone().and_then(|()| catalog.check_parts(&kind)),
            };
            match checked {
                Ok(()) => pending.push(kind),
                Err(message) => problems.push(problem(&kind, message)),
            }
        }
        loop {
            let mut left_out = Vec::new();
            let (good, bad): (Vec<KindDef>, Vec<KindDef>) =
                pending.iter().cloned().partition(|kind| {
                    match catalog.check_refs(kind, &pending) {
                        Ok(()) => true,
                        Err(message) => {
                            left_out.push(problem(kind, message));
                            false
                        }
                    }
                });
            pending = good;
            problems.extend(left_out);
            if bad.is_empty() {
                break;
            }
        }
        for kind in pending {
            let resolved = catalog.resolve(kind);
            catalog.kinds.insert(resolved.id.clone(), resolved);
        }
        (catalog, problems)
    }

    /// Whether `kind` extends a core kind, if it extends one, and only
    /// narrows the parts it shares with it.
    fn check_parts(&self, kind: &KindDef) -> Result<(), String> {
        let base = kind.extends.as_ref().and_then(|id| self.kinds.get(id));
        let slots = kind
            .parts
            .iter()
            .chain(base.into_iter().flat_map(|b| &b.parts));
        let names: BTreeSet<&str> = slots.map(|slot| slot.name.as_str()).collect();
        let adopted = kind.layout.iter().flat_map(|layout| layout.parts.keys());
        if let Some(unknown) = adopted
            .into_iter()
            .find(|name| !names.contains(name.as_str()))
        {
            return Err(format!(
                "its layout adopts files for the part {unknown:?}, which it does not have"
            ));
        }
        let Some(base) = &kind.extends else {
            return Ok(());
        };
        let Some(base) = self.kinds.get(base) else {
            return Err(format!(
                "it extends {:?}, which is not a core kind; a kind may extend only one of {}",
                base.as_str(),
                CORE_KINDS.join(", ")
            ));
        };
        for slot in &kind.parts {
            if let Some(inherited) = base.parts.iter().find(|s| s.name == slot.name) {
                slot.narrows(inherited)?;
            }
        }
        Ok(())
    }

    /// Whether every ref of `kind` names a core kind or one of `pending`,
    /// and only narrows a ref it inherits: linking to many only if that one
    /// does, and to the same kind or one that extends it.
    fn check_refs(&self, kind: &KindDef, pending: &[KindDef]) -> Result<(), String> {
        let extends = |id: &KindId| -> Option<Option<&KindId>> {
            match self.kinds.get(id) {
                Some(core) => Some(core.extends.as_ref()),
                None => pending
                    .iter()
                    .find(|k| k.id == *id)
                    .map(|k| k.extends.as_ref()),
            }
        };
        let base = kind.extends.as_ref().and_then(|id| self.kinds.get(id));
        for link in &kind.refs {
            let target = link.kind.as_ref();
            let target_base = match target.map(extends) {
                Some(None) => {
                    return Err(format!(
                        "its ref {:?} links to {}, which is not a kind here",
                        link.name,
                        target.map(KindId::as_str).unwrap_or_default()
                    ));
                }
                Some(Some(base)) => base,
                None => None,
            };
            let inherited = base.and_then(|b| b.refs.iter().find(|r| r.name == link.name));
            if let Some(inherited) = inherited {
                let fits = match (&inherited.kind, target) {
                    (None, _) => true,
                    (Some(_), None) => false,
                    (Some(wide), Some(narrow)) => wide == narrow || target_base == Some(wide),
                };
                if !fits || (link.many && !inherited.many) {
                    return Err(format!(
                        "its ref {:?} links more widely than the kind it extends allows",
                        link.name
                    ));
                }
            }
        }
        Ok(())
    }

    /// `kind` with what it inherits merged in: the base's parts and refs,
    /// each replaced by one of the same name in `kind`, then `kind`'s new
    /// ones; and the base's layout when it has none.
    fn resolve(&self, mut kind: KindDef) -> KindDef {
        let Some(base) = kind.extends.as_ref().and_then(|id| self.kinds.get(id)) else {
            return kind;
        };
        let mut parts: Vec<PartSlot> = base
            .parts
            .iter()
            .map(|s| take_named(&mut kind.parts, &s.name, |own| &own.name).unwrap_or(s.clone()))
            .collect();
        parts.append(&mut kind.parts);
        let mut refs: Vec<RefDef> = base
            .refs
            .iter()
            .map(|r| take_named(&mut kind.refs, &r.name, |own| &own.name).unwrap_or(r.clone()))
            .collect();
        refs.append(&mut kind.refs);
        KindDef {
            parts,
            refs,
            layout: kind.layout.or_else(|| base.layout.clone()),
            ..kind
        }
    }

    /// The kind `id`, resolved, if the catalog has it.
    pub fn get(&self, id: &str) -> Option<&KindDef> {
        self.kinds.get(id)
    }

    /// Every kind, by id.
    pub fn kinds(&self) -> Vec<&KindDef> {
        self.kinds.values().collect()
    }

    /// Whether `id` is a core kind.
    pub fn is_core(id: &str) -> bool {
        CORE_KINDS.contains(&id)
    }

    /// Whether an item of `kind` is an item of `ancestor`: the same kind,
    /// or one that extends it.
    pub fn is_a(&self, kind: &str, ancestor: &str) -> bool {
        kind == ancestor
            || self
                .get(kind)
                .and_then(|k| k.extends.as_ref())
                .is_some_and(|base| base.as_str() == ancestor)
    }

    /// The slot `slot` of `kind`, inherited ones included, and the
    /// [values slot](crate::bound::VALUES_SLOT) every kind takes.
    pub fn slot(&self, kind: &str, slot: &str) -> Option<&PartSlot> {
        let own = self.get(kind)?.parts.iter().find(|s| s.name == slot);
        own.or_else(|| (slot == crate::bound::VALUES_SLOT).then(crate::bound::values_slot))
    }

    /// The ref `name` of `kind`, inherited ones included.
    pub fn reference(&self, kind: &str, name: &str) -> Option<&RefDef> {
        self.get(kind)?.refs.iter().find(|r| r.name == name)
    }

    /// Whether `kind`'s slot `slot` takes a file of type `mime`.
    pub fn accepts(&self, kind: &str, slot: &str, mime: &MimeType) -> bool {
        self.slot(kind, slot)
            .is_some_and(|s| mime.matches_any(&s.accepts))
    }

    /// Every way `fields` breaks `kind`'s fields schema, or the schema of
    /// the kind it extends, each with a pointer into `fields`. Empty when
    /// they fit, or when the catalog has no such kind.
    pub fn field_errors(&self, kind: &str, fields: &Value) -> Vec<FieldError> {
        let Some(def) = self.get(kind) else {
            return Vec::new();
        };
        let base = def.extends.as_ref().and_then(|id| self.get(id.as_str()));
        [base, Some(def)]
            .into_iter()
            .flatten()
            .filter_map(|k| k.fields.as_ref())
            .flat_map(|schema| schema::validate(schema, fields))
            .collect()
    }

    /// `kind`'s field `field` as people see it: its `title` in the kind's
    /// fields schema, or the schema of the kind it extends, else its name
    /// in words, as a form labels it ([`schema::humanize`]).
    pub fn field_label(&self, kind: &str, field: &str) -> String {
        let def = self.get(kind);
        let base = def
            .and_then(|def| def.extends.as_ref())
            .and_then(|id| self.get(id.as_str()));
        [def, base]
            .into_iter()
            .flatten()
            .filter_map(|k| k.fields.as_ref())
            .find_map(|fields| fields.get("properties")?.get(field)?.get("title")?.as_str())
            .map_or_else(|| schema::humanize(field), str::to_owned)
    }
}

/// The item in `items` named `name`, taken out of it.
fn take_named<T>(items: &mut Vec<T>, name: &str, name_of: fn(&T) -> &String) -> Option<T> {
    let at = items.iter().position(|item| name_of(item) == name)?;
    Some(items.remove(at))
}

/// Why `kind` was left out.
fn problem(kind: &KindDef, message: String) -> KindProblem {
    KindProblem {
        kind: kind.id.to_string(),
        message,
    }
}

/// `base` with a project's own mime rows layered on top, under
/// [`PROJECT_MIME_SOURCE`], the way Leviath layers a blueprint's
/// `[mime_types]` over the user's: later rows win field by field.
pub fn project_registry(
    base: &MimeRegistry,
    rows: &toml::Table,
) -> Result<MimeRegistry, RegistryError> {
    base.layered(rows, PROJECT_MIME_SOURCE)
}

/// The built-in registry with Leviath's own rows on top, under
/// [`LEVIATH_MIME_SOURCE`]: the rows `mimeRows` lists, each as it resolves
/// in Leviath, including the ones the user or an agent added to its
/// `mime_types.toml`. A row Leviath's registry would refuse refuses them
/// all.
pub fn leviath_registry(rows: &BTreeMap<String, MimeRow>) -> Result<MimeRegistry, RegistryError> {
    // Every field of a row is a plain value, so writing it as TOML cannot
    // fail.
    let table = toml::Table::try_from(rows).unwrap_or_default();
    MimeRegistry::builtin().layered(&table, LEVIATH_MIME_SOURCE)
}

pub mod adopt;
pub mod animation;
pub mod lint;
pub mod pieces;
mod view;

#[cfg(test)]
mod tests;
