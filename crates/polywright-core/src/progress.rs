//! What an agent is doing, in plain words.
//!
//! Agents report the stage their run is in (`plan`, `build`, `check`) and the
//! tools they call (`read_files`, `write_file`, `shell`). Neither name is fit
//! to show a person, so the worker sends them as a [`Doing`] and the UI words
//! it for how much the user wants to see while agents work:
//!
//! | The user watches | A builder writing a file reads |
//! |---|---|
//! | just the results | Working |
//! | progress | Building |
//! | everything | Building · writing files |
//!
//! [`stage_word`] and [`tool_phrase`] cover every stage PolyWright's graphs
//! name and every tool Leviath and PolyWright offer; anything else reads as
//! "Working" or "using a tool", never as its raw name.

use serde::{Deserialize, Serialize};

/// What an agent is doing now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Doing {
    /// The stage its run is in, as its graph names it, such as `build`.
    pub stage: Option<String>,
    /// The tool it called last, as the tool is named, such as `write_file`.
    pub tool: Option<String>,
}

impl Doing {
    /// The stage, in a word such as "Building", if there is one.
    pub fn stage_word(&self) -> Option<&'static str> {
        self.stage.as_deref().map(stage_word)
    }

    /// The tool, as a phrase such as "writing files", if there is one.
    pub fn tool_phrase(&self) -> Option<&'static str> {
        self.tool.as_deref().map(tool_phrase)
    }
}

/// A stage, in one word: "Planning", "Building", "Checking", "Summarizing",
/// "Reading" or "Researching", else "Working". A stage named after one of
/// these (`design_error`, `verify_stuck`) reads as it does.
pub fn stage_word(stage: &str) -> &'static str {
    let stage = stage.trim().to_ascii_lowercase();
    known_stage(&stage)
        .or_else(|| stage.split('_').next().and_then(known_stage))
        .unwrap_or("Working")
}

fn known_stage(stage: &str) -> Option<&'static str> {
    Some(match stage {
        "plan" | "scope" | "design" | "reassess" | "triage" => "Planning",
        "build" | "build_panel" | "implement" | "scaffold" | "write" | "file" => "Building",
        "check" | "verify" | "review" | "test" | "testing" | "error_recovery" | "fix" => "Checking",
        "summary" | "summarize" | "report" | "output" => "Summarizing",
        "survey" | "study" | "investigate" | "discover" | "read" | "explore" => "Reading",
        "research" | "search" => "Researching",
        _ => return None,
    })
}

/// A tool, as what using it means: "reading the project", "writing files",
/// "running a command", and so on; "using a tool" for one it does not know.
pub fn tool_phrase(tool: &str) -> &'static str {
    let tool = tool.trim().to_ascii_lowercase();
    match tool.as_str() {
        "read_file" | "read_files" | "list_dir" | "search_files" | "glob" | "grep" => {
            "reading the project"
        }
        "write_file" | "edit_file" | "apply_patch" | "edit_document" => "writing files",
        "shell" | "bash" => "running a command",
        "which_command" | "system_info" | "environment_info" | "runtime_info" | "locale_info"
        | "current_time" | "check_environment" => "checking your system",
        "web_search" => "searching the web",
        "web_fetch" => "reading a web page",
        "ask_user" | "ask_user_choice" | "ask_user_confirm" | "ask_user_text" => "asking you",
        "present_for_review" => "asking for your review",
        "submit_output" => "handing in its work",
        "context_read" | "context_list" => "reviewing its notes",
        "context_write" | "context_append" | "context_attach" | "context_delete"
        | "context_export" => "taking notes",
        "spawn_agent" | "fan_out" | "send_to_agent" | "wait_for_agent" | "kill_agent"
        | "check_agent" | "validate_spawn" | "spawn_schema" => "working with helpers",
        "todo_add" | "todo_done" | "todo_note" => "keeping its to-do list",
        "run_history" => "reviewing earlier runs",
        "describe_blueprint" => "reading its instructions",
        "install_global_tool" | "install_self_tool" => "installing a tool",
        "record_assumption" => "noting a decision",
        "dispatch_specialist" | "follow_up_task" => "starting a task",
        "task_status" => "checking on tasks",
        "stop_task" => "stopping a task",
        "create_specialist" => "designing a specialist",
        "check_capability" => "checking the models",
        "propose_panel" => "making a panel",
        "read_panel" => "reading a panel",
        "panel_versions" => "listing a panel's versions",
        "restore_panel" => "restoring a panel",
        "report_bug" => "drafting a bug report",
        "propose_project" => "writing up the proposal",
        "propose_version_control" => "asking about version control",
        other if other.contains("github") => "working with GitHub",
        _ => "using a tool",
    }
}

