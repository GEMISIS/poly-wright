//! Hookups at work: is one sound, what can be worked out of one, and what
//! an item's pieces give a run.
//!
//! A [`Hookup`](polywright_core::hookup::Hookup) wires an installed
//! blueprint to a project's kinds. Three things are done with one, each a
//! plain function over values, with no service and no Leviath client:
//!
//! - [`check()`] says everything that is wrong with it against the
//!   project's kinds and what the blueprint declares ([`BlueprintShape`]).
//!   It never rewrites.
//! - [`derive()`] and [`complete()`] wire what names and types settle.
//! - [`fill()`] reads a picked item's pieces into typed input values and
//!   the files that go with them ([`Filled`]).
//!
//! [`preset()`] puts the first two together for the common agent: one
//! block, a kind and the piece its file lands on.
//!
//! # Which piece an input takes
//!
//! | Input | Piece |
//! |---|---|
//! | `text` | short or long text, a number, a choice, a yes or no (as text), one text file |
//! | `int`, `float`, `bool` | a whole number, a number, a yes or no |
//! | `choice` | a choice whose values are all among the options |
//! | `record` | data |
//! | `file` | one file whose types overlap the input's `accepts` |
//! | `path` | one file, passed as its path in the project |
//! | `duration`, `url` | short text |
//! | `list` of `text` | a list of lines, tags |
//! | `list` of `record` | rows, data |
//! | `list` of `file` or `path` | a slot of many files |
//! | `list` of anything | one piece the list's item takes (a list of one); that piece of the items a link to many gives, or of the items that link to the picked one (`beat<frame.image`) |
//!
//! An input that takes a `list` may be filled from several pieces, each one
//! of the above: their values are put together in the order the hookup
//! names them, each piece's own in its order. An input of one value is
//! filled from one piece.
//!
//! A `model` or `blueprint` input takes no piece: it is fixed in `[with]`
//! or left to whoever starts the run. A piece reached through a link to
//! one item counts as the item's own; through a link to many it is a list,
//! in the linked items' order. A piece of the items that link to the
//! picked one is always a list, in those items' order, however many there
//! are.

use leviath_core::mime::{MimeRegistry, MimeType};
use panel_spec::piece::{DataType, Piece, PieceSource};
use polywright_core::graph_inputs::{self, InputType};
use polywright_core::hookup::{InputValue, PieceRef};
use polywright_core::kind::{KindCatalog, KindDef, KindId};
use serde_json::Value;

pub mod check;
pub mod derive;
pub mod fill;
pub mod preset;
pub mod request;

pub use check::check;
pub use derive::{complete, derive};
pub use fill::{
    Asked, FileContent, Filled, FilledFile, FilledInput, LeftOut, MAX_BYTES, MAX_FILES, Project,
    fill, fill_project,
};
pub use preset::{Preset, preset};

/// What a blueprint declares, as far as a hookup cares: its typed inputs,
/// its artifacts and the fields of its answer.
///
/// It is PolyWright's own plain description, read from a block's manifest
/// or from what Leviath lists for an installed blueprint, so nothing here
/// depends on the Leviath client.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlueprintShape {
    /// The blueprint's installed name, as a refusal says it.
    pub name: String,
    /// Its inputs, in the order it declares them.
    pub inputs: Vec<InputDecl>,
    /// The artifacts its output stages declare.
    pub artifacts: Vec<ArtifactDecl>,
    /// The top-level fields of its answer, when the answer is JSON held to
    /// a schema; empty when it is plain text.
    pub answer_fields: Vec<String>,
}

