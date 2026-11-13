//! An open agent in a task's Agents tree, read for someone who is not
//! technical (issue #265): what it was asked, what it did in words, what
//! its check found, what it made, and its raw answer and log only behind
//! Details; and a row whose state never covers its time.

use std::sync::Arc;

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::agents::{AgentDetail, AgentNode, AgentState, AgentTree};
use polywright_core::project_file::{Picture, PictureLoad};
use polywright_core::report::CodeReport;
use polywright_core::task::{
    ChangedFile, FileChange, RunOutput, TaskDisposition, TaskLanding, TaskRecord, TaskResult,
};
use polywright_core::{Command, Event, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::project::drawer::agents::page::{
    ANSWER, ASKED, DETAILS, DID, LOG, MADE, NO_PREVIEW, NOT_KEPT, UNREAD_ANSWER,
};
use crate::screens::project::drawer::agents::{CUT, SHOW_LESS, SHOW_MORE};
use crate::screens::project::drawer::report::{CHECKS, FINDINGS};
use crate::tests::fixtures::{ready_report, task};
use crate::views::Page;

const TITLE: &str = "Tidy the release notes";

/// A checked report that failed, as a project agent hands it in.
const FAILED: &str = r##"{"verdict":"fail","findings":[{"part":"notes.md","problem":"It stops mid-line.","fix":"Finish the last line."},{"part":"cover.png","problem":"It is blank.","fix":"Draw it again."}],"report":"# Review\n\n## Outcome\nOne line is cut short.","beyond_focus":[]}"##;

/// A checked report that passed.
const PASSED: &str =
    r##"{"verdict":"pass","findings":[],"report":"Sorted the notes by date.","beyond_focus":[]}"##;

fn id() -> TaskId {
    TaskId("t1".to_string())
}

/// The finished task, landed: its run handed back a picture with its
/// hash, one without and a sound, and changed a file.
fn finished() -> TaskRecord {
    let output = |path: &str, mime: &str, sha256: Option<&str>| RunOutput {
        name: path.to_string(),
        path: path.to_string(),
        mime: mime.to_string(),
        sha256: sha256.map(str::to_string),
        ..RunOutput::default()
    };
    let landed = ["art/cover.png", "art/back.png", "art/theme.ogg", "notes.md"];
    TaskRecord {
        result: Some(TaskResult {
            summary: "Sorted the notes.".to_string(),
            outputs: vec![
                output("art/cover.png", "image/png", Some("abc")),
                output("art/back.png", "image/png", None),
                output("art/theme.ogg", "audio/ogg", Some("def")),
            ],
            changed_files: vec![ChangedFile {
                path: "notes.md".to_string(),
                change: FileChange::Modified,
            }],
            ..TaskResult::default()
        }),
        disposition: TaskDisposition::Landed,
        landing: Some(TaskLanding {
            files: landed.map(str::to_string).to_vec(),
            ..TaskLanding::default()
        }),
        ..task("t1", TITLE, TaskStatus::Succeeded)
    }
}

/// The picture the worker decoded.
fn decoded() -> PictureLoad {
    PictureLoad::Ready(Picture {
        width: 4,
        height: 2,
        rgba: Arc::from(&[200u8; 32][..]),
    })
}

/// The pictures `rig` asked the worker for since it was last asked.
fn pictures_asked(rig: &Rig) -> Vec<Command> {
    rig.commands()
        .into_iter()
        .filter(|command| matches!(command, Command::LoadAttachmentPicture { .. }))
        .collect()
}

/// The top of the first node labelled `label`.
fn top(rig: &Rig, label: &str) -> f32 {
    let node = rig.harness.query_all_by_label(label).next();
    node.unwrap_or_else(|| panic!("no {label}")).rect().top()
}

/// An agent `run` called `label` below `parent`, done after 1182 seconds.
fn agent(run: &str, parent: Option<&str>, label: &str) -> AgentNode {
    AgentNode {
        state: AgentState::Done,
        started_at: Some(100),
        ended_at: Some(1_282),
        ..AgentNode::new(run, parent, label)
    }
}

/// The Writer, with `review`, `facts` and `check` below it.
fn tree() -> AgentTree {
    AgentTree {
        nodes: vec![
            agent("r", None, "Writer"),
            agent("w1", Some("r"), "facts"),
            agent("w2", Some("r"), "check"),
        ],
    }
}

/// A rig showing the finished task's details, its agents as `tree` says.
fn detail(tree: AgentTree) -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(ready_report(), Vec::new());
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig.emit(Event::Tasks(vec![finished()]));
    rig.emit(Event::TaskAgents { task: id(), tree });
    rig.harness.run();
    let tab = super::tasks::tasks_tab(&rig);
    rig.click(&tab);
    rig.click(TITLE);
    rig
}

fn settle(rig: &mut Rig) {
    rig.harness.step();
    rig.harness.step();
}

