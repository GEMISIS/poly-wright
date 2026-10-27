//! save_item: the Project Agent makes or changes an item of one of the
//! project's kinds itself: its fields, its links to other items, and a text
//! part it writes whole, such as an episode's script, kept as a normal
//! project file where the kind keeps its items' files. Pictures, clips and
//! other files come from agents and attachments.
//!
//! Like keep_attachment, it writes straight into the project. Nothing is
//! written when the item wouldn't fit its kind ([`ItemRecord::problems`]),
//! links to an item that isn't there, or its text would replace a file the
//! item doesn't own.

use polywright_context::{Actor, Origin};
use std::collections::BTreeSet;

use chrono::Utc;
use leviath_core::mime::{Blob, MimeType};
use polywright_backend::tools::{ItemText, SaveItemArgs};
use polywright_core::files;
use polywright_core::item::{ItemKey, ItemRecord, ItemRef, PartRef};
use polywright_core::kind::KindCatalog;

use crate::service::Service;

/// The text types a text part is written as, best first, when its slot
/// names no text type of its own.
pub(crate) const TEXT_TYPES: [&str; 2] = ["text/markdown", "text/plain"];

/// The Project Agent, as the actor of the changes its tools make.
pub(crate) fn project_agent() -> Actor {
    Actor::Agent {
        id: "project-agent".to_owned(),
        run: None,
    }
}

impl Service {
    /// save_item: make or change the item `args` names, and say what was
    /// saved, or why not.
    pub(crate) fn save_item(&self, args: &SaveItemArgs) -> Result<String, String> {
        let (catalog, registry) = self.kinds()?;
        let key = ItemKey::parse(&format!("{}/{}", args.kind, args.item))?;
        if KindCatalog::is_core(key.kind.as_str()) || catalog.get(key.kind.as_str()).is_none() {
            return Err(format!(
                "There is no project kind {:?}; the kinds context lists them.",
                args.kind
            ));
        }
        let existing = self
            .store
            .load_item(&key)
            .map_err(|error| format!("PolyWright couldn't read {key}: {error}"))?;
        let made = existing.is_none();
        let mut record = existing.unwrap_or_else(|| {
            let mut fresh = ItemRecord::new(key.kind.clone(), key.id.clone());
            fresh.created = Some(Utc::now());
            fresh
        });
        for (name, value) in &args.fields {
            match value.is_null() {
                true => record.fields.remove(name),
                false => record.fields.insert(name.clone(), value.clone()),
            };
        }
        let named: BTreeSet<&str> = args.links.iter().map(|links| links.name.as_str()).collect();
        record
            .refs
            .retain(|link| !named.contains(link.name.as_str()));
        for links in &args.links {
            for text in &links.items {
                let target = ItemKey::parse(text)?;
                if !matches!(self.store.load_item(&target), Ok(Some(_))) {
                    return Err(format!(
                        "There is no item {target} to link {key}'s {} to; link items that \
                         exist, by kind/id.",
                        links.name
                    ));
                }
                record.refs.push(ItemRef {
                    name: links.name.clone(),
                    kind: target.kind,
                    id: target.id,
                });
            }
        }
        let written = match &args.text {
            Some(text) => Some(self.text_part(&catalog, &registry, &record, text)?),
            None => None,
        };
        if let Some((part, _)) = &written {
            record.parts.retain(|kept| kept.slot != part.slot);
            record.parts.push(part.clone());
        }
        record.updated = Some(Utc::now());
        let problems = record.problems(&catalog);
        if !problems.is_empty() {
            return Err(format!(
                "{key} wouldn't fit its kind: {}.",
                problems.join("; ")
            ));
        }
        if let Some((part, bytes)) = &written {
            let full = self.project.root.join(part.path.as_str());
            let parent = full.parent().unwrap_or(&self.project.root);
            std::fs::create_dir_all(parent)
                .and_then(|()| files::write_atomic(&full, bytes))
                .map_err(|error| format!("PolyWright couldn't write {}: {error}", part.path))?;
        }
        polywright_context::store::apply_record(
            self.store.as_ref(),
            record,
            project_agent(),
            Origin::System,
            None,
        )
        .map_err(|error| format!("PolyWright couldn't save {key}: {error}"))?;
        let verb = if made { "Made" } else { "Saved" };
        let file = written.map_or(String::new(), |(part, _)| {
            format!(" Its {} is {}.", part.slot, part.path)
        });
        Ok(format!("{verb} {key}.{file}"))
    }

    /// The part `text` makes for `record`, and its bytes: where the kind
    /// keeps the slot's file, as the first text type the slot names, else
    /// markdown. Refused when the kind keeps no files or the file is there
    /// already and isn't the item's own.
    fn text_part(
        &self,
        catalog: &KindCatalog,
        registry: &leviath_core::mime::MimeRegistry,
        record: &ItemRecord,
        text: &ItemText,
    ) -> Result<(PartRef, Vec<u8>), String> {
        let kind = record.kind.as_str();
        let Some(slot) = catalog.slot(kind, &text.slot) else {
            return Err(format!("A {kind} has no part {:?}.", text.slot));
        };
        let own = slot
            .accepts
            .iter()
            .filter(|pattern| pattern.starts_with("text/") && !pattern.ends_with('*'));
        // The slot's own text type, else markdown: text is saved as text
        // whatever the slot takes, and the part records that.
        let mime = own
            .map(String::as_str)
            .chain(TEXT_TYPES)
            .find_map(|candidate| MimeType::parse(candidate).ok())
            .expect("a text type parses");
        let layout = catalog
            .get(kind)
            .and_then(|def| def.layout.clone())
            .ok_or_else(|| format!("The kind {kind} doesn't say where its files go."))?;
        let info = registry.info(&mime);
        let ext = info.extensions.first().map_or("txt", String::as_str);
        let path = layout.path_for(&record.id.0, &slot.name, 1, ext)?;
        let owned = record.parts.iter().any(|part| part.path == path);
        if !owned && self.project.root.join(path.as_str()).exists() {
            return Err(format!(
                "{path} is already there and isn't {}'s; save it under another item id.",
                record.key()
            ));
        }
        let bytes = text.content.clone().into_bytes();
        let blob = Blob::new(mime, bytes.clone());
        Ok((PartRef::describe(&slot.name, path, &blob, registry), bytes))
    }
}

#[cfg(test)]
mod tests;
