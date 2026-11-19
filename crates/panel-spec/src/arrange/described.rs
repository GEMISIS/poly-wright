//! The components a piece may be shown by, described once for whoever
//! chooses one: a person in a picker, the Project Agent in a tool call, a
//! small model asked to decide.
//!
//! [`DESCRIBED`] has one entry per id of the table that draws them
//! ([`super::shown::COMPONENTS`]): what it shows, what it is for and what
//! it is not for, what it shows while its piece is empty, and its options.
//! [`candidates`] says which of them can show a piece's data, the one it
//! gets by default first, keyed to the shape of the data and never to what
//! a project is about; [`check`] holds a choice to that list.

use std::fmt::Write as _;

use serde_json::Value;

use crate::piece::{DataType, Shown};

/// One option a component takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionInfo {
    /// Its name, as `shown.options` has it.
    pub name: &'static str,
    /// What it changes.
    pub about: &'static str,
    /// The values it takes, when they are a fixed set.
    pub choices: &'static [&'static str],
}

/// One component, as it is described to whoever chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComponentInfo {
    /// Its id, as a piece names it.
    pub id: &'static str,
    /// What it shows, in a few words.
    pub shows: &'static str,
    /// What to use it for.
    pub use_for: &'static str,
    /// What to use another component for, and which.
    pub not_for: &'static str,
    /// What it shows while its piece holds nothing.
    pub empty: &'static str,
    /// Its options.
    pub options: &'static [OptionInfo],
}

/// How a long text is laid out when read.
const FORMAT: OptionInfo = OptionInfo {
    name: "format",
    about: "How the text is laid out when read.",
    choices: &crate::catalog::TEXT_FORMATS,
};

/// The language of a piece of code.
const LANGUAGE: OptionInfo = OptionInfo {
    name: "language",
    about: "The language it is written in, such as rust, json or gdscript.",
    choices: &[],
};

/// What a form's field shows while empty.
const FIELD_EMPTY: &str = "An empty field with the piece's hint in it.";
/// What a file's surface shows while empty.
const FILE_EMPTY: &str = "Its label and a line saying it isn't made (\"No picture yet\"), with a \
                          button for the agent that makes the piece when there is one.";

/// Shorthand for an entry: its id, what it shows, what it is for and not
/// for, what it shows while empty, and its options.
macro_rules! info {
    ($id:expr, $shows:expr, $use_for:expr, $not_for:expr, $empty:expr, $options:expr $(,)?) => {
        ComponentInfo {
            id: $id,
            shows: $shows,
            use_for: $use_for,
            not_for: $not_for,
            empty: $empty,
            options: $options,
        }
    };
}

