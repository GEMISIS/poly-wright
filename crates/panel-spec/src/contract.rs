//! Part contracts: what the file in a kind's part slot holds, and the
//! parameters it is made and read by.
//!
//! A mime type says how a file is encoded; a contract says what is in it.
//! Every part slot of a project kind names one, as `<id>@<version>`
//! (`tile_sheet@1`), and every reader and writer of the part holds to that
//! one shape: a view reads it, a generator makes it, landing checks it, and
//! a file that does not fit shows as invalid, never reinterpreted.
//!
//! Each contract has a **spec**: the parameters needed to make and read the
//! part (a tile sheet's tile size and its tiles, a sprite's frame size and
//! states, a map's size and the tile set it draws from). The spec lives in
//! the model, not in prose: a kind gives its values (its slot's `spec`),
//! an item may give its own as fields, and both are checked against the
//! contract's [`Contract::spec_schema`]. The spec is authoritative; a brief
//! written for a model is generated from it.
//!
//! Each contract also has its file's shape: a JSON Schema for a JSON part
//! ([`Contract::file_schema`]) and semantic checks no schema says (every
//! cell names a tile of the linked set, entities lie on the grid, a sheet is
//! exactly its tile grid), or a picture's exact size. Both kinds of problem
//! are [`ContractError`]s: where, what was expected, what was there, and
//! how to fix it.
//!
//! The schemas are in the subset [`crate::schema`] checks, kept as JSON
//! Schema so other tools (typed adapters) can be generated from them
//! ([`schemas`]). Nothing here is specific to an engine or a file format a
//! tool reads: a contract describes content (a grid of named tiles, a sheet
//! of frames, a record of values).
//!
//! A file is held to its contract by [`check`], the one entry point every
//! caller (landing, a proposal, the gap review, a view) goes through: it
//! takes what the file *is*, measured ([`FileFacts`]), what the check needs
//! of other items ([`Linked`]) and the resolved spec, and dispatches to the
//! contract's own rules, so everyone says the same of the same file.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::pointer;
use crate::schema;

pub mod image;
pub mod media;
pub mod sprite;
pub mod tile_map;
pub mod tile_sheet;
pub mod values;

/// The version every contract is at now.
pub const VERSION: u32 = 1;

/// Which contract a part holds to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Contract {
    /// One still picture of an exact size.
    Image,
    /// One picture that is a grid of named tiles of one size.
    TileSheet,
    /// A sheet of frames, one row per named state, and its JSON index.
    SpriteAnimation,
    /// A grid of cells, each a tile of a linked tile sheet or empty, and
    /// the things placed on it.
    TileMap,
    /// The item's values file: a JSON object of its fields.
    Values,
    /// Any other JSON written whole, of the JSON Schema its spec gives.
    Data,
    /// A sound.
    Audio,
    /// A clip.
    Video,
    /// A 3D model.
    Model3d,
    /// Text read as text: a script, notes.
    Text,
    /// Source code.
    Code,
}

/// Every contract, in the order [`Contract::id`] lists them.
pub const ALL: [Contract; 11] = [
    Contract::Image,
    Contract::TileSheet,
    Contract::SpriteAnimation,
    Contract::TileMap,
    Contract::Values,
    Contract::Data,
    Contract::Audio,
    Contract::Video,
    Contract::Model3d,
    Contract::Text,
    Contract::Code,
];

/// When a spec is checked, which decides which of its parameters must be
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Designing the kind: the parameters every item of it shares.
    Kind,
    /// Making or reading one item's part: every parameter.
    Make,
}

/// One problem with a spec or a part's file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractError {
    /// A JSON Pointer into what was checked (the spec, or the file), `""`
    /// for the whole of it.
    pub pointer: String,
    /// What the contract expects there.
    pub expected: String,
    /// What is there.
    pub actual: String,
    /// How to fix it, in a sentence.
    pub fix: String,
    /// The spec's parameters whose values a file is held to here, when one
    /// of them is the reason it is refused (`seconds` for a sound's length,
    /// `width` and `height` for a picture's size); empty otherwise. Whoever
    /// knows the kind and the item says who sets each one: the item, by a
    /// field of its own, or the kind, for every item.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<String>,
    /// Which way what was measured falls outside what it is held to, when
    /// that is the problem (a sound shorter or longer than its spec
    /// admits); `None` otherwise. Two findings off the same way at the same
    /// check are the same shortfall, whatever each measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<Off>,
}

