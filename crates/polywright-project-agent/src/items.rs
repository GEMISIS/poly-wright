//! The project's items in a task: what a dispatch hands its specialist.
//!
//! A dispatch may name items as `kind/id` (`shot/opening`). Each one's files
//! go to the task as attachments: a project file by its path, which the
//! task's workspace has too, and bytes kept on this machine alone (the blob
//! cache, which no workspace copies) as the bytes. A file lands in the
//! graph's region named after its item's kind, when the graph has one that
//! takes its type, and in the task's own region otherwise. What each item
//! says (its fields and links) goes in the task's `items` context, with the
//! items it links to, one hop out, whose files are attached too: the
//! references that keep the work consistent, such as the pictures a
//! character must look like.
//!
//! An agent that produces kinds also gets an [`ItemPlan`] on its task, which
//! [`crate::outputs`] lands its run's files by.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use leviath_core::mime::{MimeRegistry, MimeType};
use polywright_backend::tools::DispatchArgs;
use polywright_backend::{AttachmentContent, TaskAttachment};
use polywright_core::MARKER_DIR;
use polywright_core::item::{ItemKey, ItemRecord, PartRef};
use polywright_core::kind::{KindCatalog, KindDef, project_registry};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::{ItemPlan, TaskLanding};
use serde_json::Value;

use crate::service::Service;

/// The context block a task's items are described in.
pub(crate) const ITEMS: &str = "items";

/// The most files a dispatch attaches, its items' and the items they link
/// to, so one dispatch can't flood its model with pictures.
pub(crate) const MAX_ATTACHED: usize = 16;

/// What a dispatch's items give its task.
#[derive(Debug, Default)]
pub(crate) struct Handed {
    /// The files to attach.
    pub(crate) attachments: Vec<TaskAttachment>,
    /// The `items` context, when it named any.
    pub(crate) context: Option<(String, String)>,
    /// How its run's files become items, for an agent that produces kinds.
    pub(crate) plan: Option<ItemPlan>,
}

impl Handed {
    /// The task's landing, holding its plan; `None` without one.
    pub(crate) fn landing(&self) -> Option<TaskLanding> {
        self.plan.clone().map(|plan| TaskLanding {
            items: Some(plan),
            ..TaskLanding::default()
        })
    }
}

impl Service {
    /// The project's kinds with the core ones, and its mime registry: the
    /// built-in rows with the project's own on top. Kinds or rows that can't
    /// be read are left out, and the problem is the error.
    pub(crate) fn kinds(&self) -> Result<(KindCatalog, MimeRegistry), String> {
        let kinds = self
            .store
            .load_kinds()
            .map_err(|error| format!("PolyWright couldn't read this project's kinds: {error}"))?;
        let rows = self.store.load_mime_rows().map_err(|error| {
            format!("PolyWright couldn't read this project's mime types: {error}")
        })?;
        let registry = project_registry(&MimeRegistry::builtin(), &rows)
            .map_err(|error| format!("This project's mime types don't load: {error}"))?;
        Ok((KindCatalog::with_project(kinds).0, registry))
    }

    /// Why the items `args` names can't be handed to its specialist, in
    /// words that say what to do; `None` when they can.
    pub(crate) fn items_problem(&self, args: &DispatchArgs) -> Option<String> {
        self.check_items(args).err()
    }

    fn check_items(&self, args: &DispatchArgs) -> Result<(), String> {
        for text in &args.items {
            let key = ItemKey::parse(text)?;
            self.item(&key)?
                .ok_or_else(|| format!("There is no item {key} in this project."))?;
        }
        let Some(target) = &args.target else {
            return Ok(());
        };
        let key = ItemKey::parse(target)?;
        let produces = self
            .project_specialist(&args.specialist)
            .map(|specialist| specialist.produces)
            .unwrap_or_default();
        match produces.iter().any(|kind| kind.kind == key.kind) {
            true => Ok(()),
            false => Err(format!(
                "The {} specialist doesn't make {} items, so its output can't fill {key}. \
                 Leave target out, or dispatch a specialist that produces them.",
                args.specialist, key.kind
            )),
        }
    }

