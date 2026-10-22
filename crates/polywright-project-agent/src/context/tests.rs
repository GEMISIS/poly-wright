//! Context assembly's pure parts.

use std::path::PathBuf;

use chrono::Utc;
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::task::{
    ChangedFile, FileChange, TaskDisposition, TaskRecord, TaskResult, TaskStatus,
};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{DecisionId, MessageId, TaskId};
use serde_json::json;

use super::*;
use crate::tests::support::catalog;

fn task(n: usize, status: TaskStatus, files: &[&str]) -> TaskRecord {
    TaskRecord {
        id: TaskId(format!("task_{n}")),
        conversation: None,
        specialist: "coder".to_string(),
        title: format!("Task {n}"),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::from("w"),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status,
        run_id: None,
        result: (!files.is_empty()).then(|| TaskResult {
            changed_files: files
                .iter()
                .map(|path| ChangedFile {
                    path: path.to_string(),
                    change: FileChange::Modified,
                })
                .collect(),
            ..TaskResult::default()
        }),
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
    }
}

fn decision(n: usize, status: DecisionStatus) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId(format!("dec_{n}")),
        at: Utc::now(),
        conversation: None,
        task: None,
        summary: format!("Decision {n}"),
        choice: format!("choice {n}"),
        rationale: String::new(),
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::Low,
        decided_by: DecidedBy::Agent,
        status,
        revert: None,
    }
}

fn message(role: Role, content: MessageContent) -> TranscriptRecord {
    TranscriptRecord::Message {
        message: Message {
            id: MessageId::generate(),
            role,
            author: None,
            panel: None,
            attachments: Vec::new(),
            file: None,
            at: Utc::now(),
            content,
        },
    }
}

fn text(role: Role, text: &str) -> TranscriptRecord {
    message(
        role,
        MessageContent::Text {
            text: text.to_string(),
        },
    )
}

#[test]
fn instructions_list_specialists_then_preferences() {
    let catalog = catalog();
    let preferences = policy::effective_preferences(None, &Default::default());
    let text = instructions(
        &catalog.project_agent,
        &catalog.specialists,
        &[],
        &preferences,
    );
    assert_eq!(
        text,
        format!(
            "You are the Project Agent.\n\n# Specialists you can dispatch\n- coder: does coder \
             work\n- investigator: does investigator work (read-only)\n- scaffolder: does \
             scaffolder work\n\n# The user's decision preferences\n{}",
            policy::describe(&preferences)
        )
    );
}

#[test]
fn the_projects_own_specialists_follow_the_built_in_ones() {
    use polywright_core::capability::{ContentNeed, Direction};
    use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
    let catalog = catalog();
    let preferences = policy::effective_preferences(None, &Default::default());
    let mine = |id: &str, needs: Vec<ContentNeed>, read_only| ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: id.to_string(),
        name: id.to_string(),
        description: format!("does {id} work"),
        read_only,
        needs,
        regions: Vec::new(),
        model_reason: String::new(),
        route: None,
        graph: json!({}),
        created_at: Utc::now(),
        consumes: Vec::new(),
        produces: Vec::new(),
    };
    let obj = ContentNeed {
        mime: "model/obj".to_string(),
        direction: Direction::Read,
        why: "meshes".to_string(),
    };
    let text = instructions(
        &catalog.project_agent,
        &catalog.specialists[..1],
        &[
            mine("mesh-checker", vec![obj], true),
            mine("tidy", Vec::new(), false),
        ],
        &preferences,
    );
    assert!(
        text.contains(
            "- coder: does coder work\n- mesh-checker: does mesh-checker work (read-only) \
             (designed for this project; its model must read model/obj (meshes))\n- tidy: does \
             tidy work (designed for this project)\n"
        ),
        "{text}"
    );
}

