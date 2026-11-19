//! What crosses between the model and a panel: the [`ModelSlice`] a view
//! renders, the [`ViewState`] it keeps, and the [`Mutation`]s packs emit.
//!
//! Views never hold a store. A binding resolves to a slice; packs turn
//! input into mutations, each one tagged with its [`MutationKind`] so a
//! host can enforce a pack's `emits` whitelist; the store applies them as
//! an [`Actor`] from an [`Origin`]. View state (selections, scroll,
//! playback) is local to a panel and never a mutation.
//!
//! Tags follow the owner spec: mutations are tagged `op` with the spec's
//! names (`{"op": "SetField", ..}`); actors and origins `type` in
//! snake_case.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::address::{self, Facts};
use crate::model::EditPolicy;
use crate::spec::RegionShape;

/// Whether one asset part exists yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartStatus {
    /// Its file exists and matches its fingerprint.
    Made,
    /// Not made yet.
    #[default]
    Missing,
    /// Being made (a transform or task is running).
    Pending,
    /// Out of date: its file changed since it was recorded or under a
    /// working copy, or is there as recorded but no longer meets what its
    /// item asks of it now (its spec's `unmet` says why).
    Stale,
    /// Its file is there but breaks its contract, and its agent could not
    /// repair it: what was asked needs a look.
    Invalid,
}

/// One layer of a part's working copy, as a slice shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerInfo {
    /// The layer's id, unique within its working copy.
    pub id: String,
    /// What sort of layer.
    pub kind: LayerKind,
    /// Who added it.
    #[serde(default = "user")]
    pub actor: Actor,
    /// Whether it shows in the composite.
    #[serde(default = "yes")]
    pub visible: bool,
    /// Its data (see [`crate::raster`] for what each kind holds). An
    /// image layer's pixels are not in it: the host supplies them decoded.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub payload: Value,
}

/// [`Actor::User`], for serde defaults.
fn user() -> Actor {
    Actor::User
}

/// A part's working copy: edits staged in layers over the file, which
/// stays untouched until a `CommitAsset` flattens them into it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkingInfo {
    /// The fingerprint of the file the layers were made over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_sha256: Option<String>,
    /// The layers, bottom first: order is the whole semantics.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerInfo>,
    /// Whether the file changed under the layers (an external edit), so
    /// the working copy waits on the conflict resolver.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

impl WorkingInfo {
    /// The layers that show in the composite, bottom first.
    pub fn visible(&self) -> impl Iterator<Item = &LayerInfo> {
        self.layers.iter().filter(|layer| layer.visible)
    }

    /// The layer `id`.
    pub fn layer(&self, id: &str) -> Option<&LayerInfo> {
        self.layers.iter().find(|layer| layer.id == id)
    }
}

/// One asset part of a resolved item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SlicePart {
    /// The asset slot (`content`, `frames`).
    pub slot: String,
    /// The project-relative file, once made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Its media type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// Its content fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Whether it exists yet.
    #[serde(default)]
    pub status: PartStatus,
    /// Its working copy, when edits are staged over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working: Option<WorkingInfo>,
    /// A small JSON part's content, read, for a view that shows it as
    /// data (a level's tile layout); `None` for any other part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// Its file's size in bytes, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// The start of a text part's content, read
    /// ([`address::TEXT_HEAD`] bytes at most), for a view that shows what
    /// a file says; `None` for any other part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
}

impl SlicePart {
    /// A made part in `slot` at `path`, of media type `mime`.
    pub fn made(slot: &str, path: &str, mime: &str) -> Self {
        Self {
            slot: slot.to_owned(),
            path: Some(path.to_owned()),
            mime: Some(mime.to_owned()),
            status: PartStatus::Made,
            ..Self::default()
        }
    }

    /// Whether its file changed under its working copy.
    pub fn is_stale(&self) -> bool {
        self.status == PartStatus::Stale || self.working.as_ref().is_some_and(|w| w.stale)
    }
}

