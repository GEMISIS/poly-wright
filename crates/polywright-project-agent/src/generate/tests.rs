//! The starting panels' generation: its words, its designer's part and its cards.

use polywright_core::clock::Timestamp;
use polywright_core::task::TaskDisposition;

use super::*;

#[test]
fn panels_are_counted_in_words() {
    assert_eq!(panels_label(1), "1 panel");
    assert_eq!(panels_label(2), "2 panels");
    assert_eq!(panels_label(4), "4 panels");
}

#[test]
fn the_added_card_names_the_panels() {
    assert_eq!(
        added_card(&["Overview", "Pipeline", "Calendar"], None),
        "Added Overview, Pipeline and Calendar. Ask for any other panel any time."
    );
    assert_eq!(
        added_card(&["Overview"], Some("a conflict.")),
        "Added Overview, but they haven't all landed in the project yet: a conflict. Its card \
         shows what is left."
    );
}

#[test]
fn the_designer_s_progress_reads_as_its_steps() {
    assert_eq!(PLANNING, "Planning panels");
    assert_eq!(WRITING, "Writing panels");
    assert_eq!(CHECKING, "Checking");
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
        created_at: Timestamp::now(),
        status: TaskStatus::Running { stage: None },
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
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
        generation: Some(Generation { designer }),
        ..Conversation::default()
    };
    conversations.insert(
        id.clone(),
        generation(Designer::Waiting("panels".to_string())),
    );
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

#[test]
fn another_task_s_stage_changes_nothing_on_the_panels_step() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let task = TaskId("task_d".to_string());
    let writing = TaskEvent::Status {
        task: task.clone(),
        status: TaskStatus::Running {
            stage: Some("write".to_string()),
        },
    };
    // The setup is not waiting on this task.
    unit.service.designer_progress(&task, &writing);
    assert!(unit.events().is_empty());
}
