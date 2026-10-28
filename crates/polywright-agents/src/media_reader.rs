//! The media reader: the graph a heavy transform runs as a Leviath task
//! (`tf.image_regions`, `tf.ocr`, `tf.transcribe`). It reads one item's
//! picture or recording, attached, and hands back what the transform asks
//! for as JSON. Not dispatchable: a person's Refresh of a binding with such
//! a step starts it.
//!
//! PolyWright picks its model from Leviath's catalog, a model that reads
//! the file's type, and names it bare, so Leviath routes it on the user's
//! own providers ([`media_reader`]).

use polywright_backend::SpecialistDefinition;
use serde_json::{Value, json};

use crate::MEDIA_READER_ID;

/// The media reader's graph, as written.
const MEDIA_READER: &str = include_str!("graphs/media_reader.toml");

/// The media reader, its one stage on `model` (a bare model name), its
/// answer held to `schema`.
pub fn media_reader(model: &str, schema: Value) -> SpecialistDefinition {
    let mut definition = crate::specialists::specialist(
        MEDIA_READER_ID,
        "Media reader",
        "Reads one item's picture or recording and hands back what a transform asks for.",
        true,
        MEDIA_READER,
    );
    let stages = definition.graph["stages"]
        .as_array_mut()
        .into_iter()
        .flatten();
    for stage in stages {
        stage["model"]["models"] = json!([{"model": model}]);
    }
    crate::specialists::set_schema(&mut definition.graph, schema);
    definition
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reader_runs_on_the_model_it_is_given_and_answers_to_its_schema() {
        let schema = json!({"type": "object", "properties": {"text": {"type": "string"}}});
        let reader = media_reader("muse-spark-1.3", schema.clone());
        assert_eq!(reader.id, MEDIA_READER_ID);
        assert!(reader.read_only);
        let graph = &reader.graph;
        assert_eq!(graph["entry"], "read");
        let stage = &graph["stages"][0];
        assert_eq!(
            stage["model"]["models"],
            json!([{"model": "muse-spark-1.3"}])
        );
        assert_eq!(stage["model"]["allow_user_default"], false);
        assert_eq!(stage["tools"], json!(["submit_output"]));
        assert_eq!(stage["output"]["schema"], schema);
        assert_eq!(stage["output"]["format"], "json");
        // It writes and runs nothing.
        for tool in ["write_file", "edit_file", "shell", "bash"] {
            assert_eq!(graph["tool_permissions"][tool], "deny", "{tool}");
        }
        let regions: Vec<&str> = graph["layout"]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|region| region["name"].as_str())
            .collect();
        for input in graph["inputs"].as_array().unwrap() {
            let bound = input["binds"][0]["region"].as_str().unwrap();
            assert!(regions.contains(&bound), "{bound}");
        }
        assert!(regions.contains(&"attachments"));
    }
}