/// One resolved item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SliceItem {
    /// `kind/id`.
    pub key: String,
    /// Its kind.
    pub kind: String,
    /// Its version, bumped by every applied mutation.
    pub version: u64,
    /// Its field values (a JSON object).
    #[serde(default)]
    pub fields: Map<String, Value>,
    /// Its asset parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<SlicePart>,
    /// Link name → the keys it points at.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub refs: BTreeMap<String, Vec<String>>,
    /// What edits its kind allows.
    #[serde(default)]
    pub policy: EditPolicy,
    /// Whether it is computed from other items (by a transform).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub derived: bool,
    /// Whether it is still being computed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending: bool,
    /// The fields that can't be edited now, each with why: a field bound
    /// to a constant the code no longer defines once, until the binding
    /// is fixed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locked: BTreeMap<String, String>,
    /// For each part not made yet that a person can start by hand, by
    /// slot, the content it starts from (a tile map: an empty map of the
    /// planned size, in its siblings' form); a view offers to start it
    /// ([`Mutation::StartPart`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub starts: BTreeMap<String, Value>,
    /// Each part's contract and the item's spec of it, by slot, for every
    /// slot of its kind that names a contract: what a view reads the part
    /// by ([`crate::contract`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub specs: BTreeMap<String, SliceSpec>,
}

/// A part's contract and the item's spec of it, as a view reads the part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SliceSpec {
    /// The contract the part holds to.
    pub contract: crate::contract::ContractRef,
    /// The spec, resolved: the contract's defaults, the kind's values and
    /// the item's. `Null` when it isn't complete.
    #[serde(default)]
    pub spec: Value,
    /// What the spec lacks or gets wrong; empty when it is complete.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<crate::contract::ContractError>,
    /// Why the slot's files, there as recorded, no longer meet what the
    /// item asks of them now (made against values it has since changed),
    /// the contract's own lines: what makes its parts read out of date.
    /// Empty when they meet it, or weren't held to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmet: Vec<crate::contract::ContractError>,
}

impl SliceItem {
    /// Whether `part`'s file changed outside, under its record or under
    /// its working copy ([`SlicePart::is_stale`]), rather than reading out
    /// of date because it no longer meets what the item asks of it
    /// ([`SliceSpec::unmet`]): what a view settles before it saves over it.
    pub fn changed_outside(&self, part: &SlicePart) -> bool {
        let unmet = self
            .specs
            .get(&part.slot)
            .is_some_and(|spec| !spec.unmet.is_empty());
        let working = part.working.as_ref().is_some_and(|w| w.stale);
        working || (part.is_stale() && !unmet)
    }

    /// A version-1 authored item `kind/id` with no fields.
    pub fn new(kind: &str, id: &str) -> Self {
        Self {
            key: format!("{kind}/{id}"),
            kind: kind.to_owned(),
            version: 1,
            fields: Map::new(),
            parts: Vec::new(),
            refs: BTreeMap::new(),
            policy: EditPolicy::Authored,
            derived: false,
            pending: false,
            locked: BTreeMap::new(),
            starts: BTreeMap::new(),
            specs: BTreeMap::new(),
        }
    }

    /// The part in `slot` by place only: the slot's first part whatever its
    /// type (for a slot that holds many), or for an address `slot#n` its
    /// `n`th ([`address::first`]). For the part a view of the slot shows,
    /// see [`SliceItem::media_part`].
    pub fn first_part(&self, slot: &str) -> Option<&SlicePart> {
        let at = address::first(&self.parts(), slot)?;
        self.parts.get(at)
    }

    /// The address of the part at `at` among its parts: its slot when it
    /// is the part the slot alone names ([`SliceItem::media_part`]), else
    /// `slot#n`, its place in the slot. Every file of a slot that holds
    /// many has its own, so a view shows (and edits) each one.
    pub fn address(&self, at: usize) -> Option<String> {
        let named = address::media_place(&self.parts(), &self.parts.get(at)?.slot);
        Some(self.address_at(at, named))
    }

    /// The address of the part at `at`, given where its slot alone names.
    fn address_at(&self, at: usize, named: Option<usize>) -> String {
        let slot = &self.parts[at].slot;
        if named == Some(at) {
            return slot.clone();
        }
        let n = self.parts[..at]
            .iter()
            .filter(|before| before.slot == *slot)
            .count();
        slot_at(slot, n + 1)
    }

