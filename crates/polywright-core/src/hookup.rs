//! Hookups: how an installed Leviath blueprint is wired to a project.
//!
//! A blueprint says what it is given (typed inputs) and what it hands back
//! (declared artifacts and an answer). A [`Hookup`] is the one thing a
//! project adds: which piece of the picked item fills each input, the
//! inputs that are the same every run, and which piece each output lands
//! on. It is kept in `.polywright/agents/<id>.toml` with `schema = 2`,
//! beside the older whole-graph files ([`crate::specialist`], `schema = 1`):
//!
//! ```toml
//! schema = 2
//! id = "frame-artist"
//! name = "Frame artist"
//! description = "Draws one storyboard frame from its shot notes."
//! blueprint = "polywright-make-image"
//! for = "frame"
//!
//! [inputs]
//! task = "frame.shot"
//! context = "frame.beat.summary"
//! references = ["frame.characters.reference", "frame.location.reference"]
//!
//! [with]
//! instructions = "Wide cinematic frames, muted palette."
//!
//! [outputs]
//! image = "frame.image"
//! ```
//!
//! A piece is named by a [`PieceRef`]: `kind.piece`; `kind.link.piece` for
//! a piece of the items one link away; or `kind<other.piece` for a piece
//! of the `other` items that link to the picked one, such as the frames of
//! a beat. Nothing reaches deeper. An input that takes a list may be filled
//! from several pieces, written as a list of them ([`InputPieces`]).
//!
//! This module holds the file and its grammar only. Whether a hookup is
//! sound against a project's kinds and a blueprint, and what an item's
//! pieces give a run, is `polywright_project_agent::hookup`.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::kind::KindId;
use crate::specialist::ProjectSpecialist;

/// The hookup file's format version. A file that says any other version is
/// read as the whole-graph format ([`ProjectSpecialist`]).
pub const HOOKUP_SCHEMA: u32 = 2;

/// The inputs PolyWright fills itself when a blueprint declares them and
/// no piece does: `task` (the request in words), `note` (what the user
/// added for this run), `spec` (the contract and spec of the piece the run
/// fills, a record) and `focus` (what the work centres on).
pub const CONVENTIONAL_INPUTS: [&str; 4] = ["task", "note", "spec", "focus"];

/// The output name that means a run's whole answer, where no declared
/// artifact has that name.
pub const ANSWER: &str = "answer";

/// A piece of a kind, or of the items one link away from it, in either
/// direction.
///
/// It is written one of four ways, each starting with the kind an item is
/// picked from, and any of them may end in [`FILE_MARK`]:
///
/// | Written | Read as |
/// |---|---|
/// | `frame.shot` | the `shot` piece of the picked `frame` |
/// | `frame.beat.summary` | the `summary` piece of the items the picked `frame` links to through its link `beat` |
/// | `beat<frame.image` | the `image` piece of every `frame` that links to the picked `beat`, in the frames' order |
/// | `beat<frame.scene.image` | the same, counting only the frames that link to the beat through their link `scene` |
///
/// The `<` reads "from the items that link here": what stands after it is
/// a kind whose items link to the picked one, then, when that kind has
/// more than one link to it, which link. With one such link the short
/// form says it all. A piece reached that way is always a list, since any
/// number of items may link to one: the items that say where they come
/// (their `order` field) first, by it, then the others by id.
///
/// A kind may keep a field and a file piece under one name (a tile set's
/// `tiles`, the list of its tile names, and `tiles`, the sheet itself).
/// Written plainly, the name is the field's; with [`FILE_MARK`] after it
/// (`tileset.tiles:file`) it is the file piece's, so a hookup can name
/// either.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PieceRef {
    /// The kind an item is picked from.
    pub kind: KindId,
    /// The kind whose items the piece is read from, when they are the
    /// items that link to the picked one (`beat<frame.image`); `None` when
    /// the piece is the picked item's, or of the items it links to.
    pub back: Option<KindId>,
    /// The link followed, when the piece is one link away: a link of the
    /// picked kind, or with [`PieceRef::back`], the link of that kind that
    /// leads to the picked one.
    pub link: Option<String>,
    /// The piece: a field, a file slot, or (never usable as a value) a link.
    pub piece: String,
    /// Whether it names the file piece `piece`, where a field of the same
    /// name would otherwise be meant: written with [`FILE_MARK`].
    pub file: bool,
}

/// What a piece's name is followed by to name the file piece of that name,
/// where a field of its kind shares it: `tileset.tiles:file`.
pub const FILE_MARK: &str = ":file";

impl PieceRef {
    /// The piece `piece` of `kind` itself.
    pub fn own(kind: &KindId, piece: &str) -> Self {
        Self {
            kind: kind.clone(),
            back: None,
            link: None,
            piece: piece.to_owned(),
            file: false,
        }
    }

