//! A panel built in sections: named parts of one panel, each a subtree
//! of its `ui` and the nodes it owns, built by builders of their own at
//! once and joined where they meet.
//!
//! A section's id names its root element, and every element, node and
//! schema it owns is namespaced by it: the section `toolbar` owns
//! `toolbar` and `toolbar-*`. It declares its interface: the ports of its
//! own that other sections may read (`exports`) or drive (`inputs`), and
//! those of other sections it reads or drives (`uses`). A builder scoped
//! to a section may change only what it owns, and pipe only within it or
//! across a declared interface ([`Scope`]); so sections built at once
//! never touch each other's work.
//!
//! The plan is kept beside the panel's brief in the workspace
//! ([`plan_file`]), never with the panel. Once every section's builder is
//! done, [`assemble`] checks the interfaces were joined and lifts the
//! scope, for the panel to be checked and finished whole.

use std::path::Path;

use pipeui_core::PortRef;
use pipeui_core::path::is_node_id;
use polywright_core::panel::valid_panel_id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::builder_briefs::BUILDER_BRIEFS_DIR;
use crate::panel_doc::{self, Place};

/// A panel's sections, as its plan keeps them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct Plan {
    /// The sections, in the order they were declared.
    pub(crate) sections: Vec<Section>,
    /// Whether they were joined ([`assemble`]): the scope is lifted.
    #[serde(default)]
    pub(crate) assembled: bool,
}

/// One section of a panel.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct Section {
    /// Its id: its root element's, and the prefix of what it owns.
    pub(crate) id: String,
    /// What it is for and what it shows, for its builder.
    #[serde(default)]
    pub(crate) purpose: String,
    /// Ports of its own (`node.port`) that other sections may read.
    #[serde(default)]
    pub(crate) exports: Vec<String>,
    /// Ports of its own that other sections may drive.
    #[serde(default)]
    pub(crate) inputs: Vec<String>,
    /// Other sections' exports it reads and inputs it drives.
    #[serde(default)]
    pub(crate) uses: Vec<String>,
    /// The parts PolyWright built in it when it was declared, in words
    /// with their ids, for its builder to keep and build around.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) parts: Vec<String>,
    /// Whether its builder's work was accepted.
    #[serde(default)]
    pub(crate) done: bool,
}

/// Where the plan of the panel `panel` is kept, by path in the workspace.
pub(crate) fn plan_file(panel: &str) -> String {
    format!("{BUILDER_BRIEFS_DIR}/{panel}/sections.json")
}

/// Where the brief of the section `section` of `panel` is kept.
pub(crate) fn brief_file(panel: &str, section: &str) -> String {
    format!("{}/{section}.md", briefs_dir(panel))
}

/// Where the briefs of `panel`'s sections are kept.
fn briefs_dir(panel: &str) -> String {
    format!("{BUILDER_BRIEFS_DIR}/{panel}/sections")
}

/// The plan of `panel` in the workspace at `work`; `None` while it has
/// none (or none that reads).
pub(crate) fn load(work: &Path, panel: &str) -> Option<Plan> {
    let text = std::fs::read_to_string(work.join(plan_file(panel))).ok()?;
    serde_json::from_str(&text).ok()
}

/// Keep `plan` as `panel`'s in the workspace at `work`.
pub(crate) fn save(work: &Path, panel: &str, plan: &Plan) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(plan).unwrap_or_default();
    polywright_core::files::write_atomic(&work.join(plan_file(panel)), text.as_bytes())
}

/// Forget the sections' plan and briefs of `panel` in the workspace at
/// `work`: a new build of a panel starts with none, so a plan an earlier
/// build left never holds it. A name that isn't a panel id names nothing.
pub(crate) fn forget(work: &Path, panel: &str) {
    if valid_panel_id(panel) {
        let _ = std::fs::remove_file(work.join(plan_file(panel)));
        let _ = std::fs::remove_dir_all(work.join(briefs_dir(panel)));
    }
}

/// The most sections a panel is split into: as many builders as the
/// fan-out that builds them takes.
pub(crate) const MAX_SECTIONS: usize = 5;

/// Whether the section `section` owns `id`: its own, or namespaced by it.
pub(crate) fn owns(section: &str, id: &str) -> bool {
    id == section
        || id
            .strip_prefix(section)
            .is_some_and(|rest| rest.starts_with('-'))
}

