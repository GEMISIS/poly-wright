//! The end of a setup: its words, and the request about a new project.

use super::*;

#[test]
fn panels_are_counted_in_words() {
    assert_eq!(panels_label(1), "1 panel");
    assert_eq!(panels_label(2), "2 panels");
    assert_eq!(panels_label(4), "4 panels");
}

#[test]
fn the_request_says_the_proposal_and_where_panels_are_kept() {
    assert_eq!(storage_word(PanelStorage::Committed), "committed");
    assert_eq!(storage_word(PanelStorage::Local), "local");
    let mut args = ProposeProjectArgs {
        name: "Todo".to_string(),
        description: "A tiny todo list.".to_string(),
        kind: "static web app".to_string(),
        tools: vec!["html".to_string(), "javascript".to_string()],
        rationale: "Plain files.".to_string(),
        autonomy: None,
        starting_setup: " index.html and a test ".to_string(),
        kinds: Vec::new(),
        workflow: Vec::new(),
        agents: Vec::new(),
        live_view: String::new(),
    };
    assert_eq!(
        starting_request(&args),
        format!(
            "{STARTING_REQUEST}\n\nThe proposal the user accepted:\nName: Todo\nDescription: A \
             tiny todo list.\nKind: static web app\nTools: html, javascript\nWhy: Plain \
             files.\nStarting setup: index.html and a test"
        )
    );
    args.starting_setup = "  ".to_string();
    assert!(starting_request(&args).ends_with("Why: Plain files."));
}
