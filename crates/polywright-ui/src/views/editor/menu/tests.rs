//! What a selection is: its text, its lines and the context a message
//! carries. The menus themselves are driven in `app::tests::editor`.

use super::*;

fn range(from: usize, to: usize) -> CCursorRange {
    CCursorRange::two(CCursor::new(from), CCursor::new(to))
}

const TEXT: &str = "fn a() {\n    let é = 1;\n}\n";

#[test]
fn a_selection_is_its_characters_whichever_way_it_was_made() {
    assert_eq!(
        selected_text(TEXT, range(13, 19)).as_deref(),
        Some("let é ")
    );
    assert_eq!(
        selected_text(TEXT, range(19, 13)).as_deref(),
        Some("let é ")
    );
    assert_eq!(selected_text(TEXT, range(4, 4)), None);
    assert_eq!(selected_text(TEXT, range(0, 99)).as_deref(), Some(TEXT));
}

#[test]
fn a_selection_names_its_lines() {
    let lines = selection("src/a.rs", TEXT, range(0, 26)).unwrap();
    assert_eq!(lines.path, "src/a.rs");
    assert_eq!(lines.lines, Some((1, 3)));
    assert_eq!(lines.selection, "fn a() {\n    let é = 1;\n}\n");
    let one = selection("src/a.rs", TEXT, range(13, 16)).unwrap();
    assert_eq!(one.lines, Some((2, 2)));
    assert_eq!(one.selection, "let");
    let trailing = selection("src/a.rs", TEXT, range(9, 24)).unwrap();
    assert_eq!(
        trailing.lines,
        Some((2, 2)),
        "a selection ending on a line break stays on its line"
    );
    assert_eq!(selection("src/a.rs", TEXT, range(3, 3)), None);
}