/// The node a port reference `node.port` names.
pub(crate) fn node_of(port: &str) -> &str {
    port.split_once('.').map_or(port, |(node, _)| node)
}

impl Plan {
    /// The section `id`, or why the panel has none.
    pub(crate) fn section(&self, id: &str) -> Result<&Section, String> {
        self.sections.iter().find(|s| s.id == id).ok_or_else(|| {
            let ids: Vec<&str> = self.sections.iter().map(|s| s.id.as_str()).collect();
            format!(
                "the panel has no section {id:?}; its sections are: {}",
                ids.join(", ")
            )
        })
    }

    /// Whether builders are building it now: its sections are declared
    /// and not yet joined.
    pub(crate) fn building(&self) -> bool {
        !self.sections.is_empty() && !self.assembled
    }
}

/// What a builder scoped to one section may change.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Scope<'a> {
    /// Its section.
    pub(crate) section: &'a Section,
    /// The panel's plan.
    pub(crate) plan: &'a Plan,
}

impl Scope<'_> {
    /// Why the section may not change `id`, when it may not.
    pub(crate) fn may_change(&self, id: &str) -> Result<(), String> {
        let section = &self.section.id;
        match owns(section, id) {
            true => Ok(()),
            false => Err(format!(
                "{id} is outside your section {section}: you change only {section} and \
                 {section}-* (name what you add {section}-...)"
            )),
        }
    }

    /// Why the section may not add an element of ids `ids` under
    /// `parent`, when it may not.
    pub(crate) fn may_add_element(
        &self,
        ids: &[String],
        parent: Option<&str>,
    ) -> Result<(), String> {
        ids.iter().try_for_each(|id| self.may_change(id))?;
        let section = &self.section.id;
        match parent {
            Some(parent) if owns(section, parent) => Ok(()),
            _ => Err(format!(
                "add your elements under your section's element {section} (parent \"{section}\") or \
                 one of yours inside it"
            )),
        }
    }

    /// Why the section may not pipe `from` to `to`, when it may not: a
    /// pipe stays within it, or crosses a declared interface.
    pub(crate) fn may_pipe(&self, from: &str, to: &str, via: &[&str]) -> Result<(), String> {
        let section = &self.section.id;
        if let Some(other) = via.iter().find(|via| !owns(section, via)) {
            return Err(format!(
                "{other} is outside your section {section}: pipe through your own transforms"
            ));
        }
        let (mine_from, mine_to) = (owns(section, node_of(from)), owns(section, node_of(to)));
        let others = || self.plan.sections.iter().filter(|s| s.id != *section);
        let exported = others().any(|s| s.exports.iter().any(|port| port == from));
        let input = others().any(|s| s.inputs.iter().any(|port| port == to));
        if (mine_to && (mine_from || exported)) || (mine_from && input) {
            return Ok(());
        }
        Err(format!(
            "{from} -> {to} leaves your section {section}: pipe within it, read another section's \
             exports, or drive its inputs, as your brief lists them"
        ))
    }
}

/// A section as a skeleton declares it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Declared {
    /// Its id.
    pub(crate) id: String,
    /// What it is for and shows.
    #[serde(default)]
    pub(crate) purpose: String,
    /// Its root element's kind when it has none yet (a column by default).
    #[serde(default)]
    pub(crate) container: Option<String>,
    /// The element its root goes under when it has none yet (the root
    /// by default).
    #[serde(default)]
    pub(crate) parent: Option<String>,
    /// Ports of its own others may read.
    #[serde(default)]
    pub(crate) exports: Vec<String>,
    /// Ports of its own others may drive.
    #[serde(default)]
    pub(crate) inputs: Vec<String>,
    /// Other sections' ports it reads or drives.
    #[serde(default)]
    pub(crate) uses: Vec<String>,
    /// The parts PolyWright builds in it as it is declared, each as the
    /// tool that builds it takes it: `{"block": "item_editor", ...}` (first,
    /// once) or `{"block": <a panel_block>, ...}`.
    #[serde(default)]
    pub(crate) parts: Vec<Value>,
}

