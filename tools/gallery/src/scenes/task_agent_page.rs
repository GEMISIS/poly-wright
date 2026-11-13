//! One agent open in a task's Agents tree, read for someone who is not
//! technical: a project agent whose own check failed (what it made not
//! kept), one that passed and made files, a helper whose answer is some
//! other JSON, and a run still at work.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use polywright_core::agents::{AgentDetail, AgentNode, AgentState, AgentTree};
use polywright_core::project_file::{Picture, PictureLoad};
use polywright_core::task::{
    ChangedFile, FileChange, RunOutput, TaskDisposition, TaskLanding, TaskRecord, TaskResult,
};
use polywright_core::{Event, TaskId, TaskStatus};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The task's title.
const TITLE: &str = "Refresh the release notes";

/// What the task asked.
const ASKED: &str = "Rewrite the release notes for 2.4 in plain words, add a cover picture \
    for each section, and keep the order of the changes.";

/// The project agent's report when its own check failed.
const FAILED: &str = r###"{"verdict":"fail","findings":[{"part":"docs/release-notes.md","problem":"The Fixes section stops mid-sentence after the third item.","fix":"Finish the sentence and list the two fixes that are missing."},{"part":"docs/covers/fixes.png","problem":"The cover is blank.","fix":"Draw it again from the section's summary."}],"report":"## Outcome\nThe notes are rewritten, but the Fixes section is not finished and one cover is blank.\n\n## What changed\n- Shortened every heading.\n- Moved the upgrade steps to the top.\n- Added covers for New and Changed.\n\n## Checks\nTwo of three sections read well; the third stops early.","beyond_focus":[]}"###;

/// The project agent's report when its own check passed.
const PASSED: &str = r###"{"verdict":"pass","findings":[],"report":"## Outcome\nThe release notes for 2.4 are rewritten in plain words, with a cover for each section.\n\n## Checks\nEvery section reads well and each cover matches its section.","beyond_focus":[]}"###;

/// A helper's answer that is no report PolyWright knows.
const FIELDS: &str = r#"{"summary":"Checked every date and version number against the changelog.","checked_items":14,"all_match":false,"mismatches":[{"line":12,"found":"2.3.9","expected":"2.4.0"},{"line":31,"found":"March 3","expected":"March 4"}],"sources":["CHANGELOG.md","docs/versions.json"],"notes":"Two lines name the wrong version or date; every other one matches what the changelog says, including the three patch releases and the security fix that shipped between them, which the old notes left out entirely."}"#;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("task-agent-failed", Launch::Project, failed_scene),
        Scene::app("task-agent-made", Launch::Project, made_scene),
        Scene::app("task-agent-fields", Launch::Project, fields_scene),
        Scene::app("task-agent-running", Launch::Project, running_scene),
    ]
}

/// The wall clock, in unix seconds.
fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// An agent `run` called `label` below `parent`, which worked `secs`,
/// ended unless `state` is still at work.
fn agent(run: &str, parent: Option<&str>, label: &str, state: AgentState, secs: u64) -> AgentNode {
    let start = now() - 3_600;
    let ended = state.is_terminal().then_some(start + secs);
    AgentNode {
        state,
        started_at: Some(start),
        ended_at: ended,
        working_secs: secs * 9 / 10,
        tokens: secs * 40,
        cost_micros: Some(secs * 480),
        ..AgentNode::new(run, parent, label)
    }
}

/// The task's own run, named for what it did, and its two helpers.
fn tree(state: AgentState) -> AgentTree {
    AgentTree {
        nodes: vec![
            agent(
                "r",
                None,
                "Release notes writer for version 2.4",
                state,
                1_182,
            ),
            agent("w1", Some("r"), "fact check", AgentState::Done, 259),
            agent("w2", Some("r"), "cover artist", AgentState::Done, 208),
        ],
    }
}

/// The task as `status`, its run having handed back `made` and changed a
/// notes file: landed when it succeeded, kept back otherwise.
fn record(status: TaskStatus, made: &[&str]) -> TaskRecord {
    let outputs = made
        .iter()
        .map(|path| RunOutput {
            name: (*path).to_string(),
            path: (*path).to_string(),
            mime: mime(path).to_string(),
            sha256: Some(sha(path)),
            ..RunOutput::default()
        })
        .collect();
    let notes = "docs/release-notes.md";
    let landed = status == TaskStatus::Succeeded;
    let landing = landed.then(|| TaskLanding {
        files: made
            .iter()
            .chain([&notes])
            .map(|path| (*path).to_string())
            .collect(),
        ..TaskLanding::default()
    });
    let disposition = match landed {
        true => TaskDisposition::Landed,
        false => TaskDisposition::Pending,
    };
    TaskRecord {
        instructions: ASKED.to_string(),
        disposition,
        landing,
        result: Some(TaskResult {
            summary: "Rewrote the release notes.".to_string(),
            outputs,
            changed_files: vec![ChangedFile {
                path: notes.to_string(),
                change: FileChange::Modified,
            }],
            ..TaskResult::default()
        }),
        ..fixtures::task("t1", TITLE, "project_agent", status, 22)
    }
}

