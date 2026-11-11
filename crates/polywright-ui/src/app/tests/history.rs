//! History: what tasks landed, newest first, their files and diffs, and
//! confirmed Undo, Land anyway and Try again.

use eframe::egui;
use polywright_core::task::{
    ChangedFile, FileChange, TaskDisposition, TaskLanding, TaskRecord, TaskResult,
};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{
    call, conflicted_task, finished_task, in_conv, land_record, landed_task, open_conflict, task,
    task_at, time,
};
use crate::views::diff_view::{DIFF_FAILED, NO_FILES, hunk_starts, line_colors, rows};
use crate::views::history::{NO_HISTORY, PICK_TASK, UNKNOWN_TASK, entries, landed_line, when};
use crate::views::landing::{
    LAND_ANYWAY, LAND_ANYWAY_BUTTON, LAND_NOTE, TRY_AGAIN, UNDO, UNDO_BUTTON, UNDO_NOTE,
    land_title, undo_title,
};
use polywright_core::spend::CallLedger;

fn id(name: &str) -> TaskId {
    TaskId(name.to_string())
}

const DIFF: &str = "diff --git a/app.js b/app.js\n--- a/app.js\n+++ b/app.js\n@@ -1,2 +1,2 @@\n same line\n-old line\n+new line\n";

/// A loaded rig on History with `tasks` and what landed, the drawer closed.
fn history_with(tasks: Vec<TaskRecord>, landed: Vec<polywright_core::landing::LandRecord>) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Tasks(tasks));
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("History");
    // Opening History asks for it; the worker answers.
    rig.emit(Event::History(landed));
    rig.harness.run();
    rig.commands();
    rig
}

fn failed(id: &str, title: &str) -> TaskRecord {
    task(
        id,
        title,
        TaskStatus::Failed {
            message: "The tests failed.".to_string(),
        },
    )
}

#[test]
fn landed_tasks_come_newest_first_with_the_ones_still_settling() {
    let _trace = tracing_guard();
    let mut undone = land_record("u", 40, &["old.md"]);
    undone.undone = true;
    let resolving = conflicted_task(
        "r",
        "Resolving",
        TaskDisposition::Resolving,
        vec![open_conflict("a.ts", None), open_conflict("b.ts", None)],
    );
    let needs = conflicted_task(
        "n",
        "Needs you",
        TaskDisposition::NeedsYou,
        vec![open_conflict("App.tsx", Some("Both rewrote the header."))],
    );
    let records = vec![
        landed_task("l1", "Older", &["a.js"]),
        landed_task("l2", "Newer", &["b.js", "c.js"]),
        TaskRecord {
            disposition: TaskDisposition::Undone,
            ..landed_task("u", "Undone one", &["old.md"])
        },
        task_at("w", "Working", TaskStatus::Running { stage: None }, 90),
        TaskRecord {
            created_at: time(70).into(),
            ..resolving
        },
        TaskRecord {
            created_at: time(60).into(),
            ..needs
        },
        task_at(
            "f",
            "Broke",
            TaskStatus::Failed {
                message: "x".to_string(),
            },
            50,
        ),
    ];
    let landed = vec![
        land_record("l2", 30, &["b.js", "c.js"]),
        land_record("l1", 20, &["a.js"]),
        undone,
        land_record("gone", 10, &["x.md"]),
    ];
    let rig = history_with(records, landed);
    let model = &rig.project_screen().model.tasks;
    let listed = entries(model);
    let titles: Vec<&str> = listed.iter().map(|entry| entry.title()).collect();
    assert_eq!(
        titles,
        [
            "Resolving",
            "Needs you",
            "Broke",
            "Undone one",
            "Newer",
            "Older",
            UNKNOWN_TASK
        ],
        "a running task has nothing here yet"
    );
    assert!(rig.has_label("Resolving 2 conflicts…"));
    assert!(rig.has_label("1 file needs you"));
    assert!(rig.has_label("Didn't land"));
    assert!(rig.has_label("Undone"));
    assert!(rig.has_label("Landed · 2 files"));
    assert!(rig.has_label("Landed · 1 file"));
    assert!(rig.has_label(PICK_TASK));
    assert_eq!(rig.nav_value("History"), "1", "one task needs you");

    // A landing whose task record is gone still shows what it changed.
    let mut rig = rig;
    rig.click(UNKNOWN_TASK);
    assert!(rig.has_label("M x.md"));
    assert!(
        !rig.has_label(UNDO_BUTTON),
        "nothing to act on without its record"
    );
}

