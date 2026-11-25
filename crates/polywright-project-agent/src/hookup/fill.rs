//! Filling a run's inputs from a picked item's pieces.
//!
//! [`fill`] reads each piece a hookup names into a typed value
//! ([`InputValue`]) and gathers the files that go with them
//! ([`FilledFile`]). What it hands back ([`Filled`]) is plain data: a later
//! step maps it onto the Leviath client's start call, one input value per
//! [`FilledInput`] and one attachment per [`FilledFile`].
//!
//! # The order of things
//!
//! - Inputs come in the order the blueprint declares them, and files in
//!   the order they were read, so the same item always fills the same way.
//! - A piece of the items a link to many gives is a list in the linked
//!   items' order: those that say where they come (their `order` field)
//!   first, by it, then the others as the item links them.
//! - A piece of the items that link to the picked one (`beat<frame.image`)
//!   is a list in those items' order: those that say where they come
//!   first, by it, then the others by id.
//! - A slot of many files gives them in the order the item's record lists
//!   them.
//! - A list filled from several pieces gets each piece's values in turn,
//!   in the order the hookup names the pieces, each in its own order
//!   above.
//!
//! # What an input gets
//!
//! - A fixed input (`[with]`) gets its value as written.
//! - A `file` input gets the name of an attached file; a list of files, a
//!   list of names. A `path` input gets the file's path in the project,
//!   which is its path in the run's working directory.
//! - A `text` input reading a text file gets the file's text.
//! - An input no piece fills, or whose piece is empty, gets PolyWright's
//!   own value when it is a conventional one ([`Asked`], and `spec`: the
//!   contract and spec of the piece the run's first artifact lands on).
//! - An input with no value is left out, which is a problem only when it
//!   is required.
//!
//! At most [`MAX_FILES`] files and [`MAX_BYTES`] bytes are attached, in
//! all: over every input and every piece of a list filled from several,
//! so the pieces named first are the ones handed over. A file past either,
//! of a type its input doesn't take, or that can't be read is left out and
//! listed ([`LeftOut`]), never dropped in silence.

use std::path::Path;

use leviath_core::mime::MimeRegistry;
use panel_spec::piece::{Piece, PieceSource};
use polywright_context::ItemStore;
use polywright_context::query::ORDER_FIELD;
use polywright_core::MARKER_DIR;
use polywright_core::hookup::{ANSWER, Hookup, InputPieces, InputValue, PieceRef};
use polywright_core::item::{ItemKey, ItemRecord, PartRef};
use polywright_core::kind::contracts::files::{self, Lookup};
use polywright_core::kind::{KindCatalog, KindId};
use serde_json::Value;

use super::check::resolve;
use super::{BlueprintShape, Found, InputDecl, InputKind, takes_list, takes_one};

/// The most files one run is handed.
pub const MAX_FILES: usize = crate::items::MAX_ATTACHED;

/// The most bytes of files one run is handed.
pub const MAX_BYTES: u64 = crate::items::MAX_ATTACHED_BYTES;

/// Where a run's inputs are read from: the project's kinds, mime types,
/// items and folder.
#[derive(Clone, Copy)]
pub struct Project<'a> {
    /// The project's kinds.
    pub catalog: &'a KindCatalog,
    /// The mime types it knows.
    pub registry: &'a MimeRegistry,
    /// Its items.
    pub store: &'a dyn ItemStore,
    /// Its folder, where its items' files are.
    pub root: &'a Path,
}

/// What whoever starts a run says in words, for the conventional inputs
/// no piece fills. Each goes only to a `text` input of its name that the
/// blueprint declares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Asked<'a> {
    /// The request, for the input `task`.
    pub task: Option<&'a str>,
    /// What the user added for this run, for the input `note`.
    pub note: Option<&'a str>,
    /// What the work centres on, for the input `focus`.
    pub focus: Option<&'a str>,
}

/// One run's inputs, filled.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filled {
    /// Each input that has a value, in the order the blueprint declares
    /// them.
    pub inputs: Vec<FilledInput>,
    /// The files to attach, in the order they were read. A `file` input's
    /// value names one by [`FilledFile::name`].
    pub files: Vec<FilledFile>,
    /// The files that were not handed over, and why.
    pub left_out: Vec<LeftOut>,
}

