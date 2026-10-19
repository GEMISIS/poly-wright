//! Tests for the filed issue's body, its gist and the conversation check.

use std::path::PathBuf;

use super::*;

fn draft(description: &str) -> BugDraft {
    BugDraft {
        title: "It crashed".to_string(),
        description: description.to_string(),
        include_conversation: false,
        runs: Vec::new(),
    }
}

fn bundle(summary: &str) -> BundleResult {
    BundleResult {
        path: PathBuf::from("/Users/someone/Downloads/polywright-report.zip"),
        summary_markdown: summary.to_string(),
        included: Vec::new(),
        excluded: Vec::new(),
    }
}

fn file(name: &str, text: &str) -> BundleFile {
    BundleFile {
        name: name.to_string(),
        text: text.to_string(),
    }
}

#[test]
fn conversations_are_told_apart_by_folder_or_id() {
    for name in [
        "conversations/conv_1.md",
        "Conversations/notes.txt",
        "/conversations/x",
        "chat\\conv_0192.jsonl",
        "conv_7.md",
    ] {
        assert!(is_conversation_file(name), "{name}");
    }
    for name in [
        "",
        "logs/polywright.log",
        "leviath/run_1/conversation.json",
        "system-info.md",
        "convert.txt",
    ] {
        assert!(!is_conversation_file(name), "{name}");
    }
}

#[test]
fn only_an_issue_on_polywright_s_repository_is_one() {
    assert!(is_issue_url(&format!("{ISSUE_PREFIX}42")));
    for url in [
        ISSUE_PREFIX.to_string(),
        format!("{ISSUE_PREFIX}42/edit"),
        "https://github.com/someone/else/issues/42".to_string(),
        "https://gist.github.com/abc".to_string(),
    ] {
        assert!(!is_issue_url(&url), "{url}");
    }
    assert_eq!(REPO_OWNER, "GEMISIS");
    assert!(ISSUE_PREFIX.contains(REPO_NAME));
}

#[test]
fn the_closing_line_links_the_gist_or_never_names_the_zip_s_path() {
    assert_eq!(
        closing_line(Some("https://gist.github.com/x/1")),
        "The report's text files, redacted, are in a secret gist: https://gist.github.com/x/1"
    );
    assert_eq!(closing_line(None), LOCAL_LINE);
    assert!(!LOCAL_LINE.contains('/'));
}

#[test]
fn a_body_holds_the_description_the_summary_and_collapsed_excerpts() {
    let body = issue_body(
        &draft("It crashed on launch."),
        &bundle("## System info\nmacos aarch64"),
        &[
            file("logs/polywright.log", "line 1\nline 2\n"),
            file("a<b>&c.txt", "has ``` a fence"),
        ],
    );
    assert_eq!(
        body,
        "It crashed on launch.\n\n## System info\nmacos aarch64\n\n\
         <details><summary>logs/polywright.log</summary>\n\n```text\nline 1\nline 2\n```\n\n\
         </details>\n\n\
         <details><summary>a&lt;b&gt;&amp;c.txt</summary>\n\n````text\nhas ``` a fence\n````\n\n\
         </details>"
    );
}

#[test]
fn a_summary_that_holds_the_description_is_not_repeated() {
    let body = issue_body(&draft("It crashed."), &bundle("It crashed.\n\nmacos"), &[]);
    assert_eq!(body, "It crashed.\n\nmacos");
    assert_eq!(issue_body(&draft("  "), &bundle(""), &[]), "");
    assert_eq!(
        issue_body(&draft("Only words"), &bundle(""), &[]),
        "Only words"
    );
}

#[test]
fn a_long_file_shows_its_end() {
    let text = format!("{}END", "x".repeat(MAX_EXCERPT * 2));
    let body = issue_body(&draft("d"), &bundle(""), &[file("big.log", &text)]);
    assert!(body.contains(EXCERPT_CUT), "{body}");
    assert!(body.contains("END\n```"), "{body}");
    assert!(body.chars().count() < MAX_EXCERPT + 200);
}

#[test]
fn files_past_the_body_s_limit_are_named_instead() {
    let files: Vec<BundleFile> = (0..20)
        .map(|n| file(&format!("logs/{n}.log"), &"y".repeat(MAX_EXCERPT)))
        .collect();
    let body = issue_body(&draft("d"), &bundle(""), &files);
    assert!(
        body.chars().count() + 200 <= MAX_ISSUE_BODY,
        "{}",
        body.len()
    );
    assert!(body.contains("<summary>logs/0.log</summary>"));
    assert!(body.contains("Also in the report, not excerpted here: "));
    assert!(body.ends_with("logs/19.log."), "{body}");
}

#[test]
fn a_description_past_the_limit_is_cut_and_says_so() {
    let body = issue_body(&draft(&"é".repeat(MAX_ISSUE_BODY * 2)), &bundle(""), &[]);
    assert!(body.ends_with("…(cut short)"), "{}", body.len());
    assert!(body.chars().count() <= MAX_ISSUE_BODY);
}

#[test]
fn a_gist_keeps_every_file_until_it_is_full() {
    let small = vec![file("a.txt", "a"), file("b.txt", "b")];
    assert_eq!(gist_files(&small), small);

    let files = vec![
        file("first.log", &"1".repeat(MAX_GIST - 100)),
        file("second.log", &format!("{}2", "z".repeat(500))),
        file("third.log", "never"),
    ];
    let kept = gist_files(&files);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0], files[0]);
    assert!(kept[1].text.starts_with(EXCERPT_CUT));
    assert!(kept[1].text.ends_with('2'));
    let total: usize = kept.iter().map(|f| f.text.chars().count()).sum();
    assert_eq!(total, MAX_GIST);
}