#[test]
fn nothing_landed_yet_says_what_will_appear() {
    let _trace = tracing_guard();
    let rig = history_with(Vec::new(), Vec::new());
    assert!(rig.has_label("Nothing has landed yet"));
    assert!(rig.has_label(NO_HISTORY));

    let mut loading = Rig::new();
    loading.show("History");
    assert!(loading.has_label("Loading the history…"));
}

#[test]
fn opening_history_asks_for_it_again() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.commands();
    rig.show("History");
    assert_eq!(
        rig.commands(),
        [Command::LoadHistory, Command::LoadTimeline]
    );
    rig.show("Inbox");
    assert_eq!(rig.commands(), [Command::LoadInbox]);
    rig.emit(Event::Inbox(Vec::new()));
    rig.harness.run();
    assert!(rig.has_label("Nothing is waiting"));
}

/// A change to the model, from a panel, at `seq`.
fn change(seq: u64, summary: &str, undone: bool) -> polywright_core::timeline::TimelineEntry {
    polywright_core::timeline::TimelineEntry {
        seq,
        at: chrono::DateTime::<chrono::Utc>::from(time(1_000_000 + seq)),
        actor: "user".to_string(),
        origin: "panel brand".to_string(),
        kind: polywright_core::timeline::TimelineKind::Mutation,
        summary: summary.to_string(),
        keys: vec!["brand_asset/shore".to_string()],
        undone,
    }
}

#[test]
fn changes_to_the_model_share_the_timeline_and_undo_from_it() {
    let _trace = tracing_guard();
    let mut record = landed_task("t1", "Add a footer", &["app.js"]);
    record.created_at = chrono::DateTime::<chrono::Utc>::from(time(1_000_001));
    let mut rig = history_with(vec![record], vec![land_record("t1", 1, &["app.js"])]);
    let landed = polywright_core::timeline::TimelineEntry {
        kind: polywright_core::timeline::TimelineKind::Landed {
            task: "t1".to_string(),
        },
        ..change(3, "Landed the changes of t1", false)
    };
    rig.emit(Event::Timeline(vec![
        change(5, "Set /title of brand_asset/shore", false),
        landed,
        change(2, "Created brand_asset/logo", true),
    ]));
    rig.harness.run();
    assert!(rig.has_label("Set /title of brand_asset/shore"));
    assert!(
        !rig.has_label("Landed the changes of t1"),
        "its task shows it"
    );
    rig.click("Set /title of brand_asset/shore");
    assert!(rig.has_label("brand_asset/shore"));
    rig.click(crate::views::history::UNDO);
    // Undo anyway asks first: cancelled, it does nothing.
    rig.click(crate::views::history::UNDO_ANYWAY);
    assert!(rig.has_label(crate::views::history::UNDO_ANYWAY_TITLE));
    rig.click("Cancel");
    assert!(!rig.has_label(crate::views::history::UNDO_ANYWAY_TITLE));
    rig.click(crate::views::history::UNDO_ANYWAY);
    rig.click(crate::views::history::UNDO_OVERWRITE);
    assert_eq!(
        rig.commands(),
        [
            Command::UndoEntry {
                seq: 5,
                force: false
            },
            Command::UndoEntry {
                seq: 5,
                force: true
            }
        ]
    );
    rig.click("Created brand_asset/logo");
    assert!(rig.label_count(crate::views::history::UNDONE) >= 2);
    assert_eq!(rig.label_count(crate::views::history::UNDO_ANYWAY), 0);
    // Back to a task.
    rig.click("Add a footer");
    assert!(rig.has_label_containing("Landed"));
}

