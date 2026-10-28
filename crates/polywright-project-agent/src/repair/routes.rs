//! Routing a design that makes several kinds by the task, in code.
//!
//! An agent that makes two kinds' media in separate stages, designed as
//! one line (brief, then the character sheets, then the tiles, then the
//! check), runs every media stage on every task: live run 6's Sprite
//! Artist drew a character sheet for a tile set's task. So where one
//! media stage leads straight on to another that makes a different kind
//! ([`serves`]), the design branches from the stage that plans them
//! instead: the plain edge from the first media stage to the second is
//! dropped, the planning stage gets an edge to the second like the one it
//! has to the first (its gate too), each hinted with the kind it is for,
//! so its model picks the one the task needs, and the first goes on where
//! the second did:
//!
//! ```mermaid
//! flowchart LR
//!   brief -->|"a character's sprite"| sheets
//!   brief -->|"a tile set's tiles"| tiles
//!   sheets --> deliver
//!   tiles --> deliver
//! ```
//!
//! A design is left as it is wherever that isn't clear: a media stage
//! whose words name no kind it makes, or several; a chain whose first
//! stage is entered from more than one planning stage, or whose second
//! leads on to nothing.

use polywright_core::kind::{KindCatalog, KindRef};
use serde_json::{Value, json};

use super::own_words;

/// The edges a run takes when a stage ends normally: no `when`, or
/// `always`.
fn plain(edge: &Value) -> bool {
    edge.get("when").is_none_or(|when| when == "always")
}

/// A word's stem, for matching a stage's words to a kind's: lowercase,
/// less a plural `s`.
fn stem(word: &str) -> String {
    let word = word.to_lowercase();
    match word.strip_suffix('s') {
        Some(single) if single.len() > 2 => single.to_owned(),
        _ => word,
    }
}

/// The stems of `text`'s words.
fn stems(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty()).map(stem).collect()
}

/// The kind of `produces` (by its place) the media stage `name` of `graph`
/// makes, by the words of its own name and description: the one kind
/// whose id, name or slot they say; `None` when they say none, or several.
pub(crate) fn serves(
    graph: &Value,
    name: &str,
    (produces, catalog): (&[&KindRef], &KindCatalog),
) -> Option<usize> {
    let said = stems(&own_words(graph, name));
    let says = |text: &str| stems(text).iter().all(|word| said.contains(word));
    let named: Vec<usize> = produces
        .iter()
        .enumerate()
        .filter(|(_, kind)| {
            let def = catalog.get(kind.kind.as_str());
            let slots = kind
                .slots(catalog)
                .into_iter()
                .map(|slot| slot.name.as_str());
            let mut words: Vec<&str> = vec![kind.kind.as_str()];
            words.extend(def.map(|def| def.name.as_str()));
            words.extend(slots);
            words.into_iter().any(|text| !text.is_empty() && says(text))
        })
        .map(|(at, _)| at)
        .collect();
    match named[..] {
        [only] => Some(only),
        _ => None,
    }
}

/// The edges of `graph`, by value.
fn edges(graph: &Value) -> Vec<Value> {
    graph["edges"].as_array().cloned().unwrap_or_default()
}

/// What a planning stage's edge into a media stage for `kind` is hinted
/// with: what the task is for.
fn hint(kind: &KindRef, catalog: &KindCatalog) -> String {
    let name = catalog
        .get(kind.kind.as_str())
        .map_or(kind.kind.as_str(), |def| def.name.as_str());
    match &kind.slot {
        Some(slot) => format!("The task is for a {name}'s {slot}"),
        None => format!("The task is for a {name}"),
    }
}

