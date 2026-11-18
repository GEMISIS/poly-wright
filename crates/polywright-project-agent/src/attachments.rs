//! What the user attaches to messages: staged on a blocking thread (read,
//! hashed and kept in the blob cache, and decoded when it is a picture, so
//! the window never waits), then made `attachment` items when the message
//! is sent, and kept as part of the project when the Project Agent's
//! keep_attachment asks.

use polywright_context::{Actor, Origin};
use std::io::Cursor;
use std::sync::Arc;

use image::{ImageFormat, RgbaImage};
use leviath_core::mime::hydrate::{Family, family_of};
use leviath_core::mime::{Blob, MimeRegistry, MimeType, sha256_hex};
use polywright_backend::tools::KeepAttachmentArgs;
use polywright_core::attachment::{AttachmentSource, MAX_ATTACHMENT_BYTES, StagedAttachment};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::Attachment;
use polywright_core::item::{ItemKey, ItemRecord, ItemRef, PartRef};
use polywright_core::kind::{self, KindCatalog, KindId, KindRef, PartSlot};
use polywright_core::project_file::{self, PictureLoad};
use polywright_core::worker::Event;
use polywright_core::{ConversationId, ItemId, files};
use serde_json::{Map, json};

use crate::pictures::{self, MAX_PICTURE_BYTES};
use crate::service::Service;

/// What a picture pasted from the clipboard is called.
pub(crate) const PASTED: &str = "Pasted image.png";

/// The slot an attachment item keeps its file in.
pub(crate) const CONTENT: &str = "content";

/// Why nothing can be attached before `.polywright/` exists.
pub(crate) const NO_STATE: &str = "PolyWright keeps what you attach in this project's \
    .polywright folder, which isn't set up yet.";

impl Service {
    /// StageAttachment: keep `source`'s bytes on a blocking thread, then
    /// answer with what was kept and, for a picture, the picture.
    pub(crate) fn stage_attachment(self: &Arc<Self>, id: u64, source: AttachmentSource) {
        self.spawn(Box::new(move |service| {
            let attachment = service.stage(source);
            if let Ok(staged) = &attachment {
                service.emit_picture(staged);
            }
            service.emit(Event::AttachmentStaged { id, attachment });
        }));
    }

    /// `source`'s bytes, kept in the blob cache under their hash, with the
    /// type the project's mime registry gives them.
    fn stage(&self, source: AttachmentSource) -> Result<StagedAttachment, String> {
        let (name, bytes) = read(source)?;
        let registry = self
            .kinds()
            .map_or_else(|_| MimeRegistry::builtin(), |(_, registry)| registry);
        let mime = registry.resolve(None, Some(&name), &bytes);
        let blob = Blob::new(mime, bytes).named(name.clone());
        let reference = blob.describe(&registry);
        let path = self
            .store
            .put_blob(&reference.sha256, &blob.bytes)
            .map_err(|_| NO_STATE.to_string())?;
        Ok(StagedAttachment {
            name,
            path,
            blob: reference,
        })
    }

    /// Send the picture `staged` holds, when it is one PolyWright decodes.
    fn emit_picture(&self, staged: &StagedAttachment) {
        if is_picture(&staged.blob.mime_type) {
            let sha256 = staged.blob.sha256.clone();
            let picture = self.attachment_picture(&sha256, staged.path.as_str());
            self.emit(Event::AttachmentPicture { sha256, picture });
        }
    }

    /// LoadAttachmentPicture: decode the picture on a blocking thread.
    pub(crate) fn load_attachment_picture(self: &Arc<Self>, sha256: String, path: String) {
        self.spawn(Box::new(move |service| {
            let picture = service.attachment_picture(&sha256, &path);
            service.emit(Event::AttachmentPicture { sha256, picture });
        }));
    }

    /// The picture whose bytes hash to `sha256`: from the blob cache, or
    /// the project file `path` while it still holds them.
    fn attachment_picture(&self, sha256: &str, path: &str) -> PictureLoad {
        let cached = self.store.load_blob(sha256).ok().flatten();
        let bytes = match cached {
            Some(bytes) => bytes,
            None => match project_file::read_bytes(&self.project.root, path, MAX_PICTURE_BYTES) {
                Ok(Some(bytes)) if sha256_hex(&bytes) == sha256 => bytes,
                Ok(_) => return PictureLoad::Missing,
                Err(why) => return PictureLoad::Failed(why),
            },
        };
        pictures::decode_image(path, &bytes)
    }