#[test]
fn selecting_a_landed_task_loads_and_tints_its_diff() {
    let _trace = tracing_guard();
    let mut record = landed_task("t1", "Add a footer", &["app.js", "new.css", "old.css"]);
    if let Some(result) = record.result.as_mut() {
        result.summary = "Added the footer.".to_string();
    }
    let mut rig = history_with(
        vec![record],
        vec![land_record("t1", 30, &["app.js", "new.css", "old.css"])],
    );
    rig.click("Add a footer");
    assert_eq!(rig.commands(), [Command::LoadDiff(id("t1"))]);
    assert!(rig.has_label("Loading the changes…"));
    assert!(rig.has_label("Added the footer."));
    assert!(rig.has_label("M app.js"));
    assert!(rig.has_label("A new.css"));
    assert!(rig.has_label("D old.css"));
    assert!(rig.has_label_containing("Landed Jan 1 · 3 files"));

    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Ok(DIFF.to_string()),
    });
    rig.harness.run();
    assert!(rig.has_label("1 file changed"));
    assert!(rig.has_label("+1"));
    assert!(rig.has_label("−1"));
    for line in [
        "app.js",
        "@@ -1,2 +1,2 @@",
        " same line",
        "-old line",
        "+new line",
    ] {
        assert!(rig.has_label(line), "{line}");
    }
    assert!(!rig.has_label("--- a/app.js"), "folded into the file's bar");
    let p = &crate::theme::DARK;
    use crate::diff::LineKind;
    assert_eq!(line_colors(p, LineKind::Added).0, Some(p.success_subtle));
    assert_eq!(line_colors(p, LineKind::Removed).0, Some(p.danger_subtle));
    assert_eq!(line_colors(p, LineKind::Context).0, None);
    assert_eq!(line_colors(p, LineKind::Removed).1, p.danger);
    assert_eq!(line_colors(p, LineKind::Context).2, p.text_secondary);
}

#[test]
fn a_json_summary_reads_as_a_line_and_the_tasks_cost_adds_up() {
    let _trace = tracing_guard();
    let mut record = landed_task("t1", "Design the artist", &["a.toml"]);
    if let Some(result) = record.result.as_mut() {
        result.summary = r#"{"name": "Sprite artist", "graph": {}}"#.to_string();
        result.cost_micros = Some(290_654);
    }
    let mut cheap = landed_task("t2", "Name it", &["b.toml"]);
    if let Some(result) = cheap.result.as_mut() {
        result.cost_micros = Some(5_000);
    }
    let mut rig = history_with(
        vec![record, cheap],
        vec![land_record("t1", 30, &["a.toml"])],
    );
    assert!(rig.has_label("Spent so far: $0.30"));
    rig.click("Design the artist");
    rig.commands();
    assert!(rig.has_label("Designed the Sprite artist agent."));
    assert!(!rig.has_label_containing("{\"name\""));
    rig.reveal_and_click("Details");
    assert!(rig.has_label_containing("\"name\": \"Sprite artist\""));
    // A run that said nothing of its cost, and nothing priced: the cost is
    // unknown, never "$0.00" or "at least $0.00".
    let rig = history_with(
        vec![landed_task("t3", "Unsaid", &["c.toml"])],
        vec![land_record("t3", 30, &["c.toml"])],
    );
    assert!(rig.has_label("Spent so far: cost unknown"));
    // Nothing spent and nothing unknown: not said.
    let mut free = landed_task("t4", "Free", &["d.toml"]);
    if let Some(result) = free.result.as_mut() {
        result.cost_micros = Some(0);
    }
    let rig = history_with(vec![free], vec![land_record("t4", 30, &["d.toml"])]);
    assert!(!rig.has_label_containing("Spent so far"));
}