    /// The address a view of a part sends the host to name exactly that
    /// file ([`SliceItem::address`]): the slot alone for the part it
    /// means, else its `slot#n`, so what the worker opens never depends on
    /// the order of types in the slot. A part that is none of the item's
    /// (one made up for a slot not made yet) is its own slot.
    pub fn address_of_part(&self, part: &SlicePart) -> String {
        self.parts
            .iter()
            .position(|known| std::ptr::eq(known, part))
            .and_then(|at| self.address(at))
            .unwrap_or_else(|| part.slot.clone())
    }

    /// Each part's address ([`SliceItem::address`]), in part order.
    pub fn addresses(&self) -> Vec<String> {
        let mut named: Vec<(&str, Option<usize>)> = Vec::new();
        let mut out = Vec::with_capacity(self.parts.len());
        for (at, part) in self.parts.iter().enumerate() {
            let slot = part.slot.as_str();
            let place = match named.iter().find(|(known, _)| *known == slot) {
                Some((_, place)) => *place,
                None => {
                    let place = address::media_place(&self.parts(), slot);
                    named.push((slot, place));
                    place
                }
            };
            out.push(self.address_at(at, place));
        }
        out
    }

    /// The pictures in `slot`, each with its address
    /// ([`SliceItem::address`]), in the slot's order.
    pub fn pictures(&self, slot: &str) -> Vec<(String, &SlicePart)> {
        // The part the slot alone names, worked out once for the slot.
        let named = address::media_place(&self.parts(), slot);
        self.parts
            .iter()
            .enumerate()
            .filter(|(_, part)| {
                part.slot == slot
                    && part
                        .mime
                        .as_deref()
                        .is_some_and(|mime| mime.starts_with("image/"))
            })
            .map(|(at, part)| (self.address_at(at, named), part))
            .collect()
    }

    /// The part in `slot` whose media type starts with `mime` (`image/`),
    /// else its first: a sprite's picture, not the frame index kept beside
    /// it in the same slot. A picture is the sheet the slot's index names
    /// ([`SliceItem::sheet`]), never the key pose beside it.
    pub fn part_of_type(&self, slot: &str, mime: &str) -> Option<&SlicePart> {
        let at = address::place(&self.parts(), slot, mime)?;
        self.parts.get(at)
    }

    /// The part in `slot` that media views show: its picture (as
    /// [`SliceItem::part_of_type`] finds it), sound, video or model, else
    /// its first.
    pub fn media_part(&self, slot: &str) -> Option<&SlicePart> {
        let at = address::media_place(&self.parts(), slot)?;
        self.parts.get(at)
    }

    /// What is known of each part, in order, for [`crate::address`]: the
    /// one place an address is read, here and in the worker. Nothing is
    /// built: each part is read as it is asked about.
    fn parts<'a>(&'a self) -> address::Parts<impl Fn(usize) -> Facts<'a> + 'a> {
        address::Parts::new(self.parts.len(), |at| {
            let part = &self.parts[at];
            Facts {
                slot: &part.slot,
                mime: part.mime.as_deref(),
                file: part
                    .path
                    .as_deref()
                    .and_then(|path| path.rsplit('/').next()),
                sheet: part
                    .value
                    .as_ref()
                    .and_then(|value| value.get("sheet")?.as_str()),
            }
        })
    }

    /// The sprite sheet of `slot`: the part its JSON index (a part of the
    /// slot whose read value has a `sheet`) names by file name.
    pub fn sheet(&self, slot: &str) -> Option<&SlicePart> {
        let at = address::sheet_place(&self.parts(), slot)?;
        self.parts.get(at)
    }

    /// The JSON index of `slot`: the read value of its part that names a
    /// sheet or its states.
    pub fn index(&self, slot: &str) -> Option<&Value> {
        self.parts
            .iter()
            .filter(|part| part.slot == slot)
            .filter_map(|part| part.value.as_ref())
            .find(|value| value.get("states").is_some() || value.get("sheet").is_some())
    }
}

/// What separates a slot from a file's place in it, in an asset address:
/// `tiles#3` is the third file of the slot `tiles`.
pub const PLACE_MARK: char = '#';

/// The address of the `n`th file (from 1) of `slot`: `tiles#3`.
pub fn slot_at(slot: &str, n: usize) -> String {
    format!("{slot}{PLACE_MARK}{n}")
}

