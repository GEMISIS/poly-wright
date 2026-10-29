//! What a finished task came to, in words for the Project Agent: its
//! status, summary and changed files, and where its changes stand.

use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult};

use crate::context;

/// How many changed files a report names before it counts the rest: a
/// task's copy can hold thousands (a build folder that never lands).
pub(crate) const CHANGED_LISTED: usize = 20;

/// The first [`CHANGED_LISTED`] of `lines`, then `and N more` for the rest.
pub(crate) fn capped(mut lines: Vec<String>) -> Vec<String> {
    let more = lines.len().saturating_sub(CHANGED_LISTED);
    if more > 0 {
        lines.truncate(CHANGED_LISTED);
        lines.push(format!("and {more} more"));
    }
    lines
}

/// The dispatch call's result: the status, the summary, the changed files,
/// the areas they touch, what the agent changed beyond its focus, and any
/// notes.
pub(crate) fn task_report(record: &TaskRecord, result: &TaskResult) -> String {
    let status = context::status_label(&record.status);
    let summary = if result.summary.trim().is_empty() {
        "(the specialist gave no summary)"
    } else {
        result.summary.as_str()
    };
    let mut report = format!(
        "The {} task \"{}\" {status}.\nSummary: {summary}\n",
        record.specialist, record.title
    );
    if result.changed_files.is_empty() {
        report.push_str("Changed files: none\n");
    } else {
        report.push_str("Changed files:\n");
        let lines = result.changed_files.iter().map(|file| {
            let change = format!("{:?}", file.change).to_lowercase();
            format!("{change} {}", file.path)
        });
        for line in capped(lines.collect()) {
            report.push_str(&format!("- {line}\n"));
        }
    }
    if !result.areas.is_empty() {
        report.push_str(&format!("Areas touched: {}\n", result.areas.join(", ")));
    }
    for beyond in result.beyond_focus() {
        report.push_str(&format!(
            "Beyond the focus: {}: {}\n",
            beyond.path, beyond.why
        ));
    }
    for note in &result.notes {
        report.push_str(&format!("Note: {note}\n"));
    }
    report.push_str(&landing_report(record));
    report
}

/// What became of a task's changes, for the Project Agent, with what
/// stayed behind as generated in its copy.
pub(crate) fn landing_report(record: &TaskRecord) -> String {
    let report = standing_report(record);
    match record
        .landing
        .as_ref()
        .and_then(|landing| landing.left_out.as_ref())
    {
        Some(note) => format!("{report} {note}"),
        None => report,
    }
}

/// Where a task's changes stand, in words.
fn standing_report(record: &TaskRecord) -> String {
    let conflicts = record.open_conflicts().len();
    match record.disposition {
        TaskDisposition::Landed => match record.landed_files() {
            0 => "It changed no files.".to_string(),
            files => format!(
                "Its changes ({files} {}) are in the project now; the user can undo them in \
                 History.",
                plural(files, "file", "files")
            ),
        },
        TaskDisposition::Resolving => format!(
            "Some of its changes are in the project; PolyWright's conflict resolver is settling \
             {conflicts} {} that also changed in the project meanwhile.",
            plural(conflicts, "file", "files")
        ),
        TaskDisposition::NeedsYou => format!(
            "Some of its changes are in the project; {conflicts} {} also changed in the project \
             in ways that don't merge, and the user decides in PolyWright.",
            plural(conflicts, "file", "files")
        ),
        TaskDisposition::Discarded => {
            "It was stopped; nothing it did is in the project.".to_string()
        }
        _ => "Its changes did not land in the project. The user can see what it did and land \
              it anyway from its card."
            .to_string(),
    }
}

/// `one` for 1, `many` otherwise.
pub(crate) fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    match count {
        1 => one,
        _ => many,
    }
}