    /// The item `key`, or `None` when it has no record.
    fn item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, String> {
        self.store
            .load_item(key)
            .map_err(|error| format!("PolyWright couldn't read the item {key}: {error}"))
    }

    /// What the items `args` names give its task, whose graph is `graph`;
    /// for an agent that produces kinds, how its run's files become items.
    pub(crate) fn hand_items(&self, args: &DispatchArgs, graph: &Value) -> Result<Handed, String> {
        let plan = self
            .project_specialist(&args.specialist)
            .filter(|specialist| !specialist.produces.is_empty())
            .map(|specialist| plan(&specialist, args))
            .transpose()?;
        if args.items.is_empty() {
            return Ok(Handed {
                plan,
                ..Handed::default()
            });
        }
        let keys = args
            .items
            .iter()
            .map(|text| ItemKey::parse(text))
            .collect::<Result<Vec<_>, _>>()?;
        let mut seen: BTreeSet<ItemKey> = keys.iter().cloned().collect();
        let mut text = String::new();
        let mut files: Vec<(ItemKey, PartRef)> = Vec::new();
        for key in &keys {
            let Some(item) = self.gather(key, "- ", &mut text, &mut files) else {
                continue;
            };
            for link in &item.refs {
                let linked = link.key();
                if seen.insert(linked.clone()) {
                    let lead = format!("  - through {}: ", link.name);
                    self.gather(&linked, &lead, &mut text, &mut files);
                }
            }
        }
        let (attachments, left) = self.attach(&files, graph);
        if left > 0 {
            let _ = writeln!(
                text,
                "{left} more of their files were not attached: at most {MAX_ATTACHED} go with \
                 one task."
            );
        }
        Ok(Handed {
            attachments,
            context: Some((ITEMS.to_string(), text.trim_end().to_string())),
            plan,
        })
    }

    /// Describe the item `key` into `text` after `lead`, and add its files
    /// to `files`; the item, or `None` when it has no record or it can't be
    /// read, which `text` says.
    fn gather(
        &self,
        key: &ItemKey,
        lead: &str,
        text: &mut String,
        files: &mut Vec<(ItemKey, PartRef)>,
    ) -> Option<ItemRecord> {
        match self.item(key) {
            Ok(Some(item)) => {
                describe(text, &item, lead);
                files.extend(item.parts.iter().map(|part| (key.clone(), part.clone())));
                Some(item)
            }
            Ok(None) => {
                let _ = writeln!(text, "{lead}{key}, which has no record");
                None
            }
            Err(problem) => {
                let _ = writeln!(text, "{lead}{key}: {problem}");
                None
            }
        }
    }

    /// The attachments for `files`, at most [`MAX_ATTACHED`] of them, and
    /// how many were left out. A file missing from the project is left out
    /// too; one kept in `.polywright/local/`, which no workspace copies,
    /// goes as its bytes.
    fn attach(&self, files: &[(ItemKey, PartRef)], graph: &Value) -> (Vec<TaskAttachment>, usize) {
        let local = format!("{MARKER_DIR}/local/");
        let root = &self.project.root;
        let mut attached = Vec::new();
        for (key, part) in files.iter().filter(|(_, part)| !part.is_orphaned(root)) {
            let path = part.path.as_str();
            let content = match path.starts_with(&local) {
                true => match std::fs::read(root.join(path)) {
                    Ok(bytes) => AttachmentContent::Bytes(bytes),
                    Err(_) => continue,
                },
                false => AttachmentContent::Path(path.to_string()),
            };
            let mime = part.blob.mime_type.as_str();
            attached.push(TaskAttachment {
                name: file_name(path),
                content,
                mime: mime.to_string(),
                sha256: Some(part.blob.sha256.clone()),
                region: region_for(graph, key.kind.as_str(), &part.blob.mime_type),
                caption: Some(format!("{key}: its {}", part.slot)),
            });
        }
        let left = attached.len().saturating_sub(MAX_ATTACHED);
        attached.truncate(MAX_ATTACHED);
        (attached, left)
    }

