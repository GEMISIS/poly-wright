//! Arrangements: the small language a panel is written in.
//!
//! A [`PanelSpec`](crate::spec::PanelSpec) says everything a renderer
//! needs: slots, components, bindings, selections and controller packs. An
//! [`Arrangement`] says only what its writer means: which kinds' lists and
//! items a panel shows, which of their pieces, and how they sit beside each
//! other. [`compile`] turns one into a spec against the project's kinds
//! ([`ArrangeModel`]), and [`automatic`] is the arrangement a kind gets when
//! nobody wrote one.
//!
//! ```yaml
//! id: storyboard
//! title: Storyboard
//! description: Pick a beat, write it, board its shots.
//! layout: columns            # columns | rows | tabs
//! areas:
//!   - list: beat             # many items of a kind
//!     as: table              # table | gallery | tree | timeline | graph | board | chart
//!     show: [name, act, status]
//!   - item: beat             # the selected item of that kind
//!     show: [summary, screenplay]
//!     as: form               # form | card
//!   - list: frame
//!     of: beat               # only the selected beat's frames
//!     as: gallery
//!   - item: frame
//!     show: [image, shot]
//!   - action: frame-artist   # a button for an agent or a command
//!   - layout: rows           # an area may nest, two levels
//!     areas: [live, history]
//! ```
//!
//! # What an area is
//!
//! Each area has one of these, and reads the keys listed with it; any other
//! key it carries is left unread.
//!
//! - `list: <kind>`: the kind's items. `as` is how ([`list_ways`]; a
//!   gallery when the kind has a picture, else a table). `show` names the
//!   pieces a table has as columns (a file's column says whether it is
//!   made), the first of which captions a gallery's cards and gives a tree
//!   its paths; left out, a table shows the first few short pieces, and
//!   how long its sound or clip runs when it has one. `of: <kind>` keeps only the selected item of that kind's: the items that
//!   point at it by a link of their own (each frame's `beat`), or, when
//!   they have none, the ones it links to (a beat's `frames`); a new one
//!   is linked the same way. `via: <piece>` names the link, on whichever
//!   of the two kinds has it, when there is more than one. `by: <piece>`
//!   names the choice piece a board's columns are the values of (the
//!   kind's only choice piece when left out). A chart plots the number
//!   pieces `y: [<piece>, ...]` names (the kind's first, when left out)
//!   across the items, each labelled by the piece `x` names (what names
//!   the item, when left out), as `kind` says ([`CHART_KINDS`]).
//! - `item: <kind>`: the selected item of the kind. `show` names its
//!   pieces, in order (all of them when left out); `as` is `form` or
//!   `card` ([`item_ways`]), the component its plain values share.
//! - `action: <id>`: a button above the panel, for an agent or a command.
//! - `live: true` (or the word `live`): the running project.
//! - `web: <path>`: a web page the project has.
//! - `history: true` (or the word `history`): what changed, newest first.
//! - `layout` with `areas`: areas inside this one, which may hold areas
//!   too: at most two levels down ([`NESTING`]).
//!
//! `title` names an area's tab under a `tabs` layout.
//!
//! # What compiling gives
//!
//! One selection for each kind a list or an item names, starting on the
//! first item. A list picks into its kind's selection when something on
//! the panel follows it, and carries the kind's New button; a gallery of
//! them is one card for each item. An item's pieces are drawn in order:
//! plain values together in one form, and each piece that needs a surface
//! of its own (a document, a picture, a sound) on one, as its component
//! says (the `shown` submodule holds the table). Told no order, an item's
//! area puts each file's own spec values right under the file and its
//! documents last (the `compile::item` submodule says why). A tile sheet
//! is a gallery of its own tiles, and an animated picture its sheet over
//! its frames played. Those components are the
//! parts of one area ([`crate::catalog::SECTION`]): a panel draws them as
//! one column that scrolls together, with the item's name once over it
//! and each surface under what its piece is called. An agent that makes a
//! piece gets a button on that piece's component, saying what it does
//! (`Generate picture`, `Write summary`) and on hover who does it.
//!
//! A table always says which item a row is: with no title, name or key
//! among its columns, the piece that names the kind's items (its first
//! line of text) leads it.
//!
//! No piece is left out of an item's area. A file no other component
//! shows (a PDF, a CSV, a slot that takes any type, or one shown as a
//! plain `file`) is shown as a file: what it is called, its name, type and
//! size, and its first lines when it is text. An item's area told to show
//! nothing is the item's form with every field, so an arrangement always
//! compiles to something that can be opened.
//!
//! # What a model is told
//!
//! Every word above is a described component (the `described` submodule,
//! read through [`described()`], [`grouped`] and [`component`]): what it
//! shows, what it is for and what draws it. [`context`] makes the texts a
//! panel builder and a decision model read from those entries and from an
//! [`ArrangeModel`]; [`decision`] holds what a decision model is told and
//! reads its answer.

