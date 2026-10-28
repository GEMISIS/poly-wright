//! What the smoke test's stand-in world needs of the retired pipeui host:
//! an `agent_status` source's ports, an item part's content port, and
//! whether a part's file is made. Kept here, with the builder machinery it
//! serves, until the panel designer replaces both.

use std::path::Path;

use pipeui_core::host::Named;
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::STATUS;
use polywright_core::item::{PartRef, PartStatus};
use polywright_core::pipe_status::AgentStatus;
use serde_json::Value;

/// An `agent_status` source's outputs for `status`, its `status` port
/// typed as a status.
pub(crate) fn status_outputs(status: &AgentStatus) -> Vec<Named> {
    status
        .ports()
        .into_iter()
        .map(|(port, value)| {
            let payload = match port {
                "status" => {
                    Payload::json_as(Mime::parse(STATUS).expect("a well-known type"), &value)
                }
                _ => Payload::json(&value),
            };
            Named {
                port: port.to_owned(),
                payload,
            }
        })
        .collect()
}

/// Whether `part`'s file in the project at `root` is there, and is the
/// size its record says.
pub(crate) fn part_status(root: &Path, part: &PartRef) -> PartStatus {
    match root.join(part.path.as_str()).metadata() {
        Err(_) => PartStatus::Missing,
        Ok(meta) if meta.len() != part.blob.size => PartStatus::Changed {
            sha256: String::new(),
        },
        Ok(_) => PartStatus::Present,
    }
}

/// A part's `content` port: its text when the slot takes text, else its
/// JSON.
pub(crate) fn part_content(bytes: &[u8], text: bool) -> Named {
    let written = text.then(|| std::str::from_utf8(bytes).ok()).flatten();
    let payload = match written {
        Some(written) => Payload::text(written),
        None => Payload::json(&serde_json::from_slice::<Value>(bytes).unwrap_or(Value::Null)),
    };
    Named {
        port: "content".to_owned(),
        payload,
    }
}

/// Whether a part sink's `target` names no item, as a selection with
/// nothing picked sends it: null, an empty object, or a null or blank key.
pub(crate) fn nothing_picked(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(fields) => match fields.get("key") {
            None => fields.is_empty(),
            Some(Value::Null) => true,
            Some(key) => key.as_str().is_some_and(|key| key.trim().is_empty()),
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn nothing_is_picked_without_a_key() {
        for nothing in [
            json!(null),
            json!({}),
            json!({"key": null}),
            json!({"key": " "}),
        ] {
            assert!(nothing_picked(&nothing), "{nothing}");
        }
        for something in [json!({"key": "a/b"}), json!({"x": 1}), json!("a/b")] {
            assert!(!nothing_picked(&something), "{something}");
        }
    }

    #[test]
    fn a_part_is_missing_changed_or_present() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "four").unwrap();
        let part = |size: u64, path: &str| -> PartRef {
            serde_json::from_value(json!({
                "slot": "content", "path": path, "sha256": "x",
                "mime_type": "text/plain", "size": size,
            }))
            .unwrap()
        };
        assert_eq!(
            part_status(dir.path(), &part(4, "a.txt")),
            PartStatus::Present
        );
        let changed = PartStatus::Changed {
            sha256: String::new(),
        };
        assert_eq!(part_status(dir.path(), &part(9, "a.txt")), changed);
        assert_eq!(
            part_status(dir.path(), &part(4, "b.txt")),
            PartStatus::Missing
        );
    }

    #[test]
    fn a_part_reads_as_text_or_json() {
        assert_eq!(part_content(b"hi", true).payload.as_text().unwrap(), "hi");
        let json = part_content(b"{\"a\": 1}", false);
        assert_eq!(json.payload.as_json().unwrap(), json!({"a": 1}));
        let broken = part_content(&[0xff], true);
        assert_eq!(broken.payload.as_json().unwrap(), json!(null));
        assert_eq!(broken.port, "content");
    }
}