/// One input and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct FilledInput {
    /// The input's name.
    pub name: String,
    /// Its value.
    pub value: InputValue,
}

/// One file to attach to a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilledFile {
    /// The attachment's name, unique among the run's files: the file's
    /// own name, numbered when two files share one (`ref.png`,
    /// `ref-2.png`).
    pub name: String,
    /// The input it fills.
    pub input: String,
    /// Where it is in the project, relative to the project's root.
    pub path: String,
    /// Its mime type, as its item's record has it.
    pub mime: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its SHA-256.
    pub sha256: String,
    /// The context region to place it in: the one its input is bound to.
    pub region: Option<String>,
    /// Where its bytes come from.
    pub content: FileContent,
    /// What it is, for the model that reads it: `frame/f1: its picture`.
    pub caption: String,
}

/// Where an attached file's bytes come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileContent {
    /// The file at [`FilledFile::path`] in the run's working directory,
    /// which is a copy of the project.
    Project,
    /// These bytes: the file is kept on this machine alone
    /// (`.polywright/local/`), which no copy of the project holds.
    Bytes(Vec<u8>),
}

/// A file that was not handed to the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// The input it would have filled.
    pub input: String,
    /// Where it is in the project.
    pub path: String,
    /// Why it was left out, as the rest of a sentence about the file.
    pub why: String,
}