/// Make the elements already inside a declared section's root its own: a
/// skeleton that laid out a toolbar, then declared it a section, left its
/// buttons named outside it, and every builder of that section was refused
/// for them. Each is renamed `<section>-<id>` in `doc`, with every pipe and
/// param that names it, and in what `declared` says (purposes and ports);
/// one whose new id is taken, or that is another section's, is left for
/// [`problems`] to name. What was renamed, as (old, new).
pub(crate) fn adopt(doc: &mut Value, declared: &mut [Declared]) -> Vec<(String, String)> {
    let ids: Vec<String> = declared.iter().map(|d| d.id.clone()).collect();
    let mut renamed = Vec::new();
    for section in &ids {
        let Some(Place::Element(at)) = panel_doc::find(doc, section, false) else {
            continue;
        };
        let mut inner = Vec::new();
        within(doc.pointer(&at).unwrap_or(&Value::Null), &ids, &mut inner);
        let strays = inner
            .into_iter()
            .filter(|id| !ids.iter().any(|s| owns(s, id)));
        for old in strays {
            let new = format!("{section}-{old}");
            if is_node_id(&new) && !panel_doc::all_ids(doc).contains(&new) {
                crate::panel_check::rename_id(doc, &old, &new);
                renamed.push((old, new));
            }
        }
    }
    for section in declared.iter_mut() {
        for (old, new) in &renamed {
            section.purpose = renamed_in(&section.purpose, old, new);
            let ports = section
                .exports
                .iter_mut()
                .chain(&mut section.inputs)
                .chain(&mut section.uses);
            for port in ports.filter(|port| node_of(port) == old) {
                let rest = port.strip_prefix(old.as_str()).unwrap_or_default();
                *port = format!("{new}{rest}");
            }
        }
    }
    renamed
}

/// The ids of the elements inside `element`, never inside another
/// section's root (one of `sections`).
fn within(element: &Value, sections: &[String], found: &mut Vec<String>) {
    for child in element["children"].as_array().into_iter().flatten() {
        let id = child["id"].as_str();
        if id.is_some_and(|id| sections.iter().any(|s| s == id)) {
            continue;
        }
        found.extend(id.map(str::to_string));
        within(child, sections, found);
    }
}