/// Hand `run` the answer `output` and the log `log`.
fn read(rig: &mut Rig, run: &str, output: &str, log: &str) {
    rig.emit(Event::AgentDetail {
        task: id(),
        run: run.to_string(),
        detail: Ok(AgentDetail {
            output: Some(output.to_string()),
            output_cut: false,
            log: log.to_string(),
        }),
    });
    settle(rig);
}

#[test]
fn a_checked_report_reads_in_words_with_its_answer_as_written_behind_details() {
    let _trace = tracing_guard();
    let mut rig = detail(tree());
    read(&mut rig, "r", FAILED, "");
    assert!(rig.has_label(ASKED) && rig.has_label(DID));
    assert!(rig.has_label("Its own check failed"));
    assert!(rig.has_label("Review") && rig.has_label("One line is cut short."));
    assert!(rig.has_label(FINDINGS));
    assert!(rig.has_label("notes.md: It stops mid-line."));
    assert!(rig.has_label("Fix: Finish the last line."));
    assert!(!rig.has_label_containing("\"verdict\""), "no raw JSON");
    assert!(!rig.has_label(LOG), "a finished agent has no log to head");
    assert!(!rig.has_label(ANSWER), "Details starts closed");
    rig.reveal_and_click(DETAILS);
    assert!(rig.has_label(ANSWER));
    assert!(rig.has_label(FAILED), "the answer exactly as written");
    assert!(!rig.has_label(LOG));
}

#[test]
fn show_more_sits_under_the_report_it_cuts_above_the_findings() {
    let _trace = tracing_guard();
    let mut rig = detail(tree());
    let long = FAILED.replace(
        "One line is cut short.",
        &"Every line was read. ".repeat(60),
    );
    read(&mut rig, "r", &long, "");
    assert!(top(&rig, SHOW_MORE) < top(&rig, FINDINGS));
}

#[test]
fn what_the_task_s_run_made_shows_and_opens_once_it_landed() {
    let _trace = tracing_guard();
    let mut rig = detail(tree());
    rig.commands();
    read(&mut rig, "r", PASSED, "");
    assert!(rig.has_label("Its own check passed"));
    assert!(rig.has_label("Sorted the notes by date."));
    assert!(!rig.has_label(FINDINGS), "a pass with nothing found");
    assert!(rig.has_label(MADE) && rig.has_label("art/theme.ogg"));
    assert_eq!(rig.label_count("notes.md"), 1, "changed files are Result's");
    let cover = Command::LoadAttachmentPicture {
        sha256: "abc".to_string(),
        path: "art/cover.png".to_string(),
    };
    assert_eq!(
        pictures_asked(&rig),
        std::slice::from_ref(&cover),
        "once, by its hash"
    );
    // A picture that can't be read says so, and is asked for again once
    // its task moves on.
    rig.emit(Event::AttachmentPicture {
        sha256: "abc".to_string(),
        picture: PictureLoad::Missing,
    });
    settle(&mut rig);
    assert!(rig.has_label(NO_PREVIEW));
    assert_eq!(pictures_asked(&rig), [], "not while nothing changed");
    let mut resolving = finished();
    resolving.disposition = TaskDisposition::Resolving;
    rig.emit(Event::Tasks(vec![resolving]));
    settle(&mut rig);
    assert_eq!(pictures_asked(&rig), [cover]);
    rig.emit(Event::AttachmentPicture {
        sha256: "abc".to_string(),
        picture: decoded(),
    });
    settle(&mut rig);
    assert!(!rig.has_label(NO_PREVIEW));
    let opens = rig
        .harness
        .query_all_by_label("art/cover.png")
        .any(|node| node.accesskit_node().role() == Role::Button);
    assert!(opens, "a landed file's preview opens it");
    rig.click("art/cover.png");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("art/cover.png".to_string())
    );
    rig.reveal_and_click("art/back.png");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("art/back.png".to_string())
    );
    rig.reveal_and_click("notes.md");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("notes.md".to_string())
    );
}

#[test]
fn what_a_failed_task_made_is_named_as_not_kept_and_does_not_open() {
    let _trace = tracing_guard();
    let mut rig = detail(tree());
    let mut failed = finished();
    failed.status = TaskStatus::Failed {
        message: "Its own check failed.".to_string(),
    };
    failed.disposition = TaskDisposition::Pending;
    rig.emit(Event::Tasks(vec![failed]));
    read(&mut rig, "r", FAILED, "");
    assert_eq!(rig.label_count(NOT_KEPT), 3);
    // Its preview is a picture, not a button.
    let roles: Vec<Role> = rig
        .harness
        .query_all_by_label("art/back.png")
        .map(|node| node.accesskit_node().role())
        .collect();
    assert!(roles.contains(&Role::Image), "{roles:?}");
    assert!(!roles.contains(&Role::Button), "{roles:?}");
    let page = rig.project_screen().ui_state.page.clone();
    rig.click("art/back.png");
    assert_eq!(rig.project_screen().ui_state.page, page, "nothing to open");
}