mod compile;
pub mod context;
pub mod decision;
mod described;
mod shown;
mod tools;

use std::fmt;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use crate::piece::Piece;
use crate::schema::{humanize, plural};

pub use compile::{REVISION, compile, outdated};
pub use described::{
    BUILDER_GROUPS, ComponentInfo, Group, OptionInfo, OptionKind, Takes, candidates,
    candidates_text, check, choices_text, component, components_text, described, drawn, grouped,
};
pub use shown::NO_LANGUAGE;

/// The layouts an arrangement, or an area that nests, may have.
pub const LAYOUTS: [&str; 3] = ["columns", "rows", "tabs"];

/// The ways a list may be shown (`as`): the described components of
/// [`Group::Many`], by id.
pub fn list_ways() -> Vec<&'static str> {
    let ways = grouped(Group::Many);
    ways.into_iter().map(|info| info.id).collect()
}

/// The ways an item's plain values may be shown (`as`): the described
/// components of [`Group::One`], by id.
pub fn item_ways() -> Vec<&'static str> {
    let ways = grouped(Group::One);
    ways.into_iter().map(|info| info.id).collect()
}

/// How many levels down an area may be: an area of the arrangement may
/// hold areas, and those may hold areas, which hold none.
pub const NESTING: usize = 2;

/// How many levels of subschemas [`schema`] nests, its root counted: no
/// more than the model APIs it is handed to take in a tool's parameters
/// (the strictest refuses a schema past ten), with room to spare.
pub const SCHEMA_DEPTH: usize = 8;

/// How a chart may be drawn (`kind`), the one it is when told none first.
pub const CHART_KINDS: [&str; 3] = ["line", "bar", "scatter"];

/// The areas that may be written as their word alone.
const WORDS: [&str; 2] = ["live", "history"];

/// The most characters a panel id holds.
const MAX_ID: usize = 64;

/// A panel as its writer means it. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrangement {
    /// The panel's id: 1-64 lowercase letters, digits and dashes.
    pub id: String,
    /// The title shown in the panel's tab.
    pub title: String,
    /// A sentence on what the panel is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// How its areas share the panel: one of [`LAYOUTS`], `columns` when
    /// left out.
    #[serde(default = "columns")]
    pub layout: String,
    /// What it shows, in order.
    #[serde(deserialize_with = "areas")]
    pub areas: Vec<Area>,
}

/// The layout an arrangement has when it names none.
fn columns() -> String {
    "columns".to_owned()
}

/// One area of an arrangement. See the module docs for what each is and
/// which keys it reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    /// The kind whose items it lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
    /// The kind whose selected item it shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The agent or command its button starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Whether it shows the running project.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
    /// The web page it shows, by its path in the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<String>,
    /// Whether it shows what changed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub history: bool,
    /// How the areas inside it share it: one of [`LAYOUTS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    /// A list: the kind whose selected item it lists the items of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// A list `of` a kind: the link piece that joins the two, on either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// A board: the choice piece whose values are its columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// A chart: the piece along its x axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    /// A chart: the number pieces it plots, a series each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Vec<String>>,
    /// A chart: how it is drawn, one of [`CHART_KINDS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// How a list (one of [`list_ways`]) or an item (one of
    /// [`item_ways`]) is shown.
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub shown_as: Option<String>,
    /// The pieces it shows, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<Vec<String>>,
    /// The areas inside it.
    #[serde(
        default,
        deserialize_with = "areas",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub areas: Vec<Area>,
    /// Its tab's title, under a `tabs` layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Area {
    /// A list of `kind`'s items.
    pub fn list(kind: &str) -> Self {
        Self {
            list: Some(kind.to_owned()),
            ..Self::default()
        }
    }

    /// The selected item of `kind`.
    pub fn item(kind: &str) -> Self {
        Self {
            item: Some(kind.to_owned()),
            ..Self::default()
        }
    }

    /// An area from its written form: a map, or one of the words that are
    /// an area alone (`live`, `history`).
    pub fn from_value(value: Value) -> Result<Self, String> {
        let map = match value {
            Value::String(word) if WORDS.contains(&word.as_str()) => json!({word: true}),
            Value::String(word) => {
                return Err(format!(
                    "an area is a map such as `list: <kind>`, or the word {}, not {word:?}",
                    WORDS.join(" or ")
                ));
            }
            other => other,
        };
        serde_json::from_value(map).map_err(|why| why.to_string())
    }
}

