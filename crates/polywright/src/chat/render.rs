//! How `polywright chat` words questions, tasks and decisions. Pure
//! functions over the core types, with no state.

use polywright_core::conversation::Question;
use polywright_core::decision::{DecidedBy, DecisionRecord, DecisionStatus, Door};
use polywright_core::task::{ALLOW_ONCE, DENY};
use polywright_core::task::{ChangedFile, FileChange, TaskDisposition, TaskRecord};
use polywright_core::{AnswerChoice, TaskStatus};

/// How many characters of an id [`short_id`] keeps: the random end of a
/// time-ordered id, which tells apart ids made in the same second.
pub const SHORT_ID: usize = 6;

/// `id` shortened for display, such as `#3fa9c1`. `/apply` and `/discard`
/// accept it.
pub fn short_id(id: &str) -> String {
    let start = id.len().saturating_sub(SHORT_ID);
    format!("#{}", id.get(start..).unwrap_or(id))
}

/// A question with its options numbered from 1 and how to answer it.
pub fn question(question: &Question) -> String {
    let door = match question.door {
        Door::OneWay => " (a one-way door: hard to undo)",
        Door::TwoWay => "",
    };
    let mut text = format!("agent asks{door}: {}\n", question.prompt);
    for (index, option) in question.options.iter().enumerate() {
        let recommended = if question.recommended == Some(index) {
            " (recommended)"
        } else {
            ""
        };
        let description = if option.description.is_empty() {
            String::new()
        } else {
            format!(": {}", option.description)
        };
        text.push_str(&format!(
            "  {}. {}{recommended}{description}\n",
            index + 1,
            option.label
        ));
    }
    let how = match (question.options.is_empty(), question.allow_free_text) {
        (false, true) => "Answer with /answer N, or in your own words.",
        (false, false) => "Answer with /answer N.",
        (true, _) => "Answer in your own words.",
    };
    text.push_str(&format!("  {how}\n"));
    text
}

/// Where a task stands, in a few words.
pub fn status(status: &TaskStatus) -> String {
    match status {
        TaskStatus::Queued => "queued".to_string(),
        TaskStatus::Starting => "starting".to_string(),
        TaskStatus::Running { stage: Some(stage) } => format!("running ({stage})"),
        TaskStatus::Running { stage: None } => "running".to_string(),
        TaskStatus::NeedsAttention { reason } => format!("needs attention: {reason}"),
        TaskStatus::Succeeded => "succeeded".to_string(),
        TaskStatus::Failed { message } => format!("failed: {message}"),
        TaskStatus::Cancelled => "cancelled".to_string(),
    }
}

/// How to answer a question that offers its own options (not the tool
/// approval's scopes): each with its word, the bare `/approve` taking the
/// first, and `/deny`. Empty for a request that offers none.
pub fn answer_words(options: &[AnswerChoice]) -> String {
    let own: Vec<&AnswerChoice> = options
        .iter()
        .filter(|option| !option.id.starts_with(ALLOW_ONCE) && !option.id.starts_with(DENY))
        .collect();
    let Some(first) = own.first() else {
        return String::new();
    };
    let mut lines: Vec<String> = own
        .iter()
        .map(|option| format!("/approve {} — {}", option.id, option.label))
        .collect();
    lines.push("/deny — cancel the task".to_string());
    format!(
        "Answer with one of these (/approve alone is /approve {}):\n    {}",
        first.id,
        lines.join("\n    ")
    )
}

/// The line saying which agent a task runs as, once it is known.
pub fn runs_as(record: &TaskRecord) -> Option<String> {
    let how = record.runs_as.as_deref()?;
    let id = short_id(&record.id.0);
    Some(match how.starts_with("inline: ") {
        true => format!("task {id} runs {how}\n"),
        false => format!("task {id} runs as {how}\n"),
    })
}

