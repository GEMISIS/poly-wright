use serde_json::json;

use super::*;

#[test]
fn open_work_runs_open_and_by_task_follows_the_task() {
    assert!(Clarity::Open.open(false));
    assert!(Clarity::Open.open(true));
    assert!(!Clarity::ByTask.open(false));
    assert!(Clarity::ByTask.open(true));
    assert!(!Clarity::Defined.open(true));
    assert_eq!(Clarity::default(), Clarity::Defined);
}

#[test]
fn a_marking_reads_loosely_and_writes_its_word() {
    for clarity in [Clarity::Defined, Clarity::Open, Clarity::ByTask] {
        assert_eq!(Clarity::parse(clarity.word()), Some(clarity));
        let json = serde_json::to_value(clarity).unwrap();
        assert_eq!(json, json!(clarity.word()));
    }
    assert_eq!(Clarity::parse(" By-Task "), Some(Clarity::ByTask));
    assert_eq!(Clarity::parse("OPEN"), Some(Clarity::Open));
    assert_eq!(Clarity::parse("vague"), None);
}

#[test]
fn words_say_how_clear_a_stage_is() {
    let cases = [
        (
            "investigate",
            "Read the files that answer the question",
            Clarity::Open,
        ),
        ("research", "Find a model", Clarity::Open),
        (
            "study",
            "Clarify the requirements with the user",
            Clarity::Open,
        ),
        ("plan", "Turn the task into a plan", Clarity::ByTask),
        ("design", "Design the approach", Clarity::ByTask),
        // A name that carries the work out is defined, whatever else it says.
        (
            "implement",
            "Make the planned change after research",
            Clarity::Defined,
        ),
        ("report", "Investigate nothing; report", Clarity::Defined),
        ("render_frame", "Draw the frame", Clarity::Defined),
        ("check", "Check the result", Clarity::Defined),
    ];
    for (name, description, clarity) in cases {
        assert_eq!(from_words(name, description), clarity, "{name}");
    }
}

#[test]
fn unmarked_stages_are_marked_from_their_words_and_marks_are_kept() {
    let mut graph = json!({"stages": [
        {"name": "investigate", "description": "Find out why"},
        {"name": "plan", "clarity": "open"},
        {"name": "summary", "clarity": "nonsense"},
        "not a stage",
    ]});
    assert_eq!(mark_missing(&mut graph), 2);
    assert_eq!(graph["stages"][0][CLARITY], "open");
    assert_eq!(graph["stages"][1][CLARITY], "open");
    assert_eq!(graph["stages"][2][CLARITY], "defined");
    assert_eq!(mark_missing(&mut json!({})), 0);
}

#[test]
fn taking_the_marks_leaves_a_graph_leviath_reads() {
    let mut graph = json!({"stages": [
        {"name": "investigate", "clarity": "open"},
        {"name": "plan", "clarity": "by_task"},
        {"name": "summary"},
        "not a stage",
    ]});
    assert_eq!(
        take(&mut graph),
        vec![
            ("investigate".to_string(), Clarity::Open),
            ("plan".to_string(), Clarity::ByTask),
            ("summary".to_string(), Clarity::Defined),
            (String::new(), Clarity::Defined),
        ]
    );
    assert_eq!(
        graph,
        json!({"stages": [
            {"name": "investigate"},
            {"name": "plan"},
            {"name": "summary"},
            "not a stage",
        ]})
    );
    assert_eq!(take(&mut json!(null)), vec![]);
}