#[test]
fn spent_so_far_is_the_whole_project_s_and_says_its_split_quietly() {
    let _trace = tracing_guard();
    let mut priced = landed_task("t1", "Draw a slime", &["slime.png"]);
    if let Some(result) = priced.result.as_mut() {
        result.cost_micros = Some(1_000_000);
    }
    // Tasks only: the total, and no split.
    let mut rig = history_with(vec![priced], vec![land_record("t1", 30, &["slime.png"])]);
    assert!(rig.has_label("Spent so far: $1.00"));
    assert!(!rig.has_label_containing("Chat"));
    // PolyWright's own turns are in the total, the split under it.
    let mut calls = CallLedger::default();
    calls.add(&in_conv(), call(Some(250_000)));
    rig.emit(Event::CallsSpent(calls.clone()));
    rig.harness.run();
    assert!(rig.has_label("Spent so far: $1.25"));
    assert!(rig.has_label("Tasks $1.00 · Chat $0.25"));
    // A turn nothing priced makes the whole a floor.
    let spent = calls.add(&in_conv(), call(None));
    rig.emit(Event::CallSpent {
        what: in_conv(),
        spent,
    });
    rig.harness.run();
    assert!(rig.has_label("Spent so far: at least $1.25"));
    assert!(rig.has_label("Tasks $1.00 · Chat at least $0.25"));
}

#[test]
fn a_total_is_hidden_at_nothing_and_never_a_floor_of_nothing() {
    use crate::views::history::{spent_line, spent_lines};
    use polywright_core::agents::Spend;
    let spend = |priced_micros, unpriced| Spend {
        priced_micros,
        unpriced,
        read: true,
    };
    assert_eq!(spent_line(&spend(0, false)), None, "nothing spent");
    assert_eq!(
        spent_line(&spend(0, true)).as_deref(),
        Some("Spent so far: cost unknown")
    );
    assert_eq!(
        spent_line(&spend(20_000, true)).as_deref(),
        Some("Spent so far: at least $0.02")
    );
    // The split names only parts that say something.
    let (total, split) = spent_lines(&spend(0, false), &spend(250_000, false)).unwrap();
    assert_eq!((total.as_str(), split), ("Spent so far: $0.25", None));
}

#[test]
fn with_nothing_landed_history_still_says_what_the_turns_cost() {
    let _trace = tracing_guard();
    let mut rig = history_with(Vec::new(), Vec::new());
    assert!(!rig.has_label_containing("Spent so far"));
    let mut calls = CallLedger::default();
    calls.add(&in_conv(), call(Some(420_000)));
    rig.emit(Event::CallsSpent(calls));
    rig.harness.run();
    assert!(rig.has_label(NO_HISTORY));
    assert!(rig.has_label("Spent so far: $0.42"));
    assert!(!rig.has_label_containing("Tasks $"));
}

#[test]
fn a_big_diff_lays_out_only_what_is_in_view() {
    let _trace = tracing_guard();
    let mut rig = history_with(vec![landed_task("t1", "Big", &["a"])], Vec::new());
    rig.click("Big");
    let mut diff = String::from("@@ -1 +1,5000 @@\n");
    for n in 0..5000 {
        diff.push_str(&format!("+line {n}\n"));
    }
    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Ok(diff),
    });
    rig.harness.run();
    assert!(rig.has_label("+line 0"));
    assert!(!rig.has_label("+line 4999"));
}

#[test]
fn an_empty_or_failed_diff_says_so_calmly() {
    let _trace = tracing_guard();
    let mut rig = history_with(vec![landed_task("t1", "Add a footer", &["a"])], Vec::new());
    rig.click("Add a footer");
    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Ok(String::new()),
    });
    rig.harness.run();
    assert!(rig.has_label(NO_FILES));

    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Err("no landing for task t1".to_string()),
    });
    rig.harness.run();
    assert!(rig.has_label(DIFF_FAILED));
    assert!(!rig.has_label("no landing for task t1"), "behind Details");
    rig.click("Details");
    assert!(rig.has_label("no landing for task t1"));
    assert!(rig.played().is_empty(), "errors are silent");
    rig.commands();
    rig.click("Try again");
    assert_eq!(rig.commands(), [Command::LoadDiff(id("t1"))]);
}

