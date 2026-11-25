//! `tile_map@1`: a grid of cells, each a tile of a linked tile sheet or
//! empty, and the things placed on it.
//!
//! The spec says the map's size (`width` and `height`, in cells), the link
//! its tiles come through (`tileset`: the name of a one-item ref of the
//! kind, to an item whose part is a `tile_sheet@1`) and the kinds of thing
//! placed on it (`entities`, each a name and what it is). The file is one
//! JSON object, and nothing else:
//!
//! ```json
//! {"width": 3, "height": 2, "tileset": "meadow",
//!  "grid": [[null, null, "flower"], ["grass", "grass", "grass"]],
//!  "entities": [{"kind": "start", "x": 0, "y": 0}, {"kind": "enemy", "x": 2, "y": 0, "props": {"patrol": 2}}]}
//! ```
//!
//! `grid` is `height` rows from the top, each `width` cells from the left;
//! a cell is the `name` of one of the sheet's tiles, or `null` for an empty
//! cell. An entity is at the cell `x` (column) and `y` (row), its `kind` one
//! of the spec's entities, and `props` anything else it carries.
//!
//! Those are the rules every map holds to, drawn or painted by hand. A map
//! an agent lays out is held to more, which its spec says ([`review`]): how
//! much of it holds a tile (`fill`), every kind of entity placed, and each
//! where its kind stands (`placed`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Contract, ContractError, ContractRef, FileFacts, Linked, NAME_PATTERN};

mod review;

pub use review::{Fill, Placed, review, rules, unused};

/// The most cells a side has.
pub const MAX_SIDE: u32 = 1000;
/// The most kinds of entity a spec names.
pub const MAX_ENTITIES: u32 = 32;

/// One kind of thing placed on a map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitySpec {
    /// Its name, which an entity's `kind` is.
    pub name: String,
    /// What it is.
    #[serde(default)]
    pub description: String,
    /// Where on the grid one of it stands, when its kind says: a map an
    /// agent lays out is held to it ([`review`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed: Option<Placed>,
}

/// A `tile_map@1` spec, read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSpec {
    /// Its width in cells.
    pub width: u32,
    /// Its height in cells.
    pub height: u32,
    /// The ref its tiles come through.
    pub tileset: String,
    /// The kinds of thing placed on it.
    #[serde(default)]
    pub entities: Vec<EntitySpec>,
    /// How much of it holds a tile, when its spec says: a map an agent
    /// lays out is held to it ([`review`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
}

/// One thing placed on a map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    /// Which of the spec's entities it is.
    pub kind: String,
    /// Its column.
    pub x: u32,
    /// Its row.
    pub y: u32,
    /// Anything else it carries.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub props: Map<String, Value>,
}

/// A tile map, read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TileMap {
    /// Its width in cells.
    pub width: u32,
    /// Its height in cells.
    pub height: u32,
    /// The id of the tile set item it draws from.
    pub tileset: String,
    /// Its rows, each cell a tile's name or empty.
    pub grid: Vec<Vec<Option<String>>>,
    /// What is placed on it.
    pub entities: Vec<Entity>,
}

/// The spec's properties.
pub(super) fn spec_properties() -> Value {
    json!({
        "width": {"type": "integer", "minimum": 1, "maximum": MAX_SIDE,
                  "description": "Its width in cells."},
        "height": {"type": "integer", "minimum": 1, "maximum": MAX_SIDE,
                   "description": "Its height in cells."},
        "tileset": {"type": "string", "pattern": NAME_PATTERN,
                    "description": "The kind's one-item ref to the tile set its cells name tiles of."},
        "fill": {"type": "string", "enum": Fill::NAMES,
                 "description": format!("How much of it holds a tile when an agent lays it out: {}. Left out, any amount is taken.", Fill::bands_in_words())},
        "entities": {
            "type": "array", "maxItems": MAX_ENTITIES, "default": [],
            "description": "The kinds of thing placed on it, such as start, goal, enemy. A map an agent lays out places each at least once.",
            "items": {
                "type": "object",
                "required": ["name"],
                "additionalProperties": false,
                "properties": {
                    "name": {"type": "string", "pattern": NAME_PATTERN},
                    "description": {"type": "string"},
                    "placed": {"type": "string", "enum": Placed::NAMES,
                               "description": format!("Where one stands when an agent lays the map out: {}. Left out, anywhere on the map.", Placed::in_words())},
                },
            },
        },
    })
}

/// The file's schema.
pub(super) fn file_schema() -> Value {
    json!({
        "type": "object",
        "required": ["width", "height", "tileset", "grid", "entities"],
        "additionalProperties": false,
        "properties": {
            "width": {"type": "integer", "minimum": 1, "maximum": MAX_SIDE},
            "height": {"type": "integer", "minimum": 1, "maximum": MAX_SIDE},
            "tileset": {"type": "string", "description": "The linked tile set item's id."},
            "grid": {
                "type": "array",
                "description": "height rows from the top, each width cells from the left: a tile's name, or null for an empty cell.",
                "items": {"type": "array", "items": {"type": ["string", "null"]}},
            },
            "entities": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["kind", "x", "y"],
                    "additionalProperties": false,
                    "properties": {
                        "kind": {"type": "string"},
                        "x": {"type": "integer", "minimum": 0},
                        "y": {"type": "integer", "minimum": 0},
                        "props": {"type": "object"},
                    },
                },
            },
        },
    })
}

