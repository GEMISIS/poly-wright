//! A kind's part contracts and their specs, in the model.
//!
//! Each part slot of a project kind names its contract
//! ([`panel_spec::contract`]) and gives the spec values every item of the
//! kind shares (`spec`). An item gives its own values as fields: the
//! parameter's name (`tile_size`, `tiles`), or `<slot>_<param>` when two of
//! the kind's slots take a parameter of that name ([`spec_field`]). The
//! catalog adds each such field to the kind's fields schema, typed by the
//! contract and starting from the kind's value ([`with_spec_fields`]), so it
//! validates like any field and a panel's form edits it.
//!
//! What a part is made and read by is its [`PartSpec`]: the contract's
//! defaults, under the kind's values, under the item's, checked
//! ([`super::KindCatalog::part_spec`]).
//!
//! The design check ([`design_errors`]) refuses a part with no contract,
//! one whose types the contract does not take, and a spec missing what the
//! kind must give or holding what it does not take; a tile map's tile set
//! must be a one-item ref to a kind whose part is a tile sheet. Each
//! problem is a [`ContractError`] whose pointer is into the kind
//! (`/parts/0/spec/tile_size`), with how to fix it.

use serde_json::{Map, Value, json};

use panel_spec::contract::{
    self, Contract, ContractError, ContractRef, Need, image, sprite::SpriteSpec, tile_map::MapSpec,
};

pub use panel_spec::contract::tile_sheet::SheetSpec;

use super::{AnimationSpec, AnimationState, AnimationStorage, ImageSpec, KindDef, PartSlot};

/// A part's contract and its resolved spec.
#[derive(Debug, Clone, PartialEq)]
pub struct PartSpec {
    /// The contract.
    pub contract: ContractRef,
    /// Its spec: defaults, the kind's values and the item's, checked.
    pub spec: Value,
}

impl PartSpec {
    /// The tile sheet it describes, for a `tile_sheet@1` part.
    pub fn sheet(&self) -> Option<SheetSpec> {
        (self.contract.contract == Contract::TileSheet)
            .then(|| SheetSpec::of(&self.spec))
            .flatten()
    }

    /// The map it describes, for a `tile_map@1` part.
    pub fn map(&self) -> Option<MapSpec> {
        (self.contract.contract == Contract::TileMap)
            .then(|| MapSpec::of(&self.spec))
            .flatten()
    }

    /// The sprite it describes, for a `sprite_animation@1` part.
    pub fn sprite(&self) -> Option<SpriteSpec> {
        (self.contract.contract == Contract::SpriteAnimation)
            .then(|| SpriteSpec::of(&self.spec))
            .flatten()
    }

    /// What its pictures must look like as they land: an image at its
    /// size, a tile sheet's tiles at the tile size, a sprite's frames at
    /// the frame size; `None` for a part that keeps no picture.
    pub fn picture_rules(&self) -> Option<ImageSpec> {
        picture_rules(self.contract.contract, &self.spec)
    }

    /// Its animation as the frames' jobs and files take it, for a sprite.
    pub fn animation(&self) -> Option<AnimationSpec> {
        self.sprite().map(|sprite| animation_of(&sprite))
    }
}

/// The picture rules `spec` (of `contract`) says.
fn picture_rules(contract: Contract, spec: &Value) -> Option<ImageSpec> {
    let flag = |name: &str| spec[name].as_bool().unwrap_or(false);
    let size = match contract {
        Contract::Image => {
            let image = image::ImageSpec::of(spec)?;
            Some(format!("{}x{}", image.width, image.height))
        }
        Contract::TileSheet => spec["tile_size"]
            .as_u64()
            .map(|side| format!("{side}x{side}")),
        Contract::SpriteAnimation => spec["frame_size"].as_str().map(str::to_owned),
        _ => return None,
    };
    Some(ImageSpec {
        size,
        alpha: flag("alpha"),
        pixel_art: flag("pixel_art"),
    })
}