#[test]
fn dispatch_may_name_the_projects_own_specialists() {
    use polywright_backend::tools::DISPATCH_SPECIALIST;
    let tool = |name: &str, parameters| ToolSpec {
        name: name.to_string(),
        description: String::new(),
        parameters,
    };
    let schema = json!({"properties": {"specialist": {"enum": ["coder"]}}});
    let tools = vec![
        tool(DISPATCH_SPECIALIST, schema.clone()),
        tool("read_file", schema.clone()),
        tool(FOLLOW_UP_TASK, schema.clone()),
    ];
    let ids = vec!["mesh-checker".to_string()];
    let out = dispatchable(&tools, &ids);
    for at in [0, 2] {
        assert_eq!(
            out[at].parameters["properties"]["specialist"]["enum"],
            json!(["coder", "mesh-checker"])
        );
    }
    assert_eq!(out[1], tools[1]);
    // A dispatch tool without a list of names is left as it is.
    let loose = vec![tool(DISPATCH_SPECIALIST, json!({"type": "object"}))];
    assert_eq!(dispatchable(&loose, &ids), loose);
}

#[test]
fn the_project_block_is_the_manifest_or_the_folder() {
    let mut manifest = ProjectManifest::named("todo");
    manifest.tools = vec!["html".to_string()];
    let text = project_block(Some(&manifest), "folder");
    assert!(text.contains("name = \"todo\""), "{text}");
    assert!(text.contains("tools = [\"html\"]"), "{text}");
    assert_eq!(project_block(None, "folder"), "folder (no manifest yet)");
}

#[test]
fn the_tasks_block_lists_the_latest_ten() {
    assert_eq!(tasks_block(&[]), "No tasks yet.");
    let mut tasks: Vec<TaskRecord> = (1..=11)
        .map(|n| task(n, TaskStatus::Succeeded, &[]))
        .collect();
    tasks.push(task(
        12,
        TaskStatus::Running { stage: None },
        &["a.js", "b.js"],
    ));
    let mut applied = task(13, TaskStatus::Cancelled, &[]);
    applied.disposition = TaskDisposition::Applied;
    tasks.push(applied);
    let mut discarded = task(14, TaskStatus::Queued, &[]);
    discarded.disposition = TaskDisposition::Discarded;
    tasks.push(discarded);
    let text = tasks_block(&tasks);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 10);
    assert_eq!(
        lines[0],
        "- Task 5 [task_5] (coder, succeeded; changes not landed): no files changed"
    );
    assert_eq!(
        lines[7],
        "- Task 12 [task_12] (coder, running; changes not landed): changed a.js, b.js"
    );
    assert_eq!(
        lines[8],
        "- Task 13 [task_13] (coder, cancelled; changes applied): no files changed"
    );
    assert_eq!(
        lines[9],
        "- Task 14 [task_14] (coder, queued; changes discarded): no files changed"
    );
}

#[test]
fn the_tasks_block_keeps_every_task_still_going_and_each_result() {
    let summarized = |n: usize, summary: &str| TaskRecord {
        result: Some(TaskResult {
            summary: summary.to_string(),
            ..TaskResult::default()
        }),
        ..task(n, TaskStatus::Succeeded, &[])
    };
    // The oldest is still running: it stays however many tasks follow.
    let mut tasks = vec![task(
        1,
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
        &[],
    )];
    tasks.push(summarized(2, "Too old to show."));
    tasks.extend((3..=11).map(|n| task(n, TaskStatus::Succeeded, &[])));
    tasks.push(summarized(
        12,
        "Added the panel.\n\n  It shows   the preview.",
    ));
    tasks.push(summarized(13, "   "));
    tasks.push(summarized(14, &"x".repeat(TASK_SUMMARY_BYTES + 10)));
    let text = tasks_block(&tasks);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "- Task 1 [task_1] (coder, running: build; changes not landed): no files changed"
    );
    assert!(!text.contains("Too old to show."), "{text}");
    assert!(
        text.contains(
            "- Task 12 [task_12] (coder, succeeded; changes not landed): no files changed\n  \
             Result: Added the panel. It shows the preview.\n- Task 13 [task_13]"
        ),
        "{text}"
    );
    assert_eq!(
        lines.last(),
        Some(&format!("  Result: {}{CUT}", "x".repeat(TASK_SUMMARY_BYTES)).as_str())
    );
    // Every task, as task_status lists them.
    assert_eq!(tasks_list(&tasks, 100).matches("\n- ").count(), 13);
}