/// Branch `graph` (whose media stages are `makers`) by the task wherever a
/// media stage leads straight on to one making another of `produces`'s
/// kinds, as the module docs say; a line for each branch made.
pub(crate) fn route_by_kind(
    graph: &mut Value,
    makers: &[String],
    (produces, catalog): (&[KindRef], &KindCatalog),
) -> Vec<String> {
    let mut kinds: Vec<&KindRef> = Vec::new();
    for kind in produces {
        if !kinds.iter().any(|known| known.kind == kind.kind) {
            kinds.push(kind);
        }
    }
    if kinds.len() < 2 {
        return Vec::new();
    }
    let mut notes = Vec::new();
    // Each pass splits one link of a chain; a chain of n has n - 1.
    for _ in 0..makers.len() {
        let Some(note) = split_one(graph, makers, (&kinds, catalog)) else {
            break;
        };
        notes.push(note);
    }
    notes
}

/// Split the first link of a chain of media stages for different kinds in
/// `graph`; what was done, or `None` when there is none to split.
fn split_one(
    graph: &mut Value,
    makers: &[String],
    (kinds, catalog): (&[&KindRef], &KindCatalog),
) -> Option<String> {
    let all = edges(graph);
    let maker = |name: &Value| makers.iter().any(|known| name == known.as_str());
    let kind_of = |name: &str| serves(graph, name, (kinds, catalog));
    let (at, link) = all.iter().enumerate().find(|(_, edge)| {
        let (from, to) = (edge["from"].as_str(), edge["to"].as_str());
        let kinds = from.zip(to).map(|(from, to)| (kind_of(from), kind_of(to)));
        plain(edge)
            && maker(&edge["from"])
            && maker(&edge["to"])
            && kinds.is_some_and(|(a, b)| a.is_some() && b.is_some() && a != b)
    })?;
    let (first, second) = (link["from"].clone(), link["to"].clone());
    let into: Vec<usize> = (0..all.len())
        .filter(|&i| plain(&all[i]) && all[i]["to"] == first && !maker(&all[i]["from"]))
        .collect();
    let [entry] = into[..] else { return None };
    let onward = all
        .iter()
        .find(|edge| plain(edge) && edge["from"] == second && !maker(&edge["to"]))?
        .clone();
    let planner = all[entry]["from"].clone();
    let (first_kind, second_kind) = (
        kinds[kind_of(first.as_str()?)?],
        kinds[kind_of(second.as_str()?)?],
    );
    let mut rewired = all.clone();
    rewired[entry]["hint"] = json!(hint(first_kind, catalog));
    rewired.remove(at);
    let mut branch = all[entry].clone();
    branch["name"] = json!(free_name(&rewired, &planner, &second));
    branch["to"] = second.clone();
    branch["hint"] = json!(hint(second_kind, catalog));
    rewired.push(branch);
    let goes_on = |edge: &Value| plain(edge) && edge["from"] == first && edge["to"] == onward["to"];
    if !rewired.iter().any(goes_on) {
        let mut on = onward.clone();
        on["name"] = json!(free_name(&rewired, &first, &onward["to"]));
        on["from"] = first.clone();
        rewired.push(on);
    }
    graph["edges"] = json!(rewired);
    Some(format!(
        "{} went straight on to {}, so a task for one kind made both: {} now picks one by \
         the task, and each goes on to {}.",
        first.as_str()?,
        second.as_str()?,
        planner.as_str()?,
        onward["to"].as_str()?
    ))
}

/// A name for an edge from `from` to `to` that no edge of `edges` leaving
/// `from` has: `<from>_to_<to>`, numbered when that is taken.
fn free_name(edges: &[Value], from: &Value, to: &Value) -> String {
    let lead = format!(
        "{}_to_{}",
        from.as_str().unwrap_or_default(),
        to.as_str().unwrap_or_default()
    );
    let taken = |name: &str| {
        edges
            .iter()
            .any(|edge| edge["from"] == *from && edge["name"] == name)
    };
    let mut name = lead.clone();
    let mut n = 2;
    while taken(&name) {
        name = format!("{lead}_{n}");
        n += 1;
    }
    name
}

#[cfg(test)]
mod tests;
