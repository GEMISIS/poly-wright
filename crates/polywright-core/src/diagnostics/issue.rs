//! The issue a report is filed as from PolyWright itself, through the task
//! runner's GitHub tools: its exact body, the files a gist holds, and how a
//! conversation is told apart from the rest of a report.
//!
//! Everything here is a pure function of what the user confirmed (the
//! [`BugDraft`]) and the report built for it (the [`BundleResult`] and the
//! text files of its zip), so the same report always files the same issue,
//! and the Report dialog can show exactly what will be sent.

use super::{BugDraft, BundleResult};

/// The repository reports are filed on: its owner.
pub const REPO_OWNER: &str = "GEMISIS";

/// The repository reports are filed on: its name.
pub const REPO_NAME: &str = "poly-wright";

/// What every filed issue's address starts with.
pub const ISSUE_PREFIX: &str = "https://github.com/GEMISIS/poly-wright/issues/";

/// The most characters of an issue body [`issue_body`] makes, the closing
/// line included. GitHub takes 65 536; the body is kept far shorter so the
/// agent that files it can copy it exactly.
pub const MAX_ISSUE_BODY: usize = 20_000;

/// The most characters of one file an issue's excerpt shows: its end, where
/// a log's latest lines are.
pub const MAX_EXCERPT: usize = 3_000;

/// The most characters of the report's files a gist holds, altogether.
pub const MAX_GIST: usize = 60_000;

/// What an excerpt cut short starts with.
pub const EXCERPT_CUT: &str = "…(earlier lines left out)\n";

/// Where a gist's address goes in [`GIST_LINE`].
pub const GIST_URL: &str = "{gist_url}";

/// The closing line of an issue whose report's files are in a gist, with
/// [`GIST_URL`] where the gist's address goes.
pub const GIST_LINE: &str = "The report's text files, redacted, are in a secret gist: {gist_url}";

/// The closing line of an issue whose report's files are not in a gist. It
/// never names the zip's path, which would carry the user's folders.
pub const LOCAL_LINE: &str = "The full report was saved as a zip on the reporter's computer. \
    Ask for it in a comment if it would help.";

/// The folder of a report's zip that holds conversations with the Project
/// Agent, one file each, named by the conversation's id.
pub const CONVERSATIONS_DIR: &str = "conversations";

/// One text file of a built report, by its path inside the zip.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BundleFile {
    /// Its path inside the zip, with `/` separators.
    pub name: String,
    /// What it holds, redacted.
    pub text: String,
}

/// Whether the file at `name` inside a report's zip is a conversation with
/// the Project Agent: anything under [`CONVERSATIONS_DIR`], or a file named
/// by a conversation id (`conv_…`). Meant to over-match rather than miss:
/// what it matches is left out of anything filed without the user's opt-in.
pub fn is_conversation_file(name: &str) -> bool {
    let name = name.replace('\\', "/");
    let first = name
        .split('/')
        .find(|part| !part.is_empty())
        .unwrap_or_default();
    let file = name.rsplit('/').next().unwrap_or_default();
    first.eq_ignore_ascii_case(CONVERSATIONS_DIR) || file.to_ascii_lowercase().starts_with("conv_")
}

/// Whether `url` is the address of an issue on PolyWright's repository.
pub fn is_issue_url(url: &str) -> bool {
    url.strip_prefix(ISSUE_PREFIX)
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// The closing line of an issue: [`GIST_LINE`] with the gist's address, or
/// [`LOCAL_LINE`] without one.
pub fn closing_line(gist: Option<&str>) -> String {
    match gist {
        Some(url) => GIST_LINE.replace(GIST_URL, url),
        None => LOCAL_LINE.to_string(),
    }
}

/// Room kept at the end of a body for its closing line and the list of
/// files left out.
const RESERVE: usize = 1_000;

/// What a body cut short says where it was cut.
const BODY_CUT: &str = "\n\n…(cut short)";

/// The body of the issue filed for `draft` with `bundle`, before its
/// closing line ([`closing_line`]): the description, the report's summary
/// (its system info), then each of `files` as a collapsed `<details>`
/// excerpt, in order, while they fit in [`MAX_ISSUE_BODY`]. Files that do
/// not fit are named instead. The description is left out when the summary
/// already holds it, as a summary built for the same report does.
pub fn issue_body(draft: &BugDraft, bundle: &BundleResult, files: &[BundleFile]) -> String {
    let description = draft.description.trim();
    let summary = bundle.summary_markdown.trim();
    let mut head = Vec::new();
    if !description.is_empty() && !summary.contains(description) {
        head.push(description);
    }
    if !summary.is_empty() {
        head.push(summary);
    }
    let budget = MAX_ISSUE_BODY - RESERVE;
    let mut body = keep_start(&head.join("\n\n"), budget - BODY_CUT.chars().count());
    let mut used = body.chars().count();
    let mut left_out = Vec::new();
    for file in files {
        let section = format!("\n\n{}", details(file));
        let size = section.chars().count();
        if used + size <= budget {
            body.push_str(&section);
            used += size;
        } else {
            left_out.push(file.name.as_str());
        }
    }
    if !left_out.is_empty() {
        let names = left_out.join(", ");
        let note = format!("\n\nAlso in the report, not excerpted here: {names}.");
        body.push_str(&keep_start(&note, RESERVE / 2));
    }
    body.trim_start().to_string()
}

/// The files a gist holds: `files` in order, each cut to its end when the
/// total would pass [`MAX_GIST`], and the rest left out once it is reached.
pub fn gist_files(files: &[BundleFile]) -> Vec<BundleFile> {
    let mut left = MAX_GIST;
    let mut kept = Vec::new();
    for file in files {
        if left <= EXCERPT_CUT.chars().count() {
            break;
        }
        let text = keep_end(&file.text, left);
        left -= text.chars().count();
        kept.push(BundleFile {
            name: file.name.clone(),
            text,
        });
    }
    kept
}

/// One file as a collapsed section of an issue: its name, then the end of
/// its text in a fence no line of it can close.
fn details(file: &BundleFile) -> String {
    let excerpt = keep_end(&file.text, MAX_EXCERPT);
    let fence = "`".repeat(longest_backtick_run(&excerpt).max(2) + 1);
    format!(
        "<details><summary>{}</summary>\n\n{fence}text\n{}\n{fence}\n\n</details>",
        escape_html(&file.name),
        excerpt.trim_end()
    )
}

/// `text`, or its last characters with [`EXCERPT_CUT`] before them, in at
/// most `max` characters.
fn keep_end(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(EXCERPT_CUT.chars().count());
    let start = text
        .char_indices()
        .nth(count - keep)
        .map_or(text.len(), |(at, _)| at);
    format!("{EXCERPT_CUT}{}", text.get(start..).unwrap_or_default())
}

/// `text`, or its first characters with [`BODY_CUT`] after them, in at most
/// `max` characters plus the marker.
fn keep_start(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}{BODY_CUT}", text.get(..end).unwrap_or_default()),
        None => text.to_string(),
    }
}

/// The longest run of backticks in `text`.
fn longest_backtick_run(text: &str) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// `text` safe inside HTML: `&`, `<` and `>` escaped.
fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
#[path = "issue_tests.rs"]
mod tests;