    /// The piece `piece` of the items `kind` links to through `link`.
    pub fn linked(kind: &KindId, link: &str, piece: &str) -> Self {
        Self {
            kind: kind.clone(),
            back: None,
            link: Some(link.to_owned()),
            piece: piece.to_owned(),
            file: false,
        }
    }

    /// The piece `piece` of every `from` item that links to the picked
    /// `kind` item: through `link` of theirs when one is named, else
    /// through the one link `from` has to `kind`.
    pub fn linking(kind: &KindId, from: &KindId, link: Option<&str>, piece: &str) -> Self {
        Self {
            kind: kind.clone(),
            back: Some(from.clone()),
            link: link.map(str::to_owned),
            piece: piece.to_owned(),
            file: false,
        }
    }

    /// The same piece, naming the file piece of its name ([`FILE_MARK`])
    /// when `file` says so.
    pub fn as_file(self, file: bool) -> Self {
        Self { file, ..self }
    }
}

impl FromStr for PieceRef {
    type Err = String;

    /// One of the four forms ([`PieceRef`]); the message says what is
    /// valid.
    fn from_str(text: &str) -> Result<Self, String> {
        let refused = || {
            format!(
                "`{text}` doesn't name a piece: write kind.piece, such as frame.shot; \
                 kind.link.piece for a piece one link away, such as frame.beat.summary; or \
                 kind<other.piece for that piece of every item of another kind that links to \
                 this one, such as beat<frame.image; end any of them in {FILE_MARK} to name the \
                 file piece where a field of its kind has the same name, such as \
                 tileset.tiles{FILE_MARK}"
            )
        };
        // `...:file`: the file piece of that name.
        let (named, file) = match text.strip_suffix(FILE_MARK) {
            Some(named) => (named, true),
            None => (text, false),
        };
        // `picked<other...`: what follows is read from the items that link
        // to the picked one.
        let (picked, path) = match named.split_once('<') {
            Some((picked, path)) => (Some(picked), path),
            None => (None, named),
        };
        let names: Vec<&str> = path.split('.').collect();
        let bad =
            |name: &&str| name.trim() != *name || name.is_empty() || name.contains(['<', '.', ':']);
        if picked.iter().chain(&names).any(bad) {
            return Err(refused());
        }
        let (first, link, piece) = match names.as_slice() {
            [first, piece] => (first, None, piece),
            [first, link, piece] => (first, Some((*link).to_owned()), piece),
            _ => return Err(refused()),
        };
        let kind_of = |name: &str| KindId::new(name).map_err(|_| refused());
        let (kind, back) = match picked {
            Some(picked) => (kind_of(picked)?, Some(kind_of(first)?)),
            None => (kind_of(first)?, None),
        };
        Ok(Self {
            kind,
            back,
            link,
            piece: (*piece).to_owned(),
            file,
        })
    }
}

impl TryFrom<String> for PieceRef {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<PieceRef> for String {
    fn from(piece: PieceRef) -> Self {
        piece.to_string()
    }
}

impl fmt::Display for PieceRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let back = self.back.as_ref().map(|back| format!("<{back}"));
        let link = self.link.as_ref().map(|link| format!(".{link}"));
        let (back, link) = (back.unwrap_or_default(), link.unwrap_or_default());
        let file = if self.file { FILE_MARK } else { "" };
        write!(f, "{}{back}{link}.{}{file}", self.kind, self.piece)
    }
}

/// The piece, or the pieces in order, that fill one input.
///
/// One piece is written as its [`PieceRef`] alone, as every hookup file
/// before it was written, and means what it always meant:
///
/// ```toml
/// [inputs]
/// task = "frame.shot"
/// references = ["frame.characters.reference", "frame.location.reference"]
/// ```
///
/// Several fill only an input that takes a list (of files, paths, text or
/// records): their values are put together in the order written, each
/// piece's own in its own order (the linked items', or those that link
/// here). An input of one value takes one piece; the check says so
/// (`polywright_project_agent::hookup::check`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "WrittenPieces", into = "WrittenPieces")]
pub struct InputPieces(Vec<PieceRef>);

impl InputPieces {
    /// Filled from `pieces`, in that order; the message says what is valid
    /// when there are none.
    pub fn new(pieces: Vec<PieceRef>) -> Result<Self, String> {
        match pieces.is_empty() {
            true => Err(
                "an input's list of pieces is empty: name at least one piece, such as \
                         frame.shot, or leave the input out"
                    .to_owned(),
            ),
            false => Ok(Self(pieces)),
        }
    }

    /// The pieces, in order: never none.
    pub fn pieces(&self) -> &[PieceRef] {
        &self.0
    }