impl BlueprintShape {
    /// What the blueprint installed as `name` declares, read from its
    /// `graph`: its inputs in order, each artifact its output stages
    /// declare (once, however many stages declare it), and the fields of
    /// the answer the first output stage with a schema is held to.
    pub fn of_graph(name: &str, graph: &Value) -> Self {
        let inputs = graph_inputs::typed(graph)
            .into_iter()
            .map(|input| InputDecl {
                region: input.region().map(str::to_owned),
                name: input.name,
                kind: InputKind::of(&input.kind),
                required: input.required,
            });
        let mut artifacts: Vec<ArtifactDecl> = Vec::new();
        for declared in graph_inputs::artifacts(graph) {
            if artifacts.iter().all(|known| known.name != declared.name) {
                artifacts.push(ArtifactDecl {
                    name: declared.name,
                    mime: declared.mime_type,
                    required: declared.required,
                });
            }
        }
        let stages = graph["stages"].as_array().into_iter().flatten();
        let mut schemas =
            stages.filter_map(|stage| stage["output"]["schema"]["properties"].as_object());
        let fields = schemas.next().into_iter().flatten();
        Self {
            name: name.to_owned(),
            inputs: inputs.collect(),
            artifacts,
            answer_fields: fields.map(|(field, _)| field.clone()).collect(),
        }
    }

    /// Its input named `name`.
    pub fn input(&self, name: &str) -> Option<&InputDecl> {
        self.inputs.iter().find(|input| input.name == name)
    }

    /// Its artifact named `name`.
    pub fn artifact(&self, name: &str) -> Option<&ArtifactDecl> {
        self.artifacts.iter().find(|artifact| artifact.name == name)
    }
}

/// One declared input of a blueprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDecl {
    /// Its name.
    pub name: String,
    /// Its type.
    pub kind: InputKind,
    /// Whether a start must supply it: it is required and has no default.
    pub required: bool,
    /// The context region it is bound to, where its files must be placed:
    /// Leviath puts a file named inside a list in the attachment's own
    /// region, not the input's.
    pub region: Option<String>,
}

/// The type of a declared input: Leviath's thirteen, with only the detail
/// a hookup is checked against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputKind {
    /// Text.
    Text,
    /// `true` or `false`.
    Bool,
    /// A whole number.
    Int,
    /// A number.
    Float,
    /// One of these options.
    Choice {
        /// The options.
        options: Vec<String>,
    },
    /// A list of values of one type.
    List(Box<InputKind>),
    /// Named values.
    Record,
    /// An attached file.
    File {
        /// The mime patterns it takes; empty takes any.
        accepts: Vec<String>,
    },
    /// A path inside the run's working directory.
    Path,
    /// A model's name.
    Model,
    /// An installed blueprint's name.
    Blueprint,
    /// A span of time, such as `90s`.
    Duration,
    /// An http or https URL.
    Url,
}

impl InputKind {
    /// The type a graph declares as `declared`, with the detail a hookup
    /// is checked against. A type this build has no name for is read as
    /// text, which is how its values are written.
    pub fn of(declared: &InputType) -> Self {
        match declared {
            InputType::Text => Self::Text,
            InputType::Bool => Self::Bool,
            InputType::Int => Self::Int,
            InputType::Float => Self::Float,
            InputType::Choice { options } => Self::Choice {
                options: options.clone(),
            },
            InputType::List { item } => Self::List(Box::new(Self::of(item))),
            InputType::Record { .. } => Self::Record,
            InputType::File { accepts } => Self::File {
                accepts: accepts.clone(),
            },
            InputType::Path { .. } => Self::Path,
            InputType::Other(word) => match word.as_str() {
                "model" => Self::Model,
                "blueprint" => Self::Blueprint,
                "duration" => Self::Duration,
                "url" => Self::Url,
                _ => Self::Text,
            },
        }
    }

    /// What it takes, in the words a refusal uses.
    pub fn said(&self) -> String {
        match self {
            Self::Text => "text".to_owned(),
            Self::Bool => "true or false".to_owned(),
            Self::Int => "a whole number".to_owned(),
            Self::Float => "a number".to_owned(),
            Self::Choice { options } => format!("one of {}", options.join(", ")),
            Self::List(item) => format!("a list, each {}", item.said()),
            Self::Record => "a record".to_owned(),
            Self::File { accepts } if accepts.is_empty() => "a file".to_owned(),
            Self::File { accepts } => format!("a file ({})", accepts.join(", ")),
            Self::Path => "a file's path".to_owned(),
            Self::Model => "a model's name".to_owned(),
            Self::Blueprint => "a blueprint's name".to_owned(),
            Self::Duration => "a length of time".to_owned(),
            Self::Url => "a URL".to_owned(),
        }
    }
}