/// An asset address split into its slot and, for `slot#n`, the place `n`
/// (from 1) of the one file of the slot it names. A slot alone names the
/// file of the slot a view shows ([`SliceItem::media_part`]); text after
/// a `#` that is not a place from 1 is part of the slot's name.
pub fn split_slot(address: &str) -> (&str, Option<usize>) {
    match address.split_once(PLACE_MARK) {
        Some((slot, place)) => match place.parse::<usize>() {
            Ok(n) if n > 0 => (slot, Some(n)),
            _ => (address, None),
        },
        None => (address, None),
    }
}

/// The media types' prefixes [`SliceItem::media_part`] looks for, first
/// found first.
pub const MEDIA: [&str; 4] = ["image/", "audio/", "video/", "model/"];

/// One mutation log entry, as a log binding shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Its position in the log.
    pub seq: u64,
    /// When it was applied (RFC 3339).
    pub at: String,
    /// Who made it.
    pub actor: Actor,
    /// From where.
    pub origin: Origin,
    /// What it did.
    pub mutation: Mutation,
}

/// What a binding resolved to, handed to a view to render.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModelSlice {
    /// Nothing to show yet: an empty selection, or no binding. The hint
    /// says what to do ("Select an asset").
    Empty {
        /// What would fill it.
        hint: String,
    },
    /// Still resolving or computing (a heavy transform).
    Pending,
    /// One item.
    Item {
        /// The item.
        item: SliceItem,
    },
    /// One asset part of an item.
    Asset {
        /// The item.
        item: SliceItem,
        /// The part's slot.
        slot: String,
    },
    /// Many items.
    Collection {
        /// The items, in binding order.
        items: Vec<SliceItem>,
    },
    /// One field's value.
    Field {
        /// The item's key.
        item: String,
        /// The JSON Pointer into its fields.
        path: String,
        /// The value there (null when absent).
        value: Value,
    },
    /// Mutation log entries, newest first.
    Log {
        /// The entries.
        entries: Vec<LogEntry>,
    },
    /// A transform's result that is not an item (a table, a series).
    Value {
        /// The value.
        value: Value,
    },
}

// ── View state ──────────────────────────────────────────────────────────────

/// A region within one item, the value of a region selection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Region {
    /// A rectangle in pixels.
    Rect {
        /// Left edge.
        x: f64,
        /// Top edge.
        y: f64,
        /// Width.
        w: f64,
        /// Height.
        h: f64,
    },
    /// A mask: run lengths over a `width` x `height` bitmap, row by row,
    /// alternating unset and set and starting with unset.
    Mask {
        /// Bitmap width.
        width: u32,
        /// Bitmap height.
        height: u32,
        /// The run lengths.
        runs: Vec<u32>,
    },
    /// Cells from `(row0, col0)` to `(row1, col1)` inclusive.
    CellRange {
        /// First row.
        row0: u32,
        /// First column.
        col0: u32,
        /// Last row.
        row1: u32,
        /// Last column.
        col1: u32,
    },
    /// Characters `start..end` of a document.
    TextRange {
        /// First character.
        start: u64,
        /// One past the last.
        end: u64,
    },
    /// Milliseconds `start_ms..end_ms` of a timeline.
    TimeRange {
        /// Start.
        start_ms: u64,
        /// End.
        end_ms: u64,
    },
    /// Some items of a collection.
    Subset {
        /// Their keys.
        items: Vec<String>,
    },
    /// Some nodes of a graph.
    NodeSet {
        /// Their ids.
        nodes: Vec<String>,
    },
}

impl Region {
    /// The region's shape.
    pub fn shape(&self) -> RegionShape {
        match self {
            Region::Rect { .. } => RegionShape::Rect,
            Region::Mask { .. } => RegionShape::Mask,
            Region::CellRange { .. } => RegionShape::CellRange,
            Region::TextRange { .. } => RegionShape::TextRange,
            Region::TimeRange { .. } => RegionShape::TimeRange,
            Region::Subset { .. } => RegionShape::Subset,
            Region::NodeSet { .. } => RegionShape::NodeSet,
        }
    }
}

/// What a selection holds now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SelectionValue {
    /// A region of the selecting component's item (tried first: it is
    /// tagged by `shape`, and a subset also has `items`).
    Region(Region),
    /// Selected items, by key.
    Items {
        /// Their keys; empty when nothing is selected.
        items: Vec<String>,
    },
}