/// `phrase` with its first letter in upper case: "Reading the project".
pub fn sentence(phrase: &str) -> String {
    let mut chars = phrase.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stage_the_graphs_name_reads_as_a_word() {
        let cases = [
            ("plan", "Planning"),
            ("scope", "Planning"),
            ("design", "Planning"),
            ("design_dead_end", "Planning"),
            ("reassess", "Planning"),
            ("triage", "Planning"),
            ("build", "Building"),
            ("build_panel", "Building"),
            ("implement", "Building"),
            ("scaffold", "Building"),
            ("write", "Building"),
            ("file", "Building"),
            ("check", "Checking"),
            ("verify", "Checking"),
            ("verify_stuck", "Checking"),
            ("review", "Checking"),
            ("test", "Checking"),
            ("testing", "Checking"),
            ("error_recovery", "Checking"),
            ("fix", "Checking"),
            ("summary", "Summarizing"),
            ("summarize", "Summarizing"),
            ("report", "Summarizing"),
            ("report_error", "Summarizing"),
            ("output", "Summarizing"),
            ("survey", "Reading"),
            ("study", "Reading"),
            ("investigate", "Reading"),
            ("discover", "Reading"),
            ("read", "Reading"),
            ("explore", "Reading"),
            ("research", "Researching"),
            ("search", "Researching"),
            (" Build ", "Building"),
            ("mystery", "Working"),
            ("", "Working"),
        ];
        for (stage, word) in cases {
            assert_eq!(stage_word(stage), word, "{stage:?}");
        }
    }

    #[test]
    fn every_tool_reads_as_a_plain_verb() {
        let cases = [
            ("read_file", "reading the project"),
            ("read_files", "reading the project"),
            ("list_dir", "reading the project"),
            ("search_files", "reading the project"),
            ("glob", "reading the project"),
            ("grep", "reading the project"),
            ("write_file", "writing files"),
            ("edit_file", "writing files"),
            ("apply_patch", "writing files"),
            ("edit_document", "writing files"),
            ("shell", "running a command"),
            ("bash", "running a command"),
            ("which_command", "checking your system"),
            ("system_info", "checking your system"),
            ("environment_info", "checking your system"),
            ("runtime_info", "checking your system"),
            ("locale_info", "checking your system"),
            ("current_time", "checking your system"),
            ("check_environment", "checking your system"),
            ("web_search", "searching the web"),
            ("web_fetch", "reading a web page"),
            ("ask_user", "asking you"),
            ("ask_user_choice", "asking you"),
            ("ask_user_confirm", "asking you"),
            ("ask_user_text", "asking you"),
            ("present_for_review", "asking for your review"),
            ("submit_output", "handing in its work"),
            ("context_read", "reviewing its notes"),
            ("context_list", "reviewing its notes"),
            ("context_write", "taking notes"),
            ("context_append", "taking notes"),
            ("context_attach", "taking notes"),
            ("context_delete", "taking notes"),
            ("context_export", "taking notes"),
            ("spawn_agent", "working with helpers"),
            ("fan_out", "working with helpers"),
            ("send_to_agent", "working with helpers"),
            ("wait_for_agent", "working with helpers"),
            ("kill_agent", "working with helpers"),
            ("check_agent", "working with helpers"),
            ("validate_spawn", "working with helpers"),
            ("spawn_schema", "working with helpers"),
            ("todo_add", "keeping its to-do list"),
            ("todo_done", "keeping its to-do list"),
            ("todo_note", "keeping its to-do list"),
            ("run_history", "reviewing earlier runs"),
            ("describe_blueprint", "reading its instructions"),
            ("install_global_tool", "installing a tool"),
            ("install_self_tool", "installing a tool"),
            ("record_assumption", "noting a decision"),
            ("dispatch_specialist", "starting a task"),
            ("follow_up_task", "starting a task"),
            ("task_status", "checking on tasks"),
            ("stop_task", "stopping a task"),
            ("create_specialist", "designing a specialist"),
            ("check_capability", "checking the models"),
            ("propose_panel", "making a panel"),
            ("read_panel", "reading a panel"),
            ("panel_versions", "listing a panel's versions"),
            ("restore_panel", "restoring a panel"),
            ("report_bug", "drafting a bug report"),
            ("propose_project", "writing up the proposal"),
            ("propose_version_control", "asking about version control"),
            ("mcp__github__create_issue", "working with GitHub"),
            (" Shell ", "running a command"),
            ("mystery", "using a tool"),
        ];
        for (tool, phrase) in cases {
            assert_eq!(tool_phrase(tool), phrase, "{tool:?}");
        }
    }

    #[test]
    fn doing_words_its_stage_and_tool() {
        let doing = Doing {
            stage: Some("build".to_string()),
            tool: Some("write_file".to_string()),
        };
        assert_eq!(doing.stage_word(), Some("Building"));
        assert_eq!(doing.tool_phrase(), Some("writing files"));
        let idle = Doing::default();
        assert_eq!(idle.stage_word(), None);
        assert_eq!(idle.tool_phrase(), None);
        let json = serde_json::to_string(&doing).unwrap();
        assert_eq!(serde_json::from_str::<Doing>(&json).unwrap(), doing);
    }

    #[test]
    fn a_phrase_becomes_a_sentence() {
        assert_eq!(sentence("reading the project"), "Reading the project");
        assert_eq!(sentence(""), "");
    }
}