/// One artifact a blueprint declares it hands back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactDecl {
    /// Its name.
    pub name: String,
    /// Its mime type, or a pattern such as `image/*`.
    pub mime: String,
    /// Whether a run must hand it back.
    pub required: bool,
}

/// A piece a [`PieceRef`] names, as the project's kinds resolve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// The piece: the picked kind's own, or the linked kind's.
    pub(crate) piece: Piece,
    /// Whether it is reached through a link to many items, or from the
    /// items that link to the picked one, so it gives a list.
    pub(crate) listed: bool,
    /// For a piece of the items that link to the picked one
    /// (`beat<frame.image`): their kind, and the link of theirs that leads
    /// to it.
    pub(crate) back: Option<(KindId, String)>,
}

impl Found {
    /// What it gives, in the words a refusal uses.
    pub(crate) fn said(&self) -> String {
        let piece = self.piece.data.said();
        match (self.listed, &self.back) {
            (_, Some((from, _))) => format!("a list, the {piece} of each `{from}` that links here"),
            (true, None) => format!("a list, the {piece} of each linked item"),
            (false, None) => piece,
        }
    }
}

/// The kind whose items `at` reads from, and the link of theirs that leads
/// to the picked kind `kind`, for a piece of the items that link to the
/// picked one; `from` is that kind's id. The message says what is wrong
/// and what is valid: no such kind, no link of it to the picked kind, a
/// link named that is none of those, or several with none named.
fn back_link<'a>(
    catalog: &'a KindCatalog,
    kind: &KindDef,
    (at, from): (&PieceRef, &KindId),
) -> Result<(&'a KindDef, String), String> {
    let picked = &kind.id;
    let other = self::picked(catalog, from)?;
    let links = other.refs.iter();
    let leading: Vec<String> = links
        .filter(|def| def.kind.as_ref() == Some(picked))
        .map(|def| def.name.clone())
        .collect();
    match (&at.link, leading.as_slice()) {
        (Some(link), _) if leading.contains(link) => Ok((other, link.clone())),
        (Some(link), _) => Err(format!(
            "`{from}` has no link `{link}` to `{picked}` for `{at}` to follow back; its links to \
             `{picked}` are {}",
            listing(&leading, "none")
        )),
        (None, [only]) => Ok((other, only.clone())),
        (None, []) => Err(format!(
            "`{from}` has no link to `{picked}`, so no `{from}` links to the picked `{picked}` \
             and `{at}` reads nothing: name a kind that links to `{picked}`"
        )),
        (None, _) => Err(format!(
            "`{from}` links to `{picked}` through {}: say which, as \
             `{picked}<{from}.<link>.{}`",
            leading.join(", "),
            at.piece
        )),
    }
}

/// `names` as a sentence's list, or `none` when there are none.
pub(crate) fn listing(names: &[String], none: &str) -> String {
    match names.is_empty() {
        true => none.to_owned(),
        false => names.join(", "),
    }
}

/// The names of `kind`'s pieces, in order.
pub(crate) fn piece_names(kind: &KindDef) -> Vec<String> {
    kind.pieces().into_iter().map(|piece| piece.name).collect()
}

/// The kind an agent for `for_kind` picks its items from; the message
/// lists the project's own kinds.
pub(crate) fn picked<'a>(
    catalog: &'a KindCatalog,
    for_kind: &KindId,
) -> Result<&'a KindDef, String> {
    catalog.get(for_kind.as_str()).ok_or_else(|| {
        let own: Vec<String> = catalog
            .kinds()
            .into_iter()
            .filter(|kind| !KindCatalog::is_core(kind.id.as_str()))
            .map(|kind| kind.id.to_string())
            .collect();
        format!(
            "this project has no kind `{for_kind}`; its kinds are {}",
            listing(&own, "only the built-in ones")
        )
    })
}