/// What the item `target` gives a run of the blueprint `shape` describes,
/// as `hookup` wires it: its input values and the files to attach.
///
/// `hookup` is checked first ([`super::check()`]), since the kinds may have
/// changed since it was saved. On refusal every problem is listed, each a
/// sentence that says what is wrong: an unsound hookup, an item of
/// another kind or that is not there, a piece holding what its input
/// can't take, or a required input with no value.
pub fn fill(
    hookup: &Hookup,
    shape: &BlueprintShape,
    project: &Project<'_>,
    target: &ItemKey,
    asked: &Asked<'_>,
) -> Result<Filled, Vec<String>> {
    let catalog = project.catalog;
    let (wired, problems) = resolve(hookup, shape, catalog, project.registry);
    if !problems.is_empty() {
        return Err(problems);
    }
    let Some(for_kind) = &hookup.for_kind else {
        return Err(vec![format!(
            "the agent `{}` works on the project as a whole, so it is started on no item, and \
             {target} was named",
            hookup.id
        )]);
    };
    if !catalog.is_a(target.kind.as_str(), for_kind.as_str()) {
        return Err(vec![format!(
            "the agent `{}` works on `{for_kind}` items, and {target} is a `{}`",
            hookup.id, target.kind
        )]);
    }
    let item = match project.store.load_item(target) {
        Ok(Some(item)) => item,
        Ok(None) => return Err(vec![format!("There is no item {target} in this project.")]),
        Err(error) => return Err(vec![unread(target, &error)]),
    };
    let mut filler = Filler {
        project: *project,
        files: Vec::new(),
        bytes: 0,
        left_out: Vec::new(),
        problems: Vec::new(),
    };
    let mut inputs = Vec::new();
    for input in &shape.inputs {
        let name = &input.name;
        let at = hookup.inputs.get(name);
        let value = match hookup.with.get(name) {
            Some(fixed) => Some(fixed.clone()),
            None => {
                let wired = at.zip(wired.inputs.get(name));
                let read = wired.and_then(|(at, found)| filler.read(input, at, found, &item));
                let load = |key: &ItemKey| project.store.load_item(key).ok().flatten();
                let held = (catalog, &item, &load as Lookup<'_>);
                read.or_else(|| conventional(input, (hookup, shape), held, asked))
            }
        };
        match (value, at) {
            (Some(value), _) => inputs.push(FilledInput {
                name: name.clone(),
                value,
            }),
            (None, _) if !input.required => {}
            (None, Some(at)) => {
                let left = filler
                    .left_out
                    .iter()
                    .rev()
                    .find(|left| left.input == *name);
                let why =
                    left.map(|left| format!(": {} was left out, since {}", left.path, left.why));
                filler.problems.push(format!(
                    "{target} has nothing in `{at}` for the required input `{name}`{}",
                    why.unwrap_or_default()
                ));
            }
            (None, None) => filler.problems.push(format!(
                "the required input `{name}` has no value for this run, and no piece of \
                 {target} is wired to it"
            )),
        }
    }
    match filler.problems.is_empty() {
        true => Ok(Filled {
            inputs,
            files: filler.files,
            left_out: filler.left_out,
        }),
        false => Err(filler.problems),
    }
}

/// What a run of `hookup`, an agent for the whole project
/// ([`Hookup::for_kind`] is `None`), is given: its fixed inputs, and the
/// conventional ones `asked` says, with `context` (the items it was handed,
/// in words) for a `context` input. It is checked first, as [`fill`]
/// checks; the problems, each a sentence, when it doesn't hold or a
/// required input has no value.
pub fn fill_project(
    hookup: &Hookup,
    shape: &BlueprintShape,
    asked: &Asked<'_>,
    context: Option<&str>,
) -> Result<Filled, Vec<String>> {
    let mut problems = super::check::project_check(hookup, shape);
    let mut inputs = Vec::new();
    for input in &shape.inputs {
        let name = input.name.as_str();
        let own = match (name, &input.kind) {
            ("task", InputKind::Text) => said(asked.task),
            ("note", InputKind::Text) => said(asked.note),
            ("focus", InputKind::Text) => said(asked.focus),
            ("context", InputKind::Text) => said(context),
            _ => None,
        };
        match hookup.with.get(name).cloned().or(own) {
            Some(value) => inputs.push(FilledInput {
                name: name.to_owned(),
                value,
            }),
            None if input.required => problems.push(format!(
                "the required input `{name}` has no value for this run: say it in the task's \
                 words, or set it in [with]"
            )),
            None => {}
        }
    }
    match problems.is_empty() {
        true => Ok(Filled {
            inputs,
            ..Filled::default()
        }),
        false => Err(problems),
    }
}

/// That the item `key` couldn't be read, and why.
fn unread(key: &ItemKey, error: &dyn std::fmt::Display) -> String {
    format!("PolyWright couldn't read the item {key}: {error}")
}

/// `text` as an input's value, unless it says nothing.
fn said(text: Option<&str>) -> Option<InputValue> {
    let text = text.filter(|text| !text.trim().is_empty())?;
    Some(InputValue::Text(text.to_owned()))
}

/// PolyWright's own value for `input`, when it is a conventional one of
/// the type that value has.
fn conventional(
    input: &InputDecl,
    (hookup, shape): (&Hookup, &BlueprintShape),
    (catalog, item, load): (&KindCatalog, &ItemRecord, Lookup<'_>),
    asked: &Asked<'_>,
) -> Option<InputValue> {
    match (input.name.as_str(), &input.kind) {
        ("task", InputKind::Text) => said(asked.task),
        ("note", InputKind::Text) => said(asked.note),
        ("focus", InputKind::Text) => said(asked.focus),
        ("spec", InputKind::Record) => spec(hookup, shape, catalog, item),
        // A text written whole as the answer is told its part whole: its
        // file's schema too, and for a map the tiles it is painted from.
        ("spec", InputKind::Text) if let Some(at) = hookup.outputs.get(ANSWER) => {
            let told = files::part_context(catalog, item, &at.piece, load);
            let told = told
                .and_then(Result::ok)
                .as_ref()
                .map(serde_json::to_string_pretty);
            told.and_then(Result::ok).map(InputValue::Text)
        }
        ("spec", InputKind::Text) => {
            let record = spec(hookup, shape, catalog, item)?;
            // A record of text and plain values always writes as JSON.
            let written = serde_json::to_string_pretty(&record).unwrap_or_default();
            Some(InputValue::Text(written))
        }
        _ => None,
    }
}

/// The contract and spec of the piece of `item` the run fills: the first
/// of the blueprint's artifacts that lands on a slot with a contract whose
/// spec is complete. A record of `piece`, `contract` and `spec`.
fn spec(
    hookup: &Hookup,
    shape: &BlueprintShape,
    catalog: &KindCatalog,
    item: &ItemRecord,
) -> Option<InputValue> {
    let mut landings = shape
        .artifacts
        .iter()
        .filter_map(|artifact| hookup.outputs.get(&artifact.name));
    landings.find_map(|at| {
        let part = catalog.part_spec(item.kind.as_str(), &at.piece, &item.fields)?;
        let part = part.ok()?;
        let values = InputValue::from_json(&part.spec);
        let record = [
            ("piece".to_owned(), InputValue::Text(at.piece.clone())),
            (
                "contract".to_owned(),
                InputValue::Text(part.contract.to_string()),
            ),
            (
                "spec".to_owned(),
                values.unwrap_or(InputValue::Record(Default::default())),
            ),
        ];
        Some(InputValue::Record(record.into()))
    })
}

/// Whether `value` holds nothing to hand over: a null or blank text.
fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        _ => false,
    }
}