/// A task's status line, with the files it changed once it has a result.
pub fn task(record: &TaskRecord) -> String {
    let status = status(&record.status);
    let state = match record.disposition {
        TaskDisposition::Pending => status,
        TaskDisposition::Applied => format!("{status}, applied"),
        TaskDisposition::Discarded => format!("{status}, discarded"),
        TaskDisposition::Landed => match record.landed_files() {
            0 => format!("{status}, no files changed"),
            1 => format!("{status}, landed 1 file"),
            files => format!("{status}, landed {files} files"),
        },
        TaskDisposition::Resolving => match record.open_conflicts().len() {
            1 => format!("{status}, resolving 1 conflict"),
            conflicts => format!("{status}, resolving {conflicts} conflicts"),
        },
        TaskDisposition::NeedsYou => {
            format!("{status}, a file needs you: open PolyWright to decide")
        }
        TaskDisposition::Undone => format!("{status}, undone"),
    };
    let mut text = format!(
        "task {} ({}: {}): {state}\n",
        short_id(&record.id.0),
        record.specialist,
        record.title
    );
    // Its files are listed once they reached the project: before then they
    // are its copy's, with tool state that never lands among them.
    let reached = matches!(
        record.disposition,
        TaskDisposition::Applied
            | TaskDisposition::Landed
            | TaskDisposition::Resolving
            | TaskDisposition::NeedsYou
    );
    let changed = record
        .result
        .as_ref()
        .filter(|_| reached)
        .map_or(&[][..], |result| &result.changed_files[..]);
    if !changed.is_empty() {
        text.push_str(&format!("  changed: {}\n", changed_files(changed)));
    }
    text
}

/// How many changed files a task's line names before it counts the rest.
pub const CHANGED_SHOWN: usize = 10;

/// Changed files as `M app.js, A todo.test.js`: the first
/// [`CHANGED_SHOWN`] of them, then how many more.
pub fn changed_files(files: &[ChangedFile]) -> String {
    let mut marked: Vec<String> = files
        .iter()
        .take(CHANGED_SHOWN)
        .map(|file| {
            let mark = match file.change {
                FileChange::Added => 'A',
                FileChange::Modified => 'M',
                FileChange::Deleted => 'D',
                FileChange::Other => 'R',
            };
            format!("{mark} {}", file.path)
        })
        .collect();
    if files.len() > CHANGED_SHOWN {
        marked.push(format!("and {} more", files.len() - CHANGED_SHOWN));
    }
    marked.join(", ")
}

/// A task list for `/tasks`.
pub fn tasks(records: &[&TaskRecord]) -> String {
    if records.is_empty() {
        return "No tasks yet.\n".to_string();
    }
    let mut text = "Tasks:\n".to_string();
    for record in records {
        text.push_str(&task(record));
    }
    text
}

/// The decision ledger for `/decisions`.
pub fn decisions(records: &[DecisionRecord]) -> String {
    if records.is_empty() {
        return "No decisions yet.\n".to_string();
    }
    let mut text = "Decisions:\n".to_string();
    for record in records {
        text.push_str(&decision(record));
    }
    text
}

/// One ledger entry: what was decided, what kind of door it is, who decided,
/// and how to undo it.
pub fn decision(record: &DecisionRecord) -> String {
    let door = match record.door {
        Door::OneWay => "one-way",
        Door::TwoWay => "two-way",
    };
    let by = match record.decided_by {
        DecidedBy::User => "you",
        DecidedBy::Agent => "the Project Agent",
    };
    let state = match record.status {
        DecisionStatus::Pending => "pending",
        DecisionStatus::Accepted => "accepted",
        DecisionStatus::Rejected => "rejected",
        DecisionStatus::Superseded => "superseded",
    };
    let category = format!("{:?}", record.category).to_lowercase();
    let mut text = format!(
        "  {}: {}\n    {door} door, {category}, decided by {by}, {state}\n",
        record.summary, record.choice
    );
    if let Some(revert) = &record.revert {
        text.push_str(&format!("    to undo: {revert}\n"));
    }
    text
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
