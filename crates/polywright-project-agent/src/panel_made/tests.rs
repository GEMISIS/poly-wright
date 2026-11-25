//! A panel's card says what the panel shows, in words.

use panel_spec::arrange::Arrangement;
use serde_json::json;

use super::*;

#[test]
fn an_arrangement_is_outlined_area_by_area() {
    let board: Arrangement = serde_json::from_value(json!({
        "id": "board",
        "title": "Storyboard",
        "layout": "rows",
        "areas": [
            {"list": "beat", "as": "table", "show": ["name", "act"]},
            {"item": "beat"},
            {"layout": "tabs", "areas": [
                {"list": "frame", "of": "beat"},
                {"item": "frame", "as": "card", "show": ["image"]},
                {"areas": ["live", "history"]}
            ]},
            {"action": "frame-artist"},
            {"web": "web/report.html"}
        ]
    }))
    .unwrap();
    assert_eq!(
        outline(&board),
        [
            "In rows:",
            "  The beat items as a table: name, act",
            "  The picked beat",
            "  In tabs:",
            "    The frame items of the picked beat",
            "    The picked frame as a card: image",
            "    In columns:",
            "      The running project",
            "      What changed, newest first",
            "  A button for frame-artist",
            "  The page web/report.html",
        ]
    );
}