#[test]
fn statuses_read_as_words() {
    let cases = [
        (TaskStatus::Queued, "queued"),
        (TaskStatus::Starting, "starting"),
        (
            TaskStatus::Running {
                stage: Some("test".to_string()),
            },
            "running: test",
        ),
        (TaskStatus::Running { stage: None }, "running"),
        (
            TaskStatus::NeedsAttention {
                reason: "approve".to_string(),
            },
            "needs attention: approve",
        ),
        (TaskStatus::Succeeded, "succeeded"),
        (
            TaskStatus::Failed {
                message: "boom".to_string(),
            },
            "failed: boom",
        ),
        (TaskStatus::Cancelled, "cancelled"),
    ];
    for (status, label) in cases {
        assert_eq!(status_label(&status), label);
    }
}

#[test]
fn the_decisions_block_lists_the_latest_thirty_accepted() {
    assert_eq!(decisions_block(&[]), "No decisions recorded yet.");
    assert_eq!(
        decisions_block(&[decision(1, DecisionStatus::Superseded)]),
        "No decisions recorded yet."
    );
    let mut ledger: Vec<DecisionRecord> = (1..=31)
        .map(|n| decision(n, DecisionStatus::Accepted))
        .collect();
    ledger.push(decision(32, DecisionStatus::Rejected));
    let text = decisions_block(&ledger);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 30);
    assert_eq!(lines[0], "- Decision 2: choice 2");
    assert_eq!(lines[29], "- Decision 31: choice 31");
}

#[test]
fn history_replays_model_items_and_drops_what_no_longer_parses() {
    let user = TurnItem::user("hi".to_string());
    let opaque = TurnItem::Opaque {
        item: json!({"type": "reasoning", "id": "r1"}),
    };
    let records = vec![
        text(Role::User, "hi"),
        TranscriptRecord::ModelItems {
            items: vec![
                serde_json::to_value(&user).unwrap(),
                json!({"type": "nonsense"}),
            ],
        },
        TranscriptRecord::ModelItems {
            items: vec![serde_json::to_value(&opaque).unwrap()],
        },
    ];
    assert_eq!(history(&records), vec![user, opaque]);
    assert_eq!(messages(&records).len(), 1);
}

#[test]
fn dangling_calls_are_the_ones_without_a_result() {
    let call = |id: &str| TurnItem::ToolCall {
        id: id.to_string(),
        name: "read_file".to_string(),
        arguments: json!({}),
    };
    let result = |id: &str| TurnItem::ToolResult {
        id: id.to_string(),
        output: String::new(),
        is_error: false,
    };
    let history = vec![
        TurnItem::user("go".to_string()),
        call("a"),
        call("b"),
        result("a"),
        call("c"),
    ];
    assert_eq!(dangling_calls(&history), ["b", "c"]);
}

#[test]
fn a_specialist_gets_the_users_last_three_messages() {
    let records = vec![
        text(Role::User, "one"),
        text(Role::Agent, "reply"),
        text(Role::User, "two"),
        message(
            Role::System,
            MessageContent::Notice {
                text: "note".to_string(),
                tone: polywright_core::conversation::NoticeTone::Warning,
            },
        ),
        text(Role::User, "three"),
        message(
            Role::User,
            MessageContent::Answer {
                question: polywright_core::QuestionId("q".to_string()),
                answer: polywright_core::conversation::Answer::Option(0),
            },
        ),
        text(Role::User, "four"),
    ];
    assert_eq!(latest_requests(&records), "two\n\nthree\n\nfour");
    assert_eq!(latest_requests(&[]), "");
}

fn result(id: &str, output: String) -> TurnItem {
    TurnItem::ToolResult {
        id: id.to_string(),
        output,
        is_error: false,
    }
}

