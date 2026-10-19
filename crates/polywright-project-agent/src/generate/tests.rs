//! How a workspace generation's turn ending becomes its Panels step.

use chrono::Utc;
use polywright_backend::StopReason;
use polywright_core::task::TaskDisposition;

use super::*;

fn running(panels: &[&str]) -> Conversation {
    Conversation {
        generation: Some(Generation {
            running: true,
            panels: panels.iter().map(|panel| panel.to_string()).collect(),
            designer: Designer::Off,
        }),
        ..Conversation::default()
    }
}

#[test]
fn panels_are_counted_in_words() {
    assert_eq!(panels_label(1), "1 panel");
    assert_eq!(panels_label(2), "2 panels");
    assert_eq!(panels_label(4), "4 panels");
}

#[test]
fn a_model_failure_is_explained_in_plain_words() {
    let detail = || "detail".to_string();
    assert_eq!(
        failure(&ReasonerError::NoCredentials(detail())),
        NEEDS_MODEL
    );
    assert_eq!(failure(&ReasonerError::Unauthorized(detail())), NEEDS_MODEL);
    for error in [
        ReasonerError::RateLimited(detail()),
        ReasonerError::Transport(detail()),
        ReasonerError::Protocol(detail()),
    ] {
        assert_eq!(failure(&error), GENERATION_FAILED);
    }
}

#[test]
fn any_panel_made_means_the_step_is_done() {
    for end in [
        End::Done(StopReason::EndTurn),
        End::Waiting,
        End::Capped,
        End::Cancelled,
        End::Failed(ReasonerError::Transport("offline".to_string())),
    ] {
        let mut conversation = running(&["roadmap", "tests"]);
        assert_eq!(
            generation_outcome(&mut conversation, &end),
            Some((StepState::Done, Some("2 panels".to_string())))
        );
        assert_eq!(conversation.generation, None, "it ended");
    }
}

#[test]
fn no_panel_made_means_the_step_failed() {
    let failed = |message: &str| StepState::Failed(message.to_string());
    let cases = [
        (
            End::Failed(ReasonerError::Unauthorized("bad key".to_string())),
            failed(NEEDS_MODEL),
            Some("the API key was rejected: bad key".to_string()),
        ),
        (End::Cancelled, failed(PANELS_STOPPED), None),
        (End::Done(StopReason::EndTurn), failed(NO_PANELS), None),
        (End::Capped, failed(NO_PANELS), None),
    ];
    for (end, state, detail) in cases {
        let mut conversation = running(&[]);
        let outcome = generation_outcome(&mut conversation, &end);
        assert_eq!(outcome.as_ref().map(|(state, _)| state), Some(&state));
        if let Some(detail) = detail {
            assert_eq!(outcome.unwrap().1.unwrap(), detail);
        }
    }
}

#[test]
fn a_turn_that_was_not_a_generation_reports_nothing() {
    let mut idle = Conversation::default();
    assert_eq!(generation_outcome(&mut idle, &End::Waiting), None);
    let mut queued = Conversation {
        generation: Some(Generation::default()),
        ..Conversation::default()
    };
    assert_eq!(generation_outcome(&mut queued, &End::Waiting), None);
    assert_eq!(
        queued.generation,
        Some(Generation::default()),
        "still queued"
    );
}

#[test]
fn panels_the_designer_could_not_land_still_finish_the_step() {
    let mut conversation = Conversation {
        generation: Some(Generation {
            running: true,
            panels: vec!["architecture".to_string()],
            designer: Designer::Built {
                titles: vec!["Architecture".to_string()],
                waiting: Some("a conflict".to_string()),
            },
        }),
        ..Conversation::default()
    };
    assert_eq!(
        generation_outcome(&mut conversation, &End::Done(StopReason::EndTurn)),
        Some((StepState::Done, Some(format!("{PANELS_WAITING}a conflict"))))
    );
}

#[test]
fn a_generation_waits_while_its_designer_is_to_start_or_working() {
    let with = |designer: Designer| Generation {
        designer,
        ..Generation::default()
    };
    assert!(with(Designer::Waiting("panels".to_string())).designing());
    assert!(with(Designer::Working(Progress::default())).designing());
    assert!(!with(Designer::Off).designing());
    let built = Designer::Built {
        titles: Vec::new(),
        waiting: None,
    };
    assert!(!with(built).designing());
}

