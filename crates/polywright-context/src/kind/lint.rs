//! A deterministic lint for a kind's design, run when a kind is proposed
//! and again whenever kinds are saved.
//!
//! A form is only as good as its fields' schemas, and a model writes
//! schemas loosely. The lint finds what code can tell for sure:
//!
//! - **Options in a description** (`"player, enemy, boss or npc"`): a
//!   string field that names its choices in words is a closed set, so its
//!   form should be a dropdown. When the description is only the list and
//!   it has at least three options, the `enum` is applied
//!   ([`Finding::Applied`]); otherwise it is suggested
//!   ([`Finding::Suggested`]).
//! - **A number with no default**: its form would open on 0, whatever 0
//!   means for it. It is flagged with a default to start from
//!   ([`Finding::NoDefault`]); choosing one is the author's call.
//! - **Reserved names**: a field named like a record's own keys, or like
//!   one of the kind's parts or refs, is refused ([`reserved`]).
//! - **A state too short to move**: an animated part's state of one frame
//!   is a still picture, and one that plays over and over needs a few to
//!   read as motion. The live run of 2026-11-19's character kind was
//!   proposed with a jump of one frame. It is flagged with the fewest it
//!   needs ([`Finding::FewFrames`]); a count kept as it is on a second
//!   proposal stands, and one the user sets is never looked at.
//! - **A tile map that says no fill**: how much of a level an agent
//!   builds was a sentence in a prompt, and a 100x20 map came back as a
//!   floor and four markers (2026-11-19). A map's spec can say it
//!   (`fill`), as a value each item shows and the user sets; one that
//!   doesn't is flagged ([`Finding::NoFill`]), and proposed again as it
//!   is, it stands: any amount is then taken.

use std::collections::BTreeSet;

use panel_spec::contract::Contract;
use panel_spec::contract::tile_map::Fill;
use serde_json::{Map, Value};

use super::KindDef;

/// Field names a record keeps for itself.
pub const RESERVED_FIELDS: [&str; 7] =
    ["id", "kind", "parts", "refs", "fields", "created", "origin"];

/// The fewest options a description lists for the enum to be applied
/// without asking: two options could as well be two synonyms.
pub const APPLY_AT: usize = 3;

/// The fewest frames a state has to move at all.
pub const MIN_FRAMES: u32 = 2;

/// The fewest frames a state that plays over and over has to read as
/// motion.
pub const MIN_LOOP_FRAMES: u32 = 4;

/// The most characters an option has.
const MAX_OPTION: usize = 24;

/// What the lint found in a kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Finding {
    /// The field's description listed its options, and they were made its
    /// `enum`.
    Applied {
        /// The field.
        field: String,
        /// Its options.
        options: Vec<String>,
    },
    /// The field's description seems to list options, but not plainly
    /// enough to act on: make it an `enum`, or say it plainly.
    Suggested {
        /// The field.
        field: String,
        /// The options it seems to list.
        options: Vec<String>,
    },
    /// A number with no `default`.
    NoDefault {
        /// The field.
        field: String,
        /// A value to start from, inside its bounds.
        suggested: Value,
    },
    /// An animated part's state with too few frames to read as motion.
    FewFrames {
        /// The part.
        part: String,
        /// The state.
        state: String,
        /// The frames it is given.
        frames: u32,
        /// Whether it plays over and over.
        looping: bool,
    },
    /// A tile map part whose spec says no `fill`.
    NoFill {
        /// The part.
        part: String,
    },
}

impl Finding {
    /// The finding as advice to the kind's author; `None` for one that was
    /// applied and needs nothing more.
    #[must_use]
    pub fn advice(&self, kind: &str) -> Option<String> {
        match self {
            Self::Applied { .. } => None,
            Self::Suggested { field, options } => Some(format!(
                "The kind {kind:?}: its field {field:?} seems to list its options ({}) in the \
                 description. If they are all it can be, give it \"options\" so its form is a \
                 dropdown; if not, say so in the description.",
                options.join(", ")
            )),
            Self::NoDefault { field, suggested } => Some(format!(
                "The kind {kind:?}: its number field {field:?} has no default, so its form opens \
                 on 0. Give it a \"default\" that makes sense for it, such as {suggested}, and \
                 its \"minimum\" and \"maximum\" when it has them."
            )),
            Self::FewFrames {
                part,
                state,
                frames,
                looping,
            } => {
                let needs = match looping {
                    true => format!(
                        "a state that plays over and over needs at least {MIN_LOOP_FRAMES} to \
                         read as motion (or \"loop\": false when it plays once, and at least \
                         {MIN_FRAMES})"
                    ),
                    false => format!("a state needs at least {MIN_FRAMES} to move at all"),
                };
                Some(format!(
                    "The kind {kind:?}: its part {part:?} gives the state {state:?} {frames} \
                     frame(s), and {needs}. Give it more; if it is right as it is (a pose held \
                     still), propose it again as it is."
                ))
            }
            Self::NoFill { part } => Some(format!(
                "The kind {kind:?}: its part {part:?} is a tile map whose spec says no \"fill\", \
                 so nothing says how much of it an agent builds, and a level can come back as a \
                 floor and little else. Give its spec \"fill\": \"sparse\", \"medium\" or \
                 \"dense\" ({}); each item then shows it as a choice the user can change. On \
                 an entity that stands on the tiles, say \"placed\" too. If any amount is \
                 right, propose it again as it is.",
                Fill::bands_in_words()
            )),
        }
    }
}