/// The piece `name` of `kind`: its file piece of that name when `file`
/// says so ([`polywright_core::hookup::FILE_MARK`]), else the first of
/// that name, a field before a file piece. The message lists the pieces it
/// has.
fn piece_of(kind: &KindDef, name: &str, file: bool) -> Result<Piece, String> {
    if !file {
        return kind.piece(name).ok_or_else(|| {
            format!(
                "`{}` has no piece `{name}`; it has {}",
                kind.id,
                listing(&piece_names(kind), "no pieces")
            )
        });
    }
    let pieces = kind.pieces().into_iter();
    let mut files = pieces.filter(|piece| piece.source == PieceSource::Part);
    files.find(|piece| piece.name == name).ok_or_else(|| {
        let files: Vec<String> = kind.parts.iter().map(|slot| slot.name.clone()).collect();
        format!(
            "`{}` has no file piece `{name}`; its file pieces are {}",
            kind.id,
            listing(&files, "none")
        )
    })
}

/// Whether a field of `kind` has the name of its file piece `name`, so
/// that piece is named with [`polywright_core::hookup::FILE_MARK`].
pub(crate) fn shadowed(kind: &KindDef, name: &str) -> bool {
    kind.piece(name)
        .is_some_and(|first| first.source != PieceSource::Part)
        && kind.parts.iter().any(|slot| slot.name == name)
}

/// The piece `at` names for an agent that picks items of `for_kind`; the
/// message says what is wrong and what is valid.
pub(crate) fn find(
    catalog: &KindCatalog,
    for_kind: &KindId,
    at: &PieceRef,
) -> Result<Found, String> {
    if at.kind != *for_kind {
        return Err(format!(
            "`{at}` starts at `{}`, but this agent is for `{for_kind}`: start it with `{for_kind}.`",
            at.kind
        ));
    }
    let kind = picked(catalog, for_kind)?;
    if let Some(from) = &at.back {
        let (other, link) = back_link(catalog, kind, (at, from))?;
        return Ok(Found {
            piece: piece_of(other, &at.piece, at.file)?,
            listed: true,
            back: Some((from.clone(), link)),
        });
    }
    let Some(link) = &at.link else {
        let piece = piece_of(kind, &at.piece, at.file)?;
        return Ok(Found {
            piece,
            listed: false,
            back: None,
        });
    };
    let Some(def) = kind.refs.iter().find(|def| def.name == *link) else {
        let links: Vec<String> = kind.refs.iter().map(|def| def.name.clone()).collect();
        return Err(format!(
            "`{for_kind}` has no link `{link}` for `{at}` to follow; its links are {}",
            listing(&links, "none")
        ));
    };
    let linked = def.kind.as_ref().and_then(|to| catalog.get(to.as_str()));
    let Some(linked) = linked else {
        return Err(format!(
            "`{for_kind}.{link}` links to items of any kind, so `{at}` names no piece that is \
             known: use a link to one kind"
        ));
    };
    Ok(Found {
        piece: piece_of(linked, &at.piece, at.file)?,
        listed: def.many,
        back: None,
    })
}

/// Whether the mime patterns `a` and `b` can name the same type: equal, or
/// either is a family or anything.
fn patterns_overlap(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    let (a, b) = (a.split_once('/'), b.split_once('/'));
    let same = |x: &str, y: &str| x == y || x == "*" || y == "*";
    match (a, b) {
        (Some((a_type, a_sub)), Some((b_type, b_sub))) => {
            same(a_type, b_type) && same(a_sub, b_sub)
        }
        _ => false,
    }
}

/// Whether a file that fits one of `slot`'s patterns can fit one of
/// `accepts`; no `accepts` takes any file.
pub(crate) fn overlap(accepts: &[String], slot: &[String]) -> bool {
    accepts.is_empty()
        || accepts
            .iter()
            .any(|wanted| slot.iter().any(|held| patterns_overlap(wanted, held)))
}