/// Which way a measured value falls outside what it is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Off {
    /// Less than it admits: a sound too short.
    Under,
    /// More than it admits: a sound too long.
    Over,
}

impl ContractError {
    /// The problem at `pointer`.
    pub fn new(pointer: &str, expected: impl Into<String>, actual: impl Into<String>) -> Self {
        Self {
            pointer: pointer.to_owned(),
            expected: expected.into(),
            actual: actual.into(),
            fix: String::new(),
            params: Vec::new(),
            off: None,
        }
    }

    /// It, its measured value `off` the way given ([`ContractError::off`]).
    #[must_use]
    pub fn off(mut self, off: Off) -> Self {
        self.off = Some(off);
        self
    }

    /// It, with how to fix it.
    #[must_use]
    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = fix.into();
        self
    }

    /// It, held to the spec's `params` ([`ContractError::params`]).
    #[must_use]
    pub fn held_by(mut self, params: &[&str]) -> Self {
        self.params = params.iter().map(|param| (*param).to_owned()).collect();
        self
    }

    /// It, its pointer under `base`.
    #[must_use]
    pub fn under(mut self, base: &str) -> Self {
        self.pointer = format!("{base}{}", self.pointer);
        self
    }
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = match self.pointer.is_empty() {
            true => "the whole".to_owned(),
            false => self.pointer.clone(),
        };
        let fix = match self.fix.is_empty() {
            true => String::new(),
            false => format!(". {}", self.fix),
        };
        write!(
            f,
            "at {at}: expected {}, found {}{fix}",
            self.expected, self.actual
        )
    }
}

/// `errors`, one a line.
pub fn lines(errors: &[ContractError]) -> String {
    errors
        .iter()
        .map(ContractError::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The schema errors `found` gives for `value`, as contract errors: what
/// the schema says, and what the value holds there.
pub fn from_schema(found: Vec<schema::FieldError>, value: &Value) -> Vec<ContractError> {
    found
        .into_iter()
        .map(|error| {
            let actual = value
                .pointer(&error.pointer)
                .map_or_else(|| "nothing".to_owned(), pointer::describe);
            ContractError::new(&error.pointer, error.message, actual)
        })
        .collect()
}

/// A contract and its version, as a part slot names it: `tile_sheet@1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContractRef {
    /// The contract.
    pub contract: Contract,
    /// Its version.
    pub version: u32,
}

impl ContractRef {
    /// `contract` at the current [`VERSION`].
    pub const fn current(contract: Contract) -> Self {
        Self {
            contract,
            version: VERSION,
        }
    }

    /// What `text` names: `<id>@<version>`, the id one of [`ALL`]'s and
    /// the version one there is. The message says what to write instead.
    pub fn parse(text: &str) -> Result<Self, String> {
        let ids = ALL.map(Contract::id).join(", ");
        let (id, version) = text.trim().split_once('@').ok_or_else(|| {
            format!("{text:?} names no contract version: write <id>@{VERSION}, one of {ids}")
        })?;
        let contract = Contract::from_id(id)
            .ok_or_else(|| format!("{id:?} is not a contract: use one of {ids}"))?;
        match version.parse::<u32>() {
            Ok(VERSION) => Ok(Self::current(contract)),
            _ => Err(format!(
                "{text:?}: {id} has only version {VERSION}; write {id}@{VERSION}"
            )),
        }
    }
}

impl fmt::Display for ContractRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.contract.id(), self.version)
    }
}

