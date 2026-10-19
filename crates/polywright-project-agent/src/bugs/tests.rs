//! Tests for the pure parts of bug reports: the draft's description, the
//! report's zip, and what the bug filer is given.

use std::io::Write;

use polywright_core::diagnostics::{GIST_URL, REDACTED};
use serde_json::json;
use zip::write::SimpleFileOptions;

use super::*;

fn args() -> ReportBugArgs {
    ReportBugArgs {
        title: "Crash".to_string(),
        description: "  It quit.  ".to_string(),
        steps: Vec::new(),
        expected: None,
        actual: None,
        include_conversation: false,
        runs: Vec::new(),
    }
}

#[test]
fn a_description_gathers_the_steps_and_what_was_expected() {
    assert_eq!(bug_description(&args()), "It quit.");
    let full = ReportBugArgs {
        steps: vec!["Open a project".into(), "  ".into(), " Press Run ".into()],
        expected: Some("It runs".into()),
        actual: Some("  ".into()),
        ..args()
    };
    assert_eq!(
        bug_description(&full),
        "It quit.\n\n### Steps to reproduce\n1. Open a project\n2. Press Run\n\n### Expected\nIt runs"
    );
    let actual = ReportBugArgs {
        actual: Some("It quit with code 101".into()),
        ..args()
    };
    assert_eq!(
        bug_description(&actual),
        "It quit.\n\n### What happened\nIt quit with code 101"
    );
}

/// A zip at `path` holding `entries`; a name ending in `/` is a folder.
pub(crate) fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, bytes) in entries {
        if name.ends_with('/') {
            zip.add_directory(*name, SimpleFileOptions::default())
                .unwrap();
        } else {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
    }
    zip.finish().unwrap();
}

#[test]
fn a_report_s_text_files_are_read_and_redacted_again() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("report.zip");
    let big = vec![b'a'; usize::try_from(MAX_ENTRY).unwrap() + 1];
    let home = std::env::home_dir().unwrap();
    let log = format!(
        "token sk-abcdefghijklmnopqrstuvwxyz0123 in {}/projects\n",
        home.display()
    );
    write_zip(
        &path,
        &[
            ("README.md", b"# Report\n"),
            ("logs/", b""),
            ("logs/polywright.log", log.as_bytes()),
            ("picture.png", &[0x89, 0x50, 0xff, 0xfe]),
            ("nul.txt", b"a\0b"),
            ("huge.log", &big),
        ],
    );
    let files = read_bundle(&path).unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["README.md", "logs/polywright.log"]);
    assert_eq!(files[0].text, "# Report\n");
    assert_eq!(files[1].text, format!("token {REDACTED} in ~/projects\n"));
}

#[test]
fn a_report_that_is_missing_or_not_a_zip_is_an_error() {
    let temp = tempfile::tempdir().unwrap();
    assert!(read_bundle(&temp.path().join("gone.zip")).is_err());
    let path = temp.path().join("not.zip");
    std::fs::write(&path, "plain text").unwrap();
    assert!(read_bundle(&path).is_err());
}

#[test]
fn a_report_with_a_broken_entry_is_an_error() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("broken.zip");
    write_zip(&path, &[("a.txt", b"hello")]);
    // The directory at the end still lists the file; its own header, at
    // the start, no longer reads.
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[..4].copy_from_slice(b"XXXX");
    std::fs::write(&path, bytes).unwrap();
    assert!(read_bundle(&path).is_err());
}

fn github() -> McpServer {
    McpServer {
        name: "gh".into(),
        url: Some("https://api.githubcopilot.com/mcp/".into()),
        ..McpServer::default()
    }
}

#[test]
fn the_filer_is_given_the_server_s_issue_and_gist_tools_by_name() {
    assert_eq!(
        filer_tools(&github()),
        ["gh__create_issue", "gh__issue_write", "gh__create_gist"]
    );
    let graph = json!({"stages": [
        {"name": BUG_FILER_STAGE, "tools": ["context_append"]},
        {"name": "other"},
        {"name": BUG_FILER_STAGE},
    ]});
    assert_eq!(
        filer_graph(&graph, &github()),
        json!({"stages": [
            {"name": BUG_FILER_STAGE, "tools": ["context_append", "gh__create_issue", "gh__issue_write", "gh__create_gist"]},
            {"name": "other"},
            {"name": BUG_FILER_STAGE, "tools": ["gh__create_issue", "gh__issue_write", "gh__create_gist"]},
        ]})
    );
    let bare = json!({"entry": "file"});
    assert_eq!(filer_graph(&bare, &github()), bare);
}

#[test]
fn the_filer_s_task_names_the_repository_and_both_endings() {
    let task = filer_task();
    assert!(task.contains("GEMISIS/poly-wright"), "{task}");
    assert!(task.contains(GIST_LINE), "{task}");
    assert!(task.contains(&format!("in place of {GIST_URL}")), "{task}");
    assert!(task.ends_with(LOCAL_LINE), "{task}");
    let files = [
        BundleFile {
            name: "a.txt".into(),
            text: "one\n".into(),
        },
        BundleFile {
            name: "b.log".into(),
            text: "two".into(),
        },
    ];
    assert_eq!(
        gist_text(&files),
        "--- file: a.txt ---\none\n\n--- file: b.log ---\ntwo"
    );
    assert_eq!(gist_text(&[]), "");
}
