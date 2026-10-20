//! Finding in a file: the matches, what the bar says, and moving between
//! them. The bar itself is driven in `app::tests::editor`.

use super::*;

#[test]
fn matches_ignore_ascii_case_and_stay_on_the_original_text() {
    let text = "Plan plan PLAN plán";
    assert_eq!(matches(text, "plan"), [0..4, 5..9, 10..14]);
    assert_eq!(matches(text, "plán"), [Range { start: 15, end: 20 }]);
    assert!(matches(text, "").is_empty());
    assert!(matches(text, "nope").is_empty());
    let many = "a".repeat(MAX_MATCHES + 5);
    assert_eq!(matches(&many, "a").len(), MAX_MATCHES);
}

#[test]
fn the_bar_counts_from_one_and_says_when_nothing_matches() {
    assert_eq!(count_text(0, 0), NO_RESULTS);
    assert_eq!(count_text(1, 7), "2 of 7");
    assert_eq!(
        count_text(9, 3),
        "3 of 3",
        "a match past the end shows the last"
    );
}

#[test]
fn moving_wraps_around_both_ways() {
    assert_eq!(step(0, 0, false), 0);
    assert_eq!(step(0, 3, false), 1);
    assert_eq!(step(2, 3, false), 0);
    assert_eq!(step(0, 3, true), 2);
    assert_eq!(step(2, 3, true), 1);
}

#[test]
fn a_byte_is_found_by_its_character() {
    assert_eq!(char_index("café plan", 6), 5);
    assert_eq!(char_index("abc", 2), 2);
    assert_eq!(char_index("abc", 99), 3);
}

#[test]
fn opening_keeps_the_query_unless_a_line_s_text_was_selected() {
    let mut editor = EditorUi::default();
    open(&mut editor, None);
    let find = editor.find.clone().unwrap();
    assert_eq!(find.query, "");
    assert!(find.focus);
    editor.find.as_mut().unwrap().query = "plan".to_owned();
    editor.find.as_mut().unwrap().current = 2;
    open(&mut editor, None);
    assert_eq!(editor.find.as_ref().unwrap().query, "plan");
    open(&mut editor, Some("draft".to_owned()));
    let find = editor.find.as_ref().unwrap();
    assert_eq!((find.query.as_str(), find.current), ("draft", 0));
    assert_eq!(take_reveal(&mut editor), None);
    editor.find.as_mut().unwrap().reveal = Some(4);
    assert_eq!(take_reveal(&mut editor), Some(4));
    assert_eq!(take_reveal(&mut editor), None);
    assert_eq!(take_reveal(&mut EditorUi::default()), None);
}