/// Every component, described.
pub const DESCRIBED: [ComponentInfo; 21] = [
    info!(
        "text.line",
        "One line of text.",
        "A name, a title, a short label.",
        "Anything longer than a line (text.area).",
        FIELD_EMPTY,
        &[],
    ),
    info!(
        "text.area",
        "A few lines of plain text, in the item's form.",
        "Short notes, a summary, a description of a few sentences.",
        "Text someone writes at length and rereads (text.doc), or text a program reads (text.code).",
        FIELD_EMPTY,
        &[],
    ),
    info!(
        "text.doc",
        "A document with a place of its own to write and to read.",
        "Prose written at length: a scene, a chapter, lyrics, an argument, a spec.",
        "A sentence or two (text.area).",
        "Its label, the piece's hint where the text goes, and \"Nothing written yet\" when read.",
        &[FORMAT],
    ),
    info!(
        "text.code",
        "Source text in a fixed-width face.",
        "Text a program reads: code, a config, a query, a shader.",
        "Prose (text.doc).",
        "Its label and the piece's hint where the text goes.",
        &[LANGUAGE],
    ),
    info!(
        "text.diagram",
        "A flowchart drawn from Mermaid text.",
        "A text piece that holds a Mermaid diagram.",
        "Any text that is not a Mermaid diagram.",
        "\"Nothing to draw yet\".",
        &[],
    ),
    info!(
        "image",
        "One picture, with zoom.",
        "Any still picture: a drawing, a photo, a frame, a cover, a texture.",
        "A picture cut into frames (image.frames) or into tiles (image.tiles).",
        FILE_EMPTY,
        &[],
    ),
    info!(
        "image.frames",
        "A picture cut into frames, played.",
        "A picture that moves: a sprite sheet, an animation's frames.",
        "A single still picture (image).",
        FILE_EMPTY,
        &[],
    ),
    info!(
        "image.tiles",
        "A picture cut into named tiles, one card each.",
        "A sheet of separate small pictures picked one at a time: a tile set, an icon set.",
        "A single picture (image).",
        FILE_EMPTY,
        &[],
    ),
    info!(
        "grid",
        "A grid of cells drawn from a tile sheet.",
        "A map laid out in cells: a level, a board, a floor plan in tiles.",
        "A picture (image).",
        FILE_EMPTY,
        &[],
    ),
    info!(
        "audio",
        "A sound as a waveform, with play, step and scrub.",
        "Any sound: music, speech, an effect, a recording.",
        "A file that is not a sound (file).",
        FILE_EMPTY,
        &[],
    ),
    info!(
        "video",
        "A clip with play and scrub.",
        "Any moving picture: footage, a render, a screen recording.",
        "A file that is not a video (file).",
        FILE_EMPTY,
        &[],
    ),
    info!(
        "model3d",
        "A 3D model in a viewer.",
        "A mesh or a scene.",
        "A file that is not a 3D model (file).",
        FILE_EMPTY,
        &[],
    ),
    info!(
        "file",
        "Any file: its name, type and size, and its first lines when it is text.",
        "A file no other component shows: a document, a data file, an archive.",
        "A picture, a sound, a video or a model, which have components of their own.",
        FILE_EMPTY,
        &[],
    ),
    info!(
        "choice",
        "One of a fixed set of values, as a dropdown.",
        "A status, a category, a type.",
        "Several values at once (tags).",
        FIELD_EMPTY,
        &[],
    ),
    info!(
        "tags",
        "Any number of a fixed set of values, as chips.",
        "Labels, moods, abilities, topics.",
        "Exactly one value (choice).",
        FIELD_EMPTY,
        &[],
    ),
    info!(
        "number",
        "A number in a box.",
        "A count, a size, a place in an order, a duration.",
        "A yes or no (toggle).",
        FIELD_EMPTY,
        &[],
    ),
    info!(
        "toggle",
        "A yes or no switch.",
        "Something that is on or off.",
        "One of several values (choice).",
        "The switch, off.",
        &[],
    ),
    info!(
        "link",
        "The items of another kind this one points at, picked from that kind's items.",
        "What an item belongs to or uses: a frame's beat, a level's creatures.",
        "A value typed in (text.line).",
        "\"None yet\", with a way to pick.",
        &[],
    ),
    info!(
        "rows",
        "A small table of records, a row each.",
        "A short list of things with the same few values each: steps, ingredients, tiles.",
        "Items the project keeps for themselves, which are a kind of their own (link).",
        "An empty table with a way to add a row.",
        &[],
    ),
    info!(
        "text.list",
        "A list of short lines.",
        "Checkpoints, aliases, bullet points.",
        "Prose (text.area).",
        "An empty list with a way to add a line.",
        &[],
    ),
    info!(
        "data",
        "A structured value, shown as it is.",
        "A value no other component edits.",
        "Anything a person edits by hand.",
        "Nothing.",
        &[],
    ),
];

/// The component `id`, described.
pub fn component(id: &str) -> Option<&'static ComponentInfo> {
    DESCRIBED.iter().find(|info| info.id == id)
}

/// The ids of the components that can show `data`, the one it gets when
/// none is chosen first.
fn candidate_ids(data: &DataType) -> &'static [&'static str] {
    match data {
        DataType::ShortText => &["text.line"],
        DataType::LongText => &["text.area", "text.doc", "text.code", "text.diagram"],
        DataType::Number { .. } => &["number"],
        DataType::Toggle => &["toggle"],
        DataType::Choice { .. } => &["choice"],
        DataType::Tags { .. } => &["tags"],
        DataType::TextList => &["text.list"],
        DataType::Link { .. } => &["link"],
        DataType::Rows => &["rows"],
        DataType::Data => &["data"],
        DataType::File {
            accepts, contract, ..
        } => {
            let contract = contract.as_deref().unwrap_or_default();
            let family = accepts
                .first()
                .and_then(|pattern| pattern.split('/').next())
                .unwrap_or_default();
            match (contract.split('@').next().unwrap_or_default(), family) {
                ("sprite_animation", _) => &["image.frames", "image", "file"],
                ("tile_sheet", _) => &["image.tiles", "image", "file"],
                ("tile_map", _) => &["grid", "file"],
                (_, "image") => &["image", "file"],
                (_, "audio") => &["audio", "file"],
                (_, "video") => &["video", "file"],
                (_, "model") => &["model3d", "file"],
                _ => &["file"],
            }
        }
    }
}

/// The components that can show `data`, the one it gets when none is
/// chosen first.
pub fn candidates(data: &DataType) -> Vec<&'static ComponentInfo> {
    candidate_ids(data)
        .iter()
        .filter_map(|id| component(id))
        .collect()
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

/// One component in two lines, as a model reads it: what it shows and is
/// for, then its options.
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
    }
    text
}

/// The components that can show `data`, as a model reads them: one entry
/// each, the default first.
pub fn candidates_text(data: &DataType) -> String {
    let entries: Vec<String> = candidates(data).into_iter().map(lines).collect();
    entries.join("\n")
}

/// Every choice there is to make, as a model reads it: for each shape of
/// data more than one component can show, its candidates, the default
/// first. Shapes only one component shows are left out.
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

#[cfg(test)]
mod tests;