impl TryFrom<String> for ContractRef {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<ContractRef> for String {
    fn from(contract: ContractRef) -> Self {
        contract.to_string()
    }
}

/// A positive whole number no bigger than `most`.
fn whole(most: u32, description: &str) -> Value {
    json!({"type": "integer", "minimum": 1, "maximum": most, "description": description})
}

/// What is wrong with the names in `list`, an array of objects with a
/// `name` (`what` each is, such as `tile`) at `base`: each is named once.
fn unique_names(list: &Value, base: &str, what: &str) -> Vec<ContractError> {
    let names: Vec<&str> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["name"].as_str())
        .collect();
    names
        .iter()
        .enumerate()
        .filter(|(at, name)| names[..*at].contains(name))
        .map(|(at, name)| {
            ContractError::new(
                &format!("{base}/{at}/name"),
                format!("a name no other {what} has"),
                format!("{name:?} again"),
            )
            .fix(format!("give each {what} its own name"))
        })
        .collect()
}

/// A switch, `default` when left out.
fn switch(default: bool, description: &str) -> Value {
    json!({"type": "boolean", "default": default, "description": description})
}

/// The pattern a node id (a tile's, a state's, an entity's name) matches.
pub const NAME_PATTERN: &str = "^[a-z][a-z0-9_-]{0,63}$";