/// A kind after the lint, and what it found.
#[derive(Debug, Clone, PartialEq)]
pub struct Linted {
    /// The kind, with the unambiguous findings applied.
    pub def: KindDef,
    /// Everything found, in field order.
    pub findings: Vec<Finding>,
}

/// `Err` naming the first field called a reserved name, or called the
/// same as one of the kind's parts or refs.
pub fn reserved(def: &KindDef) -> Result<(), String> {
    let taken: BTreeSet<&str> = def
        .parts
        .iter()
        .map(|part| part.name.as_str())
        .chain(def.refs.iter().map(|link| link.name.as_str()))
        .collect();
    for name in properties(def).into_iter().flat_map(Map::keys) {
        if RESERVED_FIELDS.contains(&name.as_str()) {
            return Err(format!(
                "its field {name:?} is a name a record keeps for itself: use another, such as \
                 \"{name}_value\" or a more specific word"
            ));
        }
        if taken.contains(name.as_str()) {
            return Err(format!(
                "its field {name:?} has the name of one of its parts or refs: each name is used \
                 once"
            ));
        }
    }
    Ok(())
}

/// The properties of `def`'s fields schema.
fn properties(def: &KindDef) -> Option<&Map<String, Value>> {
    def.fields.as_ref()?.get("properties")?.as_object()
}

/// `def` with every unambiguous fix applied, and what the lint found: for
/// a kind being proposed, whose fields have no values yet.
#[must_use]
pub fn lint(def: &KindDef) -> Linted {
    lint_stored(def, &|_, _| true)
}

/// [`lint`] for a kind that exists, whose items may hold values already:
/// an `enum` is applied to a field only when `fits` says the values its
/// items hold for it (field name, options) are all among the options.
/// Otherwise it is only suggested, and nothing a project holds is
/// changed or contradicted.
#[must_use]
pub fn lint_stored(def: &KindDef, fits: &dyn Fn(&str, &[String]) -> bool) -> Linted {
    let mut def = def.clone();
    let mut findings = few_frames(&def);
    findings.extend(no_fill(&def));
    let Some(Value::Object(properties)) = def
        .fields
        .as_mut()
        .and_then(|fields| fields.get_mut("properties"))
    else {
        return Linted { def, findings };
    };
    for (name, schema) in properties.iter_mut() {
        match schema.get("type").and_then(Value::as_str) {
            Some("string") => options_found(name, schema, fits, &mut findings),
            Some("number" | "integer") if schema.get("default").is_none() => {
                findings.push(Finding::NoDefault {
                    field: name.clone(),
                    suggested: suggested_default(schema),
                });
            }
            _ => {}
        }
    }
    order_fields(&mut def, &[]);
    Linted { def, findings }
}

/// The states of `def`'s animated parts given too few frames to read as
/// motion: under [`MIN_LOOP_FRAMES`] for one that plays over and over,
/// under [`MIN_FRAMES`] for one that plays once.
fn few_frames(def: &KindDef) -> Vec<Finding> {
    let mut found = Vec::new();
    for part in &def.parts {
        let states = part.animation().map(|spec| spec.states);
        for state in states.into_iter().flatten() {
            let least = match state.looping {
                true => MIN_LOOP_FRAMES,
                false => MIN_FRAMES,
            };
            if state.frames < least {
                found.push(Finding::FewFrames {
                    part: part.name.clone(),
                    state: state.name,
                    frames: state.frames,
                    looping: state.looping,
                });
            }
        }
    }
    found
}

/// The tile map parts of `def` whose spec says no `fill`.
fn no_fill(def: &KindDef) -> Vec<Finding> {
    let maps = def
        .parts
        .iter()
        .filter(|part| part.holds(Contract::TileMap));
    maps.filter(|part| !part.spec.contains_key("fill"))
        .map(|part| Finding::NoFill {
            part: part.name.clone(),
        })
        .collect()
}

/// A value for a number to start from: its minimum when it has one (or
/// the nearest bound to 0), otherwise 0.
fn suggested_default(schema: &Value) -> Value {
    let min = schema.get("minimum").and_then(Value::as_f64);
    let max = schema.get("maximum").and_then(Value::as_f64);
    let start = 0.0_f64.max(min.unwrap_or(0.0)).min(max.unwrap_or(f64::MAX));
    match start.fract() == 0.0 && start.abs() < 9.0e15 {
        true => Value::from(start as i64),
        false => Value::from(start),
    }
}

