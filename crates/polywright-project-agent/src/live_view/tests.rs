use std::path::Path;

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
    let plain = args(false);
    assert_eq!(give(&plain, None), None);
    let live = args(true);
    assert_eq!(
        give(&live, None),
        Some((LIVE_VIEW_PROTOCOL.to_string(), protocol(None)))
    );
    assert_eq!(live.task, "Add the client.", "the task itself is unchanged");
}