    /// The project's kinds in words, for the agent creator: each one's
    /// slots and their types, its links and where its files go. The
    /// project's own kinds come first.
    pub(crate) fn kinds_text(&self) -> String {
        let catalog = match self.kinds() {
            Ok((catalog, _)) => catalog,
            Err(problem) => return problem,
        };
        let (core, own): (Vec<&KindDef>, Vec<&KindDef>) = catalog
            .kinds()
            .into_iter()
            .partition(|kind| KindCatalog::is_core(kind.id.as_str()));
        let mut text = String::new();
        if own.is_empty() {
            text.push_str("This project has no kinds of its own yet.\n");
        }
        for kind in own.into_iter().chain(core) {
            kind_line(&mut text, kind);
        }
        text.trim_end().to_string()
    }
}

/// The plan for `specialist`'s task on `args`: the kinds it produces, the
/// items it was handed, and the item its output fills.
fn plan(specialist: &ProjectSpecialist, args: &DispatchArgs) -> Result<ItemPlan, String> {
    let from = args
        .items
        .iter()
        .map(|text| ItemKey::parse(text))
        .collect::<Result<Vec<_>, _>>()?;
    let target = args.target.as_deref().map(ItemKey::parse).transpose()?;
    Ok(ItemPlan {
        agent: specialist.id.clone(),
        produces: specialist.produces.clone(),
        from,
        target,
        prompt: args.task.clone(),
    })
}

/// One line about `item` into `text`, after `lead`: its key, its fields,
/// its files and its links.
pub(crate) fn describe(text: &mut String, item: &ItemRecord, lead: &str) {
    let _ = write!(text, "{lead}{}", item.key());
    if !item.fields.is_empty() {
        let fields = Value::Object(item.fields.clone());
        let _ = write!(text, "; fields {fields}");
    }
    for part in &item.parts {
        let _ = write!(
            text,
            "; its {} is {} ({})",
            part.slot, part.path, part.blob.mime_type
        );
    }
    for link in &item.refs {
        let _ = write!(text, "; {} -> {}", link.name, link.key());
    }
    text.push('\n');
}

/// One line about `kind` into `text`.
fn kind_line(text: &mut String, kind: &KindDef) {
    let _ = write!(text, "- {} ({})", kind.id, kind.name);
    if !kind.description.is_empty() {
        let _ = write!(text, ": {}", kind.description);
    }
    for slot in &kind.parts {
        let many = if slot.many { ", many" } else { "" };
        let _ = write!(
            text,
            "; slot {} takes {}{many}",
            slot.name,
            slot.accepts.join(", ")
        );
    }
    for link in &kind.refs {
        let target = link.kind.as_ref().map_or("any kind", |kind| kind.as_str());
        let many = if link.many { ", many" } else { "" };
        let _ = write!(text, "; links {} to {target}{many}", link.name);
    }
    if let Some(layout) = &kind.layout {
        let _ = write!(text, "; files go in {}/{}", layout.folder, layout.file);
    }
    text.push('\n');
}

/// The last part of `path`.
fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// The region of `graph` a file of type `mime` from an item of `kind` goes
/// in: the one named after the kind, when it takes the type.
pub(crate) fn region_for(graph: &Value, kind: &str, mime: &MimeType) -> Option<String> {
    let regions = graph["layout"]["regions"].as_array()?;
    let region = regions.iter().find(|region| region["name"] == kind)?;
    let accepts: Vec<&str> = region["accepts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    (accepts.is_empty() || mime.matches_any(&accepts)).then(|| kind.to_string())
}

#[cfg(test)]
mod tests;