#[test]
fn undo_takes_a_confirmation_and_shows_its_progress() {
    let _trace = tracing_guard();
    let mut rig = history_with(
        vec![landed_task("t1", "Add a footer", &["a.js"])],
        vec![land_record("t1", 20, &["a.js"])],
    );
    rig.click("Add a footer");
    rig.commands();

    rig.click(UNDO_BUTTON);
    assert!(rig.has_label(&undo_title("Add a footer")));
    assert!(rig.has_label(UNDO_NOTE));
    rig.click("Cancel");
    assert!(!rig.has_label(&undo_title("Add a footer")));
    assert!(rig.commands().is_empty());

    rig.click(UNDO_BUTTON);
    rig.click(UNDO);
    assert_eq!(rig.commands(), [Command::UndoTask(id("t1"))]);
    assert!(rig.has_label("Undoing…"));

    let undone = TaskRecord {
        disposition: TaskDisposition::Undone,
        ..landed_task("t1", "Add a footer", &["a.js"])
    };
    rig.emit(Event::TaskUpdated(Box::new(undone)));
    let mut record = land_record("t1", 20, &["a.js"]);
    record.undone = true;
    rig.emit(Event::History(vec![record]));
    rig.harness.run();
    assert!(!rig.has_label("Undoing…"));
    assert!(!rig.has_label(UNDO_BUTTON));
    assert!(rig.label_count("Undone") >= 2, "in the list and the detail");
}

#[test]
fn a_confirmation_closed_by_escape_sends_nothing() {
    let _trace = tracing_guard();
    let mut rig = history_with(vec![landed_task("t1", "Add a footer", &["a"])], Vec::new());
    rig.click("Add a footer");
    rig.commands();
    rig.click(UNDO_BUTTON);
    assert!(rig.has_label(&undo_title("Add a footer")));
    rig.harness.key_press(egui::Key::Escape);
    rig.harness.run();
    assert!(!rig.has_label(&undo_title("Add a footer")));
    assert_eq!(rig.project_screen().ui_state.confirm, None);
    assert!(rig.commands().is_empty());
}

#[test]
fn a_failed_task_can_be_landed_anyway_once_confirmed() {
    let _trace = tracing_guard();
    let mut record = failed("f1", "Broke");
    record.result = Some(TaskResult {
        summary: "Half of it.".to_string(),
        changed_files: vec![
            ChangedFile {
                path: "src/a.js".to_string(),
                change: FileChange::Modified,
            },
            ChangedFile {
                path: "src/moved.js".to_string(),
                change: FileChange::Other,
            },
            ChangedFile {
                path: "src/old.js".to_string(),
                change: FileChange::Deleted,
            },
        ],
        ..TaskResult::default()
    });
    let mut rig = history_with(vec![record], Vec::new());
    rig.click("Broke");
    assert!(rig.has_label("M src/a.js"));
    assert!(rig.has_label("R src/moved.js"));
    assert!(rig.has_label("D src/old.js"));
    assert!(rig.has_label_containing("Started"));
    rig.commands();
    rig.click(LAND_ANYWAY_BUTTON);
    assert!(rig.has_label(&land_title("Broke")));
    assert!(rig.has_label(LAND_NOTE));
    rig.click(LAND_ANYWAY);
    assert_eq!(rig.commands(), [Command::LandTask(id("f1"))]);
    assert!(rig.has_label("Landing…"));
}

