use panel_spec::slice::Region;
use panel_spec::{ErrorCode, Where};

use super::*;

#[test]
fn an_agent_button_asks_with_everything_it_was_given() {
    let request = InvokeRequest {
        agent: "painter".to_owned(),
        prompt: "Bluer".to_owned(),
        items: vec!["art/a".to_owned()],
        region: Some(Region::Rect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }),
        halo: Some(0.2),
    };
    let asked = ask(request);
    assert_eq!(asked.agent, "painter");
    assert_eq!(asked.items, ["art/a"]);
    assert!(asked.region.is_some());
    assert_eq!(asked.halo, Some(0.2));
}

#[test]
fn a_problem_details_its_suggestions_place_and_code() {
    let error = PanelError::new(ErrorCode::UnknownPack, "no ctl.x")
        .suggest(["ctl.select"])
        .at(Where::new().panel("p").component("main"));
    let said = details(&error).unwrap();
    assert!(said.starts_with("Try: ctl.select\nAt "), "{said}");
    assert!(said.ends_with("Code: UnknownPack"), "{said}");
    let bare = PanelError::new(ErrorCode::ParseError, "bad");
    assert_eq!(details(&bare).unwrap(), "Code: ParseError");
}