/// A sprite spec as an [`AnimationSpec`].
fn animation_of(sprite: &SpriteSpec) -> AnimationSpec {
    AnimationSpec {
        frame_size: sprite.frame_size.clone(),
        fps: sprite.fps,
        storage: match sprite.storage.as_str() {
            "frames" => AnimationStorage::Frames,
            _ => AnimationStorage::Sheet,
        },
        states: sprite
            .states
            .iter()
            .map(|state| AnimationState {
                name: state.name.clone(),
                frames: state.frames,
                looping: state.looping,
                fps: state.fps,
            })
            .collect(),
    }
}

impl PartSlot {
    /// The slot's spec as the kind gives it, over the contract's defaults,
    /// unchecked; `None` with no contract.
    fn kind_spec(&self) -> Option<(Contract, Value)> {
        let contract = self.contract?.contract;
        let spec = contract::resolve(contract, &[&self.spec], Need::Kind)
            .unwrap_or_else(|_| Value::Object(self.spec.clone()));
        Some((contract, spec))
    }

    /// What its pictures must look like, as the kind says ([`PartSpec`]
    /// says it for one item).
    pub fn image(&self) -> Option<ImageSpec> {
        let (contract, spec) = self.kind_spec()?;
        picture_rules(contract, &spec)
    }

    /// Its animation, as the kind declares it, for a sprite part.
    pub fn animation(&self) -> Option<AnimationSpec> {
        let (contract, spec) = self.kind_spec()?;
        (contract == Contract::SpriteAnimation)
            .then(|| SpriteSpec::of(&spec))
            .flatten()
            .map(|sprite| animation_of(&sprite))
    }

    /// Whether it holds to `contract`.
    pub fn holds(&self, contract: Contract) -> bool {
        self.contract.is_some_and(|c| c.contract == contract)
    }
}

impl super::KindCatalog {
    /// The tile sheet `kind`'s part `slot` is for an item whose fields are
    /// `fields`, with its picture rules; `Err` with what is wrong when its
    /// spec isn't complete or the part is no `tile_sheet@1`.
    pub fn sheet_spec(
        &self,
        kind: &str,
        slot: &str,
        fields: &Map<String, Value>,
    ) -> Result<(SheetSpec, Option<ImageSpec>), Vec<ContractError>> {
        let spec = self.made_spec(kind, slot, fields, Contract::TileSheet)?;
        let sheet = spec
            .sheet()
            .ok_or_else(|| not_a(slot, Contract::TileSheet))?;
        Ok((sheet, spec.picture_rules()))
    }

    /// The animation `kind`'s part `slot` is for an item whose fields are
    /// `fields`, with its frames' picture rules; `Err` with what is wrong
    /// when its spec isn't complete or the part is no `sprite_animation@1`.
    pub fn animation_spec(
        &self,
        kind: &str,
        slot: &str,
        fields: &Map<String, Value>,
    ) -> Result<(AnimationSpec, Option<ImageSpec>), Vec<ContractError>> {
        let spec = self.made_spec(kind, slot, fields, Contract::SpriteAnimation)?;
        let animation = spec
            .animation()
            .ok_or_else(|| not_a(slot, Contract::SpriteAnimation))?;
        Ok((animation, spec.picture_rules()))
    }

    /// `kind`'s part `slot`'s spec for an item whose fields are `fields`,
    /// when it holds to `contract`; `Err` with what is wrong otherwise.
    fn made_spec(
        &self,
        kind: &str,
        slot: &str,
        fields: &Map<String, Value>,
        contract: Contract,
    ) -> Result<PartSpec, Vec<ContractError>> {
        let spec = self
            .part_spec(kind, slot, fields)
            .ok_or_else(|| not_a(slot, contract))??;
        match spec.contract.contract == contract {
            true => Ok(spec),
            false => Err(not_a(slot, contract)),
        }
    }
}

