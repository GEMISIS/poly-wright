//! A panel proposal: what a panel would be, agreed with the user before
//! anything is built.
//!
//! Asked for a panel, PolyWright used to plan and build it in one run, and
//! the user first saw it built: a panel "to work on the game" came out as
//! tabs of source files, with no question asked. A proposal comes first.
//! The Panel Proposer, an agent with a conversation of its own, writes
//! what the panel is for and what it holds ([`ProposalBrief`]) and a
//! draft of its spec, which is checked and drawn with the project's real
//! items; the user reads both, says what to change in that conversation,
//! and only "Build it" makes the panel.
//!
//! A [`PanelProposal`] is the record of one: the user's own words, the
//! conversation it is discussed in, its brief and draft as last written,
//! and where it stands ([`ProposalState`]). It is kept on this machine
//! only, with its conversation and its draft, so a proposal left open
//! survives a restart, and nothing of it reaches the project until it is
//! built.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ConversationId;
use crate::ids::new_id;

/// Identifies one panel proposal.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProposalId(pub String);

impl ProposalId {
    /// A new proposal id.
    pub fn generate() -> Self {
        Self(new_id("pp"))
    }
}

/// What the id a proposal's draft is drawn under starts with: no panel's
/// id can (a panel id has no colon), so nothing kept for a panel is ever
/// a draft's, and a request under it is known to be about a draft.
pub const DRAFT_PREFIX: &str = "draft:";

/// The id the draft of the proposal `id` is drawn under, as a panel is
/// under its own.
pub fn draft_panel(id: &ProposalId) -> String {
    format!("{DRAFT_PREFIX}{}", id.0)
}

/// The proposal whose draft the panel id `panel` names; `None` for a
/// panel's own id.
pub fn proposal_of_draft(panel: &str) -> Option<ProposalId> {
    panel
        .strip_prefix(DRAFT_PREFIX)
        .map(|id| ProposalId(id.to_owned()))
}

/// One panel proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelProposal {
    /// Its id.
    pub id: ProposalId,
    /// What the user asked for, in their own words: never a paraphrase.
    pub words: String,
    /// The existing panel it reworks, by id; `None` for a new panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reworks: Option<String>,
    /// The conversation it was asked from, which hears how it ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ConversationId>,
    /// The conversation it is discussed in, with the Panel Proposer.
    pub conversation: ConversationId,
    /// What the panel is for and holds, as last written; `None` until the
    /// proposer first wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<ProposalBrief>,
    /// Its draft spec, as last written and checked; `None` until one
    /// passed the check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    /// Where it stands.
    #[serde(default)]
    pub state: ProposalState,
    /// How many of what its brief says the project needs first are made:
    /// a build that stopped part way is taken up from here.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub made: usize,
    /// Whether it is one of a set: several panels proposed together (a
    /// new project's first panels), each a proposal of its own, all
    /// discussed in the one `conversation` and built by one "Build them".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub set: bool,
    /// What the tasks that made its needs said they left undone, a line
    /// each, naming the task: shown with the proposal while it is built,
    /// and told to the panel's build.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<String>,
    /// When it was asked for.
    pub at: DateTime<Utc>,
}

impl PanelProposal {
    /// What it is called where proposals are listed: its brief's title
    /// once it has one, else the start of the user's words.
    pub fn title(&self) -> String {
        match self.brief.as_ref().map(|brief| brief.title.trim()) {
            Some(title) if !title.is_empty() => title.to_owned(),
            _ => {
                let line = self.words.lines().next().unwrap_or_default().trim();
                match line.char_indices().nth(TITLE_CHARS) {
                    Some((at, _)) => format!("{}…", line.get(..at).unwrap_or(line).trim_end()),
                    None => line.to_owned(),
                }
            }
        }
    }
}

/// Whether `count` is none, which is not written.
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// The most characters of the user's words a proposal with no brief yet
/// is called by.
pub const TITLE_CHARS: usize = 48;

/// Where a proposal stands.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalState {
    /// Being discussed: its window is, or may be, open.
    #[default]
    Open,
    /// Set aside by the user ("Not now"): kept, and shown only when they
    /// ask for it.
    Parked,
    /// Being built ("Build it"): the panel designer is making its panel
    /// from the approved draft. Built, the proposal is done and forgotten;
    /// a build that failed leaves it open again.
    Building {
        /// The task that builds it.
        task: crate::TaskId,
    },
    /// Waiting its turn: the user built its set, whose panels are built
    /// one after another, and one before it is still being built.
    Queued,
}

/// A proposal's draft spec, as last checked: the file is kept beside the
/// proposal, and this says which writing of it that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// How many drafts passed the check so far: 1 for the first.
    pub revision: u32,
    /// The hash of the spec's text, by which a window knows it changed.
    pub hash: String,
}

/// What a proposed panel is for and holds, in words: what the user reads
/// beside its draft.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalBrief {
    /// The panel's title.
    pub title: String,
    /// The panel's id (1-64 lowercase letters, digits and dashes): the
    /// reworked panel's own for a rework.
    pub panel_id: String,
    /// What the panel is for, in a sentence or two.
    pub purpose: String,
    /// The one thing the request is for, when it names one: the component
    /// that shows it, which the built panel is held to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<Main>,
    /// What it holds, a section each.
    pub sections: Vec<Section>,
    /// What the project lacks that the panel needs, made first when the
    /// user builds it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs_first: Vec<NeedFirst>,
    /// What the request asked for that no panel can do yet, each with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cant_do_yet: Vec<Limit>,
    /// What the proposer assumed, for the user to correct.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assumptions: Vec<String>,
}

