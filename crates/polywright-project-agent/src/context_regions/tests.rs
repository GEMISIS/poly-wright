//! The regions' shapes, keys and budgets.

use leviath_core::region::Volatility;
use polywright_backend::region_text;
use polywright_core::capability::{ContentNeed, Direction};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::Role;
use polywright_core::specialist::SPECIALIST_SCHEMA;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::workspace::ViewSpec;
use serde_json::json;

use super::*;
use crate::tests::records::{about_file, attachment, decision, task, text, with_attachments};
use crate::tests::support::catalog;

/// The texts of `region`'s entries, by key.
fn entries(region: &Region) -> Vec<(String, String)> {
    region
        .content
        .iter()
        .map(|entry| {
            let key = entry.key.clone().unwrap_or_default();
            (key, entry.content.to_string())
        })
        .collect()
}

fn mine(id: &str, needs: Vec<ContentNeed>, read_only: bool) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: id.to_string(),
        name: id.to_string(),
        description: format!("does {id} work"),
        read_only,
        focus: None,
        needs,
        regions: Vec::new(),
        model_reason: String::new(),
        route: None,
        graph: json!({}),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
        consumes: Vec::new(),
        produces: Vec::new(),
    }
}

use crate::leviath_agents::listing::Installed;

#[test]
fn the_specialists_region_lists_the_built_in_ones_then_the_projects_own() {
    let catalog = catalog();
    let obj = ContentNeed {
        purpose: None,
        mime: "model/stl".to_string(),
        direction: Direction::Read,
        why: "meshes".to_string(),
    };
    let region = specialists_region(
        &catalog.specialists,
        &[
            mine("mesh-checker", vec![obj], true),
            mine("tidy", Vec::new(), false),
        ],
        &Installed::Listed(Vec::new()),
    );
    assert_eq!(region.name, SPECIALISTS);
    assert_eq!(region.kind, RegionKind::Pinned);
    assert_eq!(region.volatility, Volatility::Stable);
    assert_eq!(region.max_tokens, SPECIALISTS_TOKENS);
    assert_eq!(
        region_text(&region),
        "- coder: does coder work\n- investigator: does investigator work (read-only)\n\
         - scaffolder: does scaffolder work\n- mesh-checker: does mesh-checker work (read-only) \
         (designed for this project; its model must read model/stl (meshes))\n- tidy: does \
         tidy work (designed for this project)"
    );
    // While what Leviath has installed isn't read yet, it says so, never
    // that there are none.
    let unread = specialists_region(&catalog.specialists, &[], &Installed::NotLoaded);
    let text = region_text(&unread);
    assert!(text.ends_with(crate::leviath_agents::NOT_LOADED), "{text}");
    let failed = specialists_region(&catalog.specialists, &[], &Installed::Unreadable);
    let failed = region_text(&failed);
    assert!(failed.contains("couldn't be read from Leviath"), "{failed}");
    assert!(!failed.contains("not loaded yet"), "{failed}");
    assert!(Installed::Unreadable.listed().is_empty());
    assert!(text.contains("not loaded yet"), "{text}");
}

#[test]
fn the_preferences_region_says_them_in_words() {
    let preferences = policy::effective_preferences(None, &Default::default());
    let region = preferences_region(&preferences);
    assert_eq!(region.name, PREFERENCES);
    assert_eq!(region.kind, RegionKind::Pinned);
    assert_eq!(region.volatility, Volatility::Stable);
    assert_eq!(region.max_tokens, PREFERENCES_TOKENS);
    assert_eq!(region_text(&region), policy::describe(&preferences));
}

#[test]
fn the_decisions_region_keeps_the_latest_thirty_accepted_by_id() {
    let empty = decisions_region(&[decision(1, DecisionStatus::Superseded)]);
    assert_eq!(empty.name, DECISIONS);
    assert_eq!(
        empty.kind,
        RegionKind::HashMap {
            max_entries: Some(RECENT_DECISIONS)
        }
    );
    assert_eq!(empty.volatility, Volatility::Grows);
    assert_eq!(empty.max_tokens, DECISIONS_TOKENS);
    assert_eq!(empty.description.as_deref(), Some(DECISIONS_HOLD));
    assert_eq!(empty.entry_count(), 0);
    let mut ledger: Vec<DecisionRecord> = (1..=31)
        .map(|n| decision(n, DecisionStatus::Accepted))
        .collect();
    ledger.push(decision(32, DecisionStatus::Rejected));
    let region = decisions_region(&ledger);
    let kept = entries(&region);
    assert_eq!(kept.len(), RECENT_DECISIONS);
    assert_eq!(kept[0], ("dec_2".into(), "Decision 2: choice 2".into()));
    assert_eq!(kept[29], ("dec_31".into(), "Decision 31: choice 31".into()));
}