#[test]
fn the_designer_s_progress_reads_as_its_steps() {
    let at = |stage: Option<&str>, builders: u32| {
        Progress {
            stage: stage.map(str::to_string),
            builders,
            ..Progress::default()
        }
        .detail()
    };
    assert_eq!(at(None, 0), DESIGNING);
    assert_eq!(at(Some("survey"), 0), DESIGNING);
    assert_eq!(at(Some("plan"), 0), DESIGNING);
    assert_eq!(at(Some("build"), 0), BUILDING);
    assert_eq!(at(Some("build"), 1), "Building 1 panel");
    assert_eq!(at(Some(PANEL_BUILDER_STAGE), 3), "Building 3 panels");
    for stage in ["check", "error_recovery", "summary"] {
        assert_eq!(at(Some(stage), 3), CHECKING);
    }
}

fn designer_task(conversation: Option<&str>, specialist: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_d".to_string()),
        conversation: conversation.map(|id| ConversationId(id.to_string())),
        specialist: specialist.to_string(),
        title: DESIGN_TITLE.to_string(),
        instructions: DESIGN_TASK.to_string(),
        constraints: Vec::new(),
        workdir: "/w".into(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
    }
}

#[test]
fn only_a_generation_s_working_designer_is_followed() {
    let id = ConversationId("c1".to_string());
    let mut conversations = BTreeMap::new();
    let task = designer_task(Some("c1"), PANEL_DESIGNER);
    // Not open, or open without a generation.
    assert!(working(&mut conversations, &task).is_none());
    conversations.insert(id.clone(), Conversation::default());
    assert!(working(&mut conversations, &task).is_none());
    // A generation whose designer is not working.
    let generation = |designer: Designer| Conversation {
        generation: Some(Generation {
            designer,
            ..Generation::default()
        }),
        ..Conversation::default()
    };
    conversations.insert(id.clone(), generation(Designer::Off));
    assert!(working(&mut conversations, &task).is_none());
    conversations.insert(
        id.clone(),
        generation(Designer::Working(Progress::default())),
    );
    assert_eq!(
        working(&mut conversations, &task).map(|(id, _)| id),
        Some(id)
    );
    // Another specialist, or a task with no conversation.
    assert!(working(&mut conversations, &designer_task(Some("c1"), "coder")).is_none());
    assert!(working(&mut conversations, &designer_task(None, PANEL_DESIGNER)).is_none());
}

#[test]
fn the_designer_is_told_the_proposal_and_where_panels_are_kept() {
    assert_eq!(storage_word(PanelStorage::Committed), "committed");
    assert_eq!(storage_word(PanelStorage::Local), "local");
    let mut args = ProposeProjectArgs {
        name: "Todo".to_string(),
        description: "A tiny todo list.".to_string(),
        kind: "static web app".to_string(),
        stack: vec!["html".to_string(), "javascript".to_string()],
        rationale: "Plain files.".to_string(),
        autonomy: None,
        scaffold: " index.html and a test ".to_string(),
    };
    assert_eq!(
        starting_request(&args),
        format!(
            "{STARTING_REQUEST}\n\nThe proposal the user accepted:\nName: Todo\nDescription: A \
             tiny todo list.\nKind: static web app\nStack: html, javascript\nWhy: Plain \
             files.\nScaffold: index.html and a test"
        )
    );
    args.scaffold = "  ".to_string();
    assert!(starting_request(&args).ends_with("Why: Plain files."));
}

#[test]
fn the_first_turn_says_what_the_designer_added_and_where_it_is() {
    let titles = ["Architecture".to_string(), "Roadmap".to_string()];
    let landed = summarize(&titles, None);
    assert!(landed.contains(
        "panels to its workspace: Architecture and Roadmap. They are in the project now."
    ));
    assert!(landed.contains("Ask for any other panel any time."));
    let waiting = summarize(&titles, Some("a conflict"));
    assert!(
        waiting.contains("They haven't all landed in the project yet (a conflict)"),
        "{waiting}"
    );
}