#[test]
fn a_landing_that_went_wrong_says_why_and_can_be_tried_again() {
    let _trace = tracing_guard();
    let record = TaskRecord {
        landing: Some(TaskLanding {
            problem: Some("PolyWright couldn't bring its changes into the project.".to_string()),
            details: Some("couldn't write src/a.js: disk full".to_string()),
            ..TaskLanding::default()
        }),
        ..finished_task("p1", "Stuck")
    };
    let plain = TaskRecord {
        landing: Some(TaskLanding {
            problem: Some("Its files changed while it worked.".to_string()),
            ..TaskLanding::default()
        }),
        ..finished_task("p2", "Plain")
    };
    let mut rig = history_with(vec![record, plain], Vec::new());
    rig.click("Plain");
    assert!(rig.has_label("Its files changed while it worked."));
    assert!(!rig.has_label("Details"), "no details, no toggle");
    rig.click("Stuck");
    assert!(rig.has_label("PolyWright couldn't bring its changes into the project."));
    assert!(!rig.has_label("couldn't write src/a.js: disk full"));
    rig.click("Details");
    assert!(rig.has_label("couldn't write src/a.js: disk full"));
    rig.commands();
    rig.click(TRY_AGAIN);
    assert_eq!(rig.commands(), [Command::LandTask(id("p1"))]);
}

#[test]
fn files_still_settling_are_listed_with_decide_for_the_ones_that_wait() {
    let _trace = tracing_guard();
    let record = conflicted_task(
        "n1",
        "Header",
        TaskDisposition::NeedsYou,
        vec![
            open_conflict("src/App.tsx", Some("Both rewrote the header.")),
            open_conflict("src/b.ts", None),
        ],
    );
    let mut rig = history_with(vec![record], Vec::new());
    rig.click("Header");
    assert!(rig.has_label("NOT LANDED YET"));
    assert!(rig.has_label("src/App.tsx"));
    assert!(rig.has_label("needs you"));
    assert!(rig.has_label("being resolved"));
    rig.click("Decide");
    assert!(rig.has_label("This task and your edits both changed App.tsx"));
}

#[test]
fn a_notice_settles_a_waiting_action_and_reads_plainly() {
    let _trace = tracing_guard();
    let mut rig = history_with(vec![landed_task("t1", "Add a footer", &["a"])], Vec::new());
    rig.click("Add a footer");
    rig.click(UNDO_BUTTON);
    rig.click(UNDO);
    assert!(rig.has_label("Undoing…"));
    rig.emit(Event::Notice {
        level: NoticeLevel::Warning,
        text: polywright_core::worker::with_details(
            "“Add a footer” couldn't be undone.",
            "couldn't write a: read-only",
        ),
    });
    rig.emit(Event::Notice {
        level: NoticeLevel::Info,
        text: "For your information.".to_string(),
    });
    rig.emit(Event::Notice {
        level: NoticeLevel::Error,
        text: "That failed.".to_string(),
    });
    rig.harness.run();
    assert!(!rig.has_label("Undoing…"));
    assert!(rig.has_label("“Add a footer” couldn't be undone."));
    assert!(
        !rig.has_label("couldn't write a: read-only"),
        "behind Details"
    );
    assert!(rig.has_label(UNDO_BUTTON));
    rig.click("Dismiss notice 1");
    assert!(!rig.has_label("“Add a footer” couldn't be undone."));
    assert!(rig.has_label("That failed."));
}

#[test]
fn a_selected_task_that_disappears_says_so() {
    let _trace = tracing_guard();
    let mut rig = history_with(vec![landed_task("t1", "Add a footer", &["a"])], Vec::new());
    rig.click("Add a footer");
    rig.emit(Event::Tasks(vec![landed_task("t2", "Another", &["b"])]));
    rig.harness.run();
    assert!(rig.has_label(PICK_TASK));
}

#[test]
fn without_a_worker_the_diff_can_be_asked_for_again() {
    let _trace = tracing_guard();
    let mut rig = history_with(vec![landed_task("t1", "Add a footer", &["a"])], Vec::new());
    rig.endpoint().clear();
    // The window sees the worker gone, and says so above the page.
    rig.harness.run();
    rig.click("Add a footer");
    assert!(rig.has_label("Load changes"));
    rig.click("Load changes");
    assert!(rig.has_label("Load changes"));
}

