//! `image@1`: one still picture of an exact size.
//!
//! A slot that keeps a set of separate pictures (`many`) names them in the
//! spec's `pieces`, each a name and a look. The set is exactly those
//! pieces: piece `name` of the item `id` is the file `<id>-<name>.<ext>`
//! ([`piece_name`] reads the name back), each drawn alone and never packed.
//! A slot that keeps one picture has no `pieces`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ContractError, NAME_PATTERN, tile_sheet, unique_names};

/// The largest side, in pixels, a spec asks for.
pub const MAX_SIDE: u32 = 4096;

/// An `image@1` spec, read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSpec {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Whether its background is transparent.
    #[serde(default)]
    pub alpha: bool,
    /// Whether it is pixel art.
    #[serde(default)]
    pub pixel_art: bool,
}

/// One picture of a set, as a spec names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceSpec {
    /// What its file and code call it, such as `cover`.
    pub name: String,
    /// How it looks, in a sentence.
    #[serde(default)]
    pub look: String,
}

/// The pieces `spec` (resolved, [`super::resolve`]) names, in order; none
/// when it names none.
pub fn pieces_of(spec: &Value) -> Vec<PieceSpec> {
    serde_json::from_value(spec["pieces"].clone()).unwrap_or_default()
}

/// The name of the piece the file at `path` is of the item `id`: its file
/// name without the extension and without the `<id>-` before it.
pub fn piece_name(id: &str, path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    stem.strip_prefix(&format!("{id}-"))
        .unwrap_or(stem)
        .to_owned()
}

/// The spec's `pieces` property, as [`super::Contract::spec_schema`] lists
/// it.
pub(super) fn pieces_schema() -> Value {
    json!({
        "type": "array", "minItems": 1, "maxItems": tile_sheet::MAX_TILES,
        "description": "The separate pictures a part that keeps many holds: each a name and \
                        a look. Required when the part keeps many; none otherwise.",
        "items": {
            "type": "object",
            "required": ["name"],
            "additionalProperties": false,
            "properties": {
                "name": {"type": "string", "pattern": NAME_PATTERN,
                         "description": "What its file and code call it."},
                "look": {"type": "string", "description": "How it looks, in a sentence."},
            },
        },
    })
}

/// The rules no schema says: each piece named once.
pub(super) fn check_spec(spec: &Value) -> Vec<ContractError> {
    unique_names(&spec["pieces"], "/pieces", "piece")
}

/// What is wrong with the set of pictures called `names` (each a file's
/// [`piece_name`]) held to the pieces `spec` names: a piece with no
/// picture is at its place in the spec's list, a picture of no piece (or
/// of one already there) after the list.
pub(super) fn check_pieces(spec: &Value, names: &[String]) -> Vec<ContractError> {
    let pieces = pieces_of(spec);
    if pieces.is_empty() {
        return vec![
            ContractError::new(
                "/pieces",
                "the pieces of the set, named in the spec",
                "nothing",
            )
            .fix("give the set its pieces: [{name, look}], one for each picture")
            .held_by(&["pieces"]),
        ];
    }
    let wanted: Vec<&str> = pieces.iter().map(|piece| piece.name.as_str()).collect();
    let mut errors: Vec<ContractError> = wanted
        .iter()
        .enumerate()
        .filter(|(_, piece)| !names.iter().any(|name| name == *piece))
        .map(|(at, piece)| {
            ContractError::new(
                &format!("/pieces/{at}"),
                format!("a picture of the piece {piece:?}"),
                "none",
            )
            .fix(format!(
                "draw the piece {piece:?} (ask for the missing pieces)"
            ))
            .held_by(&["pieces"])
        })
        .collect();
    let mut seen = BTreeSet::new();
    let mut extra = pieces.len();
    for name in names {
        if seen.insert(name.as_str()) && wanted.contains(&name.as_str()) {
            continue;
        }
        errors.push(
            ContractError::new(
                &format!("/pieces/{extra}"),
                format!("only the pieces the spec names ({})", wanted.join(", ")),
                format!("another picture of {name:?}"),
            )
            .fix(format!("remove the file of {name:?}"))
            .held_by(&["pieces"]),
        );
        extra += 1;
    }
    errors
}

impl ImageSpec {
    /// The spec `spec` (resolved, [`super::resolve`]) holds; `None` when it
    /// is not one.
    pub fn of(spec: &Value) -> Option<Self> {
        serde_json::from_value(spec.clone()).ok()
    }

    /// Its size, width then height.
    pub const fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The spec in words, such as "64x64 pixels, pixel art, transparent
    /// background".
    pub fn describe(&self) -> String {
        let mut words = vec![format!("{}x{} pixels", self.width, self.height)];
        if self.pixel_art {
            words.push("pixel art".to_owned());
        }
        if self.alpha {
            words.push("transparent background".to_owned());
        }
        words.join(", ")
    }
}

/// What is wrong with a picture of `size` held to `want` (width, height):
/// nothing when it is exactly that size.
pub(super) fn check_size(size: (u32, u32), want: (u32, u32)) -> Vec<ContractError> {
    match size == want {
        true => Vec::new(),
        false => vec![
            ContractError::new(
                "",
                format!("a picture of exactly {}x{} pixels", want.0, want.1),
                format!("{}x{} pixels", size.0, size.1),
            )
            .fix("make it again at the spec's size")
            .held_by(&["width", "height"]),
        ],
    }
}