    /// The first piece, the only one when it is filled from one.
    pub fn first(&self) -> &PieceRef {
        &self.0[0]
    }

    /// Whether it is filled from more than one piece.
    pub fn is_many(&self) -> bool {
        self.0.len() > 1
    }
}

impl From<PieceRef> for InputPieces {
    fn from(piece: PieceRef) -> Self {
        Self(vec![piece])
    }
}

impl FromStr for InputPieces {
    type Err = String;

    /// One piece, written as a [`PieceRef`] is.
    fn from_str(text: &str) -> Result<Self, String> {
        text.parse::<PieceRef>().map(Self::from)
    }
}

impl fmt::Display for InputPieces {
    /// One piece as it is written; several as a list, `[a, b]`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.as_slice() {
            [one] => write!(f, "{one}"),
            many => {
                let said: Vec<String> = many.iter().map(ToString::to_string).collect();
                write!(f, "[{}]", said.join(", "))
            }
        }
    }
}

/// An input's pieces as a file, or a model's answer, writes them: one
/// piece's name, or a list of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WrittenPieces {
    /// One piece, `"frame.shot"`.
    One(String),
    /// Several, in order, `["frame.a.reference", "frame.b.reference"]`.
    Many(Vec<String>),
}

impl WrittenPieces {
    /// The pieces it names. The message says what is wrong with the first
    /// that names none, and what is valid.
    pub fn read(&self) -> Result<InputPieces, String> {
        match self {
            Self::One(text) => text.parse(),
            Self::Many(texts) => {
                let read: Result<Vec<PieceRef>, String> =
                    texts.iter().map(|text| text.parse()).collect();
                InputPieces::new(read?)
            }
        }
    }
}

impl TryFrom<WrittenPieces> for InputPieces {
    type Error = String;

    fn try_from(written: WrittenPieces) -> Result<Self, String> {
        written.read()
    }
}

impl From<InputPieces> for WrittenPieces {
    fn from(pieces: InputPieces) -> Self {
        let mut written: Vec<String> = pieces.0.into_iter().map(String::from).collect();
        match written.len() {
            1 => Self::One(written.remove(0)),
            _ => Self::Many(written),
        }
    }
}

/// A typed input value: what a hookup's `[with]` table fixes, and what
/// filling an input from an item's pieces gives.
///
/// It is the whole of what a Leviath input can carry (`text`, `bool`,
/// `int`, `float`, `list`, `record`), kept as PolyWright's own plain data
/// so nothing here depends on the Leviath client. A `file` input's value
/// is [`InputValue::Text`] naming an attached file, and a `path` input's
/// is the path as text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum InputValue {
    /// `true` or `false`.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A number with a fraction.
    Float(f64),
    /// Text.
    Text(String),
    /// A list of values.
    List(Vec<InputValue>),
    /// Named values.
    Record(BTreeMap<String, InputValue>),
}

impl InputValue {
    /// What it is, in the words a refusal uses: "text", "a list".
    pub fn said(&self) -> &'static str {
        match self {
            Self::Bool(_) => "true or false",
            Self::Int(_) => "a whole number",
            Self::Float(_) => "a number",
            Self::Text(_) => "text",
            Self::List(_) => "a list",
            Self::Record(_) => "a record",
        }
    }

    /// `value` as an input value. No input carries a null: a null inside a
    /// list or a record is left out, and a null alone is `None`.
    pub fn from_json(value: &serde_json::Value) -> Option<Self> {
        use serde_json::Value;
        Some(match value {
            Value::Null => return None,
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Number(number) => match number.as_i64() {
                Some(whole) => Self::Int(whole),
                None => Self::Float(number.as_f64().unwrap_or(f64::NAN)),
            },
            Value::String(text) => Self::Text(text.clone()),
            Value::Array(items) => Self::List(items.iter().filter_map(Self::from_json).collect()),
            Value::Object(fields) => Self::Record(
                fields
                    .iter()
                    .filter_map(|(name, value)| Some((name.clone(), Self::from_json(value)?)))
                    .collect(),
            ),
        })
    }
}

/// How one installed blueprint is wired to this project: the file
/// `.polywright/agents/<id>.toml` with `schema = 2`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hookup {
    /// The file's format version, [`HOOKUP_SCHEMA`].
    pub schema: u32,
    /// A stable id, unique among the project's agents and the built-in
    /// ones. It names the file, so it is ASCII letters, digits, `-` and
    /// `_`.
    pub id: String,
    /// The display name.
    pub name: String,
    /// What it is for, shown to the Project Agent so it can choose.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The installed blueprint it runs: a building block
    /// (`polywright-make-image`), or this project's own.
    pub blueprint: String,
    /// The kind an item is picked from; `None` for an agent that works on
    /// the project as a whole and makes no piece: one that reads it and
    /// reports, or one that changes its files. Such an agent wires no piece
    /// and lands nothing on one.
    #[serde(rename = "for", default, skip_serializing_if = "Option::is_none")]
    pub for_kind: Option<KindId>,
    /// The piece, or pieces in order, that fill each input, by the input's
    /// name ([`InputPieces`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, InputPieces>,
    /// The inputs that are the same every run, by name: an agent's
    /// instructions, when it is a preset of a block.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub with: BTreeMap<String, InputValue>,
    /// The piece each output lands on, by the output's name: a declared
    /// artifact, a field of a JSON answer, or [`ANSWER`] for the whole
    /// answer.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub outputs: BTreeMap<String, PieceRef>,
}