#[test]
fn the_decisions_budget_evicts_the_oldest() {
    let mut ledger: Vec<DecisionRecord> = (1..=3)
        .map(|n| decision(n, DecisionStatus::Accepted))
        .collect();
    ledger[0].choice = "x".repeat(DECISIONS_TOKENS * 4 - 100);
    ledger[1].choice = "y".repeat(400);
    let region = decisions_region(&ledger);
    assert_eq!(region.keys(), ["dec_2", "dec_3"]);
    assert!(region.current_tokens <= DECISIONS_TOKENS);
}

#[test]
fn the_tasks_region_lists_those_going_first_then_the_latest_finished() {
    let (empty, pointers) = tasks_region(&[], RECENT_TASKS, &[]);
    assert_eq!(empty.name, TASKS);
    assert_eq!(empty.kind, RegionKind::HashMap { max_entries: None });
    assert_eq!(empty.volatility, Volatility::Rewritten);
    assert_eq!(empty.max_tokens, TASKS_TOKENS);
    assert_eq!(empty.description.as_deref(), Some(TASKS_HOLD));
    assert!(empty.describe_in_prompt);
    assert_eq!(empty.entry_count(), 0);
    assert!(pointers.is_empty());
    // The oldest is still running: it stays however many tasks follow.
    let mut tasks = vec![task(
        1,
        TaskStatus::Running {
            stage: Some("build".into()),
        },
        &[],
    )];
    tasks.extend((2..=12).map(|n| task(n, TaskStatus::Succeeded, &[])));
    tasks.push(task(13, TaskStatus::Queued, &["a.js"]));
    let (region, _) = tasks_region(&tasks, RECENT_TASKS, &[]);
    let keys = region.keys();
    assert_eq!(keys.len(), 2 + RECENT_TASKS);
    assert_eq!(keys[..2], ["task_1", "task_13"]);
    assert_eq!(keys[2], "task_3");
    assert_eq!(keys.last(), Some(&"task_12"));
    assert_eq!(
        entries(&region)[0].1,
        "- Task 1 [task_1] (coder, running: build; changes not landed): no files changed"
    );
    // Those going are sticky, the finished ones not.
    let sticky: Vec<bool> = region.content.iter().map(|entry| entry.sticky).collect();
    assert_eq!(sticky[..3], [true, true, false]);
    // More of them when the agent asked for every task.
    assert_eq!(tasks_region(&tasks, 100, &[]).0.entry_count(), 13);
}

fn report(call: &str, task: &str, text: &str) -> Report {
    Report {
        call: call.to_string(),
        task: task.to_string(),
        text: text.to_string(),
    }
}

#[test]
fn a_task_report_replaces_its_line_in_place_and_leaves_a_pointer() {
    let tasks: Vec<TaskRecord> = (1..=3)
        .map(|n| task(n, TaskStatus::Succeeded, &[]))
        .collect();
    let reports = [
        report("c1", "task_2", "Task 2 in full"),
        report("c2", "task_0", "An older task in full"),
    ];
    let (region, pointers) = tasks_region(&tasks, 2, &reports);
    assert_eq!(
        entries(&region),
        [
            ("task_2".into(), "Task 2 in full".into()),
            ("task_3".into(), tasks_line(&tasks[2])),
            ("task_0".into(), "An older task in full".into()),
        ]
    );
    assert_eq!(pointers.len(), 2);
    assert!(
        pointers["c1"]
            .starts_with("[output (4 tokens) is in your context under the 'tasks' heading"),
        "{}",
        pointers["c1"]
    );
    assert!(pointers["c2"].ends_with("Preview: An older task in full]"));
}

fn tasks_line(task: &TaskRecord) -> String {
    crate::context::task_line(task)
}

