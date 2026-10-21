use std::path::Path;

use serde_json::json;

use super::*;

fn args(live_view: bool) -> DispatchArgs {
    DispatchArgs {
        specialist: "coder".to_string(),
        title: "Add a live view".to_string(),
        task: "Add the client.".to_string(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        live_view,
        items: Vec::new(),
        target: None,
        new_panels: Vec::new(),
    }
}

fn definition(graph: serde_json::Value) -> SpecialistDefinition {
    SpecialistDefinition {
        id: "coder".to_string(),
        name: "Coder".to_string(),
        description: "Changes code".to_string(),
        read_only: false,
        graph,
    }
}

#[test]
fn the_protocol_says_how_to_run_its_check() {
    let named = protocol(Some(Path::new("/Apps/PolyWright/polywright")));
    assert!(named.starts_with(
        "Check the client with `\"/Apps/PolyWright/polywright\" surface-test -- <the app's run command>`"
    ));
    assert!(named.ends_with(pipeui_surface::PROTOCOL));
    let bare = protocol(None);
    assert_eq!(
        bare,
        format!(
            "Check the client with `polywright surface-test -- <the app's run command>`.\n\n{}",
            pipeui_surface::PROTOCOL
        )
    );
}

#[test]
fn only_a_live_view_task_gets_the_protocol() {
    let coder = definition(json!({"inputs": [{"name": "task"}, {"name": LIVE_VIEW_PROTOCOL}]}));
    let mut plain = args(false);
    assert_eq!(give(&mut plain, &coder, None), None);
    assert_eq!(plain, args(false));

    let mut live = args(true);
    assert_eq!(
        give(&mut live, &coder, None),
        Some((LIVE_VIEW_PROTOCOL.to_string(), protocol(None)))
    );
    assert_eq!(live, args(true), "the task itself is unchanged");
}

#[test]
fn a_graph_without_the_input_gets_it_in_its_task() {
    for graph in [json!({"inputs": [{"name": "task"}]}), json!({})] {
        let mut live = args(true);
        assert_eq!(give(&mut live, &definition(graph), None), None);
        assert_eq!(
            live.task,
            format!(
                "Add the client.\n\n# The live view protocol\n\n{}",
                protocol(None)
            )
        );
    }
}