impl MapSpec {
    /// The spec `spec` (resolved) holds; `None` when it is not one.
    pub fn of(spec: &Value) -> Option<Self> {
        serde_json::from_value(spec.clone()).ok()
    }

    /// An empty map of its size on the tile set `tileset`: every cell
    /// empty, nothing placed.
    pub fn empty(&self, tileset: &str) -> Value {
        let row = vec![Value::Null; self.width as usize];
        json!({
            "width": self.width,
            "height": self.height,
            "tileset": tileset,
            "grid": vec![row; self.height as usize],
            "entities": [],
        })
    }
}

/// `doc` read as a map held to `spec`, its cells naming the tiles `tiles`
/// (the linked sheet's, in order; `None` when no sheet is linked, which
/// leaves the cells' names unchecked); every problem when it is not one.
pub(super) fn read(
    doc: &Value,
    spec: &MapSpec,
    tiles: Option<&[String]>,
) -> Result<TileMap, Vec<ContractError>> {
    let schema = file_schema();
    let errors = super::from_schema(crate::schema::validate(&schema, doc), doc);
    if !errors.is_empty() {
        return Err(errors);
    }
    let map = parse(doc)?;
    let errors = check(&map, spec, tiles);
    match errors.is_empty() {
        true => Ok(map),
        false => Err(errors),
    }
}

/// `doc`, which holds to the file schema, as a map; the problem when its
/// numbers are past what a cell holds.
fn parse(doc: &Value) -> Result<TileMap, Vec<ContractError>> {
    serde_json::from_value(doc.clone())
        .map_err(|why| vec![ContractError::new("", "a tile map", why.to_string())])
}

/// The rules no schema says, for `map`.
fn check(map: &TileMap, spec: &MapSpec, tiles: Option<&[String]>) -> Vec<ContractError> {
    let mut errors = Vec::new();
    let resize = "start it again at the spec's size";
    if (map.width, map.height) != (spec.width, spec.height) {
        errors.push(
            ContractError::new(
                "",
                format!(
                    "a map of {}x{} cells, as its spec says",
                    spec.width, spec.height
                ),
                format!("one that says {}x{}", map.width, map.height),
            )
            .fix(resize)
            .held_by(&["width", "height"]),
        );
    }
    if map.grid.len() != map.height as usize {
        errors.push(
            ContractError::new(
                "/grid",
                format!("{} rows", map.height),
                format!("{} rows", map.grid.len()),
            )
            .fix(resize)
            .held_by(&["height"]),
        );
    }
    for (at, row) in map.grid.iter().enumerate() {
        if row.len() != map.width as usize {
            errors.push(ContractError::new(
                &format!("/grid/{at}"),
                format!("{} cells", map.width),
                format!("{} cells", row.len()),
            ));
        }
        let Some(tiles) = tiles else { continue };
        for (col, cell) in row.iter().enumerate() {
            if let Some(name) = cell
                && !tiles.contains(name)
            {
                errors.push(
                    ContractError::new(
                        &format!("/grid/{at}/{col}"),
                        format!("null or one of the tile set's tiles ({})", tiles.join(", ")),
                        format!("{name:?}"),
                    )
                    .fix("name a tile of the linked tile set, or null for an empty cell"),
                );
            }
        }
    }
    let kinds: Vec<&str> = spec.entities.iter().map(|e| e.name.as_str()).collect();
    for (at, entity) in map.entities.iter().enumerate() {
        if !kinds.contains(&entity.kind.as_str()) {
            errors.push(
                ContractError::new(
                    &format!("/entities/{at}/kind"),
                    match kinds.is_empty() {
                        true => "no entities: the spec names none".to_owned(),
                        false => format!("one of {}", kinds.join(", ")),
                    },
                    format!("{:?}", entity.kind),
                )
                .fix(match kinds.is_empty() {
                    true => "remove the entity: the map's spec names none to place",
                    false => "use an entity kind the map's spec names",
                })
                .held_by(&["entities"]),
            );
        }
        if entity.x >= map.width || entity.y >= map.height {
            errors.push(ContractError::new(
                &format!("/entities/{at}"),
                format!("a cell inside the {}x{} grid", map.width, map.height),
                format!("x {}, y {}", entity.x, entity.y),
            ));
        }
    }
    errors
}

impl TileMap {
    /// `doc` read as the map its part's resolved `spec` (a `tile_map@1`
    /// spec, [`super::resolve`]) describes, checked by its contract
    /// ([`super::check`]) with `linked` for its tile set's names; every
    /// problem when it doesn't hold to it. The one typed reader of a map.
    pub fn read(doc: &Value, spec: &Value, linked: &Linked) -> Result<Self, Vec<ContractError>> {
        let contract = ContractRef::current(Contract::TileMap);
        let errors = super::check(contract, spec, &FileFacts::Json(doc.clone()), linked);
        match errors.is_empty() {
            true => parse(doc),
            false => Err(errors),
        }
    }

    /// The tile name at `[row, col]`, `None` for an empty cell or one
    /// that is not there.
    pub fn cell(&self, row: usize, col: usize) -> Option<&str> {
        self.grid.get(row)?.get(col)?.as_deref()
    }
}