#[test]
fn other_json_reads_as_labelled_fields_cut_until_show_more() {
    let _trace = tracing_guard();
    let mut rig = detail(tree());
    rig.reveal_and_click("facts");
    let long = format!("{} end", "word ".repeat(60));
    let answer = format!(
        r#"{{"summary_line": "{long}", "steps": ["Read", {{"name": "Sort", "line": 3}}, {{"name": "Group", "by": ["date"]}}], "owner": {{"team": "Docs"}}}}"#
    );
    read(&mut rig, "w1", &answer, "read notes.md\nsorted 12 lines");
    assert!(!rig.has_label(ASKED), "only the task's own run says it");
    assert!(
        !rig.has_label(MADE),
        "a sub-agent lists no files of its own"
    );
    for label in [
        "Summary line",
        "Steps",
        "Read",
        "Name: Sort · Line: 3",
        "Name",
        "Group",
        "By",
        "date",
        "Owner",
        "Team",
        "Docs",
    ] {
        assert!(rig.has_label(label), "{label}");
    }
    assert!(top(&rig, "Summary line") < top(&rig, "Steps"), "as written");
    assert!(top(&rig, "Steps") < top(&rig, "Owner"), "as written");
    assert!(!rig.has_label_containing("{\""), "no raw JSON");
    assert!(!rig.has_label_containing(" end"), "the long value is cut");
    rig.reveal_and_click(SHOW_MORE);
    assert!(rig.has_label_containing(" end"));
    rig.reveal_and_click(SHOW_LESS);
    assert!(rig.has_label(SHOW_MORE));
    rig.reveal_and_click(DETAILS);
    assert!(rig.has_label(LOG), "a log there is has its heading");
    assert!(rig.has_label("read notes.md\nsorted 12 lines"));
}

#[test]
fn a_coder_s_report_after_a_lead_in_and_an_answer_cut_short_read_in_words() {
    let _trace = tracing_guard();
    let mut rig = detail(tree());
    rig.reveal_and_click("check");
    let led = format!(
        "Here is my summary:\n```json\n{}\n```",
        CodeReport::example()
    );
    read(&mut rig, "w2", &led, "");
    assert!(rig.has_label("Here is my summary:"));
    assert!(rig.has_label("<one sentence: what the change does now>"));
    assert!(rig.has_label(CHECKS));
    assert!(!rig.has_label_containing("\"outcome\""));
    rig.emit(Event::AgentDetail {
        task: id(),
        run: "w2".to_string(),
        detail: Ok(AgentDetail {
            output: Some(r#"{"verdict": "pa"#.to_string()),
            output_cut: true,
            log: String::new(),
        }),
    });
    settle(&mut rig);
    assert!(rig.has_label(UNREAD_ANSWER));
    assert!(rig.has_label(CUT));
    rig.reveal_and_click(DETAILS);
    assert!(rig.has_label_containing("{\"verdict\": \"pa"));
}

#[test]
fn a_row_s_state_never_covers_its_time() {
    let _trace = tracing_guard();
    let long = "Redraw the release notes keeping their current voice, order and headings";
    let tree = AgentTree {
        nodes: vec![agent("r", None, long)],
    };
    let rig = detail(tree);
    let rect = |label: &str| {
        let node = rig
            .harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() == Role::Label)
            .unwrap_or_else(|| panic!("no {label}"));
        node.rect()
    };
    let time = rect("19m 42s");
    let chip = rig
        .harness
        .query_all_by_label("Done")
        .map(|node| node.rect())
        .find(|chip| (chip.center().y - time.center().y).abs() < 6.0)
        .expect("the row's chip");
    assert!(chip.right() <= time.left(), "{chip:?} reaches {time:?}");
    let name = rig
        .harness
        .query_all_by_label(long)
        .map(|node| node.rect())
        .find(|name| (name.center().y - time.center().y).abs() < 6.0)
        .expect("the row's name");
    assert!(name.right() <= chip.left(), "{name:?} reaches {chip:?}");
}

#[test]
fn a_run_that_handed_back_nothing_lists_nothing_made() {
    let _trace = tracing_guard();
    let mut rig = detail(tree());
    let mut record = finished();
    if let Some(result) = record.result.as_mut() {
        result.outputs.clear();
    }
    rig.emit(Event::Tasks(vec![record.clone()]));
    read(&mut rig, "r", PASSED, "");
    assert!(rig.has_label(DID) && !rig.has_label(MADE));
    record.result = None;
    rig.emit(Event::Tasks(vec![record]));
    settle(&mut rig);
    assert!(rig.has_label(DID) && !rig.has_label(MADE));
}