/// A list of areas, each a map or a word ([`Area::from_value`]).
fn areas<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Area>, D::Error> {
    Vec::<Value>::deserialize(deserializer)?
        .into_iter()
        .enumerate()
        .map(|(at, value)| {
            Area::from_value(value).map_err(|why| D::Error::custom(format!("areas[{at}]: {why}")))
        })
        .collect()
}

/// What an arrangement is compiled against: the project's kinds, agents
/// and commands, as plain values (this crate never reads a store).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArrangeModel {
    /// The kinds.
    pub kinds: Vec<ArrangeKind>,
    /// The agents a button may start.
    pub agents: Vec<ArrangeAgent>,
    /// The commands a button may run, by id (the `tune` of the item
    /// `command/tune`).
    pub commands: Vec<String>,
}

impl ArrangeModel {
    /// The kind `id`.
    pub fn kind(&self, id: &str) -> Option<&ArrangeKind> {
        self.kinds.iter().find(|kind| kind.id == id)
    }
}

/// A kind, as an arrangement sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArrangeKind {
    /// Its id.
    pub id: String,
    /// The name a person sees, in the singular.
    pub name: String,
    /// What it is, in a sentence; empty when nobody said. Compiling reads
    /// none of it: it is for whoever is told about the kind
    /// ([`context::kinds_text`]).
    pub description: String,
    /// How many items of it the project has, when somebody counted.
    /// Compiling reads none of it, and a model of the project made to
    /// compile against leaves it `None`: whoever tells a model about the
    /// kinds ([`context::kinds_text`]) counts them first.
    pub items: Option<usize>,
    /// Its pieces, in the order they are shown.
    pub pieces: Vec<Piece>,
}

impl ArrangeKind {
    /// Its piece named `name`.
    pub fn piece(&self, name: &str) -> Option<&Piece> {
        self.pieces.iter().find(|piece| piece.name == name)
    }

    /// What it is called: its name, or its id as words when it has none.
    pub fn called(&self) -> String {
        match self.name.trim().is_empty() {
            true => humanize(&self.id),
            false => self.name.clone(),
        }
    }
}

/// An agent, as an arrangement sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArrangeAgent {
    /// Its id.
    pub id: String,
    /// The name a person sees; its buttons say it. Empty when it has none.
    pub name: String,
    /// The pieces it makes, each as its kind's id and the piece's name.
    pub makes: Vec<(String, String)>,
    /// What it takes in to make them, each as a kind's id and the name of
    /// one piece of it, or `None` for the kind's items as a whole.
    /// Compiling reads none of it ([`context::agents_text`] does).
    pub reads: Vec<(String, Option<String>)>,
}

/// One thing wrong with an arrangement, in the arrangement's own words,
/// with what would be right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrangeProblem {
    /// Where it is: `areas[2]`, `areas[4].areas[0]`, or empty for the
    /// arrangement itself.
    pub at: String,
    /// What is wrong, and what is valid there.
    pub message: String,
}

impl fmt::Display for ArrangeProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.at.is_empty() {
            true => f.write_str(&self.message),
            false => write!(f, "{}: {}", self.at, self.message),
        }
    }
}

/// The arrangement a kind gets when nobody wrote one: its items in a list
/// beside the selected one, every piece shown. It compiles for any kind of
/// `model`, whatever its pieces.
///
/// Its id is the kind's id as a panel id (`sound_effect` is
/// `sound-effect`) and its title the kind's name in the plural. Nothing of
/// `model` is read yet: how each piece is shown, and which agents' buttons
/// it gets, are worked out when it is compiled.
pub fn automatic(kind: &ArrangeKind, _model: &ArrangeModel) -> Arrangement {
    Arrangement {
        id: panel_id(&kind.id),
        title: plural(&kind.called()),
        description: None,
        layout: columns(),
        areas: vec![Area::list(&kind.id), Area::item(&kind.id)],
    }
}

/// `id` as a panel id: lowercase, anything but a letter or a digit a
/// dash, cut to the length a panel id may have; `panel` when nothing is
/// left.
fn panel_id(id: &str) -> String {
    let dashed: String = id
        .to_lowercase()
        .chars()
        .map(
            |letter| match letter.is_ascii_lowercase() || letter.is_ascii_digit() {
                true => letter,
                false => '-',
            },
        )
        .take(MAX_ID)
        .collect();
    match dashed.is_empty() {
        true => "panel".to_owned(),
        false => dashed,
    }
}