/// Look for options in the string field `name`'s description, applying
/// them when plain.
fn options_found(
    name: &str,
    schema: &mut Value,
    fits: &dyn Fn(&str, &[String]) -> bool,
    findings: &mut Vec<Finding>,
) {
    let prose = schema.get("format").and_then(Value::as_str) == Some("textarea")
        || schema.get("x-multiline") == Some(&Value::Bool(true))
        || schema.get("maxLength").is_some()
        || schema.get("pattern").is_some();
    let Some(description) = schema.get("description").and_then(Value::as_str) else {
        return;
    };
    if prose || schema.get("enum").is_some() {
        return;
    }
    let Some((options, plain)) = options_in(description) else {
        return;
    };
    let field = name.to_owned();
    if plain && options.len() >= APPLY_AT && fits(name, &options) {
        schema["enum"] = Value::from(options.clone());
        findings.push(Finding::Applied { field, options });
    } else {
        findings.push(Finding::Suggested { field, options });
    }
}

/// The options a description lists, and whether the description is only
/// that list.
fn options_in(description: &str) -> Option<(Vec<String>, bool)> {
    let text = description.trim().trim_end_matches('.').trim();
    let lower = text.to_ascii_lowercase();
    let list = ["one of:", "one of", "either", "options:", "options"]
        .iter()
        .find_map(|prefix| {
            lower
                .starts_with(prefix)
                .then(|| text.get(prefix.len()..).unwrap_or_default())
        })
        .unwrap_or(text);
    if let Some(options) = list_of(list) {
        return Some((options, true));
    }
    let inside = text
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(inside, _)| inside)
        .or_else(|| text.split_once(':').map(|(_, rest)| rest));
    inside.and_then(list_of).map(|options| (options, false))
}

/// `text` as a list of single-word options: "a, b or c", "a/b/c" or "a, b,
/// and c"; `None` for anything else.
fn list_of(text: &str) -> Option<Vec<String>> {
    let text = text.trim().trim_end_matches('.');
    let spaced = text.replace(" or ", ",").replace(" and ", ",");
    let mut options: Vec<String> = Vec::new();
    for part in spaced.split([',', '/']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let plain = part.len() <= MAX_OPTION
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !plain || options.iter().any(|seen| seen == part) {
            return None;
        }
        options.push(part.to_owned());
    }
    (options.len() >= 2).then_some(options)
}

/// The keyword that carries a fields schema's field order, as panels'
/// forms read it.
pub const ORDER_KEY: &str = "x-order";

/// Names that identify an item; they come first.
const IDENTITY: [&str; 4] = ["name", "title", "label", "id"];

/// The property names, `given` first as given, then any others.
fn in_order(properties: &Map<String, Value>, given: &[String]) -> Vec<String> {
    let mut names: Vec<String> = given
        .iter()
        .filter(|name| properties.contains_key(name.as_str()))
        .cloned()
        .collect();
    for name in properties.keys() {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// `fields`' property names in the order a form should list them: what
/// identifies the item, then its short choices and text, then its prose,
/// then its numbers, its switches and last its lists and links. Names in
/// the same group keep the order they are given in.
#[must_use]
pub fn natural_order(properties: &Map<String, Value>, given: &[String]) -> Vec<String> {
    let mut names = in_order(properties, given);
    let rank = |name: &String| -> u8 {
        let schema = &properties[name.as_str()];
        let format = schema.get("format").and_then(Value::as_str).unwrap_or("");
        match schema.get("type").and_then(Value::as_str) {
            _ if IDENTITY.contains(&name.as_str()) => 0,
            _ if format.starts_with("ref:") => 6,
            Some("string") if format == "textarea" => 2,
            Some("string") => 1,
            Some("number" | "integer") => 3,
            Some("boolean") => 4,
            _ => 5,
        }
    };
    names.sort_by_key(rank);
    names
}

/// `def` with its fields' `x-order` set when it has none: from `given`
/// as it is when that is a deliberate order (not just alphabetical, which
/// is what a file written from a map looks like), else the
/// [`natural_order`] of the properties.
pub fn order_fields(def: &mut KindDef, given: &[String]) {
    let Some(fields) = def.fields.as_mut() else {
        return;
    };
    if fields.get(ORDER_KEY).is_some() {
        return;
    }
    let Some(properties) = fields.get("properties").and_then(Value::as_object) else {
        return;
    };
    let sorted = given.windows(2).all(|pair| pair[0] <= pair[1]);
    let order = match sorted {
        true => natural_order(properties, &[]),
        false => in_order(properties, given),
    };
    fields[ORDER_KEY] = Value::from(order);
}

/// The names of the fields a kind's YAML text lists, in the order the file
/// lists them; empty when it lists none or is not YAML.
#[must_use]
pub fn file_order(text: &str) -> Vec<String> {
    let Ok(document) = serde_norway::from_str::<serde_norway::Value>(text) else {
        return Vec::new();
    };
    document
        .get("fields")
        .and_then(|fields| fields.get("properties"))
        .and_then(serde_norway::Value::as_mapping)
        .map(|map| {
            map.keys()
                .filter_map(serde_norway::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