impl Contract {
    /// Its id, as a slot names it.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::TileSheet => "tile_sheet",
            Self::SpriteAnimation => "sprite_animation",
            Self::TileMap => "tile_map",
            Self::Values => "values",
            Self::Data => "data",
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Model3d => "model3d",
            Self::Text => "text",
            Self::Code => "code",
        }
    }

    /// The contract `id` names.
    pub fn from_id(id: &str) -> Option<Self> {
        ALL.into_iter().find(|contract| contract.id() == id.trim())
    }

    /// What it is, in a sentence, for an agent choosing one.
    pub const fn summary(self) -> &'static str {
        match self {
            Self::Image => "one still picture made at exactly width x height pixels",
            Self::TileSheet => {
                "one picture that is exactly a grid of tile_size tiles, the spec's `tiles` in \
                 order, row by row, `columns` to a row; each tile drawn alone and packed by \
                 PolyWright"
            }
            Self::SpriteAnimation => {
                "an animated picture: a JSON index and one sheet, one row per state, its \
                 frames left to right, every frame frame_size"
            }
            Self::TileMap => {
                "a JSON grid of width x height cells, each the name of a tile of the linked \
                 tile sheet or null, and the entities placed on it; `fill` says how much of it \
                 an agent builds, and an entity's `placed` where one stands"
            }
            Self::Values => "the item's values for the project's code: a JSON object of its fields",
            Self::Data => {
                "any other JSON written whole, held to the JSON Schema its spec's `schema` gives"
            }
            Self::Audio => "a sound (its slot's purpose says what for)",
            Self::Video => "a clip of width x height pixels",
            Self::Model3d => "a 3D model",
            Self::Text => "text read as text, such as a script or notes",
            Self::Code => "source code",
        }
    }

    /// The mime patterns its files have; a slot takes these or narrower.
    pub const fn accepts(self) -> &'static [&'static str] {
        match self {
            Self::Image | Self::TileSheet => &["image/*"],
            Self::SpriteAnimation => &["image/*", "application/json"],
            Self::TileMap | Self::Values | Self::Data => &["application/json"],
            Self::Audio => &["audio/*"],
            Self::Video => &["video/*"],
            Self::Model3d => &["model/*"],
            Self::Text => &["text/*"],
            Self::Code => &["text/*", "application/*"],
        }
    }

    /// Whether its file is JSON written whole, checked against
    /// [`Contract::file_schema`] when written.
    pub const fn is_json(self) -> bool {
        matches!(self, Self::TileMap | Self::Values | Self::Data)
    }

    /// The list of its spec whose elements are each named once (a tile
    /// sheet's `tiles`, a sprite's `states`, a picture set's `pieces`),
    /// when it has one: a kind's field for it is marked so
    /// ([`schema::UNIQUE_MARK`]), and an item that names one twice is
    /// refused when it is saved, not when its part is made.
    pub fn named_once(self) -> Option<&'static str> {
        match self {
            Self::Image => Some("pieces"),
            Self::TileSheet => Some("tiles"),
            Self::SpriteAnimation => Some("states"),
            _ => None,
        }
    }

    /// The parameters it is made and read by, as a JSON Schema object.
    pub fn spec_schema(self) -> Value {
        let properties = match self {
            Self::Image => json!({
                "width": whole(image::MAX_SIDE, "Its width in pixels."),
                "height": whole(image::MAX_SIDE, "Its height in pixels."),
                "alpha": switch(false, "Whether its background is transparent."),
                "pixel_art": switch(false, "Whether it is pixel art, scaled with hard edges."),
                "pieces": image::pieces_schema(),
            }),
            Self::TileSheet => tile_sheet::spec_properties(),
            Self::SpriteAnimation => sprite::spec_properties(),
            Self::TileMap => tile_map::spec_properties(),
            Self::Values | Self::Model3d => json!({}),
            Self::Data => json!({
                "schema": {"type": "object",
                           "description": "The JSON Schema its file holds to, in the subset PolyWright checks."},
            }),
            Self::Audio => json!({
                "loop": switch(false, "Whether it loops seamlessly."),
                "seconds": {"type": "number", "exclusiveMinimum": 0, "maximum": 3600,
                            "description": format!("About how long it lasts. {}", media::tolerance_words())},
            }),
            Self::Video => json!({
                "width": whole(image::MAX_SIDE, "Its width in pixels."),
                "height": whole(image::MAX_SIDE, "Its height in pixels."),
                "seconds": {"type": "number", "exclusiveMinimum": 0, "maximum": 3600,
                            "description": format!("About how long it lasts. {}", media::tolerance_words())},
            }),
            Self::Text => json!({
                "format": {"type": "string", "description": "Its mime type, such as text/markdown."},
            }),
            Self::Code => json!({
                "language": {"type": "string", "description": "Its language, such as rust."},
            }),
        };
        json!({
            "type": "object",
            "properties": properties,
            "additionalProperties": false,
        })
    }

    /// The parameters a kind must give (every item shares them), and those
    /// an item must have before its part is made or read.
    pub const fn required(self, need: Need) -> &'static [&'static str] {
        match (self, need) {
            (Self::Image | Self::Video, _) => &["width", "height"],
            (Self::TileSheet, Need::Kind) => &["tile_size"],
            (Self::TileSheet, Need::Make) => &["tile_size", "tiles"],
            (Self::SpriteAnimation, _) => &["frame_size", "states"],
            (Self::TileMap, _) => &["width", "height", "tileset"],
            (Self::Data, _) => &["schema"],
            _ => &[],
        }
    }

    /// Every parameter of its spec, in the order a person reads them: its
    /// size first (a width beside its height), then how it is made, and
    /// its lists last. A schema's properties have no order of their own,
    /// so a form over them follows this one.
    pub const fn params(self) -> &'static [&'static str] {
        match self {
            Self::Image => &["width", "height", "alpha", "pixel_art", "pieces"],
            Self::TileSheet => &["tile_size", "columns", "alpha", "pixel_art", "tiles"],
            Self::SpriteAnimation => &[
                "frame_size",
                "fps",
                "facing",
                "alpha",
                "pixel_art",
                "storage",
                "states",
            ],
            Self::TileMap => &["width", "height", "tileset", "fill", "entities"],
            Self::Values | Self::Model3d => &[],
            Self::Data => &["schema"],
            Self::Audio => &["seconds", "loop"],
            Self::Video => &["width", "height", "seconds"],
            Self::Text => &["format"],
            Self::Code => &["language"],
        }
    }

    /// The parameters only a kind gives, never an item: what links the
    /// part to others (a map's `tileset` names one of the kind's refs).
    pub const fn kind_only(self) -> &'static [&'static str] {
        match self {
            Self::TileMap => &["tileset"],
            Self::Data => &["schema"],
            _ => &[],
        }
    }

    /// The parameters whose value names one of the kind's refs, through
    /// which the part is read: a map's `tileset` names the link to the set
    /// whose tiles its cells name. What the link points at is part of what
    /// the part is held to.
    pub const fn links(self) -> &'static [&'static str] {
        match self {
            Self::TileMap => &["tileset"],
            _ => &[],
        }
    }

    /// The other names a kind's field might give its spec's `param`,
    /// meaning the same: a sound's or clip's `seconds` is its `length` or
    /// `duration`. An item sets a parameter only by the field its own name
    /// gives, so a field of one of these names sets nothing, which the
    /// kind's design check says. Empty for a parameter with no other name.
    pub fn other_names(self, param: &str) -> &'static [&'static str] {
        match (self, param) {
            (Self::Audio | Self::Video, "seconds") => &["length", "duration"],
            (Self::Audio, "loop") => &["looping", "loops"],
            _ => &[],
        }
    }

    /// The JSON Schema its file holds to, for a JSON part (the tile map,
    /// the values file) or a sprite's index; `None` for media.
    pub fn file_schema(self) -> Option<Value> {
        match self {
            Self::TileMap => Some(tile_map::file_schema()),
            Self::SpriteAnimation => Some(sprite::index_schema()),
            Self::Values => Some(json!({"type": "object"})),
            Self::Data => Some(json!({"description": "The schema its spec's `schema` gives."})),
            _ => None,
        }
    }
}

