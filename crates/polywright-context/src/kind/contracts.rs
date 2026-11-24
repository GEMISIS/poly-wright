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
//! must be a one-item ref to a kind whose part is a tile sheet; a field
//! named like a value of a part's spec that sets nothing is refused with
//! the name that would set it ([`feeds`]). Each
//! problem is a [`ContractError`] whose pointer is into the kind
//! (`/parts/0/spec/tile_size`), with how to fix it. A sound's or clip's
//! `seconds` is also held to what the models that could make it were seen
//! to manage ([`Ceiling`]), when the caller knows that. A length past one
//! request is made in segments its agent joins ([`crate::join`]), so the
//! kind is refused only past what [`MOST_SEGMENTS`] segments make
//! ([`over_segments`]); whether the agent that makes it has the join is
//! its own design's check ([`over_limit`]).

use panel_spec::schema::{INHERITS_MARK, SPEC_MARK};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use panel_spec::contract::media::band;
use panel_spec::contract::{
    self, Contract, ContractError, ContractRef, Need, sprite, sprite::SpriteSpec, tile_map::MapSpec,
};

pub use panel_spec::contract::tile_sheet::SheetSpec;

use super::{AnimationSpec, ImageSpec, KindDef, PartSlot};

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
        self.sprite()
            .map(|sprite| AnimationSpec::from_sprite(&sprite))
    }
}

/// The picture rules `spec` (of `contract`) says: an image's own spec; a
/// tile sheet's or a sprite's at the size of one tile or frame, with the
/// part's background and pixel-art flags. `None` for a part that keeps no
/// picture, or whose spec gives no size.
fn picture_rules(contract: Contract, spec: &Value) -> Option<ImageSpec> {
    let flag = |name: &str| spec[name].as_bool().unwrap_or(false);
    // A spec here is resolved, so a sheet's or sprite's size reads.
    let size = match contract {
        Contract::Image => return ImageSpec::of(spec),
        Contract::TileSheet => spec["tile_size"]
            .as_u64()
            .and_then(|side| u32::try_from(side).ok())
            .map(|side| (side, side)),
        Contract::SpriteAnimation => spec["frame_size"].as_str().and_then(sprite::dimensions),
        _ => None,
    };
    let (width, height) = size?;
    Some(ImageSpec {
        width,
        height,
        alpha: flag("alpha"),
        pixel_art: flag("pixel_art"),
    })
}

