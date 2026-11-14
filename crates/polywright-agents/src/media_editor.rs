//! The media editor: the built-in agent that changes one picture, sound or
//! video in place and keeps the rest, as the user asks, an item's part
//! included, whether or not an agent makes that part. Making a part again
//! stays the work of the agent that makes it: a maker makes from the item's
//! fields, and has no way to change what is there. The one exception is an
//! animated part's sheet, which no picture model gives back at its size
//! with every frame in its cell: the part's maker changes it, redrawing
//! each frame from the one it has. Its one stage's model
//! takes the file's type in and gives it out; what it makes is landed over
//! the file.
//!
//! PolyWright picks its models from Leviath's catalog for each file, models
//! that take and give the file's type and that its purpose table lets edit
//! it, and names them bare, so Leviath routes them on the user's own
//! providers ([`media_editor`]). As it ships, its stage names no model
//! ([`MODELS_NOTE`] says why where a model would be shown) and takes every
//! medium: it never runs so, and is never installed as a blueprint
//! ([`polywright_backend::SpecialistDefinition::models_per_task`]). Each
//! task narrows it to the file's own type and models.

use polywright_backend::SpecialistDefinition;
use polywright_core::capability::medium;
use serde_json::{Value, json};

use crate::{ATTACHMENTS_REGION, MEDIA_EDITOR_ID};

/// The media editor's graph, as written.
const MEDIA_EDITOR: &str = include_str!("graphs/media_editor.toml");

/// The region what its model makes is routed to.
pub const MADE: &str = "made";

/// What is said of its model where an agent's model is shown: it has none
/// of its own.
pub const MODELS_NOTE: &str = "Picked for each file from the models you set up that take its \
    type in and give it back";

/// The media editor as it ships: every medium, and no model.
pub(crate) fn shipped() -> SpecialistDefinition {
    crate::specialists::specialist(
        MEDIA_EDITOR_ID,
        "Media editor",
        "Changes one picture, sound or video in place and keeps the rest, an item's part \
         included, as the task asks: give it the file (its path) and what to change. Making a \
         part again from its item's fields is the work of the agent that makes it, and so is a \
         change to an animated part's sheet, redrawn a frame at a time. It never \
         makes a new file: the result lands over the file, kept in History so it can be undone.",
        false,
        MEDIA_EDITOR,
    )
}

/// The media editor for one file of the type `mime`: its stage on `models`
/// (bare model names, best first), taking and making that type alone. What
/// it makes is the stage's one required artifact, of the file's medium.
pub fn media_editor(models: &[String], mime: &str) -> SpecialistDefinition {
    let mut definition = shipped();
    let graph = &mut definition.graph;
    let medium = medium(mime);
    let family = format!("{medium}/*");
    let entries: Vec<Value> = models.iter().map(|model| json!({"model": model})).collect();
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages {
        stage["model"]["models"] = Value::Array(entries.clone());
        stage["output_routing"] = json!({ family.clone(): MADE });
        stage["output"]["artifacts"] = json!([{
            "name": medium,
            "mime_type": family,
            "required": true,
            "description": format!("The changed {medium} file."),
        }]);
    }
    let regions = graph["layout"]["regions"]
        .as_array_mut()
        .into_iter()
        .flatten();
    for region in regions {
        match region["name"].as_str() {
            Some(ATTACHMENTS_REGION) => region["accepts"] = json!([mime]),
            Some(MADE) => region["accepts"] = json!([family]),
            _ => {}
        }
    }
    definition
}

/// The one type `graph`, the media editor's for a file, takes in: what
/// [`media_editor`] narrowed its attachments to. `None` for any graph not
/// narrowed to one file's type, the editor as it ships among them.
pub fn edited_type(graph: &Value) -> Option<String> {
    let regions = graph["layout"]["regions"].as_array()?;
    let attachments = regions
        .iter()
        .find(|region| region["name"] == ATTACHMENTS_REGION)?;
    match attachments["accepts"].as_array()?.as_slice() {
        [one] if !one.as_str()?.ends_with("/*") => one.as_str().map(str::to_owned),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
