//! Every component a panel is made of, described once for whoever chooses
//! one: a person in a picker, the Project Agent in a tool call, the panel
//! builder, a small model asked to decide.
//!
//! An entry ([`ComponentInfo`]) says what a component shows, which data it
//! takes, what it is for and what it is not for, what it shows while there
//! is nothing in it, its options, whether a person edits in it, and which
//! view or pack of the renderer's catalog draws it. There is one for each
//! component a piece may be shown by ([`Group::Piece`]), and one for each
//! word an arrangement arranges with: the ways a list is shown
//! ([`Group::Many`]), the ways an item is ([`Group::One`]), its buttons
//! ([`Group::Action`]) and the areas that show the project itself
//! ([`Group::Project`]). The entries are kept by family, one file each, and
//! read together through [`described`].
//!
//! [`candidates`] says which components can show a piece's data, worked out
//! from what each entry takes, keyed to the shape of the data and never to
//! what a project is about; [`check`] holds a choice to that list.
//! [`candidates_text`], [`choices_text`] and [`components_text`] are the
//! entries as a model reads them, so no description is written twice.

mod actions;
mod files;
mod lists;
mod one_item;
mod project;
mod text;
mod values;

use std::fmt::Write as _;

use serde_json::Value;

use crate::piece::{DataType, Shown};

/// What a component is chosen as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// It shows one piece of an item; a piece names it (`shown.component`).
    Piece,
    /// A way to show many items: a list's `as`.
    Many,
    /// A way to show one item's plain values: an item's `as`.
    One,
    /// A button.
    Action,
    /// An area that shows the project itself, not a kind's items.
    Project,
}

/// Data a component can show: a pattern over [`DataType`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// A line of text.
    ShortText,
    /// Text of any length.
    LongText,
    /// A number, whole or not.
    Number,
    /// True or false.
    Toggle,
    /// One of a fixed set of values.
    Choice,
    /// Any number of a fixed set of values.
    Tags,
    /// A list of short lines.
    TextList,
    /// Items of another kind, one or many.
    Link,
    /// A list of small records.
    Rows,
    /// Any other structured value.
    Data,
    /// A day, with or without a time of day.
    Date,
    /// A color.
    Color,
    /// A web address.
    Url,
    /// A file held to the contract of this id (`tile_sheet`, whatever its
    /// version). A file held to a contract some component takes is matched
    /// by that contract alone, whatever type its slot says.
    Contract(&'static str),
    /// A file whose slot says a type of this family first (`image`), held
    /// to no contract a component takes.
    Family(&'static str),
    /// A file whose slot says exactly this type first (`text/csv`), held
    /// to no contract a component takes.
    Type(&'static str),
    /// Any file at all.
    AnyFile,
}

impl Takes {
    /// Whether it takes anything of its sort, whatever it is: any file, any
    /// structured value. A component that takes only such data is what is
    /// left when nothing made for the data fits.
    pub fn anything(self) -> bool {
        matches!(self, Takes::AnyFile | Takes::Data)
    }
}

/// What an option's value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind {
    /// One of the option's `choices`.
    Choice,
    /// Any text.
    Text,
    /// The name of one piece of the kind.
    Piece,
    /// The names of pieces of the kind, in order.
    Pieces,
    /// A least and a most.
    Range,
    /// On or off.
    Flag,
}

/// One option a component takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionInfo {
    /// Its name: as `shown.options` has it for a piece's component, as the
    /// area's key for an arrangement's.
    pub name: &'static str,
    /// What it changes.
    pub about: &'static str,
    /// What its value is.
    pub kind: OptionKind,
    /// The values it takes, when they are a fixed set.
    pub choices: &'static [&'static str],
    /// What it is when left out, in words; empty when that is nothing.
    pub default: &'static str,
}

/// One component, as it is described to whoever chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComponentInfo {
    /// Its id: as a piece names it, or the word an arrangement uses.
    pub id: &'static str,
    /// What it is chosen as.
    pub group: Group,
    /// What it shows, in a few words.
    pub shows: &'static str,
    /// The data it can show. Empty for anything but a piece's component,
    /// which shows items or the project, whatever their pieces hold.
    pub takes: &'static [Takes],
    /// What to use it for.
    pub use_for: &'static str,
    /// What to use another component for, and which.
    pub not_for: &'static str,
    /// What it shows while there is nothing in it.
    pub empty: &'static str,
    /// Its options.
    pub options: &'static [OptionInfo],
    /// Whether a person changes what it shows in place.
    pub edits: bool,
    /// The view or pack of the renderer's catalog that draws it
    /// ([`crate::catalog::Catalog`]): `view.table`, `ctl.invoke`. A piece
    /// shown as a field of its item's form is drawn by the form's view.
    pub draws: &'static str,
}

impl ComponentInfo {
    /// Whether it is a fallback: it shows data only as "any file" or "any
    /// structured value" ([`Takes::anything`]), and is made for none in
    /// particular. A fallback is always there to choose, but is never a
    /// reason to ask which component shows a piece.
    pub fn fallback(&self) -> bool {
        !self.takes.is_empty() && self.takes.iter().all(|takes| takes.anything())
    }
}