/// What is wrong with the part `slot` asked for as one holding to
/// `contract` when it holds to none, or another.
pub(crate) fn not_a(slot: &str, contract: Contract) -> Vec<ContractError> {
    vec![ContractError::new(
        "",
        format!("a part that holds to {}", ContractRef::current(contract)),
        format!("the part {slot:?}"),
    )]
}

/// The parameters of `slot`'s contract an item may give: those the kind
/// gives, and those an item needs to be made.
fn item_params(slot: &PartSlot) -> Vec<String> {
    let Some(contract) = slot.contract.map(|c| c.contract) else {
        return Vec::new();
    };
    let mut names: Vec<String> = slot.spec.keys().cloned().collect();
    for name in contract.required(Need::Make) {
        if !names.iter().any(|known| known == name) {
            names.push((*name).to_owned());
        }
    }
    names.retain(|name| !contract.kind_only().contains(&name.as_str()));
    names
}

/// The field of `def` that holds an item's value of `slot`'s parameter
/// `param`: its name, or `<slot>_<param>` when another of the kind's slots
/// takes a parameter of that name too.
pub fn spec_field(def: &KindDef, slot: &str, param: &str) -> String {
    let shared = def
        .parts
        .iter()
        .filter(|other| other.name != slot)
        .any(|other| item_params(other).iter().any(|name| name == param));
    match shared {
        true => format!("{slot}_{param}"),
        false => param.to_owned(),
    }
}

/// `def` with a field for each spec parameter an item of it may give, not
/// declared already: typed by the contract, its default the kind's value.
pub fn with_spec_fields(mut def: KindDef) -> KindDef {
    let mut added = Map::new();
    for slot in &def.parts {
        let Some(contract) = slot.contract.map(|c| c.contract) else {
            continue;
        };
        let schema = contract.spec_schema();
        for param in item_params(slot) {
            let Some(property) = schema["properties"].get(&param) else {
                continue;
            };
            let mut property = property.clone();
            if let Some(value) = slot.spec.get(&param) {
                property["default"] = value.clone();
            }
            added.insert(spec_field(&def, &slot.name, &param), property);
        }
    }
    if added.is_empty() {
        return def;
    }
    let fields = def
        .fields
        .get_or_insert_with(|| json!({"type": "object", "properties": {}}));
    if fields.get("properties").is_none() {
        fields["properties"] = json!({});
    }
    if let Some(properties) = fields["properties"].as_object_mut() {
        for (name, property) in added {
            properties.entry(name).or_insert(property);
        }
    }
    def
}

/// `slot` of `def`'s spec for an item whose fields are `fields`: the
/// contract's defaults, the kind's values, then the item's, checked as a
/// part being made or read needs. `None` when the slot names no contract.
pub fn part_spec(
    def: &KindDef,
    slot: &PartSlot,
    fields: &Map<String, Value>,
) -> Option<Result<PartSpec, Vec<ContractError>>> {
    let contract = slot.contract?;
    let own: Map<String, Value> = item_params(slot)
        .into_iter()
        .filter_map(|param| {
            let value = fields.get(&spec_field(def, &slot.name, &param))?;
            Some((param, value.clone()))
        })
        .collect();
    Some(
        contract::resolve(contract.contract, &[&slot.spec, &own], Need::Make)
            .map(|spec| PartSpec { contract, spec }),
    )
}

