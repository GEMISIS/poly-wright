use serde_json::json;

use super::*;
use crate::conversation::shown_summary;
use crate::report::Verdict;

/// Text, as [`Shown::Text`].
fn text(text: &str) -> Shown {
    Shown::Text(text.to_string())
}

/// A checked report that failed, as a project agent hands it in.
const CHECKED: &str = r##"{"verdict":"fail","findings":[{"part":"notes.md","problem":"It stops mid-line.","fix":"Finish the last line."}],"report":"# Review\n\n## Outcome\nOne problem.","beyond_focus":[]}"##;

/// The labels of `shown`'s top-level fields.
fn labels(shown: &Shown) -> Vec<&str> {
    match shown {
        Shown::Fields(fields) => fields.iter().map(|field| field.label.as_str()).collect(),
        _ => Vec::new(),
    }
}

/// Whether `answer` reads as a checked report.
fn is_report(answer: &str) -> bool {
    matches!(read(answer).answer, Answer::Report(TaskReport::Checked(_)))
}

/// Whether `answer` reads as text, exactly as written.
fn is_text(answer: &str) -> bool {
    read(answer)
        == Read {
            lead: None,
            answer: Answer::Text(answer.to_string()),
        }
}

#[test]
fn a_checked_report_reads_as_a_report() {
    // Issue #265: a finished agent's page printed this as raw JSON.
    let read = read(CHECKED);
    assert_eq!(read.lead, None);
    let Answer::Report(TaskReport::Checked(report)) = read.answer else {
        panic!("a checked report");
    };
    assert_eq!(report.verdict, Verdict::Fail);
    assert_eq!(report.findings[0].part, "notes.md");
    assert_eq!(report.verdict.said(), "Its own check failed");
    assert_eq!(Verdict::Pass.said(), "Its own check passed");
}

#[test]
fn a_pretty_printed_report_cut_short_is_unread() {
    let pretty = serde_json::to_string_pretty(&serde_json::from_str::<Value>(CHECKED).unwrap());
    let pretty = pretty.unwrap();
    let cut = pretty.get(..pretty.len() / 2).unwrap();
    assert!(cut.starts_with("{\n"), "{cut}");
    assert_eq!(read(cut).answer, Answer::Unread);
}