#[test]
fn times_read_relative_for_a_week_then_as_dates() {
    let now = time(30 * 86_400);
    let at = |secs: u64| chrono::DateTime::<chrono::Utc>::from(time(secs));
    assert_eq!(when(at(30 * 86_400 - 5 * 60), now), "5 min ago");
    assert_eq!(when(at(0), now), "Jan 1");
    let tasks = crate::model::tasks::Tasks {
        history: vec![land_record("t1", 30 * 86_400 - 60, &["a", "b"])],
        ..Default::default()
    };
    let listed = entries(&tasks);
    assert_eq!(landed_line(&listed[0], now), "Landed 1 min ago · 2 files");
}

#[test]
fn a_diff_reads_as_files_hunks_and_numbered_lines() {
    use crate::diff::{LineKind, parse};
    use crate::views::diff_view::Row;
    let diff = "@@ -3 +3 @@\n-lonely\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n\
        --- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n\
        diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n@@ -5,2 +4,0 @@\n-a\n kept\n\
        diff --git a/old.txt b/moved.txt\nrename from old.txt\nrename to moved.txt\n\
        diff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ\n";
    let lines = parse(diff);
    let drawn = rows(&lines);
    assert_eq!(drawn[0], Row::Hunk("@@ -3 +3 @@"));
    assert_eq!(
        drawn[1],
        Row::Line {
            kind: LineKind::Removed,
            old: Some(3),
            new: None,
            text: "lonely",
        },
        "a line before any file still counts"
    );
    assert_eq!(
        drawn[2],
        Row::File {
            path: "new.txt",
            note: Some("new"),
            added: 2,
            removed: 0,
        }
    );
    assert_eq!(
        drawn[5],
        Row::Line {
            kind: LineKind::Added,
            old: None,
            new: Some(2),
            text: "two",
        }
    );
    assert_eq!(drawn[6], Row::Gap);
    assert!(matches!(
        drawn[7],
        Row::File {
            note: Some("deleted"),
            removed: 1,
            ..
        }
    ));
    assert_eq!(
        drawn[10],
        Row::Line {
            kind: LineKind::Context,
            old: Some(6),
            new: Some(4),
            text: "kept",
        }
    );
    assert!(matches!(
        drawn[12],
        Row::File {
            path: "moved.txt",
            note: Some("renamed"),
            ..
        }
    ));
    assert!(matches!(
        drawn[14],
        Row::File {
            path: "logo.png",
            note: Some("binary"),
            ..
        }
    ));
    assert_eq!(hunk_starts("@@ nonsense @@"), (1, 1));
    assert_eq!(hunk_starts("@@ -12,4 +40 @@ fn x"), (12, 40));
}

#[test]
fn a_big_diff_draws_every_kind_of_row() {
    let _trace = tracing_guard();
    let mut rig = history_with(vec![landed_task("t1", "Big", &["a.txt"])], Vec::new());
    rig.click("Big");
    let diff = "diff --git a/a.txt b/a.txt\nnew file mode 100644\n@@ -0,0 +1 @@\n+a\n\
        diff --git a/b.txt b/b.txt\n@@ -1 +1 @@\n-b\n+c\n";
    rig.emit(Event::Diff {
        task: id("t1"),
        diff: Ok(diff.to_string()),
    });
    rig.harness.run();
    for label in ["a.txt", "b.txt", "+a", "-b", "+c"] {
        assert!(rig.has_label(label), "{label}");
    }
    assert!(rig.has_label("2 files changed"));
}

#[test]
fn a_diff_shows_its_last_lines_when_the_room_holds_them_all() {
    use crate::tests::themed;
    use egui_kittest::kittest::Queryable;
    let mut diff = String::from("@@ -0,0 +1,12 @@\n");
    for n in 0..12 {
        diff.push_str(&format!("+line {n}\n"));
    }
    let lines = crate::diff::parse(&diff);
    // 13 rows of 22 points fit in the 300 the diff is given, however far
    // apart the page spaces its own items.
    let mut harness = themed(
        move |ui: &mut eframe::egui::Ui, _: &mut ()| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.set_max_height(300.0);
            crate::views::diff_view::lines_view(ui, &lines, "test-diff", f32::INFINITY);
        },
        (),
    );
    harness.run();
    assert!(harness.query_by_label("+line 11").is_some());
}