    /// `staged`, sent in the conversation `conversation`, as `attachment`
    /// items the message names.
    pub(crate) fn attachment_items(
        &self,
        conversation: &ConversationId,
        staged: Vec<StagedAttachment>,
    ) -> Result<Vec<Attachment>, String> {
        let mut attached = Vec::new();
        for staged in staged {
            let item = ItemId::generate();
            let mut record = ItemRecord::new(attachment_kind(), item.clone());
            record.created = Some(Timestamp::now());
            record.fields.insert("name".to_string(), json!(staged.name));
            record.parts.push(PartRef {
                slot: CONTENT.to_string(),
                path: staged.path.clone(),
                blob: staged.blob.clone(),
            });
            record.refs.push(ItemRef {
                name: "conversation".to_string(),
                kind: KindId::new(kind::CONVERSATION).expect("a core kind's id is valid"),
                id: ItemId(conversation.0.clone()),
            });
            polywright_context::store::apply_record(
                self.store.as_ref(),
                record,
                Actor::User,
                Origin::System,
                None,
            )
            .map_err(|error| format!("PolyWright couldn't keep {}: {error}", staged.name))?;
            attached.push(Attachment {
                item,
                name: staged.name,
                path: staged.path,
                blob: staged.blob,
            });
        }
        Ok(attached)
    }

    /// keep_attachment: write the attachment's file where `args.kind` keeps
    /// its items' files, and make or update the item `args.item` with it,
    /// saying it came from the attachment. Nothing is written when the item
    /// would not fit its kind, or the file would replace one it doesn't own.
    pub(crate) fn keep_attachment(&self, args: &KeepAttachmentArgs) -> Result<String, String> {
        let from = attachment_key(&args.attachment)?;
        let attachment = self
            .store
            .load_item(&from)
            .ok()
            .flatten()
            .ok_or_else(|| format!("There is no attachment {from} in this project."))?;
        let part = attachment
            .parts
            .iter()
            .find(|part| part.slot == CONTENT)
            .ok_or_else(|| format!("The attachment {from} has no file."))?
            .clone();
        let (catalog, _) = self.kinds()?;
        let key = ItemKey::parse(&format!("{}/{}", args.kind, args.item))?;
        let Some(def) = catalog.get(key.kind.as_str()) else {
            return Err(format!(
                "There is no kind {:?}; the kinds context lists them.",
                args.kind
            ));
        };
        let Some(layout) = def.layout.clone() else {
            return Err(format!(
                "The kind {} doesn't say where its files go, so an attachment can't be kept \
                 as one.",
                key.kind
            ));
        };
        let slot = slot(&catalog, &key.kind, args.slot.as_deref(), &part)?;
        // An animated part is its index, frames and key pose together: one
        // file kept as it would replace them all.
        if slot.animation().is_some() {
            return Err(format!(
                "{key}'s {} is an animation: its frames are drawn by the agent that makes {} \
                 items, or edited in an animation editor, never kept from one file. Dispatch \
                 that agent with {from} among its items, as a reference.",
                slot.name, key.kind
            ));
        }
        let existing = self.store.load_item(&key).ok().flatten();
        let made = existing.is_none();
        let mut record = existing.unwrap_or_else(|| {
            let mut fresh = ItemRecord::new(key.kind.clone(), key.id.clone());
            fresh.created = Some(Timestamp::now());
            fresh
        });
        let replaced: Vec<PartRef> = match slot.many {
            true => Vec::new(),
            false => record
                .parts
                .iter()
                .filter(|p| p.slot == slot.name)
                .cloned()
                .collect(),
        };
        record.parts.retain(|p| slot.many || p.slot != slot.name);
        let n = record.parts.iter().filter(|p| p.slot == slot.name).count() + 1;
        let path = layout
            .path_for(&key.id.0, &slot.name, n, &extension(&attachment, &part))
            .expect("a checked layout places an item's file under any id and extension");
        record.parts.push(PartRef {
            slot: slot.name.clone(),
            path: path.clone(),
            blob: part.blob.clone(),
        });
        let mut provenance = record.provenance.take().unwrap_or_default();
        provenance.from.retain(|had| *had != from);
        provenance.from.push(from.clone());
        record.provenance = Some(provenance);
        record.updated = Some(Timestamp::now());
        let problems = record.problems(&catalog);
        if !problems.is_empty() {
            return Err(format!(
                "{key} wouldn't fit its kind: {}.",
                problems.join("; ")
            ));
        }
        self.write_kept(&path, &part, &replaced)?;
        polywright_context::store::apply_record(
            self.store.as_ref(),
            record,
            Actor::User,
            Origin::System,
            None,
        )
        .map_err(|error| format!("PolyWright couldn't save {key}: {error}"))?;
        // An item it only adds a file to has nothing new left empty.
        let empty = match made {
            true => crate::item_tools::left_empty::left_empty(
                &catalog,
                key.kind.as_str(),
                None,
                &Map::new(),
            ),
            false => Vec::new(),
        };
        let said = crate::item_tools::left_empty::line(&empty)
            .map_or_else(String::new, |line| format!("\n{line}"));
        Ok(format!(
            "Kept {from} as {key}'s {}: {path}. Its record says it came from {from}.{said}",
            slot.name
        ))
    }

