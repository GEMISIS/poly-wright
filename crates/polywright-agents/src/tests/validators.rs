//! Every built-in stage whose answers a tool checks is given that tool:
//! Leviath refuses a run whose output validator the stage can't call, when
//! it resolves the run, so the structural check passes it. Live run 15's
//! model designer was refused that way before it began.

use super::*;

#[test]
fn every_built_in_stage_is_given_the_tool_that_checks_its_answers() {
    let mut checked = 0;
    for path in super::caps::graph_files() {
        let source = std::fs::read_to_string(&path).expect("a graph");
        let mut file: Value = toml::from_str(&source).expect("valid TOML");
        let graph = file["graph"].take();
        for stage in stages(&graph) {
            let Some(validator) = stage["output"]["validator_tool"]["tool"].as_str() else {
                continue;
            };
            checked += 1;
            let tools = stage["tools"].as_array().into_iter().flatten();
            assert!(
                tools
                    .filter_map(Value::as_str)
                    .any(|tool| tool == validator),
                "{}: stage {} is checked by {validator} but not given it",
                path.display(),
                stage["name"]
            );
        }
    }
    assert!(checked > 0, "some built-in stage has a validator");
}
