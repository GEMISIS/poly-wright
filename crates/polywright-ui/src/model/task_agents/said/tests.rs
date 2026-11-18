//! Where an answer's prose and fields are cut, worked out once.

use polywright_core::report::answer::read;

use super::*;

fn text(text: &str) -> Shown {
    Shown::Text(text.to_string())
}

fn field(label: &str, value: Shown) -> Field {
    Field {
        label: label.to_string(),
        value,
    }
}

#[test]
fn text_is_shortened_by_characters() {
    assert_eq!(shorten("abcdef", 3), ("abc", true));
    assert_eq!(shorten("abc", 3), ("abc", false));
    assert_eq!(shorten("ééé", 2), ("éé", true));
}

#[test]
fn markdown_is_cut_at_a_line_past_half_way_or_else_at_a_word() {
    let owned = |text: &str, cut| (text.to_string(), cut);
    assert_eq!(
        cut_markdown("# A heading\nbody text", 14),
        owned("# A heading", true)
    );
    assert_eq!(cut_markdown("short", 40), owned("short", false));
    // A heading, then one long paragraph: the paragraph shows, cut at a
    // word, not just the heading.
    let paragraph = format!("# Notes\n\n{}", "word ".repeat(180));
    let (shown, cut) = cut_markdown(&paragraph, SHORT_ANSWER);
    assert!(cut && shown.starts_with("# Notes\n\nword word"), "{shown}");
    assert!(shown.ends_with("word…") && shown.chars().count() <= SHORT_ANSWER + 1);
    let leading = format!("\n{}", "long ".repeat(200));
    let (shown, cut) = cut_markdown(&leading, SHORT_ANSWER);
    assert!(cut && shown.ends_with("long…"), "{shown}");
}

#[test]
fn a_field_is_cut_at_a_word_and_a_flat_object_reads_as_a_line() {
    assert_eq!(
        cut_words("one two three", 9),
        ("one two…".to_string(), true)
    );
    assert_eq!(cut_words("abcdefgh", 4), ("abcd…".to_string(), true));
    assert_eq!(cut_words("short", 9), ("short".to_string(), false));
    let flat = [field("Line", text("12")), field("Found", text("2.3.9"))];
    assert_eq!(one_line(&flat).as_deref(), Some("Line: 12 · Found: 2.3.9"));
    let deep = [field("By", Shown::List(vec![text("date")]))];
    assert_eq!(one_line(&deep), None);
}

#[test]
fn prose_is_worked_out_whole_and_short_once() {
    let short = prose(&read("Built it.").answer).unwrap();
    assert_eq!(short.short, None);
    assert_eq!(short.shown(false), "Built it.");
    let long = "word ".repeat(200);
    let cut = prose(&read(&long).answer).unwrap();
    assert!(cut.shown(false).ends_with('…'));
    assert_eq!(cut.shown(true), &long);
    let code = polywright_core::report::CodeReport::example();
    let code = prose(&read(&code).answer).unwrap();
    assert!(code.whole.starts_with("<one sentence"));
    assert!(code.whole.contains("- `<a file, relative to the project>`"));
    assert_eq!(prose(&read("{\"a\": 1}").answer), None);
    assert_eq!(fields(&read("Built it.").answer), None);
}

#[test]
fn fields_are_worked_out_flat_and_cut_once() {
    let long = "word ".repeat(60);
    let answer =
        format!(r#"{{"notes": "{long}", "rows": [{{"line": 1}}, {{"by": ["date"]}}, "plain"]}}"#);
    let cut = fields(&read(&answer).answer).unwrap();
    let rows = Shown::List(vec![
        text("Line: 1"),
        Shown::Fields(vec![field("By", Shown::List(vec![text("date")]))]),
        text("plain"),
    ]);
    assert_eq!(
        cut.whole,
        Shown::Fields(vec![
            field("Notes", text(long.trim())),
            field("Rows", rows.clone())
        ])
    );
    let Some(Shown::Fields(short)) = &cut.short else {
        panic!("cut");
    };
    assert!(matches!(&short[0].value, Shown::Text(notes) if notes.ends_with('…')));
    assert_eq!(short[1].value, rows);
}