#[test]
fn a_compact_report_cut_short_is_unread() {
    let cut = CHECKED.get(..40).unwrap();
    assert_eq!(read(cut).answer, Answer::Unread);
    // Broken on its syntax after a key: still plainly JSON.
    assert_eq!(read(r#"{"verdict": pass}"#).answer, Answer::Unread);
}

#[test]
fn a_report_then_a_stray_brace_is_a_report_and_the_chat_agrees() {
    let stray = format!("{CHECKED}}}");
    assert!(is_report(&stray));
    assert_eq!(shown_summary(&stray).0, "Its own check failed.");
}

#[test]
fn a_report_then_a_note_on_a_later_line_is_a_report_in_both() {
    let noted = format!("{CHECKED}\nDone.");
    assert!(is_report(&noted));
    assert_eq!(shown_summary(&noted).0, "Its own check failed.");
}

#[test]
fn a_list_then_words_on_the_same_line_is_text() {
    assert!(is_text("[1] See the notes."));
    // A list never takes a note, even on a later line.
    assert!(is_text("[1, 2]\nThose two."));
}

#[test]
fn task_boxes_are_text() {
    assert!(is_text("[ ] a\n[ ] b"));
    assert!(is_text("[x] done"));
}

#[test]
fn a_wiki_link_is_text() {
    assert!(is_text("[[wiki]] page"));
    assert!(is_text("[notes.md](notes.md) is tidied."));
}

#[test]
fn a_quoted_list_then_words_is_text() {
    assert!(is_text(r#"["a", b] words"#));
}

#[test]
fn a_pretty_printed_list_cut_before_its_end_is_unread() {
    assert_eq!(
        read("[\n  {\"a\": 1},\n  {\"b\": 2}").answer,
        Answer::Unread
    );
    assert_eq!(read("Here:\n[\n1,\n2").answer, Answer::Unread);
}

#[test]
fn two_objects_on_two_lines_read_as_the_first_with_no_lead() {
    let read = read("{\"a\": 1}\n{\"b\": 2}");
    assert_eq!(read.lead, None);
    assert_eq!(
        labels(&match read.answer {
            Answer::Fields(shown) => shown,
            other => panic!("{other:?}"),
        }),
        ["A"]
    );
}

#[test]
fn a_lead_in_then_fenced_json_is_a_lead_and_fields() {
    let found = read("Here is what I found:\n\n```json\n{\"found\": 3}\n```\n");
    assert_eq!(found.lead.as_deref(), Some("Here is what I found:"));
    assert_eq!(
        found.answer,
        Answer::Fields(Shown::Fields(vec![Field {
            label: "Found".to_string(),
            value: text("3"),
        }]))
    );
    // A bare fence, and a lead-in then bare JSON.
    assert!(is_report(&format!("```\n{CHECKED}\n```")));
    let led = read(&format!("My report:\n{CHECKED}"));
    assert_eq!(led.lead.as_deref(), Some("My report:"));
    // A fence that never opens a line after it is text.
    assert!(is_text("Done.\n```"));
}

#[test]
fn an_empty_object_or_list_is_text() {
    assert!(is_text("{}"));
    assert!(is_text("[]"));
    assert!(is_text("{"));
}

#[test]
fn prose_with_json_in_the_middle_is_text() {
    assert!(is_text("Use this:\n{\"a\": 1} then\nrun it again."));
    assert!(is_text(" Built **it**. "));
}

#[test]
fn a_long_list_cut_short_is_read_with_one_parse() {
    let items: Vec<String> = (0..2_000)
        .map(|at| format!("  {{\"line\": {at}}},"))
        .collect();
    let cut = format!("[\n{}", items.join("\n"));
    let mut tried = Vec::new();
    let found = find_tracing(&cut, &mut |at| tried.push(at));
    assert_eq!(found, Found::Broken);
    assert_eq!(tried, [0], "its indented lines are never tried");
    // Unindented lines that are not JSON are each tried once, in order.
    let mut tried = Vec::new();
    find_tracing("[a] one\n[b] two\nthree", &mut |at| tried.push(at));
    assert_eq!(tried, [0, 8]);
}

#[test]
fn a_coder_s_report_reads_as_a_report() {
    let answer = crate::report::CodeReport::example();
    assert!(matches!(
        read(&answer).answer,
        Answer::Report(TaskReport::Code(_))
    ));
    let value: Value = serde_json::from_str(&answer).unwrap();
    assert!(matches!(report(&value), Some(TaskReport::Code(_))));
    assert_eq!(report(&json!({"a": 1})), None);
}

#[test]
fn other_json_reads_as_labelled_fields_in_the_order_written() {
    let answer = r#"{"steps": ["Read", {"name": "Sort", "line": 3}], "notes": " ", "files": [],
        "issue_URL": "https://x/1", "done": true, "open": false, "owner": null, "extra": {}}"#;
    let Answer::Fields(shown) = read(answer).answer else {
        panic!("fields");
    };
    assert_eq!(
        labels(&shown),
        [
            "Steps",
            "Notes",
            "Files",
            "Issue URL",
            "Done",
            "Open",
            "Owner",
            "Extra"
        ]
    );
    let Shown::Fields(fields) = &shown else {
        panic!("fields");
    };
    let values: Vec<&Shown> = fields.iter().map(|field| &field.value).collect();
    // A nested object's fields: what it is about first, then key order.
    let steps = Shown::List(vec![
        text("Read"),
        Shown::Fields(vec![
            Field {
                label: "Name".to_string(),
                value: text("Sort"),
            },
            Field {
                label: "Line".to_string(),
                value: text("3"),
            },
        ]),
    ]);
    let rest = [
        NOTHING,
        NOTHING,
        "https://x/1",
        "Yes",
        "No",
        NOTHING,
        NOTHING,
    ]
    .map(text);
    assert_eq!(values[0], &steps);
    assert_eq!(values[1..].to_vec(), rest.iter().collect::<Vec<_>>());
    assert_eq!(
        read("[1, 2]").answer,
        Answer::Fields(Shown::List(vec![text("1"), text("2")]))
    );
}

#[test]
fn keys_read_as_plain_words() {
    assert_eq!(label("beyond_focus"), "Beyond focus");
    assert_eq!(label("beyondFocus"), "Beyond focus");
    assert_eq!(label("issue_URL"), "Issue URL");
    assert_eq!(label("ID"), "ID");
    assert_eq!(label("x"), "X");
    assert_eq!(label("a--b. c"), "A b c");
    assert_eq!(label("__"), "");
}
