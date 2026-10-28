use super::*;

#[test]
fn images_are_runs_and_say_their_alt_text_in_tables() {
    assert_eq!(
        spans("see ![flow](a.png) and [docs](b)"),
        [
            Span::Text("see ".into()),
            Span::Image {
                alt: "flow".into(),
                url: "a.png".into()
            },
            Span::Text(" and ".into()),
            Span::Link {
                text: "docs".into(),
                url: "b".into()
            },
        ]
    );
    assert_eq!(
        parse("| ![x](y) |\n|---|"),
        [Block::Table {
            header: vec!["x".into()],
            rows: vec![]
        }]
    );
}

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

fn emphasis(s: &str) -> Span {
    Span::Emphasis(s.to_string())
}

#[test]
fn single_marks_are_italics_when_they_hug_their_words() {
    assert_eq!(
        spans("an *important* and _quiet_ note"),
        [
            text("an "),
            emphasis("important"),
            text(" and "),
            emphasis("quiet"),
            text(" note"),
        ]
    );
    assert_eq!(spans("*all of it*"), [emphasis("all of it")]);
    assert_eq!(
        spans("**bold** then *it* and [a *b*](https://x.io)"),
        [
            strong("bold"),
            text(" then "),
            emphasis("it"),
            text(" and "),
            link("a *b*", "https://x.io"),
        ]
    );
}

#[test]
fn marks_that_do_not_hug_a_word_stay_text() {
    for written in [
        "2 * 3 * 4",
        "snake_case_names stay",
        "a_b c_d",
        "* not closed",
        "*open only",
        "trailing *",
        "_",
        "a __ b",
        "x *y *",
    ] {
        assert_eq!(spans(written), [text(written)], "{written}");
    }
    assert_eq!(spans("é *ü* ö"), [text("é "), emphasis("ü"), text(" ö")]);
}

#[test]
fn quotes_join_their_lines_and_a_bare_mark_splits_them() {
    assert_eq!(
        parse("intro\n> first\n>second\n>\n> again\nafter"),
        [
            Block::Paragraph(vec![text("intro")]),
            Block::Quote(vec![text("first second")]),
            Block::Quote(vec![text("again")]),
            Block::Paragraph(vec![text("after")]),
        ]
    );
    assert_eq!(parse("> **said**"), [Block::Quote(vec![strong("said")])]);
}

#[test]
fn rules_are_three_or_more_of_one_mark() {
    assert_eq!(
        parse("a\n---\n***\n___\n--\n-*-"),
        [
            Block::Paragraph(vec![text("a")]),
            Block::Rule,
            Block::Rule,
            Block::Rule,
            Block::Paragraph(vec![text("-- -*-")]),
        ]
    );
}

#[test]
fn tables_need_a_header_and_a_separator() {
    assert_eq!(
        parse("| Part | **Owner** |\n|---|:---:|\n| `api` | Sam |\n| web |\n|a|b|c|\nafter"),
        [
            Block::Table {
                header: vec!["Part".to_string(), "Owner".to_string()],
                rows: vec![
                    vec!["api".to_string(), "Sam".to_string()],
                    vec!["web".to_string(), String::new()],
                    vec!["a".to_string(), "b".to_string()],
                ],
            },
            Block::Paragraph(vec![text("after")]),
        ]
    );
    assert_eq!(
        parse("| a | b\n| - | -"),
        [Block::Table {
            header: vec!["a".to_string(), "b".to_string()],
            rows: Vec::new(),
        }]
    );
    // No separator, a bad one, or none at all: the lines stay text.
    for written in [
        "| a |\n| b |",
        "| a |\n| x |",
        "| a |\n|  |",
        "| a |",
        "a | b\n---|---",
    ] {
        let blocks = parse(written);
        assert!(
            !blocks
                .iter()
                .any(|block| matches!(block, Block::Table { .. })),
            "{written}: {blocks:?}"
        );
    }
}

#[test]
fn a_mermaid_fence_is_a_diagram() {
    assert_eq!(
        parse(
            "```mermaid\nflowchart LR\n  a --> b\n```\n``` Mermaid \ngraph TD\n```\n```js\nx\n```"
        ),
        [
            Block::Diagram("flowchart LR\n  a --> b".to_string()),
            Block::Diagram("graph TD".to_string()),
            Block::Code("x".to_string()),
        ]
    );
    assert_eq!(
        parse("```mermaid\ngraph TD"),
        [Block::Diagram("graph TD".to_string())]
    );
}

#[test]
fn plain_text_drops_the_marks() {
    assert_eq!(
        plain(&spans("**a** `b` *c* [d](e) f")),
        "a b c d f".to_string()
    );
}

#[test]
fn many_openers_with_no_closer_read_in_linear_time() {
    // Each opener used to scan the rest of the line for its closer.
    let long = "*a ".repeat(40_000);
    let started = std::time::Instant::now();
    assert_eq!(spans(&long), [text(&long)]);
    assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
    // A closer far along is still found, and an underscore still needs
    // no letter after it.
    let far = format!("*{}*", "b ".repeat(1_000).trim_end());
    assert!(matches!(&spans(&far)[..], [Span::Emphasis(_)]));
    assert_eq!(spans("_x_y _z_"), [emphasis("x_y _z")]);
}