/// Every contract's schemas, by `<id>@<version>`: `{summary, accepts,
/// spec, required_by_kind, required_to_make, file}`, for an agent choosing
/// a contract and for generating typed readers.
pub fn schemas() -> Value {
    let all: Map<String, Value> = ALL
        .into_iter()
        .map(|contract| {
            let entry = json!({
                "summary": contract.summary(),
                "accepts": contract.accepts(),
                "spec": contract.spec_schema(),
                "required_by_kind": contract.required(Need::Kind),
                "required_to_make": contract.required(Need::Make),
                "file": contract.file_schema(),
            });
            (ContractRef::current(contract).to_string(), entry)
        })
        .collect();
    Value::Object(all)
}

/// `layers` (contract-wide first, then a kind's values, then an item's)
/// merged into one spec for `contract`, unchecked: each parameter the last
/// layer's that gives it (a null gives nothing), with the schema's
/// defaults for the rest, each value in the form the schema takes
/// ([`tidied`]). What [`resolve`] checks, and what a part is held to.
pub fn layered(contract: Contract, layers: &[&Map<String, Value>]) -> Map<String, Value> {
    let schema = contract.spec_schema();
    let mut spec = Map::new();
    for (name, property) in schema["properties"].as_object().into_iter().flatten() {
        if let Some(default) = property.get("default") {
            spec.insert(name.clone(), default.clone());
        }
    }
    for layer in layers {
        for (name, value) in *layer {
            if !value.is_null() {
                spec.insert(name.clone(), tidy(&schema["properties"][name], value));
            }
        }
    }
    spec
}

/// `spec`'s values for `contract`, each in the form its schema takes where
/// what was written means one thing only: a list of named things given as
/// bare names (a map's `entities` as `["start", "goal"]`) is each as
/// `{"name": ..}`, and a whole number given as text (`"16"`, or a square
/// size, `"16x16"`) is the number. Anything else is left for the schema to
/// refuse. A kind keeps its spec tidied, so every reader sees one form.
///
/// Live, a level's map was proposed as a `tile_map@1` with its entities as
/// bare names, the form the tool's own description showed; it was refused,
/// and the proposal came back as free-form `data@1`, drawn as text.
pub fn tidied(contract: Contract, spec: &Map<String, Value>) -> Map<String, Value> {
    let schema = contract.spec_schema();
    spec.iter()
        .map(|(name, value)| (name.clone(), tidy(&schema["properties"][name], value)))
        .collect()
}

