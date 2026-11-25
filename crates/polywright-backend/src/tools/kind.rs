//! The Project Agent's tool that makes and changes kinds: its name and
//! argument types. Also the parts of an item its item tool takes.

use serde::{Deserialize, Serialize};

/// Make a kind, or change one the project has: add a piece (a text, a
/// choice, a number, a link to another kind, a file such as a picture),
/// change one, take one out, or put them in order.
pub const SET_KIND: &str = "set_kind";

/// Arguments of [`SET_KIND`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetKindArgs {
    /// The kind's id, such as `frame`: one the project has is changed, and
    /// a new id makes one.
    pub kind: String,
    /// The name people see, such as `Frame`; needed for a new kind.
    #[serde(default)]
    pub name: Option<String>,
    /// What it is, in a sentence.
    #[serde(default)]
    pub description: Option<String>,
    /// The project folder its items' files go in, such as `art/frames`.
    #[serde(default)]
    pub folder: Option<String>,
    /// The pieces to add, or to put in place of the one of that name.
    #[serde(default)]
    pub pieces: Vec<PieceArg>,
    /// The pieces to take out, by name.
    #[serde(default)]
    pub remove: Vec<String>,
    /// The order its pieces are shown in, by name; ones left out follow.
    #[serde(default)]
    pub order: Vec<String>,
    /// Whether a piece may be taken out though items hold something in it:
    /// only after the user said so.
    #[serde(default)]
    pub drop_values: bool,
}

/// What a piece holds, in [`PieceArg`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceType {
    /// A line of text.
    #[default]
    ShortText,
    /// Text of any length.
    LongText,
    /// A number.
    Number,
    /// A whole number.
    WholeNumber,
    /// True or false.
    Toggle,
    /// One of its `options`.
    Choice,
    /// Any number of its `options`.
    Tags,
    /// A list of short lines.
    List,
    /// A list of small records.
    Rows,
    /// Any other structured value.
    Data,
    /// A day.
    Date,
    /// A day and a time of day.
    DateTime,
    /// A colour.
    Color,
    /// A web address.
    Url,
    /// Items of another kind.
    Link,
    /// A file.
    File,
}

/// One piece, in [`SetKindArgs`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceArg {
    /// Its name, such as `shot_notes`.
    pub name: String,
    /// What it holds.
    #[serde(rename = "type")]
    pub holds: PieceType,
    /// The label people see; left out, the name in words.
    #[serde(default)]
    pub label: Option<String>,
    /// What it is.
    #[serde(default)]
    pub description: Option<String>,
    /// What to put in it, shown while it is empty.
    #[serde(default)]
    pub hint: Option<String>,
    /// A choice's or tags' values.
    #[serde(default)]
    pub options: Vec<String>,
    /// A link's kind, by id; left out, it links to any.
    #[serde(default)]
    pub kind: Option<String>,
    /// Whether a link or a file holds any number rather than one.
    #[serde(default)]
    pub many: bool,
    /// A file's mime patterns, such as `image/*`.
    #[serde(default)]
    pub accepts: Vec<String>,
    /// A file's contract, such as `image@1`.
    #[serde(default)]
    pub contract: Option<String>,
    /// The contract's values every item shares, such as an image's width
    /// and height.
    #[serde(default)]
    pub spec: serde_json::Map<String, serde_json::Value>,
    /// The component that shows it, such as `text.doc`; left out, the one
    /// its data gets by default, or the one it had.
    #[serde(default)]
    pub component: Option<String>,
    /// The component's options, such as `{"format": "screenplay"}`.
    #[serde(default)]
    pub component_options: serde_json::Map<String, serde_json::Value>,
}

/// One ref's links, in [`super::SaveItemArgs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLinks {
    /// The kind's ref, such as `cast`.
    pub name: String,
    /// The items it links to, as `kind/id`; empty clears it.
    pub items: Vec<String>,
}

/// A text part, in [`super::SaveItemArgs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemText {
    /// The kind's part it fills, such as `script`.
    pub slot: String,
    /// The whole text.
    pub content: String,
}

/// Make a panel, or change one: by writing its arrangement (which of the
/// project's kinds it lists, which pieces of the selected item it shows,
/// and how those areas sit beside each other), or by saying what it is for
/// in `request`, which the panel builder arranges.
pub const SET_PANEL: &str = "set_panel";

/// Arguments of [`SET_PANEL`]: an arrangement written whole (`id`,
/// `title`, `layout`, `areas`), or a `request` for the panel builder,
/// never both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetPanelArgs {
    /// An arrangement's id: one the project has is replaced, a new id
    /// makes one.
    #[serde(default)]
    pub id: Option<String>,
    /// An arrangement's title, shown in the panel's tab.
    #[serde(default)]
    pub title: Option<String>,
    /// What the panel is for, in a sentence.
    #[serde(default)]
    pub description: Option<String>,
    /// How an arrangement's areas share the panel: `columns`, `rows` or
    /// `tabs`.
    #[serde(default)]
    pub layout: Option<String>,
    /// What an arrangement shows, in order: each area as the arrangement
    /// format has it.
    #[serde(default)]
    pub areas: Option<Vec<serde_json::Value>>,
    /// What the panel is for, or what to change in it, in words: the
    /// panel builder arranges it. In place of `areas`.
    #[serde(default)]
    pub request: Option<String>,
    /// With `request`, the id of the panel to change; left out, a new
    /// panel is made.
    #[serde(default)]
    pub panel: Option<String>,
    /// What the change is, in a few words, for its version.
    #[serde(default)]
    pub summary: String,
}
