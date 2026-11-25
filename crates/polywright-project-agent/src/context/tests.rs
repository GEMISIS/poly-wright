//! Context assembly's pure parts.

use polywright_core::conversation::{FileContext, MessageContent, Role};
use polywright_core::manifest::ProjectManifest;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use serde_json::json;

use super::*;
use crate::tests::records::{about_file, asked, attachment, message, task, text, with_attachments};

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
fn run_names_the_project_s_own_agents_and_is_left_out_while_there_are_none() {
    use polywright_backend::tools::RUN;
    let catalog = polywright_agents::catalog();
    let tools = &catalog.project_agent.tools;
    let ids = vec!["storyboard-artist".to_string(), "composer".to_string()];
    let out = dispatchable(tools, &ids);
    let run = out.iter().find(|tool| tool.name == RUN).unwrap();
    let named = json!(["storyboard-artist", "composer"]);
    assert_eq!(run.parameters["properties"]["agent"]["enum"], named);
    let then = &run.parameters["properties"]["then"]["items"]["properties"];
    assert_eq!(then["agent"]["enum"], named);
    let none = dispatchable(tools, &[]);
    assert!(none.iter().all(|tool| tool.name != RUN));
    assert_eq!(none.len() + 1, tools.len());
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
fn the_task_list_keeps_every_task_still_going_and_each_result() {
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
    assert_eq!(tasks_list(&[], 10), "No tasks yet.");
    let text = tasks_list(&tasks, 10);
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
        thought_signature: None,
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
fn the_request_is_every_user_message_since_the_last_task_and_the_rest_is_earlier() {
    let started = |n: &str| {
        message(
            Role::System,
            MessageContent::TaskStarted {
                task: polywright_core::TaskId(n.to_string()),
                specialist: "panel_designer".to_string(),
                title: "t".to_string(),
            },
        )
    };
    // A short reply to a clarifying question is a peer of what it answers:
    // both are the request, and nothing is earlier.
    let mut records = vec![
        text(Role::User, "Make a panel"),
        text(Role::Agent, "Which one?"),
        message(
            Role::User,
            MessageContent::Answer {
                question: polywright_core::QuestionId("q".to_string()),
                answer: polywright_core::conversation::Answer::Option(0),
            },
        ),
        text(Role::User, "the enemy one"),
    ];
    let first = requests(&records);
    assert_eq!(first.latest, "Make a panel\n\nthe enemy one");
    assert_eq!(first.earlier, "");
    assert_eq!(first.text(), first.latest);
    // A task started for them; what comes after is the next request, and
    // they are earlier context, the last two of them.
    records.insert(0, text(Role::User, "zero"));
    records.push(started("1"));
    records.push(text(Role::User, "Now a files panel"));
    let next = requests(&records);
    assert_eq!(next.latest, "Now a files panel");
    assert_eq!(next.earlier, "Make a panel\n\nthe enemy one");
    assert_eq!(
        next.text(),
        format!("Now a files panel\n\n{EARLIER_CONTEXT}\n\nMake a panel\n\nthe enemy one")
    );
    assert_eq!(
        next.around("Now a files panel, with sizes"),
        format!(
            "Now a files panel, with sizes\n\n{EARLIER_CONTEXT}\n\nMake a panel\n\nthe enemy one"
        )
    );
    // A second task started in the same turn still has its message.
    records.push(started("2"));
    records.push(started("3"));
    assert_eq!(requests(&records).latest, "Now a files panel");
    // At most six messages make a request.
    let many: Vec<_> = (1..=8).map(|n| text(Role::User, &n.to_string())).collect();
    assert_eq!(requests(&many).latest, "3\n\n4\n\n5\n\n6\n\n7\n\n8");
    assert_eq!(requests(&[]), Requests::default());
}

#[test]
fn a_model_named_only_before_the_last_task_is_not_asked_for() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let id = polywright_core::ConversationId("conv_said".to_string());
    let records = vec![
        text(Role::User, "Use lyria-3 for the music"),
        message(
            Role::System,
            MessageContent::TaskStarted {
                task: polywright_core::TaskId("t1".to_string()),
                specialist: "coder".to_string(),
                title: "t".to_string(),
            },
        ),
        text(Role::User, "Make me a composer agent"),
    ];
    unit.service.state().conversations.insert(
        id.clone(),
        crate::conversation::Conversation {
            records,
            ..Default::default()
        },
    );
    assert_eq!(unit.service.said_by_user(&id), "Make me a composer agent");
    let gone = polywright_core::ConversationId("conv_gone".to_string());
    assert_eq!(unit.service.said_by_user(&gone), "");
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
            thought_signature: None,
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
fn a_turn_with_a_picture_reads_its_bytes_from_the_cache() {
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
    let names: Vec<&str> = turn.context.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "project",
            "kinds",
            "media",
            "specialists",
            "preferences",
            "decisions",
            "attachments",
            "files",
            "panels",
            "tasks",
            "focus",
            "file_reads",
            "panel_reads",
            "checks",
        ]
    );
    // The story's kinds keep pictures and clips: the media region says who
    // makes and reads them, and never to make them as text.
    let media = &turn.context[2];
    let media = format!("{media:?}");
    assert!(media.contains("Never make media"), "{media}");
    assert_eq!(turn.blobs.fetch(&pic.blob).as_deref(), Some(&[1u8][..]));
    let picture = crate::tests::support::png();
    let sheet = crate::tests::kinds::part("sheet", "art/mira.png", "image/png", &picture).blob;
    assert_eq!(turn.blobs.fetch(&sheet).as_deref(), Some(&picture[..]));
}