/// `value` in the form `property` (a spec parameter's schema) takes. See
/// [`tidied`].
fn tidy(property: &Value, value: &Value) -> Value {
    let named = property["items"]["required"] == json!(["name"]);
    match (property["type"].as_str(), value) {
        (Some("array"), Value::Array(elements)) if named => elements
            .iter()
            .map(|element| match element {
                Value::String(name) => json!({"name": name}),
                other => other.clone(),
            })
            .collect(),
        (Some("integer"), Value::String(text)) => match whole_of(text) {
            Some(number) => Value::from(number),
            None => value.clone(),
        },
        _ => value.clone(),
    }
}

/// The whole number `text` says: its digits, or the side of a square size
/// (`16x16`).
fn whole_of(text: &str) -> Option<u64> {
    let (width, height) = text.split_once('x').unwrap_or((text, text));
    let side = width.trim().parse::<u64>().ok()?;
    (height.trim().parse::<u64>().ok()? == side).then_some(side)
}

/// [`layered`], then checked for `need`: the schema, the parameters
/// `need` requires, and the contract's own rules.
pub fn resolve(
    contract: Contract,
    layers: &[&Map<String, Value>],
    need: Need,
) -> Result<Value, Vec<ContractError>> {
    let schema = contract.spec_schema();
    let spec = Value::Object(layered(contract, layers));
    let mut errors = from_schema(schema::validate(&schema, &spec), &spec);
    for name in contract.required(need) {
        if spec.get(*name).is_none() {
            let error = ContractError::new(&format!("/{name}"), format!("its {name}"), "nothing")
                .fix(format!(
                    "give the part's spec its {name}: {}",
                    schema["properties"][name]["description"]
                        .as_str()
                        .unwrap_or_default()
                ));
            errors.push(error);
        }
    }
    if errors.is_empty() {
        errors = match contract {
            Contract::Image => image::check_spec(&spec),
            Contract::TileSheet => tile_sheet::check_spec(&spec),
            Contract::SpriteAnimation => sprite::check_spec(&spec),
            Contract::Data => match schema::check(&spec["schema"]) {
                Ok(()) => Vec::new(),
                Err(error) => vec![
                    ContractError::new(
                        &format!("/schema{}", error.pointer),
                        "a JSON Schema PolyWright checks",
                        error.message,
                    )
                    .fix("use only the JSON Schema keywords PolyWright reads"),
                ],
            },
            _ => Vec::new(),
        };
    }
    match errors.is_empty() {
        true => Ok(spec),
        false => Err(errors),
    }
}