/// The mime type of the file at `path`, by its extension.
fn mime(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("png") => "image/png",
        Some("mp3") => "audio/mpeg",
        _ => "application/pdf",
    }
}

/// A stand-in hash for the file at `path`.
fn sha(path: &str) -> String {
    format!(
        "{:064x}",
        path.len() * 7919 + path.bytes().map(usize::from).sum::<usize>()
    )
}

/// A soft two-tone picture, tinted by `hue` (0 to 2).
fn picture(hue: usize) -> PictureLoad {
    let side = 96_u32;
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let t = (x + y) as f32 / (2 * side) as f32;
            let base: [f32; 3] = match hue {
                0 => [88.0, 132.0, 220.0],
                1 => [228.0, 150.0, 90.0],
                _ => [96.0, 184.0, 140.0],
            };
            let light = if (x / 24 + y / 24) % 2 == 0 {
                1.0
            } else {
                0.86
            };
            for channel in base {
                rgba.push(((channel * (0.7 + 0.3 * t)) * light).min(255.0) as u8);
            }
            rgba.push(255);
        }
    }
    PictureLoad::Ready(Picture {
        width: side,
        height: side,
        rgba: Arc::from(rgba),
    })
}

/// The pictures at `made`, as the worker decodes them from the kept bytes.
fn pictures(stage: &mut Stage, made: &[&str]) {
    for (hue, path) in made.iter().enumerate() {
        stage.emit(Event::AttachmentPicture {
            sha256: sha(path),
            picture: picture(hue),
        });
    }
    stage.settle();
}

/// Open the task's details on its tree, the task's own run open on
/// `answer` (none yet) and `log`.
fn open(stage: &mut Stage, record: TaskRecord, tree: AgentTree, answer: Option<&str>, log: &str) {
    common::answer(
        stage,
        Startup {
            tasks: vec![record],
            ..Startup::default()
        },
    );
    stage.emit(Event::TaskAgents {
        task: TaskId("t1".to_string()),
        tree,
    });
    stage.settle();
    stage.click("Tasks");
    stage.click("Tasks, 1 running");
    stage.click(TITLE);
    detail(stage, "r", answer, log);
}

/// Hand `run` the answer `output` and the log `log`.
fn detail(stage: &mut Stage, run: &str, output: Option<&str>, log: &str) {
    stage.emit(Event::AgentDetail {
        task: TaskId("t1".to_string()),
        run: run.to_string(),
        detail: Ok(AgentDetail {
            output: output.map(str::to_string),
            output_cut: false,
            log: log.to_string(),
        }),
    });
    stage.settle();
}

/// The task's own run, its own check failed: the verdict, the report in
/// Markdown and the findings, and what it made named as not kept (its
/// pictures still show, from the kept bytes).
fn failed_scene(stage: &mut Stage) {
    let status = TaskStatus::Failed {
        message: "The agent's own check of its work failed.".to_string(),
    };
    let made = ["docs/covers/new.png", "docs/covers/fixes.png"];
    let record = record(status, &made);
    open(stage, record, tree(AgentState::Failed), Some(FAILED), "");
    pictures(stage, &made);
}

/// The task's own run passed and landed: its pictures and a sound, each
/// opening the file.
fn made_scene(stage: &mut Stage) {
    let made = [
        "docs/covers/new.png",
        "docs/covers/changed.png",
        "docs/covers/fixes.png",
        "docs/release-notes-read-aloud.mp3",
    ];
    let record = record(TaskStatus::Succeeded, &made);
    open(stage, record, tree(AgentState::Done), Some(PASSED), "");
    pictures(stage, &made[..3]);
}

/// A helper whose answer is other JSON, as labelled fields; the task's own
/// run said a line.
fn fields_scene(stage: &mut Stage) {
    let record = record(TaskStatus::Succeeded, &[]);
    let said = "Asked two helpers to check the facts and draw the covers.";
    open(stage, record, tree(AgentState::Done), Some(said), "");
    stage.click("fact check");
    let log = "read CHANGELOG.md\nread docs/versions.json\ncompared 14 lines";
    detail(stage, "w1", Some(FIELDS), log);
}

/// The task's own run at work: what it is doing, from the end of its log,
/// in the open, and nothing handed in yet.
fn running_scene(stage: &mut Stage) {
    let status = TaskStatus::Running {
        stage: Some("draft".to_string()),
    };
    let mut tree = tree(AgentState::Running);
    tree.nodes[0].stage = Some("draft".to_string());
    tree.nodes[0].tool = Some("write_file".to_string());
    let log = [
        "read docs/release-notes.md",
        "read CHANGELOG.md",
        "drafting the New section: 6 changes",
        "drafting the Changed section: 4 changes",
        "wrote docs/release-notes.md (2 of 3 sections)",
    ]
    .join("\n");
    let mut record = record(status, &[]);
    record.result = None;
    open(stage, record, tree, None, &log);
}