    /// Write `part`'s bytes to the project file `path`, unless a file is
    /// there already with other bytes that isn't one of `replaced`.
    fn write_kept(
        &self,
        path: &panel_spec::path::ProjectPath,
        part: &PartRef,
        replaced: &[PartRef],
    ) -> Result<(), String> {
        let full = self.project.root.join(path.as_str());
        let theirs = std::fs::read(&full).ok().map(|bytes| sha256_hex(&bytes));
        let owned = replaced.iter().any(|old| old.path == *path);
        if theirs.is_some_and(|sha| sha != part.blob.sha256) && !owned {
            return Err(format!(
                "{path} is already there with other content; keep it under another item id."
            ));
        }
        let bytes = self
            .store
            .load_blob(&part.blob.sha256)
            .ok()
            .flatten()
            .or_else(|| std::fs::read(self.project.root.join(part.path.as_str())).ok())
            .ok_or_else(|| format!("The bytes of {} are gone.", part.path))?;
        let parent = full.parent().unwrap_or(&self.project.root);
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("PolyWright couldn't make {}: {error}", parent.display()))?;
        files::write_atomic(&full, &bytes)
            .map_err(|error| format!("PolyWright couldn't write {path}: {error}"))
    }
}

/// The `attachment` kind.
fn attachment_kind() -> KindId {
    KindId::new(kind::ATTACHMENT).expect("a core kind's id is valid")
}

/// The attachment `text` names, as `attachment/<id>` or its id alone.
fn attachment_key(text: &str) -> Result<ItemKey, String> {
    let key = match text.contains('/') {
        true => ItemKey::parse(text)?,
        false => ItemKey::parse(&format!("{}/{text}", kind::ATTACHMENT))?,
    };
    match key.kind.as_str() == kind::ATTACHMENT {
        true => Ok(key),
        false => Err(format!(
            "{key} isn't an attachment; name one as attachment/<id>."
        )),
    }
}

/// The slot of `kind` an attachment's `part` fills: the one `named`, or
/// else the first that takes its type, or else the kind's first. A slot is
/// never refused a file for its type: the record says what the file is.
fn slot(
    catalog: &KindCatalog,
    kind: &KindId,
    named: Option<&str>,
    part: &PartRef,
) -> Result<PartSlot, String> {
    let chosen = match named {
        Some(name) => catalog
            .slot(kind.as_str(), name)
            .ok_or_else(|| format!("A {kind} has no part {name:?}."))?,
        None => KindRef {
            kind: kind.clone(),
            slot: None,
        }
        .slot_for(catalog, &part.blob.mime_type)
        .or_else(|| catalog.get(kind.as_str()).and_then(|def| def.parts.first()))
        .ok_or_else(|| format!("A {kind} keeps no files, so nothing can be kept as one."))?,
    };
    Ok(chosen.clone())
}

/// The extension a kept file gets: the attachment's name's, or else its
/// type's subtype, in letters and digits alone; `bin` when that leaves none.
fn extension(attachment: &ItemRecord, part: &PartRef) -> String {
    let name = attachment.fields.get("name").and_then(|name| name.as_str());
    let from_name = name
        .and_then(|name| std::path::Path::new(name).extension())
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    let raw = from_name.unwrap_or_else(|| {
        let subtype = part.blob.mime_type.subtype();
        subtype.rsplit('+').next().unwrap_or(subtype).to_string()
    });
    let clean: String = raw.chars().filter(char::is_ascii_alphanumeric).collect();
    match clean.is_empty() {
        true => "bin".to_string(),
        false => clean,
    }
}

/// Whether a file of type `mime` is a picture PolyWright decodes.
fn is_picture(mime: &MimeType) -> bool {
    family_of(mime) == Family::Image && pictures::DECODED.contains(&mime.subtype())
}

/// The name and bytes `source` holds, read from the disk for a file.
fn read(source: AttachmentSource) -> Result<(String, Vec<u8>), String> {
    let too_large = |name: &str| {
        format!(
            "{name} is more than the {} MB an attachment may be.",
            MAX_ATTACHMENT_BYTES / (1024 * 1024)
        )
    };
    match source {
        AttachmentSource::File(path) => {
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into(),
            );
            let size = std::fs::metadata(&path)
                .map_err(|error| format!("PolyWright couldn't read {name}: {error}"))?
                .len();
            if size > MAX_ATTACHMENT_BYTES {
                return Err(too_large(&name));
            }
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("PolyWright couldn't read {name}: {error}"))?;
            Ok((name, bytes))
        }
        AttachmentSource::Pixels {
            width,
            height,
            rgba,
        } => {
            let picture = RgbaImage::from_raw(width, height, rgba.to_vec())
                .ok_or_else(|| "The pasted picture's pixels don't fill it.".to_string())?;
            let mut png = Cursor::new(Vec::new());
            picture
                .write_to(&mut png, ImageFormat::Png)
                .expect("a whole RGBA picture encodes as a PNG in memory");
            Ok((PASTED.to_string(), png.into_inner()))
        }
        AttachmentSource::Bytes { name, bytes } => {
            match bytes.len() as u64 > MAX_ATTACHMENT_BYTES {
                true => Err(too_large(&name)),
                false => Ok((name, bytes.to_vec())),
            }
        }
    }
}

#[cfg(test)]
mod tests;