fn output_of(items: &[TurnItem], id: &str) -> String {
    items
        .iter()
        .find_map(|item| match item {
            TurnItem::ToolResult { id: at, output, .. } if at == id => Some(output.clone()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn tool_results_older_than_six_rounds_are_trimmed_in_the_request() {
    let long = "a".repeat(OLD_RESULT_BYTES + 10);
    let mut history = vec![TurnItem::user("go".to_string())];
    // The oldest round has a long and a short result; then seven rounds of
    // one long result each.
    history.push(result("old-long", long.clone()));
    history.push(result("old-short", "short".to_string()));
    for round in 0..7 {
        history.push(TurnItem::ToolCall {
            id: format!("c{round}"),
            name: "read_file".to_string(),
            arguments: json!({}),
        });
        history.push(result(&format!("r{round}"), long.clone()));
    }
    let sent = trimmed(history.clone());
    let cut = format!("{}\n{TRIMMED}", "a".repeat(OLD_RESULT_BYTES));
    assert_eq!(output_of(&sent, "old-long"), cut);
    assert_eq!(output_of(&sent, "old-short"), "short");
    // r0 is the seventh round from the end; r1 to r6 are the last six.
    assert_eq!(output_of(&sent, "r0"), cut);
    for round in 1..7 {
        assert_eq!(output_of(&sent, &format!("r{round}")), long);
    }
    assert_eq!(sent.len(), history.len());
}

#[test]
fn trimming_cuts_at_a_character_boundary() {
    // Two-byte characters: byte OLD_RESULT_BYTES falls inside one of them.
    let text = format!("x{}", "é".repeat(OLD_RESULT_BYTES));
    let cut = trim(&text);
    let kept = cut.strip_suffix(&format!("\n{TRIMMED}")).unwrap();
    assert_eq!(kept, format!("x{}", "é".repeat(OLD_RESULT_BYTES / 2 - 1)));
    assert!(kept.len() <= OLD_RESULT_BYTES);
    assert_eq!(trim(""), format!("\n{TRIMMED}"));
}

fn scoped(role: Role, content: MessageContent, panel: Option<&str>) -> TranscriptRecord {
    match message(role, content) {
        TranscriptRecord::Message { mut message } => {
            message.panel = panel.map(str::to_string);
            TranscriptRecord::Message { message }
        }
        other => other,
    }
}

fn scoped_text(role: Role, text: &str, panel: Option<&str>) -> TranscriptRecord {
    scoped(
        role,
        MessageContent::Text {
            text: text.to_string(),
        },
        panel,
    )
}

fn workspace(doc: serde_json::Value, description: &str) -> WorkspaceManifest {
    WorkspaceManifest {
        views: vec![ViewSpec {
            id: "roadmap".to_string(),
            title: "Roadmap".to_string(),
            description: description.to_string(),
            doc,
            accepted: true,
            storage: Default::default(),
            error: None,
        }],
    }
}

#[test]
fn the_panel_a_message_was_asked_from_is_the_latest_user_texts() {
    assert_eq!(asked_from(&[]), None);
    let records = [
        scoped_text(Role::User, "from a panel", Some("roadmap")),
        scoped_text(Role::Agent, "reply", None),
    ];
    assert_eq!(asked_from(&records), Some("roadmap".to_string()));
    // An answer to a question is not a message written from the panel, and
    // only the user's words count.
    let answered = [
        scoped_text(Role::User, "from a panel", Some("roadmap")),
        scoped(
            Role::User,
            MessageContent::Answer {
                question: polywright_core::QuestionId("q_1".to_string()),
                answer: polywright_core::conversation::Answer::Option(0),
            },
            None,
        ),
        scoped_text(Role::System, "notice", Some("other")),
    ];
    assert_eq!(asked_from(&answered), Some("roadmap".to_string()));
    // A newer message from nowhere in particular ends the scope.
    let moved_on = [
        scoped_text(Role::User, "from a panel", Some("roadmap")),
        scoped_text(Role::User, "from the drawer", None),
    ];
    assert_eq!(asked_from(&moved_on), None);
}

#[test]
fn the_panel_block_names_the_panel_and_its_nodes() {
    let full = workspace(
        json!({
            "pipeui": 1,
            "sources": {"history": {"kind": "state", "initial": []}},
            "transforms": {"summarize": {"kind": "js"}},
            "commands": {"jest": {"argv": ["npm", "test"]}},
            "sinks": {},
        }),
        "What ships next",
    );
    assert_eq!(
        panel_block("roadmap", &full),
        "The user is asking from the panel \"roadmap\".\nTitle: Roadmap\nDescription: What ships \
         next\nNodes: sources: history (state); transforms: summarize (js); commands: jest"
    );
    let bare = workspace(json!({"pipeui": 1, "sources": []}), "");
    assert!(panel_block("roadmap", &bare).ends_with("Nodes: none"));
}

#[test]
fn a_panels_data_and_description_are_cut_to_a_small_size() {
    let id = "x".repeat(PANEL_NODES_BYTES * 2);
    let big = json!({"pipeui": 1, "sources": {id: {"kind": "state"}}});
    let text = panel_block("roadmap", &workspace(big, &"€".repeat(200)));
    let (head, data) = text.split_once("Nodes: ").unwrap();
    assert_eq!(data.len(), PANEL_NODES_BYTES + CUT.len());
    assert!(data.ends_with(CUT));
    // 400 bytes falls inside a 3-byte character, so the cut backs up to 399.
    let description = head
        .split_once("Description: ")
        .unwrap()
        .1
        .trim_end_matches('\n');
    assert_eq!(description, format!("{}{CUT}", "€".repeat(133)));
}

#[test]
fn the_panels_block_lists_every_panel_with_its_version() {
    assert_eq!(
        panels_block(&WorkspaceManifest::default(), |_| None),
        NO_PANELS
    );
    let mut all = workspace(json!({"pipeui": 1}), "");
    let mut sketch = all.views[0].clone();
    sketch.id = "sketch".to_string();
    sketch.title = "Sketch".to_string();
    sketch.accepted = false;
    sketch.storage = panel::PanelStorage::Local;
    sketch.error = Some("not JSON".to_string());
    all.views.push(sketch);
    let version = |id: &str| (id == "roadmap").then(|| "1a2b3c4d".to_string());
    assert_eq!(
        panels_block(&all, version),
        format!(
            "{PANELS_HEAD}\n- roadmap · Roadmap · 1a2b3c4d\n- sketch · Sketch · local · proposed · \
             its file is broken"
        )
    );
}

#[test]
fn a_panel_that_is_gone_is_named_by_its_id() {
    let text = panel_block("removed-panel", &WorkspaceManifest::default());
    assert_eq!(
        text,
        "The user is asking from the panel \"removed-panel\", which is not in the workspace (it \
         may have been removed)."
    );
}

#[test]
fn every_landing_state_has_words() {
    let said: Vec<&str> = [
        TaskDisposition::Pending,
        TaskDisposition::Applied,
        TaskDisposition::Discarded,
        TaskDisposition::Landed,
        TaskDisposition::Resolving,
        TaskDisposition::NeedsYou,
        TaskDisposition::Undone,
    ]
    .into_iter()
    .map(disposition_label)
    .collect();
    assert_eq!(
        said,
        [
            "not landed",
            "applied",
            "discarded",
            "landed",
            "resolving conflicts",
            "a file waits for the user",
            "undone",
        ]
    );
}

fn attachment(n: usize) -> polywright_core::conversation::Attachment {
    let blob = leviath_core::mime::Blob::new("image/png".parse().unwrap(), vec![n as u8])
        .named(format!("pic{n}.png"))
        .describe(&leviath_core::mime::MimeRegistry::builtin());
    polywright_core::conversation::Attachment {
        item: polywright_core::ItemId(format!("pic{n}")),
        name: format!("pic{n}.png"),
        path: pipeui_core::path::ProjectPath::new(&format!(
            ".polywright/local/blobs/{}",
            blob.sha256
        ))
        .unwrap(),
        blob,
    }
}

fn with_attachments(
    text: &str,
    attachments: Vec<polywright_core::conversation::Attachment>,
) -> TranscriptRecord {
    let TranscriptRecord::Message { mut message } =
        message(Role::User, MessageContent::Text { text: text.into() })
    else {
        unreachable!("message makes a message")
    };
    message.attachments = attachments;
    TranscriptRecord::Message { message }
}

#[test]
fn the_attachments_region_lists_the_latest_by_item_oldest_first() {
    assert_eq!(attachments_block(&[]), None);
    let records: Vec<TranscriptRecord> = (0..RECENT_ATTACHMENTS + 2)
        .map(|n| with_attachments("look", vec![attachment(n)]))
        .collect();
    let text = attachments_block(&records).unwrap();
    let lines: Vec<&str> = text.lines().skip(1).collect();
    assert_eq!(lines.len(), RECENT_ATTACHMENTS);
    assert!(
        lines[0].starts_with("- attachment/pic2: [image/png"),
        "{}",
        lines[0]
    );
    assert!(lines[0].ends_with("pic2.png"), "{}", lines[0]);
}

#[test]
fn the_kinds_region_adds_the_agents_that_work_on_items() {
    let mut artist = crate::tests::kinds::artist();
    assert_eq!(kinds_block("- shot (Shot)", &[]), "- shot (Shot)");
    let mut plain = artist.clone();
    plain.consumes.clear();
    plain.produces.clear();
    assert_eq!(kinds_block("- shot (Shot)", &[plain]), "- shot (Shot)");
    artist.consumes.clear();
    assert_eq!(
        kinds_block("- shot (Shot)", &[artist]),
        "- shot (Shot)\n\nThe project's agents that work on items:\n- storyboard-artist \
         (Storyboard artist): consumes nothing; produces shot.frame"
    );
}

#[test]
fn a_turn_with_a_picture_asks_the_models_input_types_and_reads_from_the_cache() {
    use crate::tests::kinds::*;
    use crate::tests::support::Rig;
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.on_models(Ok(vec![muse()]));
    let unit = rig.unit();
    let pic = attachment(1);
    unit.service.store.put_blob(&pic.blob.sha256, &[1]).unwrap();
    let records = [
        with_attachments("what is this, next to @character/mira?", vec![pic.clone()]),
        TranscriptRecord::ModelItems {
            items: vec![
                serde_json::to_value(TurnItem::User {
                    text: "what is this?".into(),
                    parts: vec![pic.part()],
                })
                .unwrap(),
            ],
        },
    ];
    let agent = unit
        .service
        .agent(polywright_core::conversation::ConversationKind::ProjectAgent);
    let turn = request(&unit.service, agent, &records, CancelToken::new());
    assert_eq!(turn.input_types, muse().input_types);
    let names: Vec<&str> = turn.context.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "project",
            "kinds",
            "media",
            "files",
            "decisions",
            "tasks",
            "panels",
            "attachments",
            "focus"
        ]
    );
    // The story's kinds keep pictures and clips: the media region says who
    // makes and reads them, and never to make them as text.
    let media = &turn.context[2];
    let media = format!("{media:?}");
    assert!(media.contains("Never make media"), "{media}");
    assert_eq!(turn.blobs.fetch(&pic.blob).as_deref(), Some(&[1u8][..]));
    let sheet = crate::tests::kinds::part("sheet", "art/mira.png", "image/png", b"mira").blob;
    assert_eq!(turn.blobs.fetch(&sheet).as_deref(), Some(&b"mira"[..]));
    let plain = [message(
        Role::User,
        MessageContent::Text { text: "hi".into() },
    )];
    let text_only = request(&unit.service, agent, &plain, CancelToken::new());
    assert!(
        text_only.input_types.is_empty(),
        "never asked for text alone"
    );
}