#[test]
fn the_tasks_budget_evicts_the_oldest_finished_never_one_going() {
    let summarized = |n: usize, status: TaskStatus| TaskRecord {
        result: Some(TaskResult {
            summary: "z".repeat(crate::context::TASK_SUMMARY_BYTES),
            ..TaskResult::default()
        }),
        ..task(n, status, &[])
    };
    let going = |n| {
        summarized(
            n,
            TaskStatus::Running {
                stage: Some("s".repeat(TASKS_TOKENS)),
            },
        )
    };
    // Two long lines going, and finished ones that don't all fit beside them.
    let mut tasks = vec![going(1)];
    tasks.extend((2..=40).map(|n| summarized(n, TaskStatus::Succeeded)));
    tasks.push(going(41));
    // A report for a finished one, larger than all the room the going ones
    // leave: cut to that room, and still never evicting one going.
    let reports = [report("c1", "task_40", &"r".repeat(TASKS_TOKENS * 4))];
    let (region, pointers) = tasks_region(&tasks, 100, &reports);
    let keys = region.keys();
    assert_eq!(keys, ["task_1", "task_41", "task_40"]);
    assert!(region.current_tokens <= TASKS_TOKENS);
    assert!(
        pointers["c1"].starts_with("[output was too large for context region 'tasks'"),
        "{}",
        pointers["c1"]
    );
    let (region, _) = tasks_region(&tasks, 100, &[]);
    let keys = region.keys();
    assert_eq!(keys[..2], ["task_1", "task_41"]);
    assert!(keys.len() < 41, "{keys:?}");
    assert_eq!(keys.last(), Some(&"task_40"));
    assert!(region.current_tokens <= TASKS_TOKENS);
}

fn view(id: &str, title: &str) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: title.to_string(),
        description: String::new(),
        doc: json!({"pipeui": 1}),
        accepted: true,
        storage: Default::default(),
        error: None,
    }
}

#[test]
fn the_panels_region_holds_each_panel_under_its_id() {
    let empty = panels_region(&WorkspaceManifest::default(), |_| None);
    assert_eq!(empty.name, PANELS);
    assert_eq!(empty.kind, RegionKind::HashMap { max_entries: None });
    assert_eq!(empty.volatility, Volatility::Rewritten);
    assert_eq!(empty.max_tokens, PANELS_TOKENS);
    assert_eq!(empty.description.as_deref(), Some(PANELS_HOLD));
    assert_eq!(empty.entry_count(), 0);
    let mut sketch = view("sketch", "Sketch");
    sketch.accepted = false;
    sketch.storage = panel::PanelStorage::Local;
    sketch.error = Some("not JSON".to_string());
    let workspace = WorkspaceManifest {
        views: vec![view("roadmap", "Roadmap"), sketch],
    };
    let version = |id: &str| (id == "roadmap").then(|| "1a2b3c4d".to_string());
    assert_eq!(
        entries(&panels_region(&workspace, version)),
        [
            ("roadmap".into(), "Roadmap · 1a2b3c4d".into()),
            (
                "sketch".into(),
                "Sketch · local · proposed · its file is broken".into()
            ),
        ]
    );
}

#[test]
fn the_attachments_region_keeps_the_latest_by_item() {
    assert!(attachments_region(&[text(Role::User, "hi")]).is_none());
    let records: Vec<TranscriptRecord> = (0..RECENT_ATTACHMENTS + 2)
        .map(|n| with_attachments("look", vec![attachment(n)]))
        .collect();
    let region = attachments_region(&records).unwrap();
    assert_eq!(region.name, ATTACHMENTS);
    assert_eq!(
        region.kind,
        RegionKind::HashMap {
            max_entries: Some(RECENT_ATTACHMENTS)
        }
    );
    assert_eq!(region.volatility, Volatility::Grows);
    assert_eq!(region.max_tokens, ATTACHMENTS_TOKENS);
    assert_eq!(region.description.as_deref(), Some(ATTACHMENTS_HOLD));
    let kept = entries(&region);
    assert_eq!(kept.len(), RECENT_ATTACHMENTS);
    assert_eq!(kept[0].0, "attachment/pic2");
    assert!(kept[0].1.starts_with("[image/png"), "{}", kept[0].1);
    assert!(kept[0].1.ends_with("pic2.png"), "{}", kept[0].1);
}

#[test]
fn a_file_reference_is_kept_under_its_path_and_lines() {
    let whole = FileContext::whole("README.md");
    let lines = FileContext::selected("src/a.rs", (3, 9), "let a = 1;\n");
    assert_eq!(file_ref_key(&whole), "README.md");
    assert_eq!(file_ref_key(&lines), "src/a.rs:3-9");
}

