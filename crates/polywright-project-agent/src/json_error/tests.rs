use serde_json::Value;

use super::*;

/// What [`explain`] says of `text`, which is not JSON.
fn said(text: &str) -> String {
    let error = serde_json::from_str::<Value>(text).unwrap_err();
    explain(text, &error)
}

#[test]
fn an_extra_closing_brace_at_the_end_is_named_and_pointed_at() {
    let long = "x".repeat(100);
    let text = format!(r#"{{"ui": {{"kind": "text", "text": "{long}"}}}}}}"#);
    let column = text.len();
    let words = said(&text);
    let lines: Vec<&str> = words.lines().collect();
    assert_eq!(
        lines[0],
        format!("line 1, column {column}: trailing characters")
    );
    // The excerpt is cut to the spot, and the caret sits under the brace.
    assert!(lines[1].starts_with("    …x"), "{words}");
    assert!(lines[1].ends_with("\"}}}"), "{words}");
    let caret = lines[2].find('^').unwrap();
    assert_eq!(lines[1].chars().nth(caret), Some('}'), "{words}");
    assert_eq!(caret, lines[1].chars().count() - 1, "{words}");
    assert_eq!(
        lines[3],
        "There is an extra closing `}` at the end: the JSON was already closed before it. \
         Remove it."
    );
    let two = said(r#"{"a": [1]}]}"#);
    assert!(
        two.contains("There are 2 extra closing brackets (`]}`) at the end"),
        "{two}"
    );
    let other = said(r#"{"a": 1} {"b": 2}"#);
    assert!(
        other.contains("Something follows the end of the JSON"),
        "{other}"
    );
}

#[test]
fn the_usual_slips_are_told_in_plain_english() {
    for (text, cause) in [
        (
            r#"{"a": 1 "b": 2}"#,
            "A comma is missing between two members",
        ),
        ("[1 2]", "A comma is missing between two items"),
        (r#"{"a": 1,}"#, "There is a trailing comma"),
        ("[1,]", "There is a trailing comma"),
        (r#"{"a": "open"#, "A string is never closed"),
        ("{\"a\": \"one\ntwo\"}", "A string holds a raw line break"),
        (r#"{"a": 1"#, "a closing `}` is missing"),
        ("[1", "a closing `]` is missing"),
        (r#"{"a":"#, "it is cut short"),
        ("{a: 1}", "must be a string in double quotes"),
        (r#"{"a" 1}"#, "A `:` is missing"),
        (r#"{"a": "\q"}"#, "no valid escape"),
        ("{\"a\": 'b'}", "A value is missing here"),
    ] {
        let words = said(text);
        assert!(words.contains(cause), "{text}: {words}");
    }
    // A slip with no plain cause still says where.
    let error = serde_json::from_str::<Vec<u8>>("[300]").unwrap_err();
    let words = explain("[300]", &error);
    assert_eq!(words.lines().count(), 3, "{words}");
}

#[test]
fn an_excerpt_finds_its_line_and_keeps_to_it() {
    let text = "{\n\t\"a\": 1,\r\n  \"b\" 2\n}";
    let words = said(text);
    assert!(
        words.starts_with("line 3, column 7: expected `:`"),
        "{words}"
    );
    assert!(words.contains("\n      \"b\" 2\n          ^"), "{words}");
    // A tab is shown as a space, so the caret stays in line.
    assert_eq!(
        excerpt(text, 2, 2),
        Some((" \"a\": 1,".to_string(), " ".to_string()))
    );
    // A column inside a character, or past the end, falls back to it.
    assert_eq!(excerpt("é", 1, 2), Some(("é".to_string(), String::new())));
    assert_eq!(
        excerpt("ab", 1, 9),
        Some(("ab".to_string(), "  ".to_string()))
    );
    // Long on both sides: cut on both.
    let long = format!("{}|{}", "a".repeat(50), "b".repeat(50));
    let (shown, caret) = excerpt(&long, 1, 51).unwrap();
    assert_eq!(shown.chars().count(), 2 * AROUND + 2);
    assert!(shown.starts_with('…') && shown.ends_with('…'));
    assert_eq!(shown.chars().nth(caret.len()), Some('|'));
    assert_eq!(excerpt("a", 0, 1), None);
    assert_eq!(excerpt("a", 2, 1), None);
    assert_eq!(rest_from("é}", 1, 2), "é}");
}

#[test]
fn a_parse_says_what_it_parsed_or_why_not() {
    assert_eq!(parse::<Value>("[1]"), Ok(serde_json::json!([1])));
    let error = parse::<Value>("[1]]").unwrap_err();
    assert!(error.contains("extra closing `]`"), "{error}");
}
