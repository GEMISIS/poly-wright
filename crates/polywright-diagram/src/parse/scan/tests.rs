//! The cursor's pieces on their own: what a label decodes to, what an
//! error says it found, and where words end.

use super::*;

#[test]
fn labels_decode_breaks_entities_and_tags() {
    for (raw, decoded) in [
        ("plain", "plain"),
        (" a <br/> b ", "a\nb"),
        ("a<BR>b<br />c", "a\nb\nc"),
        ("<b>bold</b> and <em class=x>em</em>", "bold and em"),
        ("1 < 2 and 3 > 2", "1 < 2 and 3 > 2"),
        ("<1> <> <b", "<1> <> <b"),
        (
            "#quot;q&quot; &amp; &lt;&gt; it&#39;s&nbsp;#1 &copy;",
            "\"q\" & <> it's #1 &copy;",
        ),
        ("é <br/> ü", "é\nü"),
    ] {
        assert_eq!(decode(raw), decoded, "{raw:?}");
    }
}

#[test]
fn errors_say_what_is_at_the_cursor() {
    let mut line = Line::new("  a-very-long-identifier-indeed rest", 4);
    assert_eq!(line.found(), "`a-very-long-`");
    line.skip_space();
    assert_eq!(line.column(), 3);
    assert_eq!(line.number(), 4);
    assert_eq!(line.found(), "`a-very-long-`");
    assert_eq!(line.id(), "a-very-long-identifier-indeed");
    line.skip_space();
    assert_eq!(line.rest(), "rest");
    assert!(line.at_end() && line.at_statement_end());
    assert_eq!(line.found(), "the end of the line");
    let error = line.error("nothing here");
    assert_eq!((error.line, error.column), (4, 37));
}

#[test]
fn keywords_end_at_a_space_a_semicolon_or_the_line() {
    for (text, keyword) in [
        ("end", Some("end")),
        ("end;", Some("end")),
        ("class a b", Some("class")),
        ("classes", Some("classes")),
        ("a-->b", None),
        ("-->", None),
        ("", None),
    ] {
        assert_eq!(Line::new(text, 1).keyword().as_deref(), keyword, "{text:?}");
    }
}

#[test]
fn ids_keep_single_inner_dashes() {
    for (text, id) in [
        ("web-app-->x", "web-app"),
        ("a--b", "a"),
        ("-a", ""),
        ("a-", "a"),
        ("a_b9 c", "a_b9"),
    ] {
        assert_eq!(Line::new(text, 1).id(), id, "{text:?}");
    }
}

#[test]
fn quoted_strings_need_their_closing_quote() {
    let mut line = Line::new(r#""a (b)" rest"#, 1);
    assert_eq!(line.quoted().unwrap().as_deref(), Some("a (b)"));
    assert_eq!(line.quoted().unwrap(), None);
    let mut open = Line::new(r#"  "open"#, 2);
    open.skip_space();
    let error = open.quoted().unwrap_err();
    assert_eq!((error.line, error.column), (2, 3));
    assert!(error.message.contains("#quot;"), "{error}");
}

#[test]
fn an_empty_line_holds_no_arrow_and_no_shape() {
    let mut line = Line::new("", 1);
    assert_eq!(line.arrow().unwrap(), None);
    assert_eq!(line.shape("a").unwrap(), None);
}
