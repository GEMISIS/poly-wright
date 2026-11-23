//! A file region nothing fills.
//!
//! A design can declare a region that takes pictures, sound or video and
//! have a stage read it, with nothing that puts a file there. In a live
//! run a video maker's render stage hid `frame`, `character` and
//! `location`, where PolyWright had put the storyboard pictures, and read
//! `video_inputs`, which its planning stage was to fill with "the selected
//! image payloads". A stage's tools write text, so the region stayed
//! empty, the planner gave up, and no clip was made.
//!
//! A file reaches a region three ways: PolyWright puts an item's files in
//! the region named after its kind (or in [`ATTACHMENTS`]), a stage's
//! `output_routing` sends what its model makes to one, and a graph input
//! of the same name carries one in. A region that takes only files, is
//! reached by none of them, and that the design counts on (a stage's
//! prompt is read from it, or an edge's gate requires it) is a problem of
//! the design ([`unfilled`]). One nothing counts on only says what a
//! stage's model must be able to read, and is left alone.

use std::collections::BTreeSet;

use polywright_core::kind::KindCatalog;
use serde_json::Value;

use crate::items::ATTACHMENTS;

/// The regions PolyWright's own job graphs fill with files at dispatch.
const OWN: [&str; 4] = [ATTACHMENTS, "made", "reference", "frames"];

/// What is wrong with `graph`'s file regions: each that takes only files
/// (no `text/*`, no `*/*`), that a stage's `prompt_regions` or an edge's
/// gate counts on, and that nothing fills, in the layout's order.
pub(crate) fn unfilled(graph: &Value, kinds: &KindCatalog) -> Vec<String> {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let stages = list(&graph["stages"]);
    let mut filled: BTreeSet<String> = OWN.iter().map(|name| (*name).to_string()).collect();
    let routed = stages
        .iter()
        .filter_map(|stage| stage["output_routing"].as_object())
        .flat_map(|routing| routing.values());
    let inputs = list(&graph["inputs"]);
    let named = inputs.iter().map(|input| &input["name"]);
    filled.extend(
        routed
            .chain(named)
            .filter_map(Value::as_str)
            .map(str::to_string),
    );
    let edges = list(&graph["edges"]);
    let gated = edges.iter().flat_map(|edge| {
        let gate = &edge["gate"];
        let mut needed = list(&gate["require_regions"]);
        needed.push(gate["require_region_updated"].clone());
        needed
    });
    let prompts = stages
        .iter()
        .flat_map(|stage| list(&stage["prompt_regions"]));
    let counted: BTreeSet<String> = gated
        .chain(prompts)
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect();
    let files_only = |region: &Value| {
        let accepts = list(&region["accepts"]);
        let takes = |what: &str| accepts.iter().any(|pattern| pattern == what);
        !accepts.is_empty() && !takes("text/*") && !takes("*/*")
    };
    list(&graph["layout"]["regions"])
        .iter()
        .filter(|region| files_only(region))
        .filter_map(|region| Some((region["name"].as_str()?, &region["accepts"])))
        .filter(|(name, _)| counted.contains(*name))
        .filter(|(name, _)| !filled.contains(*name) && kinds.get(name).is_none())
        .map(|(name, accepts)| {
            format!(
                "The region \"{name}\" takes {accepts} and nothing puts a file in it: a stage's \
                 tools write text, never a picture, a sound or a clip. PolyWright puts each \
                 item's files in the region named after its kind, and a stage's output_routing \
                 sends what its model makes to a region. Have the stage that needs those files \
                 read the kind's own region (leave it out of that stage's \"hide\"), and remove \
                 \"{name}\"."
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