impl Hookup {
    /// A hookup of `blueprint` for items of `for_kind`, with nothing wired
    /// yet.
    pub fn new(id: &str, name: &str, blueprint: &str, for_kind: KindId) -> Self {
        Self {
            schema: HOOKUP_SCHEMA,
            id: id.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            blueprint: blueprint.to_owned(),
            for_kind: Some(for_kind),
            inputs: BTreeMap::new(),
            with: BTreeMap::new(),
            outputs: BTreeMap::new(),
        }
    }

    /// A hookup of `blueprint` for work on the project as a whole, picking
    /// no item ([`Hookup::for_kind`]), with nothing wired yet.
    pub fn for_project(id: &str, name: &str, blueprint: &str) -> Self {
        Self {
            schema: HOOKUP_SCHEMA,
            id: id.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            blueprint: blueprint.to_owned(),
            for_kind: None,
            inputs: BTreeMap::new(),
            with: BTreeMap::new(),
            outputs: BTreeMap::new(),
        }
    }

    /// The file's text. Its plain values come before its tables.
    pub fn to_toml(&self) -> String {
        // Strings, a number and tables of strings, numbers, lists and
        // tables: nothing in it can fail to serialize.
        toml::to_string_pretty(self).expect("a hookup holds only TOML-representable values")
    }
}

/// How a task of a hooked-up agent was started, kept on its record
/// ([`crate::task::TaskLanding::hookup`]) so its end lands what the hookup
/// said when it started, however the agent's file has changed since.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookedRun {
    /// The agent, by its hookup's id.
    pub agent: String,
    /// The installed blueprint its run was started from, by name.
    pub blueprint: String,
    /// The piece of the task's target each declared artifact lands on, by
    /// the artifact's name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub outputs: BTreeMap<String, String>,
    /// The context region what a landing check found is delivered to when
    /// the run is continued: the one the blueprint's `note` input binds.
    /// `None` delivers it as a message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_region: Option<String>,
    /// How many times its run was continued with what the landing check
    /// found.
    #[serde(default)]
    pub continued: u32,
    /// For a set block, the work items it was handed, by id, in order: a
    /// frame, a piece or a segment each, which its workers' files are read
    /// back by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
}

/// A project agent's file, in either format.
#[derive(Debug, Clone, PartialEq)]
pub enum SavedAgent {
    /// The whole-graph format (`schema = 1`): the graph is in the file.
    Graph(Box<ProjectSpecialist>),
    /// A hookup of an installed blueprint (`schema = 2`).
    Hooked(Hookup),
}

/// Only a file's `schema`, to tell the two formats apart.
#[derive(Deserialize)]
struct Versioned {
    schema: Option<u32>,
}

impl SavedAgent {
    /// The agent `text` (a file of `.polywright/agents/`) holds: a hookup
    /// when it says `schema = 2`, the whole-graph format otherwise, read
    /// exactly as before hookups existed. The message says why it holds
    /// neither.
    pub fn parse(text: &str) -> Result<Self, String> {
        let schema = toml::from_str::<Versioned>(text).map_or(None, |file| file.schema);
        if schema == Some(HOOKUP_SCHEMA) {
            return toml::from_str::<Hookup>(text)
                .map(Self::Hooked)
                .map_err(|error| error.to_string());
        }
        toml::from_str::<ProjectSpecialist>(text)
            .map(|specialist| Self::Graph(Box::new(specialist)))
            .map_err(|error| error.to_string())
    }

    /// Its id.
    pub fn id(&self) -> &str {
        match self {
            Self::Graph(specialist) => &specialist.id,
            Self::Hooked(hookup) => &hookup.id,
        }
    }

    /// Its display name.
    pub fn name(&self) -> &str {
        match self {
            Self::Graph(specialist) => &specialist.name,
            Self::Hooked(hookup) => &hookup.name,
        }
    }

    /// What it is for.
    pub fn description(&self) -> &str {
        match self {
            Self::Graph(specialist) => &specialist.description,
            Self::Hooked(hookup) => &hookup.description,
        }
    }
}

#[cfg(test)]
mod tests;
