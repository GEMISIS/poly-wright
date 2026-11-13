//! Which of a kind's fields set a part's spec values, and which look as
//! if they would and set nothing.
//!
//! An item sets a value of a part's spec ([`item_params`]) by one field
//! only: the parameter's own name, or `<slot>_<param>` when another of the
//! kind's slots takes a parameter of that name ([`spec_field`]). Wherever a
//! spec value is why a file is refused (a sound too short, a picture the
//! wrong size), who sets it is said ([`told`], [`told_of`]): that field of
//! the item, or the kind, for every item. Whoever asked for the part (a
//! refused file's notes, a repair's report) is also told how one is changed
//! ([`Reader::Asker`]); a run checking its own file is told only who sets it
//! ([`Reader::Run`]), since the value is never the run's to change. The
//! kinds the Project Agent reads say it of each part ([`feeds_words`]).
//!
//! A field named like one of a part's spec parameters, or by one of its
//! other names ([`panel_spec::contract::Contract::other_names`]: a sound's
//! `length` for its `seconds`), sets nothing unless it is the field the
//! spec reads and the kind's spec gives the value ([`unfed`]). The design
//! check refuses it with what would set it ([`unfed_error`]), and a field
//! the spec does read is held to the contract's type and the kind's value
//! ([`declared_errors`]); a kind already kept with an unfed field is only
//! told of it ([`unfed_words`]), never rewritten.
//!
//! ```mermaid
//! flowchart LR
//!   field["a field of the kind"] -->|named as spec_field says, the spec gives the value| fed["sets the part's value for its item"]
//!   field -->|another name, or the spec gives no such value| unfed["sets nothing: the design check says what would"]
//! ```

use panel_spec::contract::{Contract, ContractError};
use serde_json::{Map, Value};

use super::{item_params, spec_field};
use crate::item::ItemRecord;
use crate::kind::{KindCatalog, KindDef, PartSlot};

/// Who reads what [`set_by`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// Whoever asked for the part, the user or the Project Agent: who sets
    /// each value, and how one is changed.
    Asker,
    /// A run checking its own file: who sets each value, and nothing of how
    /// to change it, which is never the run's.
    Run,
}

/// The field of `def` an item sets `slot`'s spec parameter `param` by;
/// `None` when only the kind gives it, the same for every item.
pub fn setter(def: &KindDef, slot: &str, param: &str) -> Option<String> {
    let part = def.parts.iter().find(|part| part.name == slot)?;
    item_params(part)
        .iter()
        .any(|name| name == param)
        .then(|| spec_field(def, slot, param))
}

/// `names` in words: `a`, `a and b`, `a, b and c`.
pub fn in_words(names: &[String]) -> String {
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// The parameters `lists` name, each once, in the order first named.
pub fn held_params<'a>(lists: impl IntoIterator<Item = &'a [String]>) -> Vec<String> {
    let mut params: Vec<String> = Vec::new();
    for param in lists.into_iter().flatten() {
        if !params.contains(param) {
            params.push(param.clone());
        }
    }
    params
}

/// Who sets the values of `slot`'s spec that `params` name, for `item`, an
/// item of `def`, in a sentence each, as `reader` is told it: those the
/// item sets, by the fields it sets them by (with how one is changed for
/// whoever asked: that field saved, then the part made again); those only
/// the kind gives, as the kind's, the same for every item (with, for
/// whoever asked, that nothing in PolyWright changes a kind after setup
/// yet). None for no parameter.
pub fn set_by(
    def: &KindDef,
    (item, slot): (&str, &str),
    params: &[String],
    reader: Reader,
) -> Vec<String> {
    let mut fields = Vec::new();
    let mut set = Vec::new();
    let mut kinds = Vec::new();
    for param in params {
        match setter(def, slot, param) {
            Some(field) => {
                fields.push(format!("`{field}`"));
                set.push(param.clone());
            }
            None => kinds.push(param.clone()),
        }
    }
    let mut said = Vec::new();
    if !set.is_empty() {
        let (noun, verb, it, those) = match fields.len() {
            1 => ("field", "sets", "it", "that field"),
            _ => ("fields", "set", "them", "those fields"),
        };
        let who = format!(
            "{item}'s own {noun} {} {verb} its {slot}'s {}",
            in_words(&fields),
            in_words(&set)
        );
        said.push(match reader {
            Reader::Asker => format!(
                "{who}: to change {it} for {item}, save {those}, then have its {slot} made again."
            ),
            Reader::Run => format!("{who}."),
        });
    }
    if !kinds.is_empty() {
        let verb = match kinds.len() {
            1 => "is",
            _ => "are",
        };
        let whose = format!(
            "{item}'s {slot} {} {verb} the {} kind's, the same for every item",
            in_words(&kinds),
            def.name.to_lowercase()
        );
        said.push(match reader {
            Reader::Asker => format!(
                "{whose}, and changing a kind after setup is not something PolyWright does yet."
            ),
            Reader::Run => format!("{whose}."),
        });
    }
    said
}