/// The field value `value` as an input of `kind` takes it; `None` when it
/// is blank or not what the input takes.
fn scalar(kind: &InputKind, value: &Value) -> Option<InputValue> {
    if blank(value) {
        return None;
    }
    match (kind, value) {
        (InputKind::Int, _) => value.as_i64().map(InputValue::Int),
        (InputKind::Float, _) => value.as_f64().map(InputValue::Float),
        (InputKind::Bool, _) => value.as_bool().map(InputValue::Bool),
        (InputKind::Record, Value::Object(_)) => InputValue::from_json(value),
        (InputKind::Choice { options }, Value::String(text)) => options
            .contains(text)
            .then(|| InputValue::Text(text.clone())),
        (InputKind::Text | InputKind::Duration | InputKind::Url, Value::String(text)) => {
            Some(InputValue::Text(text.clone()))
        }
        (InputKind::Text, Value::Number(_) | Value::Bool(_)) => {
            Some(InputValue::Text(value.to_string()))
        }
        _ => None,
    }
}

/// Where `item` says it comes among its kind's items.
fn placed(item: &ItemRecord) -> Option<f64> {
    item.fields.get(ORDER_FIELD).and_then(Value::as_f64)
}

/// Put `items` in their order: those that say where they come first, by
/// it, then the others as they stand.
fn in_order(items: &mut [ItemRecord]) {
    items.sort_by(|a, b| {
        let (a, b) = (placed(a), placed(b));
        let unplaced = a.is_none().cmp(&b.is_none());
        unplaced.then(a.unwrap_or(0.0).total_cmp(&b.unwrap_or(0.0)))
    });
}

/// The reading of one item's pieces, with what it gathers on the way.
struct Filler<'a> {
    project: Project<'a>,
    /// The files attached so far.
    files: Vec<FilledFile>,
    /// Their bytes in all.
    bytes: u64,
    left_out: Vec<LeftOut>,
    problems: Vec<String>,
}