/// The one thing a panel is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Main {
    /// The catalog component that shows it, such as `view.preview_frame`.
    pub component: String,
    /// What it is, in a few words, as the request says it.
    pub what: String,
}

/// One part of a proposed panel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    /// What it is called.
    pub name: String,
    /// What it shows, and from which of the project's items.
    pub shows: String,
    /// What the user does in it, a control each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub controls: Vec<String>,
}

/// Something the request asked for that no panel can do yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    /// What it is.
    pub what: String,
    /// Why not.
    pub why: String,
}

/// Something the project lacks that a proposed panel needs, made first
/// when the user builds the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "need", rename_all = "snake_case")]
pub enum NeedFirst {
    /// A kind of item the project does not keep.
    Kind {
        /// Its id, a short lower-case word such as `tuning`.
        id: String,
        /// What an item of it holds, a field each.
        fields: Vec<FieldSketch>,
        /// Why the panel needs it.
        why: String,
    },
    /// Items of a kind, to be made.
    Items {
        /// Their kind: one the project keeps, or one this proposal needs.
        kind: String,
        /// Each item, by the id the draft names it with and what it is
        /// called.
        items: Vec<ItemSketch>,
        /// Why the panel needs them.
        why: String,
    },
    /// A command the project does not have as an item.
    Command {
        /// Its id: the draft names it `command/<id>`.
        id: String,
        /// What it is called, such as `Build`.
        title: String,
        /// What it runs, as an argv.
        argv: Vec<String>,
        /// Why the panel needs it.
        why: String,
    },
    /// The app's live view: the small client it draws into a panel with.
    LiveView {
        /// The command that runs the app, by key (`command/<id>`): one the
        /// project has, or one this proposal needs.
        command: String,
        /// Why the panel needs it.
        why: String,
    },
    /// Work for one of the project's agents.
    Task {
        /// The agent, by id.
        specialist: String,
        /// The task's title.
        title: String,
        /// What it is to do.
        what: String,
        /// The items whose values the project's code is to read once it
        /// is done, by key: the task is handed them and where their
        /// values go, and is done only when each is bound to the code.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        reads: Vec<String>,
    },
}

impl NeedFirst {
    /// It in a line, as a proposal lists it.
    pub fn said(&self) -> String {
        match self {
            Self::Kind { id, fields, why } => {
                let fields: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
                format!("A new kind, {id} ({}): {why}", fields.join(", "))
            }
            Self::Items { kind, items, why } => {
                let names: Vec<String> = items.iter().map(ItemSketch::said).collect();
                format!("New {kind} items ({}): {why}", names.join("; "))
            }
            Self::Command {
                title, argv, why, ..
            } => {
                format!("A {title} command (`{}`): {why}", argv.join(" "))
            }
            Self::LiveView { command, why } => {
                format!("A live view of {command}: {why}")
            }
            Self::Task {
                specialist,
                title,
                what,
                ..
            } => format!("{title}, by {specialist}: {what}"),
        }
    }
}

/// One item a proposal asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemSketch {
    /// Its id: lowercase letters, digits, `-` and `_`. The draft names it
    /// `<kind>/<id>`.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// The values it starts with, by its kind's field names: what the
    /// draft shows and the build saves.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub fields: Map<String, Value>,
    /// The items it links to, by its kind's links: each link's name to
    /// the item it points at, as `kind/id`, or to a list of them. Each is
    /// an item the project has or one the proposal makes.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub links: Map<String, Value>,
}

impl ItemSketch {
    /// Its links, each with the keys it points at: a link written as one
    /// key points at that one, and one written as anything but a key or a
    /// list of keys points at none.
    pub fn linked(&self) -> Vec<(String, Vec<String>)> {
        let keys = |to: &Value| match to {
            Value::String(key) => vec![key.clone()],
            Value::Array(keys) => keys
                .iter()
                .filter_map(|key| key.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        self.links
            .iter()
            .map(|(name, to)| (name.clone(), keys(to)))
            .collect()
    }

    /// It in a few words, as a proposal lists it: its name, then the
    /// values and links it is made with.
    pub fn said(&self) -> String {
        let values = self.fields.iter().map(|(field, value)| match value {
            Value::String(text) => format!("{field} {text:?}"),
            other => format!("{field} {other}"),
        });
        let links = self
            .linked()
            .into_iter()
            .map(|(name, to)| format!("{name} {}", to.join(" and ")));
        let with: Vec<String> = values.chain(links).collect();
        match with.is_empty() {
            true => self.name.clone(),
            false => format!("{}: {}", self.name, with.join(", ")),
        }
    }
}

/// One field of a kind a proposal asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldSketch {
    /// Its name.
    pub name: String,
    /// What it holds: `text`, `number`, `integer`, `boolean`, the choices
    /// of an enum as `a|b|c`, or a link to an item of another kind as
    /// `link:<kind>` (to any number of them, `links:<kind>`).
    pub holds: String,
    /// What it is for.
    pub about: String,
}

impl FieldSketch {
    /// The kind it links to and whether to any number of its items, when
    /// it is a link and not a value.
    pub fn link(&self) -> Option<(&str, bool)> {
        let holds = self.holds.trim();
        let one = holds.strip_prefix("link:").map(|kind| (kind.trim(), false));
        let many = holds.strip_prefix("links:").map(|kind| (kind.trim(), true));
        one.or(many)
    }
}

#[cfg(test)]
mod tests;