/// Whether every type `pattern` names is text, as `registry` knows it.
fn text_pattern(pattern: &str, registry: &MimeRegistry) -> bool {
    match pattern.split_once('/') {
        Some((family, "*")) => family.eq_ignore_ascii_case("text"),
        _ => MimeType::parse(pattern).is_ok_and(|mime| registry.info(&mime).text),
    }
}

/// Whether a slot that takes `accepts` holds only text files.
pub(crate) fn text_file(accepts: &[String], registry: &MimeRegistry) -> bool {
    accepts
        .iter()
        .all(|pattern| text_pattern(pattern, registry))
}

/// Whether one item's piece holding `data` gives one value an input of
/// `kind` takes.
pub(crate) fn takes_one(kind: &InputKind, data: &DataType, registry: &MimeRegistry) -> bool {
    match (kind, data) {
        (
            InputKind::Text,
            DataType::ShortText
            | DataType::LongText
            | DataType::Number { .. }
            | DataType::Toggle
            | DataType::Choice { .. },
        ) => true,
        (
            InputKind::Text,
            DataType::File {
                accepts,
                many: false,
                ..
            },
        ) => text_file(accepts, registry),
        (InputKind::Int, DataType::Number { whole: true }) => true,
        (InputKind::Float, DataType::Number { .. }) => true,
        (InputKind::Bool, DataType::Toggle) => true,
        (InputKind::Choice { options }, DataType::Choice { values }) => {
            values.iter().all(|value| options.contains(value))
        }
        (InputKind::Record, DataType::Data) => true,
        (
            InputKind::File { accepts },
            DataType::File {
                accepts: slot,
                many: false,
                ..
            },
        ) => overlap(accepts, slot),
        (InputKind::Path, DataType::File { many: false, .. }) => true,
        (InputKind::Duration | InputKind::Url, DataType::ShortText) => true,
        _ => false,
    }
}

/// Whether one item's piece holding `data` is itself a list of values an
/// input of `item` takes.
pub(crate) fn takes_list(item: &InputKind, data: &DataType) -> bool {
    match (item, data) {
        (InputKind::Text, DataType::TextList | DataType::Tags { .. }) => true,
        (InputKind::Record, DataType::Rows | DataType::Data) => true,
        (
            InputKind::File { accepts },
            DataType::File {
                accepts: slot,
                many: true,
                ..
            },
        ) => overlap(accepts, slot),
        (InputKind::Path, DataType::File { many: true, .. }) => true,
        _ => false,
    }
}

/// Whether an input of `kind` takes what `found` gives. A list takes a
/// piece that is a list of its item type, or one value of it, which gives
/// a list of one (so `frame.location.reference` joins the pictures of
/// `frame.characters.reference` in one list of references).
pub(crate) fn takes(kind: &InputKind, found: &Found, registry: &MimeRegistry) -> bool {
    let data = &found.piece.data;
    match (kind, found.listed) {
        (InputKind::List(item), _) => takes_one(item, data, registry) || takes_list(item, data),
        (_, true) => false,
        (_, false) => takes_one(kind, data, registry),
    }
}

/// Whether an input of `kind` takes the fixed `value`.
pub(crate) fn takes_fixed(kind: &InputKind, value: &InputValue) -> bool {
    match (kind, value) {
        (
            InputKind::Text
            | InputKind::Path
            | InputKind::Model
            | InputKind::Blueprint
            | InputKind::Duration
            | InputKind::Url,
            InputValue::Text(_),
        ) => true,
        (InputKind::Bool, InputValue::Bool(_)) => true,
        (InputKind::Int, InputValue::Int(_)) => true,
        (InputKind::Float, InputValue::Int(_) | InputValue::Float(_)) => true,
        (InputKind::Choice { options }, InputValue::Text(text)) => options.contains(text),
        (InputKind::List(item), InputValue::List(values)) => {
            values.iter().all(|value| takes_fixed(item, value))
        }
        (InputKind::Record, InputValue::Record(_)) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests;
