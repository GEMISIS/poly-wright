//! `tile_sheet@1`: one picture that is exactly a grid of named tiles.
//!
//! The spec says the tiles (`tiles`, each a name, whether it is a `fill`
//! that repeats edge to edge or a `subject` placed on one, and how it
//! looks), their size (`tile_size`, square, in pixels) and how many go in a
//! row (`columns`). The sheet is exactly `min(columns, n)` tiles wide and
//! `ceil(n / columns)` high; tile `i` (from 0) is in column `i % columns`
//! and row `i / columns`, row by row from the top left. A tile map's cell
//! names a tile by its `name`; the project's code finds it by the same
//! rule. Each tile is drawn alone and packed into its cell by PolyWright,
//! never drawn as a sheet by a model.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ContractError, NAME_PATTERN};

/// The most tiles one sheet has: one task draws every tile of a sheet.
pub const MAX_TILES: u32 = 24;
/// The biggest tile, in pixels.
pub const MAX_TILE: u32 = 512;
/// The most tiles in a row.
pub const MAX_COLUMNS: u32 = 64;
/// The tiles in a row when the spec says none.
pub const DEFAULT_COLUMNS: u32 = 8;

/// What a tile is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// A surface the set repeats side by side (ground, water, sky): it
    /// covers its cell edge to edge and tiles seamlessly.
    Fill,
    /// A thing placed on a surface (a leaf, a sign): it stands alone on a
    /// transparent background.
    Subject,
}

impl Shape {
    /// Its word in a spec.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Subject => "subject",
        }
    }
}

/// One tile of a sheet's spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileSpec {
    /// What cells and code call it, such as `grass-top`.
    pub name: String,
    /// Whether it fills its cell or stands on it.
    pub shape: Shape,
    /// How it looks, in a sentence.
    #[serde(default)]
    pub look: String,
}

/// A `tile_sheet@1` spec, read: its tiles and their grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetSpec {
    /// A tile's side, in pixels.
    pub tile_size: u32,
    /// The most tiles a row holds.
    #[serde(default = "default_columns")]
    pub columns: u32,
    /// The tiles, in order.
    #[serde(default)]
    pub tiles: Vec<TileSpec>,
    /// Whether subjects stand on a transparent background.
    #[serde(default = "yes")]
    pub alpha: bool,
    /// Whether the tiles are pixel art.
    #[serde(default)]
    pub pixel_art: bool,
}

fn default_columns() -> u32 {
    DEFAULT_COLUMNS
}

fn yes() -> bool {
    true
}

/// The spec's properties, as [`super::Contract::spec_schema`] lists them.
pub(super) fn spec_properties() -> Value {
    json!({
        "tile_size": {"type": "integer", "minimum": 1, "maximum": MAX_TILE,
                      "description": "A tile's side in pixels (tiles are square)."},
        "columns": {"type": "integer", "minimum": 1, "maximum": MAX_COLUMNS,
                    "default": DEFAULT_COLUMNS, "description": "The most tiles in a row."},
        "tiles": {
            "type": "array", "minItems": 1, "maxItems": MAX_TILES,
            "description": "The tiles, in sheet order: each a name, its shape and its look.",
            "items": {
                "type": "object",
                "required": ["name", "shape"],
                "additionalProperties": false,
                "properties": {
                    "name": {"type": "string", "pattern": NAME_PATTERN,
                             "description": "What map cells and code call it."},
                    "shape": {"enum": ["fill", "subject"],
                              "description": "fill: covers its cell edge to edge and tiles seamlessly; subject: a thing alone on a transparent background."},
                    "look": {"type": "string", "description": "How it looks, in a sentence."},
                },
            },
        },
        "alpha": {"type": "boolean", "default": true,
                  "description": "Whether subjects stand on a transparent background."},
        "pixel_art": {"type": "boolean", "default": false,
                      "description": "Whether the tiles are pixel art."},
    })
}

/// The rules no schema says: each tile named once.
pub(super) fn check_spec(spec: &Value) -> Vec<ContractError> {
    let names: Vec<&str> = spec["tiles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tile| tile["name"].as_str())
        .collect();
    names
        .iter()
        .enumerate()
        .filter(|(at, name)| names[..*at].contains(name))
        .map(|(at, name)| {
            ContractError::new(
                &format!("/tiles/{at}/name"),
                "a name no other tile has",
                format!("{name:?} again"),
            )
            .fix("give each tile its own name")
        })
        .collect()
}

impl SheetSpec {
    /// The spec `spec` (resolved, [`super::resolve`]) holds; `None` when it
    /// is not one.
    pub fn of(spec: &Value) -> Option<Self> {
        serde_json::from_value::<Self>(spec.clone())
            .ok()
            .filter(|sheet| sheet.tile_size > 0 && sheet.columns > 0)
    }

    /// How many tiles a row of the sheet holds: `columns`, or fewer when
    /// there are fewer tiles.
    pub fn across(&self) -> u32 {
        let count = u32::try_from(self.tiles.len()).unwrap_or(u32::MAX);
        self.columns.min(count).max(1)
    }

    /// How many rows the sheet has.
    pub fn down(&self) -> u32 {
        let count = u32::try_from(self.tiles.len()).unwrap_or(u32::MAX);
        count.div_ceil(self.across()).max(1)
    }

    /// The sheet's size in pixels, width then height.
    pub fn size(&self) -> (u32, u32) {
        (self.across() * self.tile_size, self.down() * self.tile_size)
    }

    /// The top left of tile `at`'s cell (from 0), in pixels.
    pub fn cell(&self, at: usize) -> (u32, u32) {
        let at = u32::try_from(at).unwrap_or(u32::MAX);
        let across = self.across();
        (
            (at % across) * self.tile_size,
            (at / across) * self.tile_size,
        )
    }

    /// The place of the tile called `name`.
    pub fn place(&self, name: &str) -> Option<usize> {
        self.tiles.iter().position(|tile| tile.name == name)
    }

    /// The tiles' names, in order.
    pub fn names(&self) -> Vec<String> {
        self.tiles.iter().map(|tile| tile.name.clone()).collect()
    }
}

/// What is wrong with a sheet picture of `size` held to `sheet`: nothing
/// when it is exactly the sheet's grid.
pub(super) fn check_picture(size: (u32, u32), sheet: &SheetSpec) -> Vec<ContractError> {
    let want = sheet.size();
    match size == want {
        true => Vec::new(),
        false => vec![
            ContractError::new(
                "",
                format!(
                    "a sheet of exactly {}x{} pixels: {} tiles of {}px, {} to a row",
                    want.0,
                    want.1,
                    sheet.tiles.len(),
                    sheet.tile_size,
                    sheet.across()
                ),
                format!("{}x{} pixels", size.0, size.1),
            )
            .fix("remake the tile set: each tile is drawn alone and packed into the grid"),
        ],
    }
}