impl Filler<'_> {
    /// The items the piece `found` (which `at` names) is read from, for
    /// `item`: the item itself, the items it links to, or those that link
    /// to it.
    fn sources(&mut self, at: &PieceRef, found: &Found, item: &ItemRecord) -> Vec<ItemRecord> {
        match (&found.back, &at.link) {
            (Some((from, link)), _) => self.linking(item, from, link),
            (None, Some(link)) => self.linked(item, link),
            (None, None) => vec![item.clone()],
        }
    }

    /// The value the pieces `found` (which `pieces` name, in order) give
    /// `input` for `item`; `None` when they hold nothing. A list gets the
    /// values of every piece, put together in the order they are named.
    fn read(
        &mut self,
        input: &InputDecl,
        pieces: &InputPieces,
        found: &[Found],
        item: &ItemRecord,
    ) -> Option<InputValue> {
        let InputKind::List(each) = &input.kind else {
            // An input of one value is filled from one piece, which the
            // check found.
            let (at, found) = (pieces.first(), &found[0]);
            let sources = self.sources(at, found, item);
            return self.one(input, &input.kind, &found.piece, sources.first()?);
        };
        let mut values = Vec::new();
        for (at, found) in pieces.pieces().iter().zip(found) {
            let sources = self.sources(at, found, item);
            let piece = &found.piece;
            // Through a link to many, a piece that holds one value gives
            // one of the list's; a piece that is a list itself gives all of
            // its; and a piece of one value read from one item gives one.
            let single = match found.listed {
                true => takes_one(each, &piece.data, self.project.registry),
                false => !takes_list(each, &piece.data),
            };
            for source in &sources {
                match single {
                    true => values.extend(self.one(input, each, piece, source)),
                    false => values.extend(self.many(input, each, piece, source)),
                }
            }
        }
        (!values.is_empty()).then_some(InputValue::List(values))
    }

    /// The items `item` links to through `link`, in their order: those
    /// that say where they come first, by it, then the others as linked.
    /// One that is gone, or was merged away, is passed over.
    fn linked(&mut self, item: &ItemRecord, link: &str) -> Vec<ItemRecord> {
        let mut found = Vec::new();
        for to in item.refs.iter().filter(|to| to.name == link) {
            let key = to.key();
            match self.project.store.load_item(&key) {
                Ok(Some(record)) if record.tombstone.is_none() => found.push(record),
                Ok(_) => {}
                Err(error) => self.problems.push(unread(&key, &error)),
            }
        }
        in_order(&mut found);
        found
    }

    /// The `from` items that link to `item` through their link `link`, in
    /// their order: those that say where they come first, by it, then the
    /// others by id. One that was merged away is passed over.
    fn linking(&mut self, item: &ItemRecord, from: &KindId, link: &str) -> Vec<ItemRecord> {
        let key = item.key();
        let mut found = match self.project.store.load_items(from) {
            Ok(items) => items,
            Err(error) => {
                let problem = format!("PolyWright couldn't read the `{from}` items: {error}");
                self.problems.push(problem);
                Vec::new()
            }
        };
        let leads = |other: &ItemRecord| {
            let mut links = other.refs.iter();
            links.any(|to| to.name == link && to.key() == key)
        };
        found.retain(|other| other.tombstone.is_none() && leads(other));
        found.sort_by(|a, b| a.id.0.cmp(&b.id.0));
        in_order(&mut found);
        found
    }

    /// The one value `source`'s piece `piece` gives an input of `kind`.
    fn one(
        &mut self,
        input: &InputDecl,
        kind: &InputKind,
        piece: &Piece,
        source: &ItemRecord,
    ) -> Option<InputValue> {
        if piece.source == PieceSource::Field {
            let catalog = self.project.catalog;
            let value = catalog.field_value(source.kind.as_str(), &source.fields, &piece.name)?;
            return self.field(input, kind, (source, piece), value);
        }
        let part = self.parts(source, &piece.name).into_iter().next()?;
        self.file(input, kind, source, &part)
    }

    /// Every value `source`'s piece `piece`, a list itself, gives a list
    /// input of `each`.
    fn many(
        &mut self,
        input: &InputDecl,
        each: &InputKind,
        piece: &Piece,
        source: &ItemRecord,
    ) -> Vec<InputValue> {
        if piece.source != PieceSource::Field {
            let parts = self.parts(source, &piece.name);
            let files = parts.iter();
            return files
                .filter_map(|part| self.file(input, each, source, part))
                .collect();
        }
        let catalog = self.project.catalog;
        let held = catalog.field_value(source.kind.as_str(), &source.fields, &piece.name);
        let values: Vec<&Value> = match held {
            Some(Value::Array(values)) => values.iter().collect(),
            // A data piece holding one record gives a list of one.
            Some(other) => vec![other],
            None => Vec::new(),
        };
        let values = values.into_iter();
        values
            .filter_map(|value| self.field(input, each, (source, piece), value))
            .collect()
    }

    /// The field value `value` of `source`'s piece as an input of `kind`
    /// takes it. What is there but is not what the input takes is a
    /// problem.
    fn field(
        &mut self,
        input: &InputDecl,
        kind: &InputKind,
        (source, piece): (&ItemRecord, &Piece),
        value: &Value,
    ) -> Option<InputValue> {
        let read = scalar(kind, value);
        if read.is_none() && !blank(value) {
            self.problems.push(format!(
                "{} holds {value} in `{}`, and the input `{}` takes {}",
                source.key(),
                piece.name,
                input.name,
                kind.said()
            ));
        }
        read
    }

    /// The files in `source`'s slot `slot` that are still in the project,
    /// in the order its record lists them.
    fn parts(&self, source: &ItemRecord, slot: &str) -> Vec<PartRef> {
        let root = self.project.root;
        let parts = source.parts.iter();
        parts
            .filter(|part| part.slot == slot && !part.is_orphaned(root))
            .cloned()
            .collect()
    }

    /// The value `source`'s file `part` gives an input of `kind`: an
    /// attachment's name, its path, or its text.
    fn file(
        &mut self,
        input: &InputDecl,
        kind: &InputKind,
        source: &ItemRecord,
        part: &PartRef,
    ) -> Option<InputValue> {
        let path = part.path.as_str();
        let local = path.starts_with(&format!("{MARKER_DIR}/local/"));
        let on_disk = self.project.root.join(path);
        match kind {
            InputKind::File { accepts } => {
                if let Some(why) = self.unfit(accepts, part) {
                    return self.leave(input, part, why);
                }
                let content = match local {
                    false => FileContent::Project,
                    true => match std::fs::read(&on_disk) {
                        Ok(bytes) => FileContent::Bytes(bytes),
                        Err(error) => return self.leave(input, part, unreadable(&error)),
                    },
                };
                let name = self.unique(part.path.file_name());
                self.bytes += part.blob.size;
                self.files.push(FilledFile {
                    name: name.clone(),
                    input: input.name.clone(),
                    path: path.to_owned(),
                    mime: part.blob.mime_type.as_str().to_owned(),
                    size: part.blob.size,
                    sha256: part.blob.sha256.clone(),
                    region: input.region.clone(),
                    content,
                    caption: format!("{}: its {}", source.key(), part.slot),
                });
                Some(InputValue::Text(name))
            }
            InputKind::Path if local => {
                let why = "it is kept on this machine alone, so it is not in the run's copy of \
                           the project";
                self.leave(input, part, why.to_owned())
            }
            InputKind::Path => Some(InputValue::Text(path.to_owned())),
            // A text input reading a text file.
            _ => match std::fs::read_to_string(&on_disk) {
                Ok(text) => said(Some(&text)),
                Err(error) => self.leave(input, part, unreadable(&error)),
            },
        }
    }

    /// Why `part` can't be attached to an input that takes `accepts`, if
    /// it can't: its type, or what one run is handed at most.
    fn unfit(&self, accepts: &[String], part: &PartRef) -> Option<String> {
        let mime = &part.blob.mime_type;
        if !accepts.is_empty() && !mime.matches_any(accepts) {
            return Some(format!(
                "it is {mime}, and the input takes {}",
                accepts.join(", ")
            ));
        }
        if self.files.len() >= MAX_FILES {
            return Some(format!("at most {MAX_FILES} files go with one run"));
        }
        if self.bytes + part.blob.size > MAX_BYTES {
            let megabytes = MAX_BYTES / (1024 * 1024);
            return Some(format!("at most {megabytes} MB of files go with one run"));
        }
        None
    }

    /// Note that `part` was not handed to `input`, since `why`. Always
    /// `None`: the file gives no value.
    fn leave(&mut self, input: &InputDecl, part: &PartRef, why: String) -> Option<InputValue> {
        self.left_out.push(LeftOut {
            input: input.name.clone(),
            path: part.path.as_str().to_owned(),
            why,
        });
        None
    }

    /// `base`, a file's name, made unique among the files attached so far
    /// by a number before its extension.
    fn unique(&self, base: &str) -> String {
        let taken = |name: &str| self.files.iter().any(|file| file.name == name);
        if !taken(base) {
            return base.to_owned();
        }
        let (stem, extension) = match base.rsplit_once('.') {
            Some((stem, extension)) => (stem, format!(".{extension}")),
            None => (base, String::new()),
        };
        let mut numbered = (2..).map(|n| format!("{stem}-{n}{extension}"));
        numbered.find(|name| !taken(name)).unwrap_or_default()
    }
}

/// That a file couldn't be read, as the rest of a sentence about it.
fn unreadable(error: &std::io::Error) -> String {
    format!("it couldn't be read ({error})")
}

#[cfg(test)]
mod tests;