/// Who sets each spec value `errors`, found in `item`'s part `slot` (an
/// item of `def`), are held to ([`ContractError::params`]), each once, in
/// the order they are found ([`set_by`]), as `reader` is told it.
pub fn told(
    def: &KindDef,
    (item, slot): (&str, &str),
    errors: &[ContractError],
    reader: Reader,
) -> Vec<String> {
    let params = held_params(errors.iter().map(|error| error.params.as_slice()));
    set_by(def, (item, slot), &params, reader)
}

/// [`told`] of `record`'s part `slot`, its kind found in `catalog`; none
/// when the catalog has no such kind.
pub fn told_of(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    errors: &[ContractError],
    reader: Reader,
) -> Vec<String> {
    let item = record.key().to_string();
    catalog
        .get(record.kind.as_str())
        .map(|def| told(def, (&item, slot), errors, reader))
        .unwrap_or_default()
}

/// What `slot` of `def` says of the values of its spec an item sets, for
/// the kinds the Project Agent reads: `each item sets seconds by its field
/// \`seconds\``. `None` when an item sets none.
pub fn feeds_words(def: &KindDef, slot: &PartSlot) -> Option<String> {
    let set: Vec<String> = item_params(slot)
        .into_iter()
        .map(|param| {
            let field = spec_field(def, &slot.name, &param);
            format!("{param} by its field `{field}`")
        })
        .collect();
    (!set.is_empty()).then(|| format!("each item sets {}", in_words(&set)))
}

/// A field of a kind named like a value of one of its parts' specs that
/// sets nothing: the spec reads the value from another field, or the
/// kind's spec gives no such value to set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfed {
    /// The field, as the kind names it.
    pub field: String,
    /// The part whose spec it looks like it sets.
    pub slot: String,
    /// The parameter of the part's spec it is named like.
    pub param: String,
    /// The field the spec reads that parameter from ([`spec_field`]).
    pub feeding: String,
    /// Whether the kind's spec gives the value ([`item_params`]): when it
    /// doesn't, no field sets it.
    pub given: bool,
}

/// The properties of `def`'s declared fields schema.
fn declared(def: &KindDef) -> Option<&Map<String, Value>> {
    def.fields.as_ref()?.get("properties")?.as_object()
}

/// The parameters of `part`'s contract an item could set, each with
/// whether the kind's spec gives it ([`item_params`]): every property of
/// the contract's spec but those only a kind gives.
fn settable(part: &PartSlot, contract: Contract) -> Vec<(String, bool)> {
    let given = item_params(part);
    let schema = contract.spec_schema();
    let names = schema["properties"].as_object().into_iter().flatten();
    names
        .map(|(name, _)| name.clone())
        .filter(|name| !contract.kind_only().contains(&name.as_str()))
        .map(|name| {
            let is_given = given.contains(&name);
            (name, is_given)
        })
        .collect()
}

/// Every field `def` declares named like a value of one of its parts'
/// specs, the parameter's own name or one of its other names
/// ([`Contract::other_names`]), its whole name or the name after
/// `<slot>_`, that sets nothing: not the field the spec reads it from, or
/// a value the kind's spec does not give. A field that sets a value of any
/// part is never one. A field and a part each, in the kind's order.
/// Decided from the names alone, never from a description.
pub fn unfed(def: &KindDef) -> Vec<Unfed> {
    let fed: Vec<String> = def
        .parts
        .iter()
        .flat_map(|part| {
            item_params(part)
                .into_iter()
                .map(|param| spec_field(def, &part.name, &param))
        })
        .collect();
    let mut found = Vec::new();
    for field in declared(def).into_iter().flat_map(Map::keys) {
        if fed.contains(field) {
            continue;
        }
        for part in &def.parts {
            let Some(contract) = part.contract.map(|c| c.contract) else {
                continue;
            };
            let prefix = format!("{}_", part.name);
            let names = [Some(field.as_str()), field.strip_prefix(&prefix)];
            for (param, given) in settable(part, contract) {
                let other = contract.other_names(&param);
                let named = names
                    .iter()
                    .flatten()
                    .any(|name| *name == param || other.contains(name));
                if named {
                    found.push(Unfed {
                        field: field.clone(),
                        slot: part.name.clone(),
                        feeding: spec_field(def, &part.name, &param),
                        param,
                        given,
                    });
                }
            }
        }
    }
    found
}

