//! Every built-in graph caps the regions that evict, so none hoards on a
//! large window.

use super::*;

/// The most tokens an evicting region may hold.
const CAP: u64 = 24_000;

/// Every graph PolyWright ships, as its file: the built-in agents' in
/// `src/graphs`, and the blocks' templates in the folder under it.
pub(super) fn graph_files() -> Vec<std::path::PathBuf> {
    let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/graphs")];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("a graphs directory") {
            let path = entry.expect("an entry").path();
            match path.is_dir() {
                true => folders.push(path),
                false => files.push(path),
            }
        }
    }
    files
}

#[test]
fn every_built_in_graph_caps_its_evicting_regions() {
    let mut checked = 0;
    for path in graph_files() {
        let source = std::fs::read_to_string(&path).expect("a graph");
        let mut file: Value = toml::from_str(&source).expect("valid TOML");
        let graph = file["graph"].take();
        let mut layouts = vec![&graph["layout"]];
        layouts.extend(stages(&graph).iter().map(|stage| &stage["layout"]));
        for region in layouts
            .iter()
            .filter_map(|layout| layout["regions"].as_array())
            .flatten()
        {
            let kind = region["kind"]["kind"]
                .as_str()
                .or_else(|| region["kind"].as_str())
                .expect("a kind");
            if kind == "pinned" {
                continue;
            }
            checked += 1;
            assert!(
                region["budget"]["max"]
                    .as_u64()
                    .is_some_and(|max| max <= CAP),
                "{}: {} ({kind}) has a token cap",
                path.display(),
                region["name"]
            );
        }
    }
    assert!(checked > 20, "{checked} regions checked");
}
