//! What agents are doing, worded the way the user chose to watch them work
//! (first-run setup's "Watch" question, [`AgentView`]):
//!
//! | Watch | A progress row | A task card or activity |
//! |---|---|---|
//! | Just the results | Working | nothing more than its state |
//! | Progress as it happens | the stage: Building | Building |
//! | Everything | the stage and what it does: Building · writing files | the same |
//!
//! The worker sends stages and tools by their names
//! ([`polywright_core::progress::Doing`]); they are worded here, so no raw
//! name (`read_files`, `context_write`) ever reaches the screen. What the
//! worker says in a sentence of its own, such as "Building 3 panels",
//! stands in for the stage.

use polywright_core::progress::{Doing, sentence};

use crate::detail::AgentView;

/// What a running row says when the user wants only results.
pub(crate) const WORKING: &str = "Working";

/// What a running progress row says now, for `view`: "Working", the stage,
/// or the stage and what is being done; `fallback` when nothing more is
/// known.
pub(crate) fn step_words(
    view: AgentView,
    said: Option<&str>,
    doing: Option<&Doing>,
    fallback: &str,
) -> String {
    match view {
        AgentView::Results => WORKING.to_string(),
        _ => detail_words(view, said, doing).unwrap_or_else(|| fallback.to_string()),
    }
}

/// What a running task or activity's detail line says, for `view`; nothing
/// when the user wants only results, or when nothing is known.
pub(crate) fn detail_words(
    view: AgentView,
    said: Option<&str>,
    doing: Option<&Doing>,
) -> Option<String> {
    let stage = said.or_else(|| doing.and_then(Doing::stage_word));
    let action = doing.and_then(Doing::tool_phrase);
    match (view, stage, action) {
        (AgentView::Results, ..) => None,
        (AgentView::Progress, stage, _) => stage.map(str::to_string),
        (AgentView::Everything, Some(stage), Some(action)) => Some(format!("{stage} · {action}")),
        (AgentView::Everything, Some(stage), None) => Some(stage.to_string()),
        (AgentView::Everything, None, Some(action)) => Some(sentence(action)),
        (AgentView::Everything, None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doing(stage: Option<&str>, tool: Option<&str>) -> Doing {
        Doing {
            stage: stage.map(str::to_string),
            tool: tool.map(str::to_string),
        }
    }

    #[test]
    fn results_only_ever_say_working() {
        let building = doing(Some("build"), Some("write_file"));
        assert_eq!(
            step_words(
                AgentView::Results,
                Some("Building 3 panels"),
                Some(&building),
                "x"
            ),
            "Working"
        );
        assert_eq!(
            detail_words(AgentView::Results, None, Some(&building)),
            None
        );
    }

    #[test]
    fn progress_says_the_stage_or_what_the_worker_said() {
        let building = doing(Some("build"), Some("write_file"));
        assert_eq!(
            step_words(AgentView::Progress, None, Some(&building), "x"),
            "Building"
        );
        assert_eq!(
            step_words(
                AgentView::Progress,
                Some("Building 3 panels"),
                Some(&building),
                "x"
            ),
            "Building 3 panels"
        );
        let reading = doing(None, Some("read_files"));
        assert_eq!(
            step_words(AgentView::Progress, None, Some(&reading), "Starting"),
            "Starting"
        );
        assert_eq!(
            step_words(AgentView::Progress, None, None, "Starting"),
            "Starting"
        );
    }

    #[test]
    fn everything_says_the_stage_and_what_is_being_done() {
        let cases = [
            (
                doing(Some("build"), Some("write_file")),
                "Building · writing files",
            ),
            (
                doing(Some("check"), Some("shell")),
                "Checking · running a command",
            ),
            (doing(None, Some("read_files")), "Reading the project"),
            (doing(Some("summary"), None), "Summarizing"),
        ];
        for (doing, words) in cases {
            assert_eq!(
                step_words(AgentView::Everything, None, Some(&doing), "x"),
                words
            );
        }
        let building = doing(Some("build"), Some("write_file"));
        assert_eq!(
            detail_words(
                AgentView::Everything,
                Some("Building 3 panels"),
                Some(&building)
            ),
            Some("Building 3 panels · writing files".to_string())
        );
        assert_eq!(
            step_words(
                AgentView::Everything,
                None,
                Some(&Doing::default()),
                "Starting"
            ),
            "Starting"
        );
    }

    #[test]
    fn no_raw_name_is_ever_shown() {
        for tool in [
            "read_files",
            "context_write",
            "submit_output",
            "mystery_tool",
        ] {
            for view in [AgentView::Progress, AgentView::Everything] {
                let words = step_words(view, None, Some(&doing(Some("plan"), Some(tool))), "x");
                assert!(!words.contains(tool), "{words}");
            }
        }
    }
}