/// What a form's field shows while empty.
const FIELD_EMPTY: &str = "An empty field with the piece's hint in it.";
/// What a file's surface shows while empty.
const FILE_EMPTY: &str = "Its label and a line saying it isn't made (\"No picture yet\"), with a \
                          button for the agent that makes the piece when there is one.";
/// The view that draws a piece shown as a field of its item's form.
const FORM: &str = "view.field_grid";

/// The entries, a family each.
const FAMILIES: [&[ComponentInfo]; 7] = [
    &text::ENTRIES,
    &values::ENTRIES,
    &files::ENTRIES,
    &lists::ENTRIES,
    &one_item::ENTRIES,
    &actions::ENTRIES,
    &project::ENTRIES,
];

/// Every component, described: the families one after another, each in
/// its own order. Where several components fit the same data as well as
/// each other, the earlier one is what the data gets when nobody chooses.
pub fn described() -> impl Iterator<Item = &'static ComponentInfo> {
    FAMILIES.into_iter().flatten()
}

/// The component `id`, described.
pub fn component(id: &str) -> Option<&'static ComponentInfo> {
    described().find(|info| info.id == id)
}

/// The components chosen as `group`, in order.
pub fn grouped(group: Group) -> Vec<&'static ComponentInfo> {
    described().filter(|info| info.group == group).collect()
}

/// Every view and pack of the renderer's catalog a described component is
/// drawn by, each once, in order. A renderer for anything else is drawn by
/// no component an arrangement can ask for.
pub fn drawn() -> Vec<&'static str> {
    let mut ids: Vec<&str> = described().map(|info| info.draws).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// A contract's id without its version: the `tile_sheet` of
/// `tile_sheet@1`, nothing for no contract.
fn contract_id(contract: Option<&str>) -> &str {
    let contract = contract.unwrap_or_default();
    contract.split('@').next().unwrap_or_default()
}

/// How closely `pattern` fits `data`, the closest 0; `None` when it doesn't.
/// `held` says whether `data` is a file held to a contract some component
/// takes, which its contract alone then matches.
fn fit(pattern: Takes, data: &DataType, held: bool) -> Option<usize> {
    let own = match data {
        DataType::ShortText => Takes::ShortText,
        DataType::LongText => Takes::LongText,
        DataType::Number { .. } => Takes::Number,
        DataType::Toggle => Takes::Toggle,
        DataType::Choice { .. } => Takes::Choice,
        DataType::Tags { .. } => Takes::Tags,
        DataType::TextList => Takes::TextList,
        DataType::Link { .. } => Takes::Link,
        DataType::Rows => Takes::Rows,
        DataType::Data => Takes::Data,
        DataType::Date { .. } => Takes::Date,
        DataType::Color => Takes::Color,
        DataType::Url => Takes::Url,
        DataType::File {
            accepts, contract, ..
        } => {
            let first = accepts.first().map(String::as_str).unwrap_or_default();
            let family = first.split('/').next().unwrap_or_default();
            return match pattern {
                Takes::Contract(id) => (id == contract_id(contract.as_deref())).then_some(0),
                Takes::Family(name) => (!held && name == family).then_some(1),
                Takes::Type(mime) => (!held && mime == first).then_some(1),
                Takes::AnyFile => Some(2),
                _ => None,
            };
        }
    };
    (pattern == own).then_some(1)
}

/// The components that can show `data`, the one it gets when none is
/// chosen first: the closest fit first (a file's contract, then its type's
/// family or the value's own shape, then what shows any file), and among
/// equals the order they are described in.
pub fn candidates(data: &DataType) -> Vec<&'static ComponentInfo> {
    // Only a contract's own pattern fits that closely.
    let held = described()
        .flat_map(|info| info.takes)
        .any(|takes| fit(*takes, data, false) == Some(0));
    let mut found: Vec<(usize, &ComponentInfo)> = described()
        .filter_map(|info| {
            let fits = info
                .takes
                .iter()
                .filter_map(|takes| fit(*takes, data, held));
            Some((fits.min()?, info))
        })
        .collect();
    found.sort_by_key(|(fit, _)| *fit);
    found.into_iter().map(|(_, info)| info).collect()
}

