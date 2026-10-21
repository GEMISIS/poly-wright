//! What `tile_map` edits: a grid of tile numbers in layers, over a tileset
//! picture, with objects placed on it. Fields it doesn't know are kept, so
//! a map round-trips through the editor unchanged but for the edits.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::view::span;

/// The largest side a map may have, in tiles.
pub const MAX_TILES: usize = 1024;
/// The largest side a tile may have, in pixels.
pub const MAX_TILE: usize = 512;
/// An empty cell.
pub const EMPTY: i64 = -1;

/// A tile map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct TileMap {
    /// Its width in tiles.
    pub width: usize,
    /// Its height in tiles.
    pub height: usize,
    /// A tile's width in pixels.
    #[serde(default = "tile")]
    pub tile_width: usize,
    /// A tile's height in pixels.
    #[serde(default = "tile")]
    pub tile_height: usize,
    /// The tileset picture's path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tileset: Option<String>,
    /// Its layers, bottom first.
    #[serde(default)]
    pub layers: Vec<Layer>,
    /// The objects placed on it.
    #[serde(default)]
    pub objects: Vec<Object>,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One layer of tiles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Layer {
    /// Its name.
    #[serde(default)]
    pub name: String,
    /// Its tile numbers, row by row; [`EMPTY`] for none.
    #[serde(default)]
    pub tiles: Vec<i64>,
    /// Whether it shows.
    #[serde(default = "shown")]
    pub visible: bool,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An object placed on the map: a point with a type and properties.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Object {
    /// Its id, unique in the map.
    #[serde(default)]
    pub id: String,
    /// What it is.
    #[serde(rename = "type", default)]
    pub kind: String,
    /// Where it is across, in tiles.
    #[serde(default)]
    pub x: f64,
    /// Where it is down, in tiles.
    #[serde(default)]
    pub y: f64,
    /// Anything about it.
    #[serde(default)]
    pub properties: Map<String, Value>,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Fields to change on an object, from the `object` port.
#[derive(Debug, Deserialize)]
struct Patch {
    /// Which object.
    id: Option<String>,
    /// A new type.
    #[serde(rename = "type")]
    kind: Option<String>,
    /// A new x.
    x: Option<f64>,
    /// A new y.
    y: Option<f64>,
    /// New properties.
    properties: Option<Map<String, Value>>,
    /// Every other field, to keep.
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// The default tile side.
fn tile() -> usize {
    16
}

/// Layers show unless they say otherwise.
fn shown() -> bool {
    true
}

impl TileMap {
    /// An empty map of `size` tiles of `tile` pixels with `layers`.
    pub fn blank(size: [usize; 2], tile: [usize; 2], layers: &[String]) -> Self {
        let mut map = Self {
            width: size[0],
            height: size[1],
            tile_width: tile[0],
            tile_height: tile[1],
            tileset: None,
            layers: layers.iter().map(|name| Layer::named(name)).collect(),
            objects: Vec::new(),
            extra: Map::new(),
        };
        map.normalize();
        map
    }

    /// The map `value` holds, made whole: sizes within bounds, at least one
    /// layer, each layer the map's size, and every object with an id.
    pub fn read(value: &Value) -> Result<Self, String> {
        let mut map: Self = serde_json::from_value(value.clone())
            .map_err(|error| format!("Not a tile map: {error}"))?;
        map.normalize();
        Ok(map)
    }

    /// Make it whole.
    fn normalize(&mut self) {
        self.width = self.width.clamp(1, MAX_TILES);
        self.height = self.height.clamp(1, MAX_TILES);
        self.tile_width = self.tile_width.clamp(1, MAX_TILE);
        self.tile_height = self.tile_height.clamp(1, MAX_TILE);
        if self.layers.is_empty() {
            self.layers.push(Layer::named("ground"));
        }
        let cells = self.width * self.height;
        for layer in &mut self.layers {
            layer.tiles.resize(cells, EMPTY);
        }
        for at in 0..self.objects.len() {
            if self.objects[at].id.is_empty() {
                self.objects[at].id = self.fresh_id();
            }
        }
    }

    /// The map as JSON.
    pub fn json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Its size in tiles.
    pub fn size(&self) -> [usize; 2] {
        [self.width, self.height]
    }

    /// The tile of `layer` at `at`.
    pub fn get(&self, layer: usize, [x, y]: [usize; 2]) -> i64 {
        self.layers[layer].tiles[y * self.width + x]
    }

    /// Set the tile of `layer` at `at`.
    pub fn set(&mut self, layer: usize, [x, y]: [usize; 2], tile: i64) {
        let width = self.width;
        self.layers[layer].tiles[y * width + x] = tile;
    }

    /// Fill the area of `layer` connected to `at` that has its tile.
    pub fn fill(&mut self, layer: usize, at: [usize; 2], tile: i64) {
        let from = self.get(layer, at);
        if from == tile {
            return;
        }
        let mut stack = vec![at];
        while let Some([x, y]) = stack.pop() {
            if self.get(layer, [x, y]) != from {
                continue;
            }
            self.set(layer, [x, y], tile);
            if x > 0 {
                stack.push([x - 1, y]);
            }
            if y > 0 {
                stack.push([x, y - 1]);
            }
            if x + 1 < self.width {
                stack.push([x + 1, y]);
            }
            if y + 1 < self.height {
                stack.push([x, y + 1]);
            }
        }
    }

    /// Fill the rectangle with corners `a` and `b` on `layer`.
    pub fn rect(&mut self, layer: usize, a: [usize; 2], b: [usize; 2], tile: i64) {
        let [x, y, w, h] = span(a, b);
        for row in y..y + h {
            for column in x..x + w {
                self.set(layer, [column, row], tile);
            }
        }
    }

    /// The object nearest `at` (in tiles) within half a tile of it.
    pub fn object_at(&self, at: [f64; 2]) -> Option<usize> {
        let distance = |object: &Object| (object.x - at[0]).hypot(object.y - at[1]);
        self.objects
            .iter()
            .enumerate()
            .filter(|(_, object)| distance(object) <= 0.5)
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
            .map(|(index, _)| index)
    }

    /// An id no object has yet.
    fn fresh_id(&self) -> String {
        (1..)
            .map(|n| format!("o{n}"))
            .find(|id| self.objects.iter().all(|object| object.id != *id))
            .unwrap_or_default()
    }

    /// Place a new object of `kind` at `at`; its index.
    pub fn add_object(&mut self, kind: &str, at: [f64; 2]) -> usize {
        let object = Object {
            id: self.fresh_id(),
            kind: kind.to_owned(),
            x: at[0],
            y: at[1],
            properties: Map::new(),
            extra: Map::new(),
        };
        self.objects.push(object);
        self.objects.len() - 1
    }

    /// Change the object whose id `value` names to `value`'s fields; its
    /// index, if there is one.
    pub fn update_object(&mut self, value: &Value) -> Option<usize> {
        let patch: Patch = serde_json::from_value(value.clone()).ok()?;
        let at = self
            .objects
            .iter()
            .position(|object| Some(&object.id) == patch.id.as_ref())?;
        let object = &mut self.objects[at];
        if let Some(kind) = patch.kind {
            object.kind = kind;
        }
        if let Some(x) = patch.x {
            object.x = x;
        }
        if let Some(y) = patch.y {
            object.y = y;
        }
        if let Some(properties) = patch.properties {
            object.properties = properties;
        }
        object.extra.extend(patch.extra);
        Some(at)
    }
}

impl Layer {
    /// An empty layer called `name`.
    pub fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            tiles: Vec::new(),
            visible: true,
            extra: Map::new(),
        }
    }
}

/// `at` (in tiles) on the half-tile grid objects snap to.
pub fn snap(at: [f64; 2]) -> [f64; 2] {
    at.map(|v| (v * 2.0).round() / 2.0)
}