/// `text` with every `old` that stands as a whole id (no letter, digit,
/// `-` or `_` on either side) made `new`.
fn renamed_in(text: &str, old: &str, new: &str) -> String {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((head, tail)) = rest.split_once(old).filter(|_| !old.is_empty()) {
        out.push_str(head);
        let whole = !joins(out.chars().next_back()) && !joins(tail.chars().next());
        out.push_str(if whole { new } else { old });
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// Declare `declared` as the sections of `doc`: each gets its root
/// element (made where it has none), and the plan. `Err` says every
/// declaration that doesn't hold.
pub(crate) fn declare(doc: &mut Value, declared: &[Declared]) -> Result<Plan, String> {
    let mut wrong = Vec::new();
    let ids: Vec<&str> = declared.iter().map(|d| d.id.as_str()).collect();
    if declared.len() < 2 {
        wrong.push("declare at least two sections, or build the panel whole".to_string());
    }
    if declared.len() > MAX_SECTIONS {
        wrong.push(format!(
            "declare at most {MAX_SECTIONS} sections: join the smaller ones"
        ));
    }
    for (index, section) in declared.iter().enumerate() {
        let id = &section.id;
        if !is_node_id(id) {
            wrong.push(format!("{id:?} is not an id"));
        }
        if ids[..index].contains(&id.as_str()) {
            wrong.push(format!("{id} is declared twice"));
        }
        if let Some(other) = ids.iter().find(|other| **other != id && owns(other, id)) {
            wrong.push(format!(
                "{id} would be inside {other}'s namespace: pick ids that don't start with another's"
            ));
        }
        for port in section.exports.iter().chain(&section.inputs) {
            match PortRef::parse(port) {
                Ok(end) if owns(id, &end.node) => {}
                Ok(_) => wrong.push(format!(
                    "{id} declares {port}, which isn't its own ({id}-...)"
                )),
                Err(why) => wrong.push(why),
            }
        }
        for port in &section.uses {
            let offered = declared
                .iter()
                .filter(|other| other.id != *id)
                .any(|other| other.exports.contains(port) || other.inputs.contains(port));
            if !offered {
                wrong.push(format!(
                    "{id} uses {port}, which no other section exports or takes as an input"
                ));
            }
        }
    }
    if !wrong.is_empty() {
        return Err(wrong.join("; "));
    }
    for section in declared {
        if panel_doc::find(doc, &section.id, false).is_some() {
            continue;
        }
        let kind = section.container.as_deref().unwrap_or("column");
        let mut node = json!({"kind": kind, "children": []});
        if ["column", "row"].contains(&kind) {
            node["gap"] = json!(8);
        }
        let addition = panel_doc::Addition {
            role: "element",
            id: &section.id,
            node,
            parent: section.parent.as_deref(),
            index: None,
        };
        panel_doc::add(doc, addition)?;
    }
    let sections = declared
        .iter()
        .map(|d| Section {
            id: d.id.clone(),
            purpose: d.purpose.clone(),
            exports: d.exports.clone(),
            inputs: d.inputs.clone(),
            uses: d.uses.clone(),
            parts: Vec::new(),
            done: false,
        })
        .collect();
    Ok(Plan {
        sections,
        assembled: false,
    })
}

/// What is wrong with the section `section` of `doc` as `plan` declares
/// it: its root missing, a port it offers missing, a use it never piped,
/// an element in it named outside it.
pub(crate) fn problems(doc: &Value, plan: &Plan, section: &Section) -> Vec<String> {
    let id = &section.id;
    let mut found = Vec::new();
    match panel_doc::find(doc, id, false) {
        Some(Place::Element(at)) => {
            let root = doc.pointer(&at).cloned().unwrap_or_default();
            let strays = panel_doc::element_ids(&root);
            let strays = strays.iter().filter(|inner| !owns(id, inner));
            found.extend(strays.map(|stray| {
                format!("{stray} is inside section {id} but not named {id}-...: rename it")
            }));
        }
        _ => found.push(format!(
            "section {id} has no element {id}: its root is gone"
        )),
    }
    for port in section.exports.iter().chain(&section.inputs) {
        if panel_doc::find(doc, node_of(port), false).is_none() {
            found.push(format!(
                "section {id} offers {port}, but has no {}",
                node_of(port)
            ));
        }
    }
    let pipes: Vec<&Value> = doc["pipes"].as_array().into_iter().flatten().collect();
    for port in &section.uses {
        let read = plan.sections.iter().any(|s| s.exports.contains(port));
        let joined = pipes.iter().any(|pipe| match read {
            true => pipe["from"] == **port && owns(id, node_of(pipe["to"].as_str().unwrap_or(""))),
            false => pipe["to"] == **port && owns(id, node_of(pipe["from"].as_str().unwrap_or(""))),
        });
        if !joined {
            found.push(format!(
                "section {id} was to use {port}, but no pipe of its joins it"
            ));
        }
    }
    found
}

/// Join `plan`'s sections of `doc`: what each still lacks, a section no
/// builder finished, and the plan with its scope lifted.
pub(crate) fn assemble(doc: &Value, plan: &Plan) -> (Plan, Vec<String>) {
    let mut found = Vec::new();
    for section in &plan.sections {
        if !section.done {
            found.push(format!(
                "section {} was not finished by its builder: finish it here",
                section.id
            ));
        }
        found.extend(problems(doc, plan, section));
    }
    let mut joined = plan.clone();
    joined.assembled = true;
    (joined, found)
}

/// The brief of the section `section` of the panel `panel`, as its
/// builder reads it, with `outline`, the panel as the skeleton left it.
pub(crate) fn brief(panel: &str, plan: &Plan, section: &Section, outline: &str) -> String {
    let id = &section.id;
    let list = |ports: &[String]| match ports.is_empty() {
        true => "none".to_string(),
        false => ports.join(", "),
    };
    // A use is read when another section exports it, and driven otherwise,
    // as [`problems`] judges it.
    let (reads, drives): (Vec<String>, Vec<String>) = section
        .uses
        .iter()
        .cloned()
        .partition(|port| plan.sections.iter().any(|s| s.exports.contains(port)));
    let others: Vec<String> = plan
        .sections
        .iter()
        .filter(|other| other.id != *id)
        .map(|other| {
            format!(
                "- {}: {} (exports {}; inputs {})",
                other.id,
                other.purpose,
                list(&other.exports),
                list(&other.inputs)
            )
        })
        .collect();
    format!(
        "# Section {id} of the panel {panel}\n\n{}\n\n{}\n\n\
         Build only this section: everything you add goes under the element {id} and is named \
         {id}-... (elements, nodes and schemas). Pass \"panel\": \"{panel}\" and \"section\": \
         \"{id}\" to every polywright__panel_* tool; edits outside the section are refused.\n\n\
         {}\n\n\
         Its interface:\n- exports (others read these, so build them): {}\n- inputs (others drive \
         these, so build them): {}\n- reads (pipe each to a port of your own, such as a form's \
         items or a text's value): {}\n- drives (pipe a port of your own to each): {}\n\
         Every one is joined before you submit: each answer lists what is left.\n\n\
         The other sections, built at the same time:\n{}\n\n\
         The panel as the skeleton left it:\n{outline}\n",
        section.purpose,
        built(section),
        blocks(panel, id, section.parts.is_empty()),
        list(&section.exports),
        list(&section.inputs),
        list(&reads),
        list(&drives),
        others.join("\n")
    )
}

/// What a section's brief says of the parts PolyWright built in it.
fn built(section: &Section) -> String {
    match section.parts.is_empty() {
        true => "Nothing is built in it yet.".to_string(),
        false => format!(
            "PolyWright built these in it already, wired so they pass the check: keep them (move \
             or relabel them with panel_patch, never rebuild them by hand), pipe what you add to \
             their ports, and build only what they don't cover:\n- {}",
            section.parts.join("\n- ")
        ),
    }
}

/// The parts a section's builder builds the rest from, each one call that
/// comes wired, with the call: `empty` when nothing is built in it yet, so
/// an item editor may still fill it.
fn blocks(panel: &str, id: &str, empty: bool) -> String {
    let call = |args: &str| {
        format!(
            "polywright__panel_block {{\"panel\": \"{panel}\", \"section\": \"{id}\", {args}, \
             \"parent\": \"{id}\"}}"
        )
    };
    let mut parts = vec![
        format!(
            "an agent's live status badge: {}",
            call(&format!(
                "\"block\": \"agent_status\", \"id\": \"{id}-agent\", \"agent\": \"<agent>\""
            ))
        ),
        format!(
            "a command's button, busy while it runs, with its state (and its output in a log): {}",
            call(&format!(
                "\"block\": \"command\", \"id\": \"{id}-run\", \"command\": {{\"title\": \
                 \"<title>\", \"argv\": [\"<program>\", \"<arg>\"], \"category\": \
                 \"<category>\"}}, \"log\": true"
            ))
        ),
        format!(
            "Generate new, and Regenerate on the open item: {}",
            call(&format!(
                "\"block\": \"generate\", \"id\": \"{id}-make\", \"kind\": \"<kind>\", \"agent\": \
                 \"<agent>\", \"open\": \"<its selection>\""
            ))
        ),
        format!(
            "the open item's picture, sound or clip: {}",
            call(&format!(
                "\"block\": \"media_preview\", \"id\": \"{id}-preview\", \"kind\": \"<kind>\", \
                 \"open\": \"<its selection>\""
            ))
        ),
        format!(
            "a button that opens another panel (or, with \"path\" for \"to_panel\", a file): {}",
            call(&format!(
                "\"block\": \"open\", \"id\": \"{id}-go\", \"to_panel\": \"<panel>\""
            ))
        ),
    ];
    if empty {
        parts.insert(
            0,
            format!(
                "a list of one kind's items with its form or editor, Generate new and Regenerate \
                 and the agent's badge, all in one: polywright__panel_item_editor {{\"panel\": \
                 \"{panel}\", \"section\": \"{id}\", \"kind\": \"<kind>\", \"editors\": \
                 [\"form\"], \"agent\": \"<agent>\"}} (first, while the section is empty; its \
                 selection is {id}-open)"
            ),
        );
    }
    format!(
        "Build it from PolyWright's parts first, each one call that comes wired the one way that \
         passes the check, and wire by hand only what none covers:\n- {}\n\
         A badge the check calls static is replaced in one call: polywright__panel_block \
         {{\"block\": \"agent_status\", \"replace\": \"<its id>\", \"agent\": \"<agent>\"}}.",
        parts.join("\n- ")
    )
}

/// The fan-out items for `panel`'s sections, each pointing at its brief.
pub(crate) fn items(panel: &str, plan: &Plan) -> Value {
    let items: Vec<Value> = plan
        .sections
        .iter()
        .map(|section| {
            json!({
                "id": format!("{panel}-{}", section.id),
                "inputs": {"task": format!(
                    "Build the section {} of the panel {panel}. Your whole brief is in {}: read it \
                     first, with read_file.",
                    section.id,
                    brief_file(panel, &section.id)
                )}
            })
        })
        .collect();
    Value::Array(items)
}

#[cfg(test)]
mod tests;