/// The design check's problem with `unfed`: the field sets nothing, and
/// what would set the part's value, for the kind's design. Its pointer is
/// into the kind.
pub fn unfed_error(unfed: &Unfed) -> ContractError {
    let Unfed {
        field,
        slot,
        param,
        feeding,
        given,
    } = unfed;
    let pointer = format!("/fields/properties/{field}");
    let error = match given {
        true => ContractError::new(
            &pointer,
            format!("the field `{feeding}`, which the {slot} part's spec reads its {param} from"),
            format!("`{field}`, which sets nothing"),
        )
        .fix(format!(
            "rename `{field}` to `{feeding}` so each item sets its {slot}'s {param} by it, the \
             part's spec value its default; or, if it holds something else, give it a name that \
             says what"
        )),
        false => ContractError::new(
            &pointer,
            format!("a {param} in the {slot} part's spec for `{field}` to set"),
            format!("`{field}`, which sets nothing: the {slot} part's spec gives no {param}"),
        )
        .fix(format!(
            "give the {slot} part's spec its {param}, which every item then starts from, and \
             name the field `{feeding}`, the name the spec reads it from; or, if it holds \
             something else, give it a name that says what"
        )),
    };
    error.held_by(&[param])
}

/// What the kinds the Project Agent reads say of `unfed`, a field kept
/// that sets nothing: `its field \`length\` sets nothing: the music part's
/// spec reads its seconds from \`seconds\``, or `...: the music part's spec
/// gives no seconds`.
pub fn unfed_words(unfed: &Unfed) -> String {
    let why = match unfed.given {
        true => format!("reads its {} from `{}`", unfed.param, unfed.feeding),
        false => format!("gives no {}", unfed.param),
    };
    format!(
        "its field `{}` sets nothing: the {} part's spec {why}",
        unfed.field, unfed.slot
    )
}

/// The JSON Schema types a field of `want`, a contract's type for a
/// parameter, may have: an integer is a number.
fn fits(want: &str, declared: Option<&str>) -> bool {
    match (want, declared) {
        (_, None) => false,
        ("number", Some(have)) => have == "number" || have == "integer",
        (want, Some(have)) => want == have,
    }
}

/// Whether `a` and `b` are the same value, numbers by their value (`60`
/// and `60.0` are one).
fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// The design check's problems with the fields `def` declares that do set
/// a value of a part's spec: each must be of the contract's type for it,
/// and its default, when it has one, the kind's spec value, so a form
/// shows what an item that leaves it is made at. A parameter whose schema
/// names no type (an `enum`, such as a sprite's `facing`) is not held to
/// one. Pointers are into the kind.
pub fn declared_errors(def: &KindDef) -> Vec<ContractError> {
    let Some(properties) = declared(def) else {
        return Vec::new();
    };
    let mut errors = Vec::new();
    for part in &def.parts {
        let Some(contract) = part.contract.map(|c| c.contract) else {
            continue;
        };
        let schema = contract.spec_schema();
        for param in item_params(part) {
            let field = spec_field(def, &part.name, &param);
            let Some(own) = properties.get(&field) else {
                continue;
            };
            let slot = &part.name;
            let at = format!("/fields/properties/{field}");
            let want = schema["properties"][&param]["type"].as_str();
            let have = own.get("type").and_then(Value::as_str);
            if let Some(want) = want.filter(|want| !fits(want, have)) {
                errors.push(
                    ContractError::new(
                        &format!("{at}/type"),
                        format!("a {want} field, as the {slot} part's spec takes its {param}"),
                        have.map_or_else(|| "no type".to_owned(), |have| format!("a {have} field")),
                    )
                    .fix(format!(
                        "make `{field}` a {want} field, or leave it out: PolyWright gives the kind \
                         a field for each value its parts' specs give"
                    ))
                    .held_by(&[&param]),
                );
            }
            let kinds = part.spec.get(&param);
            let theirs = own.get("default");
            if let (Some(kinds), Some(theirs)) = (kinds, theirs)
                && !same(kinds, theirs)
            {
                errors.push(
                    ContractError::new(
                        &format!("{at}/default"),
                        format!("{kinds}, the {slot} part's spec value, or no default"),
                        theirs.to_string(),
                    )
                    .fix(format!(
                        "set `{field}`'s default to {kinds} or leave it out; to start every item \
                         at {theirs}, give the {slot} part's spec {param} {theirs} instead"
                    ))
                    .held_by(&[&param]),
                );
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests;
