//! What a filled hookup sends: the typed inputs and attachments of a
//! start.
//!
//! [`fill`](super::fill()) hands back plain values
//! ([`polywright_core::hookup::InputValue`]), kept free of the task
//! runner's types. A start takes the runner's own
//! ([`polywright_backend::InputValue`]), which also say what a text is: a
//! file's name, a path, a choice. This is the one place the first becomes
//! the second, by the type each input declares.

use std::collections::BTreeMap;
use std::path::Path;

use polywright_backend::{
    AttachmentContent, InputValue as Sent, TaskAttachment, TaskInput, place_listed_files,
};
use polywright_core::hookup::InputValue;

use super::{BlueprintShape, FileContent, Filled, FilledFile, InputKind};

/// `value` as a start sends it to an input of `kind`: a text is a file's
/// name for a `file` input, a path for a `path` input and an option for a
/// `choice`; a list's items are each sent as the list's item type; a
/// record's fields go as they are.
pub fn sent(value: &InputValue, kind: &InputKind) -> Sent {
    match (value, kind) {
        (InputValue::Text(text), InputKind::File { .. }) => Sent::File(text.clone()),
        (InputValue::Text(text), InputKind::Path) => Sent::Path(text.clone()),
        (InputValue::Text(text), InputKind::Choice { .. }) => Sent::Choice(text.clone()),
        (InputValue::Text(text), _) => Sent::Text(text.clone()),
        (InputValue::Bool(flag), _) => Sent::Bool(*flag),
        (InputValue::Int(whole), _) => Sent::Int(*whole),
        (InputValue::Float(number), _) => Sent::float(*number),
        (InputValue::List(items), kind) => {
            let each = match kind {
                InputKind::List(each) => each,
                other => other,
            };
            Sent::List(items.iter().map(|item| sent(item, each)).collect())
        }
        (InputValue::Record(fields), _) => {
            let fields = fields.iter();
            Sent::Record(
                fields
                    .map(|(name, value)| (name.clone(), sent(value, &InputKind::Text)))
                    .collect(),
            )
        }
    }
}

/// The typed inputs `filled` gives a start of the blueprint `shape`
/// describes, in the order it declares them.
fn inputs(filled: &Filled, shape: &BlueprintShape) -> Vec<TaskInput> {
    let inputs = filled.inputs.iter();
    inputs
        .map(|input| {
            let declared = shape.input(&input.name);
            let kind = declared.map_or(&InputKind::Text, |declared| &declared.kind);
            TaskInput::new(&input.name, sent(&input.value, kind))
        })
        .collect()
}

/// `file` as a start attaches it, for a run that works in `copy`, a copy
/// of the project at `root`: by its path there, or by its bytes when the
/// copy lacks it (a file kept on this machine alone, or one the copy left
/// out).
fn attachment(file: &FilledFile, copy: &Path, root: &Path) -> TaskAttachment {
    let content = match &file.content {
        FileContent::Bytes(bytes) => AttachmentContent::Bytes(bytes.clone()),
        FileContent::Project => {
            let copied = copy.join(&file.path).is_file();
            match (copied, std::fs::read(root.join(&file.path))) {
                (false, Ok(bytes)) => AttachmentContent::Bytes(bytes),
                _ => AttachmentContent::Path(file.path.clone()),
            }
        }
    };
    TaskAttachment {
        name: file.name.clone(),
        content,
        mime: file.mime.clone(),
        sha256: Some(file.sha256.clone()),
        region: None,
        caption: Some(file.caption.clone()),
    }
}

/// What `filled` gives a start of the blueprint `shape` describes, whose
/// run works in `copy`, a copy of the project at `root`: its typed inputs
/// and the files they name. A file that is an input's whole value is
/// placed by the input itself; one named in a list is sent to the region
/// its input binds ([`place_listed_files`]), which Leviath would
/// otherwise put with the task.
pub fn request(
    filled: &Filled,
    shape: &BlueprintShape,
    copy: &Path,
    root: &Path,
) -> (Vec<TaskInput>, Vec<TaskAttachment>) {
    let inputs = inputs(filled, shape);
    let files = filled.files.iter();
    let mut attachments: Vec<TaskAttachment> =
        files.map(|file| attachment(file, copy, root)).collect();
    let bound = shape.inputs.iter();
    let regions: BTreeMap<String, String> = bound
        .filter_map(|input| Some((input.name.clone(), input.region.clone()?)))
        .collect();
    place_listed_files(&inputs, &regions, &mut attachments);
    (inputs, attachments)
}

#[cfg(test)]
mod tests;