impl SelectionValue {
    /// The selected keys of an item selection (none for a region).
    pub fn keys(&self) -> &[String] {
        match self {
            SelectionValue::Items { items } => items,
            SelectionValue::Region(_) => &[],
        }
    }
}

/// Where a timeline view is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Playback {
    /// The playhead.
    pub position_ms: u64,
    /// Whether it is playing.
    pub playing: bool,
}

/// A panel's view state: local, disposable, never a mutation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    /// Selection name → what it holds.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub selections: BTreeMap<String, SelectionValue>,
    /// Component slot → scroll offset `[x, y]`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scroll: BTreeMap<String, [f64; 2]>,
    /// Component slot → playback position.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub playback: BTreeMap<String, Playback>,
    /// Component slot → whatever else the component keeps (zoom, open
    /// rows), opaque here.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, Value>,
}

impl ViewState {
    /// The keys selection `name` holds (empty when none).
    pub fn selected(&self, name: &str) -> &[String] {
        self.selections.get(name).map_or(&[], SelectionValue::keys)
    }

    /// Select `keys` in the item selection `name`.
    pub fn select(&mut self, name: &str, keys: Vec<String>) {
        self.selections
            .insert(name.to_owned(), SelectionValue::Items { items: keys });
    }

    /// The region selection `name` holds, if any.
    pub fn region(&self, name: &str) -> Option<&Region> {
        match self.selections.get(name)? {
            SelectionValue::Region(region) => Some(region),
            SelectionValue::Items { .. } => None,
        }
    }
}

// ── Mutations ───────────────────────────────────────────────────────────────

/// The kind of working-copy edit layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    /// Brush strokes.
    Strokes,
    /// A placed image.
    Image,
    /// A mask over the layers below.
    Mask,
    /// A geometric operation (crop, flip, resize).
    TransformOp,
}

/// One working-copy edit layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditLayer {
    /// The layer's id, unique within its working copy.
    pub id: String,
    /// What sort of layer.
    pub kind: LayerKind,
    /// Its data, opaque here (strokes, a blob ref, a mask).
    #[serde(default)]
    pub payload: Value,
    /// Whether it shows in the composite.
    #[serde(default = "yes")]
    pub visible: bool,
}

/// `true`, for serde defaults.
fn yes() -> bool {
    true
}