/// What is wrong with `shown` as the component of a piece holding `data`:
/// a component that can't show it, an option it doesn't take, or a value
/// that is none of an option's. The message lists what would do.
pub fn check(data: &DataType, shown: &Shown) -> Result<(), String> {
    let fitting = candidates(data);
    let Some(info) = fitting.iter().find(|info| info.id == shown.component) else {
        let ids: Vec<&str> = fitting.iter().map(|info| info.id).collect();
        return Err(format!(
            "{:?} can't show a {}; use one of: {}",
            shown.component,
            data.said(),
            ids.join(", ")
        ));
    };
    for (name, value) in &shown.options {
        let Some(option) = info.options.iter().find(|option| option.name == name) else {
            let names: Vec<&str> = info.options.iter().map(|option| option.name).collect();
            return Err(match names.is_empty() {
                true => format!("{} takes no options; leave out {name:?}", info.id),
                false => format!(
                    "{} has no option {name:?}; it takes: {}",
                    info.id,
                    names.join(", ")
                ),
            });
        };
        if option.kind == OptionKind::Flag {
            if !value.is_boolean() {
                return Err(format!("{}'s {name} is true or false", info.id));
            }
            continue;
        }
        if option.kind == OptionKind::Range && !is_range(value) {
            return Err(format!(
                "{}'s {name} is a least and a most whole number, each 1 or more, such as \
                 {{\"min\": 3, \"max\": 12}}",
                info.id
            ));
        }
        let fits = option.choices.is_empty()
            || value
                .as_str()
                .is_some_and(|value| option.choices.contains(&value));
        if !fits || matches!(value, Value::Null) {
            return Err(format!(
                "{}'s {name} is one of: {}",
                info.id,
                option.choices.join(", ")
            ));
        }
    }
    Ok(())
}

/// Whether `value` is a range: an object with `min`, `max` or both, each
/// a whole number of 1 or more, the least no more than the most.
fn is_range(value: &Value) -> bool {
    let Some(range) = value.as_object().filter(|range| !range.is_empty()) else {
        return false;
    };
    let ends = ["min", "max"].map(|end| range.get(end).map(Value::as_u64));
    let whole = ends
        .iter()
        .all(|end| *end != Some(None) && *end != Some(Some(0)));
    let known = range.keys().all(|key| key == "min" || key == "max");
    let ordered = match ends {
        [Some(least), Some(most)] => least <= most,
        _ => true,
    };
    whole && known && ordered
}

/// One component as a model reads it: what it shows and is for on a line,
/// then a line for each option.
fn lines(info: &ComponentInfo) -> String {
    let mut text = format!(
        "- {}: {} Use for: {} Not for: {}",
        info.id, info.shows, info.use_for, info.not_for
    );
    for option in info.options {
        let _ = write!(text, "\n  Option {}: {}", option.name, option.about);
        if !option.choices.is_empty() {
            let _ = write!(text, " One of: {}.", option.choices.join(", "));
        }
        if option.kind == OptionKind::Flag {
            text.push_str(" true or false.");
        }
    }
    text
}

/// The components that can show `data`, as a model reads them: one entry
/// each, the default first. It is the candidate list of the question a
/// decision model is asked about a piece
/// ([`super::context::decision_text`]).
pub fn candidates_text(data: &DataType) -> String {
    let entries: Vec<String> = candidates(data).into_iter().map(lines).collect();
    entries.join("\n")
}

/// Every choice there is to make about a piece, as a model reads it: for
/// each shape of data more than one component can show, its candidates,
/// the default first. Shapes only one component shows are left out.
pub fn choices_text() -> String {
    let file = |accepts: &str, contract: Option<&str>| DataType::File {
        accepts: vec![accepts.to_owned()],
        many: false,
        contract: contract.map(str::to_owned),
        spec: serde_json::Map::new(),
    };
    let shapes = [
        ("long text", DataType::LongText),
        ("image file", file("image/*", None)),
        (
            "image file held to sprite_animation@1",
            file("image/*", Some("sprite_animation@1")),
        ),
        (
            "image file held to tile_sheet@1",
            file("image/*", Some("tile_sheet@1")),
        ),
        (
            "application file held to tile_map@1",
            file("application/json", Some("tile_map@1")),
        ),
        ("CSV file", file("text/csv", None)),
        ("PDF file", file("application/pdf", None)),
        ("audio file", file("audio/*", None)),
        ("video file", file("video/*", None)),
    ];
    let mut text = String::new();
    for (said, data) in shapes {
        let _ = writeln!(text, "A {said} is shown by one of:");
        let _ = writeln!(text, "{}", candidates_text(&data));
    }
    text.trim_end().to_owned()
}

/// What each group is headed by in [`components_text`].
const HEADINGS: [(Group, &str); 5] = [
    (
        Group::Piece,
        "A piece is shown by one of (already chosen for each piece):",
    ),
    (Group::Many, "Many items, a list's `as`:"),
    (Group::One, "One item's plain values, an item's `as`:"),
    (Group::Action, "Buttons:"),
    (
        Group::Project,
        "The project itself, each an area of its own:",
    ),
];

/// The components of `groups` as a model reads them: each group under a
/// line saying what it is, one entry per component with its options, in
/// the order they are described. The panel builder's `components` region
/// is this for [`BUILDER_GROUPS`]; its other regions are made in
/// [`super::context`].
pub fn components_text(groups: &[Group]) -> String {
    let mut text = String::new();
    for (group, heading) in HEADINGS {
        if !groups.contains(&group) {
            continue;
        }
        let _ = writeln!(text, "{heading}");
        for info in grouped(group) {
            let _ = writeln!(text, "{}", lines(info));
        }
    }
    text.trim_end().to_owned()
}

/// The groups a panel builder chooses between: every one but a piece's
/// component, which is chosen already when a panel is arranged.
pub const BUILDER_GROUPS: [Group; 4] = [Group::Many, Group::One, Group::Action, Group::Project];

#[cfg(test)]
mod tests;