/// The JSON Schema of an [`Arrangement`], for whoever is asked to write
/// one as JSON. Nesting is spelled out to its [`NESTING`] levels, so the
/// schema refers to nothing, and it nests [`SCHEMA_DEPTH`] subschemas at
/// its deepest.
pub fn schema() -> Value {
    json!({
        "type": "object",
        "description": "A panel: what it shows of the project's kinds, and how its areas sit \
                        beside each other.",
        "properties": {
            "id": {
                "type": "string",
                "pattern": "^[a-z0-9-]{1,64}$",
                "description": "The panel's id: lowercase letters, digits and dashes."
            },
            "title": {
                "type": "string",
                "minLength": 1,
                "description": "The title shown in the panel's tab."
            },
            "description": {
                "type": "string",
                "description": "A sentence on what the panel is for."
            },
            "layout": {
                "enum": LAYOUTS,
                "description": "How the areas share the panel."
            },
            "areas": {
                "type": "array",
                "minItems": 1,
                "items": area_schema(NESTING),
                "description": "What the panel shows, in order."
            }
        },
        "required": ["id", "title", "layout", "areas"],
        "additionalProperties": false
    })
}

/// The schema of one area that may hold areas `levels` levels down: none
/// of its own when that is 0.
fn area_schema(levels: usize) -> Value {
    let ways = [list_ways(), item_ways()].concat();
    let mut properties = json!({
        "list": {
            "type": "string",
            "description": "A kind's id: this area lists its items. Reads as, show, of, via, by, \
                            x, y, kind."
        },
        "item": {
            "type": "string",
            "description": "A kind's id: this area shows the selected item of it. Reads show, as."
        },
        "action": {
            "type": "string",
            "description": "An agent's or a command's id: a button above the panel."
        },
        "live": {
            "const": true,
            "description": "This area shows the running project."
        },
        "web": {
            "type": "string",
            "minLength": 1,
            "description": "The path of a web page the project has: this area shows it."
        },
        "history": {
            "const": true,
            "description": "This area shows what changed, newest first."
        },
        "as": {
            "enum": ways,
            "description": "How it is shown. A list: table, gallery, tree, timeline, graph, \
                            board or chart (a gallery when the kind has a picture, else a \
                            table). An item: form or card (form)."
        },
        "show": {
            "type": "array",
            "items": {"type": "string"},
            "description": "The names of the kind's pieces to show, in order. A list: its \
                            columns, or its caption (the first few short pieces when left \
                            out). An item: its pieces (all of them when left out)."
        },
        "of": {
            "type": "string",
            "description": "A list: a kind's id. Only the selected item of that kind's are \
                            listed (the items that link to it, or else the ones it links to), \
                            and a new one is linked to it."
        },
        "via": {
            "type": "string",
            "description": "A list with of: the name of the link piece that joins the two \
                            kinds, on either, when there is more than one."
        },
        "title": {
            "type": "string",
            "description": "The area's tab title, under a tabs layout."
        },
        "by": {
            "type": "string",
            "description": "A list as a board: the name of the choice piece whose values are \
                            its columns (the kind's only choice piece when left out)."
        },
        "x": {
            "type": "string",
            "description": "A list as a chart: the name of the piece along the x axis (what \
                            names the items when left out)."
        },
        "y": {
            "type": "array",
            "items": {"type": "string"},
            "description": "A list as a chart: the names of the number pieces plotted, a \
                            series each (the kind's first number piece when left out)."
        },
        "kind": {
            "enum": CHART_KINDS,
            "description": "A list as a chart: how it is drawn (line when left out)."
        }
    });
    match levels.checked_sub(1) {
        Some(inner) => {
            let holds = match inner {
                0 => "The areas inside this one. They hold none of their own.",
                _ => "The areas inside this one, which may hold areas of their own.",
            };
            properties["layout"] = json!({
                "enum": LAYOUTS,
                "description": "This area holds areas of its own, laid out this way."
            });
            properties["areas"] = json!({
                "type": "array",
                "minItems": 1,
                "items": area_schema(inner),
                "description": holds
            });
        }
        // The innermost areas say what `show` lists in words alone:
        // typing its items would nest the schema a level past
        // [`SCHEMA_DEPTH`], and reading the arrangement refuses anything
        // but names all the same.
        None => {
            properties["show"] = json!({
                "type": "array",
                "description": "The names (strings) of the kind's pieces to show, in order. A \
                                list: its columns, or its caption. An item: its pieces (all of \
                                them when left out)."
            });
            properties["y"] = json!({
                "type": "array",
                "description": "A list as a chart: the names (strings) of the number pieces \
                                plotted, a series each (the kind's first number piece when \
                                left out)."
            });
        }
    }
    json!({
        "type": "object",
        "description": "One area: exactly one of list, item, action, live, web, history, or \
                        layout with areas.",
        "properties": properties,
        "additionalProperties": false
    })
}

#[cfg(test)]
mod tests;