/// The region `name` of `turn`.
fn region<'a>(turn: &'a TurnRequest, name: &str) -> &'a Region {
    turn.context
        .iter()
        .find(|region| region.name == name)
        .unwrap_or_else(|| panic!("no {name} region"))
}

/// The keys `turn`'s region `name` holds.
fn keys(turn: &TurnRequest, name: &str) -> Vec<String> {
    region(turn, name)
        .keys()
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Model items, as the transcript records them.
fn recorded(items: &[TurnItem]) -> TranscriptRecord {
    TranscriptRecord::ModelItems {
        items: items
            .iter()
            .map(|item| serde_json::to_value(item).unwrap())
            .collect(),
    }
}

#[test]
fn the_instructions_are_the_agents_own_and_the_rest_is_in_regions_stable_first() {
    use leviath_core::context::assemble_system;
    use polywright_core::conversation::{ConversationKind, CreatorMode};
    use polywright_core::decision::DecisionStatus;
    use polywright_core::store::StateStore;

    use crate::tests::records::decision;
    use crate::tests::support::{Rig, block};
    let rig = Rig::new(Vec::new());
    crate::tests::kinds::with_story(&rig);
    let accepted = decision(1, DecisionStatus::Accepted);
    rig.store.inner.append_decision(&accepted).unwrap();
    let unit = rig.unit();
    // Probed: the backend keeps no blueprints, so nothing is said of them.
    unit.service.probe_backend();
    let selected = FileContext::selected("a.md", (1, 2), "one\ntwo\n");
    let records = [
        with_attachments("look", vec![attachment(1)]),
        about_file("Why?", selected),
    ];
    let agent = unit.service.agent(ConversationKind::ProjectAgent);
    let turn = request(&unit.service, agent, &records, CancelToken::new());
    assert_eq!(turn.instructions, "You are the Project Agent.");
    assert_eq!(
        block(&turn, "specialists"),
        "- coder: does coder work\n- investigator: does investigator work (read-only)\n\
         - scaffolder: does scaffolder work"
    );
    assert_eq!(keys(&turn, "decisions"), ["dec_1"]);
    // Laid out the way they are sent: stable first, then what grows, then
    // what is rewritten, the per-message origin last of all; empty ones are
    // left out.
    let assembly = assemble_system(&turn.context, |_, _| {});
    let mut order: Vec<&str> = assembly
        .blocks
        .iter()
        .map(|block| block.region.as_str())
        .collect();
    order.dedup();
    assert_eq!(
        order,
        [
            "project",
            "kinds",
            "media",
            "specialists",
            "preferences",
            "decisions",
            "attachments",
            "file_refs",
            "files",
            "origin",
        ]
    );
    // The same turn again lays out the same prefix, for the provider's cache.
    let again = request(&unit.service, agent, &records, CancelToken::new());
    let next = assemble_system(&again.context, |_, _| {});
    assert_eq!(next.block_hashes[..5], assembly.block_hashes[..5]);

    // A creator dispatches nothing, so it has no specialists, but it is told
    // the user's preferences.
    let creator = unit
        .service
        .agent(ConversationKind::Creator(CreatorMode::NewProject));
    let turn = request(&unit.service, creator, &records, CancelToken::new());
    assert_eq!(turn.instructions, "You are the Project Creator.");
    let names: Vec<&str> = turn.context.iter().map(|r| r.name.as_str()).collect();
    assert!(!names.contains(&"specialists"), "{names:?}");
    assert!(names.contains(&"preferences"), "{names:?}");
}

#[test]
fn where_the_latest_message_was_written_is_its_origin() {
    use crate::tests::support::{Rig, block};
    let rig = Rig::new(Vec::new());
    let unit = rig.unit();
    let board = workspace(json!({"pipeui": 1}), "Art");
    unit.service.store.save_workspace(&board).unwrap();
    let records = [asked("make it brighter", |message| {
        message.panel = Some("roadmap".to_string());
        message.file = Some(Box::new(FileContext::whole("notes.md")));
    })];
    let agent = unit.service.agent(Default::default());
    let turn = request(&unit.service, agent, &records, CancelToken::new());
    let origin = block(&turn, "origin");
    assert!(
        origin.starts_with("The user is asking from the panel \"roadmap\".\nTitle: Roadmap"),
        "{origin}"
    );
    assert!(
        origin.ends_with(
            "\n\nThe user is asking from the editor, about `notes.md`: it is in [file_refs] → \
             ### [notes.md]."
        ),
        "{origin}"
    );
    assert_eq!(keys(&turn, "file_refs"), ["notes.md"]);
    assert_eq!(keys(&turn, "panels"), ["roadmap"]);
    // Nothing to say about a message written from nowhere in particular.
    let hi = [text(Role::User, "hi")];
    let plain = request(&unit.service, agent, &hi, CancelToken::new());
    assert!(plain.context.iter().all(|region| region.name != "origin"));
}

#[test]
fn tool_results_land_in_their_regions_and_leave_a_pointer() {
    use polywright_backend::tools::{READ_FILE, SAVE_ITEM, TASK_STATUS};
    use polywright_core::store::StateStore;

    use crate::tests::support::{Rig, block, call};
    let rig = Rig::new(Vec::new());
    crate::tests::kinds::with_story(&rig);
    let finished = task(7, TaskStatus::Succeeded, &["a.js"]);
    rig.store.inner.save_task(&finished).unwrap();
    let unit = rig.unit();
    let records = [recorded(&[
        TurnItem::user("what changed?"),
        call("c1", READ_FILE, json!({"path": "index.html"})),
        result("c1", "1: <h1>Todo</h1>".to_string()),
        call("c2", TASK_STATUS, json!({"task": "task_7"})),
        result("c2", "a report".to_string()),
        call("c3", SAVE_ITEM, json!({"kind": "shot", "item": "opening"})),
        result("c3", "Saved shot/opening.".to_string()),
        call("c4", TASK_STATUS, json!({"task": "task_404"})),
        TurnItem::ToolResult {
            id: "c4".to_string(),
            output: "No such task".to_string(),
            is_error: true,
        },
    ])];
    let agent = unit.service.agent(Default::default());
    let turn = request(&unit.service, agent, &records, CancelToken::new());
    assert_eq!(block(&turn, "file_reads"), "1: <h1>Todo</h1>");
    let read = output_of(&turn.history, "c1");
    assert!(
        read.starts_with("[output (4 tokens) is in your context under the 'file_reads' heading"),
        "{read}"
    );
    // The task's whole report replaces its line.
    let tasks = region(&turn, "tasks");
    let report = tasks.get_by_key("task_7").unwrap().content.to_string();
    assert_eq!(report, "a report");
    assert_ne!(report, task_line(&finished));
    let pointed = output_of(&turn.history, "c2");
    assert!(
        pointed.contains("under the 'tasks' heading") && pointed.ends_with("Preview: a report]"),
        "{pointed}"
    );
    // A call that failed stays as it was.
    assert_eq!(output_of(&turn.history, "c4"), "No such task");
    assert!(tasks.get_by_key("task_404").is_none());
    // The item saved is in focus, as it is now.
    let focus = region(&turn, "focus");
    let opening = focus
        .get_by_key("shot/opening")
        .unwrap()
        .content
        .to_string();
    assert!(opening.contains("(you saved it)"), "{opening}");
    let saved = output_of(&turn.history, "c3");
    assert!(
        saved.starts_with("Saved shot/opening.\n[It is in your context"),
        "{saved}"
    );
}

#[test]
fn asking_for_every_task_lists_more_of_them() {
    use polywright_backend::tools::TASK_STATUS;
    use polywright_core::store::StateStore;

    use crate::tests::support::{Rig, call};
    let rig = Rig::new(Vec::new());
    for n in 0..RECENT_TASKS + 2 {
        let done = task(n, TaskStatus::Succeeded, &[]);
        rig.store.inner.save_task(&done).unwrap();
    }
    let unit = rig.unit();
    let agent = unit.service.agent(Default::default());
    let plain = request(&unit.service, agent, &[], CancelToken::new());
    assert_eq!(region(&plain, "tasks").entry_count(), RECENT_TASKS);
    let records = [recorded(&[
        TurnItem::user("list them all"),
        call("all", TASK_STATUS, json!({})),
        result("all", "every task".to_string()),
    ])];
    let turn = request(&unit.service, agent, &records, CancelToken::new());
    assert_eq!(region(&turn, "tasks").entry_count(), RECENT_TASKS + 2);
    assert_eq!(
        output_of(&turn.history, "all"),
        "[The tasks are in your context under [tasks], as they are now.]"
    );
}

#[test]
fn the_latest_file_asked_about_is_the_latest_user_texts() {
    assert_eq!(latest_file(&[]), None);
    let file = FileContext::whole("a.md");
    let records = [about_file("this?", file.clone()), text(Role::Agent, "yes")];
    assert_eq!(latest_file(&records), Some(file.clone()));
    assert_eq!(
        file_line(&file),
        "The user is asking from the editor, about `a.md`: it is in [file_refs] → ### [a.md]."
    );
    let moved_on = [about_file("this?", file), text(Role::User, "and?")];
    assert_eq!(latest_file(&moved_on), None);
    // An item's part names the item and the part, which focus holds.
    let part = polywright_core::conversation::FilePart {
        item: "sprite/hero".to_owned(),
        slot: "sheet".to_owned(),
    };
    let sheet = FileContext::media("art/hero.png", "image/png", Some(part));
    assert_eq!(
        file_line(&sheet),
        "The user is asking from the editor, about `art/hero.png`: it is in [file_refs] → ### \
         [art/hero.png]. It is the `sheet` part of `sprite/hero`: what they ask of it is that \
         part's agent's work."
    );
}

#[test]
fn a_task_line_names_twenty_changed_files_and_counts_the_rest() {
    let paths: Vec<String> = (0..5774).map(|n| format!("build/f{n}")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let line = task_line(&task(1, TaskStatus::Succeeded, &paths));
    assert!(line.contains("build/f19, and 5754 more"), "{line}");
    assert!(!line.contains("build/f20"), "{line}");
}
