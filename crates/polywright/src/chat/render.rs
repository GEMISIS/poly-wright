//! How `polywright chat` words questions, tasks and decisions. Pure
//! functions over the core types, with no state.

use polywright_core::conversation::Question;
use polywright_core::decision::{DecidedBy, DecisionRecord, DecisionStatus, Door};
use polywright_core::task::{ALLOW_ONCE, ALLOW_STEP, DENY};
use polywright_core::task::{COVERS_ONLY, ONLY_ONCE, ScopeOffer, keeps_nothing, scope_offers};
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

/// How a tool approval can be allowed for longer, as lines under how to
/// answer it: each wider scope it offers with what the backend says it
/// covers, which for a compound command may be only part of the line, and
/// `/approve all`. A scope whose approval keeps nothing is not offered, and
/// the request says why it can only be allowed once instead: live run 8
/// offered "/approve task" on such commands and asked again for the same
/// programs seconds later. Empty for a request that is not a tool approval.
pub fn longer(options: &[AnswerChoice]) -> String {
    let kept: Vec<ScopeOffer> = scope_offers(options)
        .into_iter()
        .filter(|offer| offer.keeps)
        .collect();
    let mut wider: Vec<String> = kept.iter().map(offered).collect();
    if options.iter().any(|option| option.id == ALLOW_ONCE) {
        wider.push("/approve all".to_string());
    }
    let mut text = String::new();
    if keeps_nothing(options) {
        text.push_str(&format!("\n  {ONLY_ONCE}"));
    }
    if !wider.is_empty() {
        text.push_str(&format!("\n  For longer: {}.", wider.join(", ")));
    }
    if kept.iter().any(|offer| offer.covers.is_some()) {
        text.push_str(&format!("\n  {COVERS_ONLY}"));
    }
    text
}

/// The chat command that answers with scope `id`.
fn scope_command(id: &str) -> &'static str {
    match id {
        ALLOW_STEP => "/approve step",
        _ => "/approve task",
    }
}

/// A scope as the chat offers it, with what it covers when the backend
/// says that is narrower than the scope.
fn offered(offer: &ScopeOffer) -> String {
    let command = scope_command(offer.id);
    match offer.covers {
        Some(reach) => format!("{command} (covers: {reach})"),
        None => command.to_string(),
    }
}

/// What `/approve step` or `/approve task` (scope `id`, for `reach`) says
/// for a request that does not offer it with anything to keep: why, when
/// the backend says it keeps nothing, and the other scope when that one
/// does keep something.
pub fn not_longer(options: &[AnswerChoice], id: &str, reach: &str) -> String {
    let offers = scope_offers(options);
    let listed = offers.iter().any(|offer| offer.id == id);
    let other = offers.iter().find(|offer| offer.id != id && offer.keeps);
    match (keeps_nothing(options), listed, other) {
        (true, _, _) => format!("{ONLY_ONCE} /approve allows it once.\n"),
        (false, true, Some(other)) => format!(
            "{} keeps nothing for this request, so it would allow it only once; {} is on \
             offer, or /approve allows it once.\n",
            scope_command(id),
            offered(other),
        ),
        _ => format!("This request can't be allowed for {reach}; /approve allows it once.\n"),
    }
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

/// The steps of plans of tasks in order that wait for the one before, a
/// line each; nothing when none waits.
pub fn queued(chains: &[polywright_core::chain::ChainView]) -> String {
    let mut text = String::new();
    for (label, after) in chains.iter().flat_map(|chain| chain.queued()) {
        let follows = polywright_core::chain::queued_after(after);
        text.push_str(&format!("  {label}: {follows}\n"));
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

/// Whether `record` ended without its changes landing on their own: it
/// failed, or its landing went wrong.
pub fn waits_to_land(record: &TaskRecord) -> bool {
    let problem = record
        .landing
        .as_ref()
        .is_some_and(|landing| landing.problem.is_some());
    // A failed task has something to land or discard when it changed
    // files, or when what it changed could not be read (no result, or one
    // with problems collecting it): never when it surely changed nothing.
    let changed = record
        .result
        .as_ref()
        .is_none_or(|result| !result.changed_files.is_empty() || !result.notes.is_empty());
    let failed = matches!(record.status, TaskStatus::Failed { .. });
    record.disposition == TaskDisposition::Pending && (problem || (failed && changed))
}

/// How a finished task ended with what its summary adds, or `None` when
/// the summary adds nothing to its status: empty, or the failure's own
/// message again (a failed task's summary is often just that). A summary
/// that says the message and more stands for it.
pub fn finished_line(ended: &TaskStatus, summary: &str) -> Option<String> {
    let said = status(ended);
    let summary = summary.trim();
    if summary.is_empty() || said.contains(summary) {
        return None;
    }
    Some(match ended {
        TaskStatus::Failed { message }
            if !message.trim().is_empty() && summary.contains(message.trim()) =>
        {
            format!("failed: {summary}")
        }
        _ => format!("{said}: {summary}"),
    })
}

/// Where a panel the chat was told of can be seen: the chat draws none.
pub const PANEL_WHERE: &str = "  It is in your workspace: open it in the PolyWright window.\n";

/// A panel made or changed, as the chat prints it: what it is called, then
/// what it shows, a line for each area in words, in place of the look at
/// it the window's card gives.
pub fn panel_made(made: &polywright_core::conversation::PanelMade) -> String {
    let what = match made.changed {
        true => "changed",
        false => "made",
    };
    let mut text = format!("panel {what}: {} ({})\n", made.title, made.panel);
    for line in &made.shows {
        text.push_str(&format!("  {line}\n"));
    }
    text.push_str(PANEL_WHERE);
    text
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