/// A typed change to the model: the one way anything is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Mutation {
    /// Create an item (under the duplicate protocol).
    CreateItem {
        /// Its kind.
        kind: String,
        /// Its id; the store picks one when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// Its initial fields.
        #[serde(default)]
        fields: Map<String, Value>,
    },
    /// Set one field.
    SetField {
        /// The item's key.
        item: String,
        /// A JSON Pointer into its fields.
        path: String,
        /// The new value.
        value: Value,
    },
    /// Point an asset slot at a file.
    SetAsset {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The project-relative file.
        path: String,
    },
    /// Set one value inside a JSON part's file (a level's tile layout):
    /// the file is rewritten with only that value changed, and the bytes
    /// it replaces are kept so the change can be undone.
    SetPartValue {
        /// The item's key.
        item: String,
        /// The part's slot.
        slot: String,
        /// A JSON Pointer into the file's value, to one that is there.
        path: String,
        /// The new value.
        value: Value,
    },
    /// Start a JSON part that is not made yet from `value`, its whole
    /// content (an empty map of the planned size, the item's
    /// [`SliceItem::starts`]): its file is written where the item's kind
    /// lays the slot out, and taken away again by undo. Refused when the
    /// part is made, or its file is there.
    StartPart {
        /// The item's key.
        item: String,
        /// The part's slot.
        slot: String,
        /// Its whole content.
        value: Value,
    },
    /// Replace the text of a project file read as an item
    /// (`file/<path>`): the file is rewritten with `text`, and the bytes
    /// it replaces are kept so the change can be undone. Refused when the
    /// file is no longer the version the edit started from.
    SetFileText {
        /// The item's key, `file/<path>`.
        item: String,
        /// The file's new text.
        text: String,
        /// The SHA-256 of the file the edit started from.
        base_sha256: String,
    },
    /// Add a link.
    AddLink {
        /// The linking item.
        from: String,
        /// The link name.
        link: String,
        /// The linked item.
        to: String,
    },
    /// Remove a link.
    RemoveLink {
        /// The linking item.
        from: String,
        /// The link name.
        link: String,
        /// The linked item.
        to: String,
    },
    /// Delete an item.
    DeleteItem {
        /// The item's key.
        item: String,
    },
    /// Attach a note to an item, optionally to a region of it.
    Annotate {
        /// The item's key.
        item: String,
        /// The note.
        note: String,
        /// The region it is about.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        region: Option<Region>,
    },
    /// Register (or replace) a kind.
    RegisterType {
        /// The kind id.
        kind: String,
        /// Its definition, as the host's kind format has it.
        definition: Value,
    },
    /// Merge `duplicate` into `survivor`, leaving a tombstone.
    MergeItems {
        /// The item that stays.
        survivor: String,
        /// The item that becomes a tombstone.
        duplicate: String,
    },
    /// Record that `item` duplicates `of`, without merging.
    MarkDuplicate {
        /// The duplicate.
        item: String,
        /// The original.
        of: String,
    },
    /// Append a layer to an asset's working copy.
    AddEditLayer {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The layer.
        layer: EditLayer,
    },
    /// Replace a layer's payload.
    UpdateLayer {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The layer id.
        layer: String,
        /// The new payload.
        payload: Value,
    },
    /// Remove a layer.
    RemoveLayer {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The layer id.
        layer: String,
    },
    /// Show or hide a layer.
    SetLayerVisibility {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The layer id.
        layer: String,
        /// Whether it shows.
        visible: bool,
    },
    /// Flatten the visible layers into a new file version.
    CommitAsset {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
    },
    /// Drop an asset's working copy.
    DiscardWorkingCopy {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
    },
    /// Record that a part's file changed outside PolyWright (an edit in
    /// another program, a `git pull`): its reference takes the file as it
    /// is now. Only the file watcher makes it.
    ExternalEdit {
        /// The item's key.
        item: String,
        /// The project-relative file.
        path: String,
        /// The SHA-256 the watcher saw.
        sha256: String,
    },
    /// Move a stale working copy onto the file as it is now: its layers
    /// stay as they are, so they may no longer line up with the picture.
    RebaseWorkingCopy {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
    },
    /// Keep a stale working copy as a new item, a `variant_of` this one:
    /// the version the copy sat on with its visible layers on top, as a
    /// new file. The copy is dropped from this item.
    ForkWorkingCopy {
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The new item's id; the store picks one when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// Bind a field bound to a constant in the project's code to that
    /// constant in another file, which must define it exactly once; with
    /// no `path`, unbind it, so the field is the item's alone. The file
    /// watcher makes it when a constant moved to one other file.
    Rebind {
        /// The item's key.
        item: String,
        /// The field bound.
        field: String,
        /// The constant it is bound to.
        name: String,
        /// The project-relative file to bind it in; none unbinds it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// Copy `from` into a new item, or onto the item `onto`: its fields,
    /// its parts (each file written again as the target's own, where the
    /// target's kind lays it out) and its links, as far as the target's
    /// kind takes them. What it does not take is left out and said in the
    /// answer, never an error. With none of `fields`, `parts` and `links`
    /// given everything is carried; with any given, only what they name
    /// (`"*"` names all of its sort). The copy records `from` as what it
    /// was made from, and is linked to nothing for it.
    CopyItem {
        /// The item copied, which is only read.
        from: String,
        /// The existing item copied onto; a new item is made without one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        onto: Option<String>,
        /// The new item's kind, `from`'s when absent. Not with `onto`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        /// The new item's id; the store picks one when absent. Not with
        /// `onto`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// The fields carried, by their names on `from`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<String>>,
        /// The parts carried, by their slots on `from`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parts: Option<Vec<String>>,
        /// The links carried, by their names on `from`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        links: Option<Vec<String>>,
        /// What a carried field, part or link is called on the target,
        /// where that differs.
        #[serde(default, skip_serializing_if = "CopyMap::is_empty")]
        map: CopyMap,
        /// Field values written on top of what is carried.
        #[serde(default, skip_serializing_if = "Map::is_empty")]
        set: Map<String, Value>,
    },
}

/// What a copy's fields, parts and links are called on its target, each by
/// its name on the item copied ([`Mutation::CopyItem`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyMap {
    /// Fields: the source's name to the target's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
    /// Parts: the source's slot to the target's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, String>,
    /// Links: the source's name to the target's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub links: BTreeMap<String, String>,
}

