use super::*;

fn text(s: &str) -> Span {
    Span::Text(s.to_string())
}

fn code(s: &str) -> Span {
    Span::Code(s.to_string())
}

fn strong(s: &str) -> Span {
    Span::Strong(s.to_string())
}

#[test]
fn plain_lines_join_into_one_paragraph_and_blank_lines_split_them() {
    assert_eq!(
        parse("first line\n  second line\n\nnext"),
        [
            Block::Paragraph(vec![text("first line second line")]),
            Block::Paragraph(vec![text("next")]),
        ]
    );
    assert_eq!(parse(""), []);
    assert_eq!(parse("\n\n"), []);
}

#[test]
fn headings_bullets_and_numbers_are_blocks_of_their_own() {
    assert_eq!(
        parse("# Plan\nintro\n- one\n* two\n+ three\n12. twelve\n###### deep"),
        [
            Block::Heading(1, vec![text("Plan")]),
            Block::Paragraph(vec![text("intro")]),
            Block::Bullet(vec![text("one")]),
            Block::Bullet(vec![text("two")]),
            Block::Bullet(vec![text("three")]),
            Block::Numbered("12.".to_string(), vec![text("twelve")]),
            Block::Heading(6, vec![text("deep")]),
        ]
    );
}

#[test]
fn near_misses_stay_paragraph_text() {
    assert_eq!(
        parse("#tag\n####### seven\n-dash\nEnd. Of sentence\n. dot"),
        [Block::Paragraph(vec![text(
            "#tag ####### seven -dash End. Of sentence . dot"
        )])]
    );
}

#[test]
fn fenced_code_is_kept_verbatim() {
    assert_eq!(
        parse("before\n```rust\n  let x = 1;\n\n- not a bullet\n```\nafter"),
        [
            Block::Paragraph(vec![text("before")]),
            Block::Code("  let x = 1;\n\n- not a bullet".to_string()),
            Block::Paragraph(vec![text("after")]),
        ]
    );
}

#[test]
fn an_unclosed_fence_still_shows_its_code() {
    assert_eq!(parse("```\nhalf"), [Block::Code("half".to_string())]);
}

#[test]
fn inline_code_and_bold_are_runs() {
    assert_eq!(
        spans("run `npm test` **now** please"),
        [
            text("run "),
            code("npm test"),
            text(" "),
            strong("now"),
            text(" please"),
        ]
    );
    assert_eq!(spans("`a``b`"), [code("a"), code("b")]);
    assert_eq!(spans(""), []);
}

#[test]
fn unmatched_markers_are_kept_as_written() {
    assert_eq!(spans("a `b"), [text("a "), text("`b")]);
    assert_eq!(
        spans("a `b` c `d"),
        [text("a "), code("b"), text(" c "), text("`d")]
    );
    assert_eq!(spans("2 ** 3"), [text("2 "), text("** 3")]);
    assert_eq!(
        spans("**a** b **c"),
        [strong("a"), text(" b "), text("**c")]
    );
}

fn link(label: &str, url: &str) -> Span {
    Span::Link {
        text: label.to_string(),
        url: url.to_string(),
    }
}

#[test]
fn links_are_runs_with_their_url() {
    assert_eq!(
        spans("see [the docs](https://example.com/a) and [b](c) now"),
        [
            text("see "),
            link("the docs", "https://example.com/a"),
            text(" and "),
            link("b", "c"),
            text(" now"),
        ]
    );
    assert_eq!(spans("[x](y)"), [link("x", "y")]);
}

#[test]
fn near_miss_links_stay_text() {
    for written in [
        "[]()", "[a]()", "[](b)", "[a](b c)", "[a] (b)", "[a](b", "a [b",
    ] {
        assert_eq!(spans(written), [text(written)], "{written}");
    }
}
