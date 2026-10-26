//! A section's parts: the item editor and blocks PolyWright builds in a
//! section of a panel the moment its skeleton declares it
//! ([`crate::panel_sections`]), so the section's builder starts from parts
//! wired the one way that passes the check, and wires by hand only what no
//! part covers.
//!
//! The section builders of the last live runs called `panel_block` in two
//! runs of twenty: the skeleton described each section in words ("a live
//! agent_status badge for scene-artist, busy and disabled wired to the
//! Paint buttons"), and the builder wired what the words said by hand, a
//! badge nothing fed among it. Here the skeleton names the parts as the
//! tools take them, and code builds them: an item editor first (the list,
//! the selection, the form or editor, Generate new and Regenerate and the
//! agent's badge), then each block, in order, under the section's element.
//!
//! A block's id is its name in the section (`<section>-<id>`, its block's
//! name when left out), and a block on the open item follows the section's
//! item editor's selection (`<section>-open`) when it names none. A block
//! that would repeat what the item editor shows (its agent's badge, its
//! Generate new and Regenerate) is refused, as is anything that doesn't
//! build: the whole declaration is, with every reason, and nothing changes.

use serde_json::{Value, json};

use crate::panel_blocks::{self, BLOCKS};
use crate::panel_edit::Site;
use crate::panel_item_editor;
use crate::panel_sections::{Declared, owns};
use crate::panel_tools::{Project, Put, put_block, put_item_editor};

/// What a part names as its kind: a block of [`BLOCKS`], or this.
pub(crate) const ITEM_EDITOR: &str = "item_editor";

/// What building one section's parts made: each part in words, for its
/// builder's brief, and the assets they bring (path in the panel's folder,
/// content).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Built {
    /// Each part, in words with its ids.
    pub(crate) said: Vec<String>,
    /// Their assets.
    pub(crate) assets: Vec<(String, String)>,
}