impl CopyMap {
    /// Whether it renames nothing.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.parts.is_empty() && self.links.is_empty()
    }
}

/// A mutation's kind, for `emits` whitelists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MutationKind {
    /// [`Mutation::CreateItem`].
    CreateItem,
    /// [`Mutation::SetField`].
    SetField,
    /// [`Mutation::SetAsset`].
    SetAsset,
    /// [`Mutation::SetPartValue`].
    SetPartValue,
    /// [`Mutation::StartPart`].
    StartPart,
    /// [`Mutation::SetFileText`].
    SetFileText,
    /// [`Mutation::AddLink`].
    AddLink,
    /// [`Mutation::RemoveLink`].
    RemoveLink,
    /// [`Mutation::DeleteItem`].
    DeleteItem,
    /// [`Mutation::Annotate`].
    Annotate,
    /// [`Mutation::RegisterType`].
    RegisterType,
    /// [`Mutation::MergeItems`].
    MergeItems,
    /// [`Mutation::MarkDuplicate`].
    MarkDuplicate,
    /// [`Mutation::AddEditLayer`].
    AddEditLayer,
    /// [`Mutation::UpdateLayer`].
    UpdateLayer,
    /// [`Mutation::RemoveLayer`].
    RemoveLayer,
    /// [`Mutation::SetLayerVisibility`].
    SetLayerVisibility,
    /// [`Mutation::CommitAsset`].
    CommitAsset,
    /// [`Mutation::DiscardWorkingCopy`].
    DiscardWorkingCopy,
    /// [`Mutation::ExternalEdit`].
    ExternalEdit,
    /// [`Mutation::RebaseWorkingCopy`].
    RebaseWorkingCopy,
    /// [`Mutation::ForkWorkingCopy`].
    ForkWorkingCopy,
    /// [`Mutation::Rebind`].
    Rebind,
    /// [`Mutation::CopyItem`].
    CopyItem,
}

impl MutationKind {
    /// Every kind, in declaration order.
    pub const ALL: [MutationKind; 24] = [
        MutationKind::CreateItem,
        MutationKind::SetField,
        MutationKind::SetAsset,
        MutationKind::SetPartValue,
        MutationKind::StartPart,
        MutationKind::SetFileText,
        MutationKind::AddLink,
        MutationKind::RemoveLink,
        MutationKind::DeleteItem,
        MutationKind::Annotate,
        MutationKind::RegisterType,
        MutationKind::MergeItems,
        MutationKind::MarkDuplicate,
        MutationKind::AddEditLayer,
        MutationKind::UpdateLayer,
        MutationKind::RemoveLayer,
        MutationKind::SetLayerVisibility,
        MutationKind::CommitAsset,
        MutationKind::DiscardWorkingCopy,
        MutationKind::ExternalEdit,
        MutationKind::RebaseWorkingCopy,
        MutationKind::ForkWorkingCopy,
        MutationKind::Rebind,
        MutationKind::CopyItem,
    ];

    /// Whether it edits an item's authored content (fields or assets),
    /// which derived and referenced items refuse.
    pub fn edits_authored(self) -> bool {
        matches!(
            self,
            MutationKind::SetField
                | MutationKind::SetAsset
                | MutationKind::SetPartValue
                | MutationKind::StartPart
                | MutationKind::SetFileText
                | MutationKind::AddEditLayer
                | MutationKind::UpdateLayer
                | MutationKind::RemoveLayer
                | MutationKind::SetLayerVisibility
                | MutationKind::CommitAsset
                | MutationKind::DiscardWorkingCopy
                | MutationKind::RebaseWorkingCopy
                | MutationKind::ForkWorkingCopy
                | MutationKind::Rebind
                | MutationKind::CopyItem
        )
    }
}

