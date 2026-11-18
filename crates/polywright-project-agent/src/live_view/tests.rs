use std::path::Path;

use super::*;

fn args(live_view: bool) -> DispatchArgs {
    DispatchArgs {
        copy: Vec::new(),
        repairing: None,
        specialist: "coder".to_string(),
        title: "Add a live view".to_string(),
        task: "Add the client.".to_string(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        live_view,
        items: Vec::new(),
        target: None,
        new_panels: Vec::new(),
        focus: None,
        ambiguous: false,
        animation: None,
        slot: None,
        count: None,
        missing: false,
        file: None,
        inputs: Default::default(),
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

#[test]
fn a_coder_that_cannot_run_yet_is_a_warning_and_nothing_starts() {
    use crate::tests::support::Rig;
    use polywright_core::creation::CreationRecord;

    let unit = Rig::new(Vec::new()).without_state().unit();
    let agent = polywright_core::ConversationId("c".to_string());
    // Nothing asked for: nothing happens.
    unit.service.start_live_view(&agent);
    assert!(unit.events().is_empty());
    let record = CreationRecord {
        live_view: Some("the app".to_string()),
        ..CreationRecord::default()
    };
    unit.service.begin_record(record);
    unit.service.start_live_view(&agent);
    let notices: Vec<String> = unit
        .events()
        .into_iter()
        .filter_map(|event| match event {
            polywright_core::Event::Notice { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].starts_with("The live view's client couldn't be started: "));
    assert!(unit.rig.backend.started().is_empty());
}