#[test]
fn the_file_refs_region_holds_what_the_user_selected() {
    assert!(file_refs_region(&[text(Role::User, "hi")]).is_none());
    let records = [
        about_file("Summarize it", FileContext::whole("README.md")),
        about_file(
            "Fix it",
            FileContext::selected("README.md", (2, 5), "```sh\nls\n```\n"),
        ),
        // Asked again about the same lines: the newer replaces the older.
        about_file(
            "And now?",
            FileContext::selected("README.md", (2, 5), "ls -la\n"),
        ),
    ];
    let region = file_refs_region(&records).unwrap();
    assert_eq!(region.name, FILE_REFS);
    assert_eq!(
        region.kind,
        RegionKind::HashMap {
            max_entries: Some(RECENT_FILE_REFS)
        }
    );
    assert_eq!(region.volatility, Volatility::Grows);
    assert_eq!(region.max_tokens, FILE_REFS_TOKENS);
    assert_eq!(region.description.as_deref(), Some(FILE_REFS_HOLD));
    assert_eq!(
        entries(&region),
        [
            (
                "README.md".into(),
                "The whole of `README.md`, open in the editor; read_file reads it.".into()
            ),
            (
                "README.md:2-5".into(),
                "Lines 2-5 of `README.md`, selected in the editor:\n```\nls -la\n```".into()
            ),
        ]
    );
    // A selection holding a fence is fenced with a longer one.
    let fenced = file_ref(&FileContext::selected("a.md", (1, 3), "```sh\nls\n```"));
    assert_eq!(
        fenced,
        "Lines 1-3 of `a.md`, selected in the editor:\n````\n```sh\nls\n```\n````"
    );
}

#[test]
fn a_media_file_is_said_to_be_one_and_the_part_it_is_leaving_who_changes_it_to_origin() {
    let part = polywright_core::conversation::FilePart {
        item: "sprite/hero".to_owned(),
        slot: "sheet".to_owned(),
    };
    let owned = file_ref(&FileContext::media("art/hero.png", "image/png", Some(part)));
    // Who changes it is the `origin` line's to say: a change that keeps
    // the rest is the media editor's, not the part's maker's alone.
    assert_eq!(
        owned,
        "The whole of `art/hero.png`, open in the editor: a picture (image/png), which \
         read_file can't read as text. It is the `sheet` part of the item `sprite/hero`."
    );
    let loose = file_ref(&FileContext::media("sfx/jump.wav", "audio/wav", None));
    assert_eq!(
        loose,
        "The whole of `sfx/jump.wav`, open in the editor: a sound (audio/wav), which read_file \
         can't read as text. It is no item's part. Look at it with a tool that reads sounds, if \
         yours do."
    );
    for said in [owned, loose] {
        assert!(!said.contains("agent that makes"), "{said}");
        assert!(!said.contains("To change it"), "{said}");
    }
    // A type its name doesn't say is a media file.
    let odd = file_ref(&FileContext::media("clips/take", "video/mp4", None));
    assert!(odd.contains("a media file (video/mp4)"), "{odd}");
}

#[test]
fn the_file_refs_region_keeps_the_latest_eight() {
    let records: Vec<TranscriptRecord> = (0..RECENT_FILE_REFS + 1)
        .map(|n| about_file("this?", FileContext::whole(&format!("f{n}.md"))))
        .collect();
    let region = file_refs_region(&records).unwrap();
    assert_eq!(region.entry_count(), RECENT_FILE_REFS);
    assert_eq!(region.keys()[0], "f1.md");
}

#[test]
fn the_origin_region_holds_each_entry_and_rolls_off_the_oldest() {
    assert!(origin_region(Vec::new()).is_none());
    let region = origin_region(vec!["from the panel".into(), "left out".into()]).unwrap();
    assert_eq!(region.name, ORIGIN);
    assert_eq!(region.kind, RegionKind::Temporary);
    assert_eq!(region.volatility, Volatility::Rewritten);
    assert_eq!(region.max_tokens, ORIGIN_TOKENS);
    assert_eq!(region.description.as_deref(), Some(ORIGIN_HOLDS));
    assert!(region.describe_in_prompt);
    assert_eq!(region_text(&region), "from the panel\n\nleft out");
    // Past its budget the oldest rolls off; one larger than it is left out.
    let half = "p".repeat(ORIGIN_TOKENS * 2);
    let full = origin_region(vec![half.clone(), half.clone(), "last".into()]).unwrap();
    assert_eq!(region_text(&full), format!("{half}\n\nlast"));
    let huge = origin_region(vec!["x".repeat(ORIGIN_TOKENS * 5), "kept".into()]).unwrap();
    assert_eq!(region_text(&huge), "kept");
}