impl Mutation {
    /// The mutation's kind.
    pub fn kind(&self) -> MutationKind {
        match self {
            Mutation::CreateItem { .. } => MutationKind::CreateItem,
            Mutation::SetField { .. } => MutationKind::SetField,
            Mutation::SetAsset { .. } => MutationKind::SetAsset,
            Mutation::SetPartValue { .. } => MutationKind::SetPartValue,
            Mutation::StartPart { .. } => MutationKind::StartPart,
            Mutation::SetFileText { .. } => MutationKind::SetFileText,
            Mutation::AddLink { .. } => MutationKind::AddLink,
            Mutation::RemoveLink { .. } => MutationKind::RemoveLink,
            Mutation::DeleteItem { .. } => MutationKind::DeleteItem,
            Mutation::Annotate { .. } => MutationKind::Annotate,
            Mutation::RegisterType { .. } => MutationKind::RegisterType,
            Mutation::MergeItems { .. } => MutationKind::MergeItems,
            Mutation::MarkDuplicate { .. } => MutationKind::MarkDuplicate,
            Mutation::AddEditLayer { .. } => MutationKind::AddEditLayer,
            Mutation::UpdateLayer { .. } => MutationKind::UpdateLayer,
            Mutation::RemoveLayer { .. } => MutationKind::RemoveLayer,
            Mutation::SetLayerVisibility { .. } => MutationKind::SetLayerVisibility,
            Mutation::CommitAsset { .. } => MutationKind::CommitAsset,
            Mutation::DiscardWorkingCopy { .. } => MutationKind::DiscardWorkingCopy,
            Mutation::ExternalEdit { .. } => MutationKind::ExternalEdit,
            Mutation::RebaseWorkingCopy { .. } => MutationKind::RebaseWorkingCopy,
            Mutation::ForkWorkingCopy { .. } => MutationKind::ForkWorkingCopy,
            Mutation::Rebind { .. } => MutationKind::Rebind,
            Mutation::CopyItem { .. } => MutationKind::CopyItem,
        }
    }

    /// The item it touches first (the new item's kind for a create, the
    /// kind id for a registration, the item copied onto or else the one
    /// copied for a copy).
    pub fn subject(&self) -> &str {
        match self {
            Mutation::CreateItem { kind, .. } | Mutation::RegisterType { kind, .. } => kind,
            Mutation::AddLink { from, .. } | Mutation::RemoveLink { from, .. } => from,
            Mutation::MergeItems { survivor, .. } => survivor,
            Mutation::CopyItem { from, onto, .. } => onto.as_ref().unwrap_or(from),
            Mutation::SetField { item, .. }
            | Mutation::SetAsset { item, .. }
            | Mutation::SetPartValue { item, .. }
            | Mutation::StartPart { item, .. }
            | Mutation::SetFileText { item, .. }
            | Mutation::DeleteItem { item }
            | Mutation::Annotate { item, .. }
            | Mutation::MarkDuplicate { item, .. }
            | Mutation::AddEditLayer { item, .. }
            | Mutation::UpdateLayer { item, .. }
            | Mutation::RemoveLayer { item, .. }
            | Mutation::SetLayerVisibility { item, .. }
            | Mutation::CommitAsset { item, .. }
            | Mutation::DiscardWorkingCopy { item, .. }
            | Mutation::ExternalEdit { item, .. }
            | Mutation::RebaseWorkingCopy { item, .. }
            | Mutation::ForkWorkingCopy { item, .. }
            | Mutation::Rebind { item, .. } => item,
        }
    }
}

/// Who made a mutation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Actor {
    /// The person at the keyboard.
    User,
    /// An agent, in a run when it has one.
    Agent {
        /// The agent's id.
        id: String,
        /// The run it acted in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<String>,
    },
    /// Another program (an external edit to a file).
    External,
    /// PolyWright itself (a transform refresh, a migration).
    System,
}

/// Where a mutation came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Origin {
    /// A panel's controller pack.
    Panel {
        /// The panel id.
        id: String,
    },
    /// An agent run's proposal.
    Run {
        /// The run id.
        id: String,
    },
    /// The file watcher.
    Watcher,
    /// Placement of a run's staged outputs.
    Placement {
        /// The run whose outputs were placed.
        run: String,
    },
    /// Undoing an earlier mutation (or landing) in the log.
    Undo {
        /// The log entry undone.
        seq: u64,
    },
    /// PolyWright itself, outside any panel or run (setup, a tool the
    /// Project Agent calls, a transform refresh).
    System,
}

#[cfg(test)]
mod tests;