/// The checks a slot that names a contract passes on its own: the types
/// it takes are the contract's, and its spec gives what the kind must.
/// Each problem's pointer is into the slot.
pub fn slot_errors(slot: &PartSlot) -> Vec<ContractError> {
    let Some(contract) = slot.contract.map(|c| c.contract) else {
        let ids: Vec<&str> = contract::ALL.iter().map(|c| c.id()).collect();
        return vec![
            ContractError::new("/contract", "the contract its file holds to", "nothing").fix(
                format!(
                    "give the part a contract, one of {}, such as `contract: image@1`, and its \
                     spec",
                    ids.join(", ")
                ),
            ),
        ];
    };
    let mut errors = Vec::new();
    let takes = contract.accepts();
    for (at, pattern) in slot.accepts.iter().enumerate() {
        if !takes
            .iter()
            .any(|wide| super::pattern_within(pattern, wide))
        {
            errors.push(
                ContractError::new(
                    &format!("/accepts/{at}"),
                    format!("a type {} takes ({})", contract.id(), takes.join(", ")),
                    pattern.clone(),
                )
                .fix(format!("accept {}", takes.join(", "))),
            );
        }
    }
    if let Err(found) = contract::resolve(contract, &[&slot.spec], Need::Kind) {
        errors.extend(found.into_iter().map(|e| e.under("/spec")));
    }
    errors
}

/// Every problem with `def`'s parts' contracts, its links considered:
/// each of its slots ([`slot_errors`]), and each tile map's tile set a
/// one-item ref of `def` to a kind `kind_of` finds whose part is a tile
/// sheet. Pointers are into the kind.
pub fn design_errors(
    def: &KindDef,
    kind_of: &dyn Fn(&str) -> Option<KindDef>,
) -> Vec<ContractError> {
    let mut errors = Vec::new();
    for (at, slot) in def.parts.iter().enumerate() {
        let base = format!("/parts/{at}");
        errors.extend(slot_errors(slot).into_iter().map(|e| e.under(&base)));
        if slot.holds(Contract::TileMap)
            && let Some(link) = slot.spec.get("tileset").and_then(Value::as_str)
            && let Some(problem) = tileset_problem(def, link, kind_of)
        {
            errors.push(problem.under(&format!("{base}/spec/tileset")));
        }
    }
    errors
}

/// [`design_errors`] for every kind of `defs`, each a sentence naming its
/// kind (`The kind "level" at /parts/0/spec/width: expected ...`), the
/// kinds looked up among `defs` and the core kinds.
pub fn design_lines(defs: &[KindDef]) -> Vec<String> {
    let core = super::core_kinds();
    let kind_of = |id: &str| {
        defs.iter()
            .chain(&core)
            .find(|def| def.id.as_str() == id)
            .cloned()
    };
    defs.iter()
        .flat_map(|def| {
            design_errors(def, &kind_of)
                .into_iter()
                .map(|error| format!("The kind {:?} {error}", def.id.as_str()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// What is wrong with `def`'s tile map drawing its tiles through the ref
/// `link`; `None` when it is a one-item ref to a kind with a tile sheet.
fn tileset_problem(
    def: &KindDef,
    link: &str,
    kind_of: &dyn Fn(&str) -> Option<KindDef>,
) -> Option<ContractError> {
    let wanted = "a one-item ref of the kind to a kind whose part is a tile_sheet@1";
    let Some(reference) = def.refs.iter().find(|r| r.name == link && !r.many) else {
        let refs: Vec<&str> = def.refs.iter().map(|r| r.name.as_str()).collect();
        return Some(
            ContractError::new("", wanted, format!("{link:?}, refs: {}", refs.join(", ")))
                .fix("add a ref to the tile set's kind (many: false) and name it here"),
        );
    };
    let target = reference.kind.as_ref().and_then(|id| kind_of(id.as_str()));
    let sheet = target
        .as_ref()
        .is_some_and(|kind| kind.parts.iter().any(|p| p.holds(Contract::TileSheet)));
    (!sheet).then(|| {
        ContractError::new(
            "",
            wanted,
            format!(
                "a ref to {}",
                reference.kind.as_ref().map_or("any kind", |id| id.as_str())
            ),
        )
        .fix("link the map's kind to a kind with a tile_sheet@1 part")
    })
}

pub mod files;

#[cfg(test)]
mod tests;