/// Build the parts `declared` lists in its section of `doc` (whose element
/// the panel has), in order, or say why one can't be.
pub(crate) fn build(
    (site, panel, project): (&Site<'_>, &str, &Project),
    doc: &mut Value,
    declared: &Declared,
) -> Result<Built, String> {
    let s = declared.id.as_str();
    let mut built = Built::default();
    // The item editor's kind and agent, once it is built.
    let mut editor: Option<panel_item_editor::Asked> = None;
    for (index, part) in declared.parts.iter().enumerate() {
        let block = part["block"].as_str().unwrap_or_default();
        let at = |why: String| format!("section {s}, part {} ({block}): {why}", index + 1);
        let put = match block {
            ITEM_EDITOR if index > 0 => Err(
                "an item_editor fills its section: it is the first part, and the only editor"
                    .to_string(),
            ),
            ITEM_EDITOR => item_editor(site, panel, project, doc, (s, part)).map(|(put, asked)| {
                editor = Some(asked);
                put
            }),
            block if BLOCKS.contains(&block) => {
                one_block(site, panel, project, doc, (s, part), editor.as_ref())
            }
            other => Err(format!(
                "there is no part {other:?}: a part is {{\"block\": \"{ITEM_EDITOR}\", ...}} or \
                 one of {}",
                BLOCKS.join(", ")
            )),
        };
        let (said, assets) = put.map_err(at)?;
        built.said.push(said);
        for asset in assets {
            if !built.assets.contains(&asset) {
                built.assets.push(asset);
            }
        }
    }
    Ok(built)
}

/// Build the item editor `part` asks for as the section `s`: what it is in
/// words, its assets, and what it was asked.
fn item_editor(
    site: &Site<'_>,
    panel: &str,
    project: &Project,
    doc: &mut Value,
    (s, part): (&str, &Value),
) -> Result<(Put, panel_item_editor::Asked), String> {
    let mut args = part.clone();
    args["section"] = json!(s);
    let asked: panel_item_editor::Asked =
        serde_json::from_value(args).map_err(|error| error.to_string())?;
    let built = project.item_editor(&asked)?;
    let (_, assets) = put_item_editor(site, panel, doc, (&asked, &built), None)?;
    Ok(((editor_said(&asked), assets), asked))
}

/// The item editor `asked` for, in words with its ids.
fn editor_said(asked: &panel_item_editor::Asked) -> String {
    let s = asked.section.as_str();
    let editors: Vec<String> = asked
        .editors
        .iter()
        .map(|editor| match editor.as_str() {
            "form" => format!("the form {s}-form of its fields, saved through {s}-update"),
            other => format!("the {other} {s}-{other}, saved through {s}-{other}-part"),
        })
        .collect();
    let making = match &asked.agent {
        Some(agent) => format!(
            "Generate new {s}-generate and Regenerate {s}-regenerate start {agent}, whose live \
             status is on {s}-agent-state (its source {s}-agent: status, busy, disabled), and \
             what they started, or why not, shows in {s}-status"
        ),
        None => format!("New {s}-new makes an empty {} and opens it", asked.kind),
    };
    format!(
        "the {kind} editor: the list {s}-list picks the open {kind}, kept by the selection \
         {s}-open (its ports item, subject, key, part and target); {}; {making}",
        editors.join("; "),
        kind = asked.kind
    )
}

/// Build the block `part` asks for in the section `s`, beside its item
/// editor `editor` when it has one: what it is in words, and its assets.
fn one_block(
    site: &Site<'_>,
    panel: &str,
    project: &Project,
    doc: &mut Value,
    (s, part): (&str, &Value),
    editor: Option<&panel_item_editor::Asked>,
) -> Result<Put, String> {
    let mut asked: panel_blocks::Asked =
        serde_json::from_value(part.clone()).map_err(|error| error.to_string())?;
    let name = match asked.id.is_empty() {
        true => asked.block.replace('_', "-"),
        false => asked.id.clone(),
    };
    asked.id = match owns(s, &name) {
        true => name,
        false => format!("{s}-{name}"),
    };
    asked.replace = None;
    let follows = ["generate", "media_preview"].contains(&asked.block.as_str());
    if follows && asked.open.is_none() && editor.is_some() {
        asked.open = Some(format!("{s}-open"));
    }
    if let Some(editor) = editor {
        repeats(&asked, editor)?;
    }
    let parent = part["parent"].as_str().unwrap_or(s);
    if !owns(s, parent) {
        return Err(format!(
            "its parent {parent} is outside the section: name {s} or an element of it"
        ));
    }
    let made = panel_blocks::build(&project.kinds, &asked)?;
    let (_, assets) = put_block(site, panel, doc, (&asked, &made), Some(parent))?;
    Ok((block_said(&asked), assets))
}

/// Why `asked` repeats what the section's item editor `editor` shows
/// already, when it does.
fn repeats(asked: &panel_blocks::Asked, editor: &panel_item_editor::Asked) -> Result<(), String> {
    let s = editor.section.as_str();
    let same_agent = editor.agent.is_some() && asked.agent == editor.agent;
    let agent = editor.agent.as_deref().unwrap_or_default();
    match asked.block.as_str() {
        "agent_status" if same_agent => Err(format!(
            "the item editor shows {agent}'s live status already, on {s}-agent-state: leave this \
             part out"
        )),
        "generate" if same_agent && asked.kind.as_deref() == Some(editor.kind.as_str()) => {
            Err(format!(
                "the item editor has Generate new and Regenerate for {agent} already ({s}-generate, \
                 {s}-regenerate): leave this part out"
            ))
        }
        _ => Ok(()),
    }
}

/// The block `asked` for, in words with its ids.
fn block_said(asked: &panel_blocks::Asked) -> String {
    let id = asked.id.as_str();
    let agent = asked.agent.as_deref().unwrap_or_default();
    let kind = asked.kind.as_deref().unwrap_or_default();
    match asked.block.as_str() {
        "agent_status" => format!(
            "{agent}'s live status on {id}-badge (its source {id}-agent: status, busy, disabled; \
             pipe busy and disabled to the buttons that start it)"
        ),
        "command" => {
            let title = asked.command.as_ref().and_then(|c| c["title"].as_str());
            let log = match asked.log {
                true => format!(", its output in {id}-log"),
                false => String::new(),
            };
            format!(
                "the button {id}-button runs {} (the command {id}-command), busy while it runs, \
                 its state on {id}-state{log}",
                title.unwrap_or("its command")
            )
        }
        "generate" => {
            let again = asked.open.as_ref().map_or(String::new(), |open| {
                format!(" and Regenerate {id}-regenerate on {open}'s open item")
            });
            format!(
                "Generate new {id}-generate{again} start {agent}, its live status on \
                 {id}-agent-state, what they started, or why not, in {id}-status"
            )
        }
        "media_preview" => format!(
            "the open {kind}'s {} in {id}-view, following {}",
            asked.slot.as_deref().unwrap_or("picture, sound or clip"),
            asked.open.as_deref().unwrap_or_default()
        ),
        _ => {
            let target = asked.path.as_ref().map_or_else(
                || {
                    format!(
                        "the panel {}",
                        asked.to_panel.as_deref().unwrap_or_default()
                    )
                },
                |path| path.clone(),
            );
            format!("the button {id}-button opens {target}")
        }
    }
}

#[cfg(test)]
mod tests;