impl PartSlot {
    /// The slot's spec as the kind gives it, over the contract's defaults,
    /// checked as a kind's must be; `None` with no contract, or a spec that
    /// fails the check: a part is never read by a spec the design check
    /// would refuse.
    fn kind_spec(&self) -> Option<(Contract, Value)> {
        let contract = self.contract?.contract;
        let spec = contract::resolve(contract, &[&self.spec], Need::Kind).ok()?;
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
            .then(|| AnimationSpec::of(&spec))
            .flatten()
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

    /// `kind`'s part `slot`'s spec for an item whose fields are `fields`;
    /// `Err` with what is wrong when it names no contract (as one holding to
    /// `contract` is asked for) or its spec isn't complete.
    fn made_spec(
        &self,
        kind: &str,
        slot: &str,
        fields: &Map<String, Value>,
        contract: Contract,
    ) -> Result<PartSpec, Vec<ContractError>> {
        self.part_spec(kind, slot, fields)
            .ok_or_else(|| not_a(slot, contract))?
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
/// gives, and those an item needs to be made. Each is held in the item's
/// field [`spec_field`] names.
pub fn item_params(slot: &PartSlot) -> Vec<String> {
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
/// One declared already with no default of its own takes the kind's value
/// as its default, so a form shows what an item that leaves it is made at.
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
            // Each of its elements named once, held when an item is saved.
            if contract.named_once() == Some(param.as_str()) {
                property[panel_spec::schema::UNIQUE_MARK] = json!("name");
            }
            if let Some(value) = slot.spec.get(&param) {
                property["default"] = value.clone();
            }
            // Whose spec it sets, so a panel shows it with that part.
            property[SPEC_MARK] = json!(slot.name);
            // A column that takes one of the spec's values while a row
            // leaves it empty takes it from the field that holds it.
            let columns = property["items"]["properties"].as_object_mut();
            for column in columns.into_iter().flatten().map(|(_, column)| column) {
                if let Some(from) = column.get(INHERITS_MARK).and_then(Value::as_str) {
                    column[INHERITS_MARK] = json!(spec_field(&def, &slot.name, from));
                }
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
            let default = property.get("default").cloned();
            let slot = property[SPEC_MARK].clone();
            let declared = properties.entry(name).or_insert(property);
            if let Some(own) = declared.as_object_mut() {
                own.entry(SPEC_MARK).or_insert(slot);
                if let Some(default) = default {
                    own.entry("default").or_insert(default);
                }
            }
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
    let own = own_values(def, slot, fields);
    Some(
        contract::resolve(contract.contract, &[&slot.spec, &own], Need::Make)
            .map(|spec| PartSpec { contract, spec }),
    )
}

/// The values of `slot`'s spec an item whose fields are `fields` gives,
/// by their parameters' names, each from its field ([`spec_field`]).
fn own_values(def: &KindDef, slot: &PartSlot, fields: &Map<String, Value>) -> Map<String, Value> {
    item_params(slot)
        .into_iter()
        .filter_map(|param| {
            let value = fields.get(&spec_field(def, &slot.name, &param))?;
            Some((param, value.clone()))
        })
        .collect()
}

/// `slot` of `def`'s spec for an item whose fields are `fields`, layered
/// as [`part_spec`] layers it ([`contract::layered`]) but unchecked: the
/// values the part is held to, complete or not. `None` when the slot names
/// no contract.
pub fn spec_values(
    def: &KindDef,
    slot: &PartSlot,
    fields: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let contract = slot.contract?.contract;
    let own = own_values(def, slot, fields);
    Some(contract::layered(contract, &[&slot.spec, &own]))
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
    errors.extend(pieces_error(slot, contract));
    errors
}

/// The problem with a picture slot's `pieces`: a slot that keeps many
/// pictures names them, and one that keeps one has none to name. Its
/// pointer is into the slot.
fn pieces_error(slot: &PartSlot, contract: Contract) -> Option<ContractError> {
    let named = slot
        .spec
        .get("pieces")
        .is_some_and(|pieces| !pieces.is_null());
    match (contract, slot.many, named) {
        (Contract::Image, true, false) => Some(
            ContractError::new(
                "/spec/pieces",
                "the pictures the set holds, named: [{name, look}]",
                "nothing",
            )
            .fix(
                "give the part's spec its pieces, one {name, look} for each picture, or make the \
                 part keep one picture (many: false)",
            ),
        ),
        (Contract::Image, false, true) => Some(
            ContractError::new(
                "/spec/pieces",
                "no pieces in a part that keeps one picture",
                "pieces",
            )
            .fix("remove the pieces, or make the part keep many pictures (many: true)"),
        ),
        _ => None,
    }
}

/// The longest sound or clip the models that could make a media type for
/// a purpose were seen to make, in seconds: present only when every one
/// of them was seen to fall short of a length asked of it, so a spec
/// asking for more is refused before anything is spent on it. Leviath's
/// catalog carries no length for any model; PolyWright learns these from
/// what lands (live run 16's music model answered 60 s with 30.8 s,
/// twice).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ceiling {
    /// The media type, a family such as `audio/*`.
    pub mime: String,
    /// What the media is for, such as `music`; `None` for media with no
    /// purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// The longest any of them made, in seconds.
    pub seconds: f64,
}

/// What a kind's slot's media can be made at most, in seconds, as the
/// caller knows it ([`Ceiling`]); `None` when nothing is known to be
/// short, so the spec passes.
pub type Ceilings<'a> = &'a dyn Fn(&KindDef, &PartSlot) -> Option<f64>;

/// No ceiling known: every length passes the design check.
pub fn no_ceiling(_: &KindDef, _: &PartSlot) -> Option<f64> {
    None
}

/// Whether a `seconds` asked of a model with the ceiling `limit` is more
/// than it makes: past the longest length a spec of `limit` seconds
/// admits ([`band`]), since a spec that close to the limit lands.
pub fn exceeds(seconds: f64, limit: f64) -> bool {
    seconds > band(limit).1
}

/// Whether a `seconds` asked of a model that makes at least `least` is
/// less than it makes: `least` is past the longest length a spec of
/// `seconds` admits ([`band`]), so what it makes is refused at landing,
/// as too long.
pub fn falls_below(seconds: f64, least: f64) -> bool {
    least > band(seconds).1
}

/// The most segments one part is made in: past them a length is refused
/// at design, however it would be joined, so a spec can't ask for a run
/// of paid requests without end.
pub const MOST_SEGMENTS: u32 = 10;

/// How many segments of at most `limit` seconds make `seconds`.
pub fn segments_for(seconds: f64, limit: f64) -> u32 {
    let count = (seconds / limit.max(f64::MIN_POSITIVE)).ceil();
    count.clamp(1.0, f64::from(u32::MAX)) as u32
}

/// A sound or a clip, as a finding names it.
fn what(contract: Contract) -> &'static str {
    match contract {
        Contract::Video => "clip",
        _ => "sound",
    }
}

/// The problem with a sound or clip (`contract`) whose spec asks for
/// `seconds` when `limit` is the most any model that could make it was
/// seen to make in one request, made by an agent with no join for it: the
/// one finding the agent's design check, the gap review and a dispatch
/// share. Its fix is the segments and the join. Its pointer is into the
/// spec.
pub fn over_limit(contract: Contract, seconds: f64, limit: f64) -> ContractError {
    let what = what(contract);
    ContractError::new(
        "/seconds",
        format!(
            "a {what} of at most {limit} s, the most any model connected that makes it was seen \
             to make in one request, or an agent that makes it in segments and joins them"
        ),
        format!("{seconds} s"),
    )
    .fix(format!(
        "{}; or lower seconds to {limit} or less, or connect a model that makes a {what} that \
         long",
        in_segments(seconds, limit)
    ))
    .held_by(&["seconds"])
}

/// How a sound of `seconds` is made from segments of at most `limit`
/// seconds, the most a model makes in one request: the first fix the
/// refusals that segments help with offer.
fn in_segments(seconds: f64, limit: f64) -> String {
    let count = segments_for(seconds, limit);
    format!(
        "make it in {count} segments of at most {limit} s and join them: the agent that makes it \
         needs a stage that makes the segments one after another, each told how the last one \
         ended, and a join stage that calls items__media_join with them and names this part"
    )
}

/// The problem with a sound or clip (`contract`) whose spec asks for
/// `seconds` when the models connected that could make it make at most
/// `limit` seconds (the most any that makes less was seen to make in one
/// request) or at least `least` (the least any that makes more is taken
/// to make): a dispatch's refusal, which the caller follows with what each
/// model makes. Segments of the shorter length join to it. Its pointer is
/// into the spec.
pub fn between_models(
    contract: Contract,
    seconds: f64,
    (limit, least): (f64, f64),
) -> ContractError {
    let what = what(contract);
    ContractError::new(
        "/seconds",
        format!(
            "a {what} of at most {limit} s or of at least {least} s: no model connected that \
             makes it makes a length between"
        ),
        format!("{seconds} s"),
    )
    .fix(format!(
        "{}; or change seconds to {limit} or less or to {least} or more, or connect a model \
         that makes a {what} that long",
        in_segments(seconds, limit)
    ))
    .held_by(&["seconds"])
}

/// The problem with a sound or clip (`contract`) whose spec asks for
/// `seconds` when every model connected that could make it makes more:
/// at least `least` seconds, the least any is taken to make. A dispatch's
/// refusal, which the caller follows with what each model makes. Its
/// pointer is into the spec.
pub fn under_least(contract: Contract, seconds: f64, least: f64) -> ContractError {
    let what = what(contract);
    ContractError::new(
        "/seconds",
        format!(
            "a {what} of at least {least} s: no model connected that makes it makes a shorter one"
        ),
        format!("{seconds} s"),
    )
    .fix(format!(
        "raise seconds to {least} or more, or connect a model that makes a shorter {what}"
    ))
    .held_by(&["seconds"])
}

/// The problem with a sound or clip (`contract`) whose spec asks for
/// `seconds` when even [`MOST_SEGMENTS`] segments of `limit` seconds, the
/// most a model makes in one request, are shorter: the kind's design
/// check's. Its pointer is into the spec.
pub fn over_segments(contract: Contract, seconds: f64, limit: f64) -> ContractError {
    let what = what(contract);
    let most = limit * f64::from(MOST_SEGMENTS);
    ContractError::new(
        "/seconds",
        format!(
            "a {what} of at most {most} s: {MOST_SEGMENTS} segments joined, each the {limit} s \
             the most any model connected that makes it was seen to make in one request"
        ),
        format!("{seconds} s"),
    )
    .fix(format!(
        "lower seconds to {most} or less, or connect a model that makes a longer {what}"
    ))
    .held_by(&["seconds"])
}

/// [`over_segments`] for `slot` of `def`, when it holds a sound or clip
/// whose spec's `seconds` is over what [`MOST_SEGMENTS`] segments of what
/// `ceiling` says one request makes can make.
fn length_error(def: &KindDef, slot: &PartSlot, ceiling: Ceilings<'_>) -> Option<ContractError> {
    let contract = slot.contract?.contract;
    if !matches!(contract, Contract::Audio | Contract::Video) {
        return None;
    }
    let seconds = slot.spec.get("seconds").and_then(Value::as_f64)?;
    let limit = ceiling(def, slot)?;
    let most = limit * f64::from(MOST_SEGMENTS);
    exceeds(seconds, most).then(|| over_segments(contract, seconds, limit).under("/spec"))
}

/// Every problem with `def`'s parts' contracts, its links considered:
/// each of its slots ([`slot_errors`]), each tile map's tile set a
/// one-item ref of `def` to a kind `kind_of` finds whose part is a tile
/// sheet, each sound's or clip's length within what [`MOST_SEGMENTS`]
/// segments of what `ceiling` says one request makes can make
/// ([`over_segments`]), and no field named like a value of a part's spec
/// that sets nothing ([`feeds::unfed`]), and each field that does set one
/// of the contract's type and the kind's value ([`feeds::declared_errors`]).
/// Pointers are into the kind.
pub fn design_errors(
    def: &KindDef,
    kind_of: &dyn Fn(&str) -> Option<KindDef>,
    ceiling: Ceilings<'_>,
) -> Vec<ContractError> {
    let mut errors: Vec<ContractError> = feeds::unfed(def).iter().map(feeds::unfed_error).collect();
    errors.extend(feeds::declared_errors(def));
    for (at, slot) in def.parts.iter().enumerate() {
        let base = format!("/parts/{at}");
        errors.extend(slot_errors(slot).into_iter().map(|e| e.under(&base)));
        errors.extend(length_error(def, slot, ceiling).map(|e| e.under(&base)));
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
/// kinds looked up among `defs` and the core kinds, lengths held to
/// `ceiling`.
pub fn design_lines(defs: &[KindDef], ceiling: Ceilings<'_>) -> Vec<String> {
    let core = super::core_kinds();
    let kind_of = |id: &str| {
        defs.iter()
            .chain(&core)
            .find(|def| def.id.as_str() == id)
            .cloned()
    };
    defs.iter()
        .flat_map(|def| {
            design_errors(def, &kind_of, ceiling)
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

pub mod feeds;
pub mod files;
pub mod findings;
pub mod held;
pub mod maps;

#[cfg(test)]
mod tests;