/// `spec` in words, for a brief: `width 64, height 64, alpha true`.
pub fn describe(spec: &Value) -> String {
    spec.as_object()
        .into_iter()
        .flatten()
        .map(|(name, value)| format!("{name} {}", compact(value)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `value` as one line of JSON, a string bare.
fn compact(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The structured context a task that makes or reads a part is given: the
/// contract, its resolved spec and its file's schema, as one JSON object.
pub fn context(contract: ContractRef, slot: &str, spec: &Value) -> Value {
    json!({
        "slot": slot,
        "contract": contract.to_string(),
        "summary": contract.contract.summary(),
        "spec": spec,
        "file_schema": contract.contract.file_schema(),
    })
}

/// What a file *is*, measured from its bytes, never declared: what a
/// check holds to its contract's spec.
#[derive(Debug, Clone, PartialEq)]
pub enum FileFacts {
    /// A picture: its size, and whether it has an alpha channel.
    Image {
        /// Its width in pixels.
        width: u32,
        /// Its height in pixels.
        height: u32,
        /// Whether it has an alpha channel.
        alpha: bool,
    },
    /// A sound: how long it runs, and how it is sampled.
    Audio {
        /// How long it runs.
        seconds: f64,
        /// How many channels it has.
        channels: u32,
        /// Its sample rate, in hertz.
        sample_rate: u32,
    },
    /// A clip: its display size and how long it runs.
    Video {
        /// Its width in pixels.
        width: u32,
        /// Its height in pixels.
        height: u32,
        /// How long it runs.
        seconds: f64,
    },
    /// The set of pictures a part that keeps many holds: the name of each
    /// piece it has a file of ([`image::piece_name`]), one for each file.
    Pieces(Vec<String>),
    /// A JSON file, parsed.
    Json(Value),
    /// Anything else: only its type is known.
    Other {
        /// Its mime type.
        mime: String,
    },
}

impl FileFacts {
    /// The family of mime type it is (`image`, `audio`, `video`,
    /// `application` for JSON), and its subtype when that is known.
    fn mime(&self) -> (&str, Option<&str>) {
        match self {
            Self::Image { .. } | Self::Pieces(_) => ("image", None),
            Self::Audio { .. } => ("audio", None),
            Self::Video { .. } => ("video", None),
            Self::Json(_) => ("application", Some("json")),
            Self::Other { mime } => mime
                .split_once('/')
                .map_or((mime.as_str(), None), |(family, sub)| (family, Some(sub))),
        }
    }

    /// Whether it is a file of the mime pattern `pattern` (`image/*`,
    /// `application/json`).
    fn is(&self, pattern: &str) -> bool {
        let (family, sub) = self.mime();
        match pattern.split_once('/') {
            Some((want, "*")) => want == family,
            Some((want, want_sub)) => want == family && sub == Some(want_sub),
            None => false,
        }
    }

    /// How long it runs, for a sound or a clip; `None` for anything else.
    pub fn seconds(&self) -> Option<f64> {
        match self {
            Self::Audio { seconds, .. } | Self::Video { seconds, .. } => Some(*seconds),
            _ => None,
        }
    }

    /// It in words, as what was found.
    pub fn describe(&self) -> String {
        match self {
            Self::Image {
                width,
                height,
                alpha,
            } => format!(
                "a {width}x{height} picture {}",
                match alpha {
                    true => "with an alpha channel",
                    false => "without an alpha channel",
                }
            ),
            Self::Audio {
                seconds,
                channels,
                sample_rate,
            } => format!("a {seconds:.1} s sound, {channels} channels at {sample_rate} Hz"),
            Self::Video {
                width,
                height,
                seconds,
            } => format!("a {width}x{height} clip of {seconds:.1} s"),
            Self::Pieces(names) => format!("pictures of the pieces {}", names.join(", ")),
            Self::Json(value) => format!("JSON: {}", pointer::describe(value)),
            Self::Other { mime } => format!("a file of {mime}"),
        }
    }
}

/// What a check needs of other items than the one whose file it checks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Linked {
    /// The names of the tiles of the tile set a map's cells name, in
    /// order; `None` leaves the cells' names unchecked.
    pub tiles: Option<Vec<String>>,
    /// The fields schema of the kind whose values file is checked; `None`
    /// takes any members.
    pub fields: Option<Value>,
    /// The measured size of the sheet a sprite's index places its frames
    /// in; `None` leaves the frames' places unchecked.
    pub sheet: Option<(u32, u32)>,
}

/// The problem with a file held to `contract` that is not a file it takes.
fn wrong_kind(contract: ContractRef, facts: &FileFacts) -> ContractError {
    ContractError::new(
        "",
        format!(
            "a file {contract} takes ({})",
            contract.contract.accepts().join(", ")
        ),
        facts.describe(),
    )
    .fix("hand the part a file of a type its contract takes")
}

/// The problem with a spec that doesn't read as `contract`'s.
fn unreadable_spec(contract: ContractRef) -> ContractError {
    ContractError::new("", format!("a {contract} spec"), "one it can't read").fix(
        "resolve the part's spec first: the contract's defaults, the kind's values, the item's",
    )
}

/// `facts` as a picture (its size and whether it has an alpha channel),
/// or the problem that it is no picture for `contract`.
fn picture(
    contract: ContractRef,
    facts: &FileFacts,
) -> Result<(u32, u32, bool), Box<ContractError>> {
    match facts {
        FileFacts::Image {
            width,
            height,
            alpha,
        } => Ok((*width, *height, *alpha)),
        other => Err(Box::new(wrong_kind(contract, other))),
    }
}

/// `facts` as a JSON document, or the problem that it is none for
/// `contract`.
fn document(contract: ContractRef, facts: &FileFacts) -> Result<&Value, Box<ContractError>> {
    match facts {
        FileFacts::Json(doc) => Ok(doc),
        other => Err(Box::new(wrong_kind(contract, other))),
    }
}

/// What is wrong with a file that is `facts`, held to `contract` by
/// `spec` (resolved, [`resolve`]) with `linked` from the items around it:
/// nothing when it holds to its contract. The one way a file is checked.
pub fn check(
    contract: ContractRef,
    spec: &Value,
    facts: &FileFacts,
    linked: &Linked,
) -> Vec<ContractError> {
    let found = match contract.contract {
        Contract::Image => match facts {
            FileFacts::Pieces(names) => Ok(image::check_pieces(spec, names)),
            _ => picture(contract, facts)
                .map_err(|error| *error)
                .map(|(width, height, alpha)| {
                    let Some(image) = image::ImageSpec::of(spec) else {
                        return vec![unreadable_spec(contract)];
                    };
                    let mut errors = image::check_size((width, height), image.size());
                    if image.alpha && !alpha {
                        errors.push(
                            ContractError::new(
                                "",
                                "a picture with a transparent background (an alpha channel)",
                                "one without an alpha channel",
                            )
                            .fix("make it again on a transparent background, kept as a PNG")
                            .held_by(&["alpha"]),
                        );
                    }
                    errors
                }),
        },
        Contract::TileSheet => {
            picture(contract, facts)
                .map_err(|error| *error)
                .map(|(width, height, _)| match tile_sheet::SheetSpec::of(spec) {
                    Some(sheet) => tile_sheet::check_picture((width, height), &sheet),
                    None => vec![unreadable_spec(contract)],
                })
        }
        Contract::SpriteAnimation => {
            let Some(sprite) = sprite::SpriteSpec::of(spec) else {
                return vec![unreadable_spec(contract)];
            };
            match facts {
                FileFacts::Json(doc) => Ok(sprite::check_index(doc, &sprite, linked.sheet)),
                FileFacts::Image { width, height, .. } => {
                    Ok(sprite::check_sheet((*width, *height), &sprite))
                }
                other => Err(wrong_kind(contract, other)),
            }
        }
        Contract::TileMap => document(contract, facts)
            .map_err(|error| *error)
            .map(|doc| match tile_map::MapSpec::of(spec) {
                Some(map) => tile_map::read(doc, &map, linked.tiles.as_deref())
                    .err()
                    .unwrap_or_default(),
                None => vec![unreadable_spec(contract)],
            }),
        Contract::Values => document(contract, facts)
            .map_err(|error| *error)
            .map(|doc| values::check(doc, linked.fields.as_ref())),
        Contract::Data => document(contract, facts)
            .map_err(|error| *error)
            .map(|doc| from_schema(schema::validate(&spec["schema"], doc), doc)),
        Contract::Audio => match facts {
            FileFacts::Audio { seconds, .. } => Ok(match media::AudioSpec::of(spec) {
                Some(audio) => media::check_sound(&audio, *seconds),
                None => vec![unreadable_spec(contract)],
            }),
            other => Err(wrong_kind(contract, other)),
        },
        Contract::Video => match facts {
            FileFacts::Video {
                width,
                height,
                seconds,
            } => Ok(match media::VideoSpec::of(spec) {
                Some(video) => media::check_clip(&video, (*width, *height), *seconds),
                None => vec![unreadable_spec(contract)],
            }),
            other => Err(wrong_kind(contract, other)),
        },
        Contract::Model3d | Contract::Text | Contract::Code => {
            let takes = contract.contract.accepts();
            match takes.iter().any(|pattern| facts.is(pattern)) {
                true => Ok(Vec::new()),
                false => Err(wrong_kind(contract, facts)),
            }
        }
    };
    found.unwrap_or_else(|error| vec![error])
}

#[cfg(test)]
mod tests;
