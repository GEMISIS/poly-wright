//! The visual check, with a fake camera and a scripted Muse: previews are
//! kept, a critique that asks for a repair is left for the check stage,
//! and nothing is asked of a panel built again or one that can't be drawn.

use std::sync::Mutex;

use pipeui_core::compile;
use polywright_backend::ReasonerError;
use polywright_core::pipe_catalog::catalog;
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::tests::support::{Rig, Step, fails, reply};
use crate::verdict::rejections;

/// A camera that draws `bytes` for every panel, or fails, and counts.
struct FakeCamera {
    picture: Result<Vec<u8>, String>,
    shots: Mutex<Vec<usize>>,
    /// What each shot read of the panel's picture, `art/look.png`.
    seen: Mutex<Vec<Option<Vec<u8>>>>,
}

impl PanelCamera for FakeCamera {
    fn shoot(
        &self,
        _: &Compiled,
        updates: &[Update],
        size: [u32; 2],
        files: &ProjectFiles,
    ) -> Result<Vec<u8>, String> {
        assert_eq!(size, SHOT_SIZE);
        self.shots.lock().unwrap().push(updates.len());
        let read = files("art/look.png").map(|bytes| bytes.to_vec());
        self.seen.lock().unwrap().push(read);
        // A failing camera still draws a panel with something on it.
        match updates.is_empty() {
            true => self.picture.clone(),
            false => Ok(b"png".to_vec()),
        }
    }
}

/// A rig whose camera draws `picture` and whose Muse plays `steps`.
fn rig(picture: Result<Vec<u8>, String>, steps: Vec<Step>) -> (Rig, Arc<FakeCamera>) {
    let mut rig = Rig::new(steps);
    let camera = Arc::new(FakeCamera {
        picture,
        shots: Mutex::default(),
        seen: Mutex::default(),
    });
    rig.camera = Some(camera.clone());
    (rig, camera)
}

/// A small panel, and what its smoke test left it showing.
fn panel() -> (PanelFile, Smoke) {
    let doc = json!({"pipeui": 1, "id": "board", "title": "Board",
                     "ui": {"kind": "column", "children": [{"kind": "text", "text": "Hi"}]}});
    let compiled = compile(
        &doc,
        &catalog(),
        &pipeui_core::test_support::FakeAssets::new(),
    )
    .unwrap();
    let panel = PanelFile {
        id: "board".to_owned(),
        title: "Board".to_owned(),
        description: "Every card.".to_owned(),
        doc,
    };
    let smoke = Smoke {
        compiled: Some(compiled),
        ..Smoke::default()
    };
    (panel, smoke)
}

/// A workspace holding the panel's brief.
fn workspace() -> TempDir {
    let work = tempfile::tempdir().unwrap();
    let briefs = work.path().join(BRIEFS_DIR);
    std::fs::create_dir_all(&briefs).unwrap();
    std::fs::write(briefs.join("board.md"), "Show every card, with New.").unwrap();
    work
}

const REPAIR: &str = r#"Here: {"verdict": "repair", "problems": ["The badge fills the panel's height."], "summary": "The toolbar is stretched."}"#;

#[test]
fn a_panel_that_needs_work_keeps_its_preview_and_leaves_its_critique() {
    let (rig, camera) = rig(Ok(b"png".to_vec()), vec![reply(REPAIR)]);
    let unit = rig.unit();
    let work = workspace();
    // The panel's picture, as the builder's workspace has it.
    std::fs::create_dir_all(work.path().join("art")).unwrap();
    std::fs::write(work.path().join("art/look.png"), b"pixels").unwrap();
    let (panel, smoke) = panel();
    unit.service
        .inspect_panel(work.path(), &panel, smoke, false);
    unit.events();
    assert_eq!(camera.shots.lock().unwrap().len(), 2);
    let seen = camera.seen.lock().unwrap().clone();
    assert_eq!(seen, [Some(b"pixels".to_vec()), Some(b"pixels".to_vec())]);
    let previews = unit.rig.project.root.join(PREVIEWS_DIR);
    assert_eq!(std::fs::read(previews.join("board.png")).unwrap(), b"png");
    assert!(previews.join("board-empty.png").exists());
    let critique = std::fs::read_to_string(work.path().join(VISUAL_DIR).join("board.md")).unwrap();
    assert!(
        critique.contains("The badge fills the panel's height."),
        "{critique}"
    );
    assert!(critique.contains("board-empty.png"));
    let list = work.path().join(CHECK_DIR).join(VISUAL_LIST);
    let line = std::fs::read_to_string(&list).unwrap();
    assert_eq!(line, "- board: visual: The toolbar is stretched.\n");
    // Muse saw both pictures, the rubric and the brief.
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked[0].instructions, RUBRIC);
    // Room to reason over two pictures and still answer.
    assert_eq!(asked[0].max_output_tokens, Some(LOOK_TOKENS));
    let TurnItem::User { text, parts } = &asked[0].history[0] else {
        panic!("a user turn");
    };
    assert!(text.contains("Show every card, with New."));
    assert_eq!(parts.len(), 2);
    let PartOf(blob) = PartOf::of(&parts[0]);
    assert_eq!(asked[0].blobs.fetch(&blob).as_deref(), Some(&b"png"[..]));
    // A panel sent back only for its look keeps its build if not rebuilt.
    let built = [("board".to_owned(), "Board".to_owned())];
    assert!(rejections(&built, None, Some(&line), &Default::default()).is_empty());
}

/// The stored blob of a part.
struct PartOf(leviath_core::mime::BlobRef);

impl PartOf {
    fn of(part: &Part) -> Self {
        match &part.body {
            leviath_core::mime::PartBody::Stored(blob) => Self(blob.clone()),
            other => panic!("not stored: {other:?}"),
        }
    }
}

#[test]
fn a_panel_that_looks_right_or_can_t_be_judged_leaves_nothing() {
    let good = r#"{"verdict": "good", "problems": [], "summary": "Clear."}"#;
    // A reply may carry reasoning items beside its text.
    let reasoned = Step {
        gate: crate::tests::support::Gate::Open,
        events: Vec::new(),
        outcome: crate::tests::support::outcome(
            vec![
                TurnItem::Opaque {
                    item: json!({"type": "reasoning"}),
                },
                TurnItem::Agent {
                    text: good.to_owned(),
                },
            ],
            polywright_backend::StopReason::EndTurn,
        ),
    };
    let steps = vec![
        reasoned,
        reply("I can't tell."),
        fails(ReasonerError::Transport("down".to_owned())),
    ];
    let (rig, _) = rig(Ok(b"png".to_vec()), steps);
    let unit = rig.unit();
    let work = workspace();
    for _ in 0..3 {
        let (panel, smoke) = panel();
        unit.service
            .inspect_panel(work.path(), &panel, smoke, false);
        unit.events();
    }
    assert_eq!(unit.rig.reasoner.request_count(), 3);
    assert!(!work.path().join(VISUAL_DIR).exists());
}

#[test]
fn a_panel_built_again_is_only_drawn_and_one_that_can_t_be_is_left_alone() {
    let (rig, camera) = rig(Ok(b"png".to_vec()), Vec::new());
    let unit = rig.unit();
    let work = workspace();
    let (panel, smoke) = panel();
    unit.service
        .inspect_panel(work.path(), &panel, smoke.clone(), true);
    unit.events();
    assert_eq!(camera.shots.lock().unwrap().len(), 2);
    assert_eq!(unit.rig.reasoner.request_count(), 0);
    // A smoke test that never compiled it leaves nothing to draw.
    let uncompiled = Smoke::default();
    unit.service
        .inspect_panel(work.path(), &panel, uncompiled, false);
    unit.events();
    assert_eq!(camera.shots.lock().unwrap().len(), 2);

    let (rig, camera) = rig_failing();
    let unit = rig.unit();
    unit.service
        .inspect_panel(work.path(), &panel, smoke.clone(), false);
    unit.events();
    assert!(!unit.rig.project.root.join(PREVIEWS_DIR).exists());
    // Drawn with items, but not empty: still nothing is kept.
    let mut drawn = smoke.clone();
    drawn.populated = vec![Update::State {
        node: "n".to_owned(),
        state: pipeui_core::engine::NodeState::Idle,
    }];
    unit.service
        .inspect_panel(work.path(), &panel, drawn, false);
    unit.events();
    assert_eq!(camera.shots.lock().unwrap().len(), 3);
    assert!(!unit.rig.project.root.join(PREVIEWS_DIR).exists());
    // With no camera, nothing is drawn at all.
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .inspect_panel(work.path(), &panel, smoke, false);
    unit.events();
    assert!(!unit.rig.project.root.join(PREVIEWS_DIR).exists());
}

fn rig_failing() -> (Rig, Arc<FakeCamera>) {
    rig(Err("no GPU".to_owned()), Vec::new())
}

#[test]
fn a_preview_or_critique_that_can_t_be_written_is_only_logged() {
    let (rig, _) = rig(Ok(b"png".to_vec()), vec![reply(REPAIR)]);
    let unit = rig.unit();
    // A file where the folders go.
    let local = unit.rig.project.root.join(".polywright/local");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("panel-previews"), "in the way").unwrap();
    let work = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(work.path().join(".polywright/local")).unwrap();
    std::fs::write(
        work.path().join(".polywright/local/panel-check"),
        "in the way",
    )
    .unwrap();
    let (panel, smoke) = panel();
    unit.service
        .inspect_panel(work.path(), &panel, smoke.clone(), false);
    unit.events();
    assert_eq!(unit.rig.reasoner.request_count(), 1);
    // A list that can't be opened, beside a folder that could be made.
    unit.rig.reasoner.push(reply(REPAIR));
    let other = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(other.path().join(CHECK_DIR).join(VISUAL_LIST)).unwrap();
    unit.service
        .inspect_panel(other.path(), &panel, smoke, false);
    unit.events();
    assert!(other.path().join(VISUAL_DIR).join("board.md").exists());
}

#[test]
fn critiques_are_read_from_the_reply_s_json() {
    let critique = critique_of(REPAIR).unwrap();
    assert!(critique.repair());
    assert_eq!(critique.problems.len(), 1);
    assert!(critique_of("no json").is_none());
    assert!(critique_of("} backwards {").is_none());
    assert!(critique_of("{ never closed").is_none());
    assert!(!critique_of("{}").unwrap().repair());
    let text = Critique {
        verdict: "REPAIR".to_owned(),
        problems: vec!["Wider.".to_owned()],
        summary: "Cramped.".to_owned(),
    };
    assert!(text.repair());
    assert!(
        text.text("board", "Board")
            .starts_with("# How the Board panel (board) looks")
    );
}

#[test]
fn the_list_of_looks_keeps_pending_lines_until_their_looks_end() {
    let work = tempfile::tempdir().unwrap();
    let list = work.path().join(CHECK_DIR).join(VISUAL_LIST);
    edit_list(work.path(), &|text| {
        format!("{text}- a: {PENDING_TAG} wait\n")
    });
    edit_list(work.path(), &|text| {
        format!("{text}- b: {VISUAL_TAG} cramped\n")
    });
    assert_eq!(
        std::fs::read_to_string(&list).unwrap(),
        format!("- a: {PENDING_TAG} wait\n- b: {VISUAL_TAG} cramped\n")
    );
    // Emptied, it is gone; gone already, nothing changes.
    edit_list(work.path(), &|_| String::new());
    assert!(!list.exists());
    edit_list(work.path(), &|_| String::new());
    assert!(!list.exists());
    // One that can't be written or removed is only logged.
    std::fs::create_dir_all(&list).unwrap();
    edit_list(work.path(), &|_| String::new());
    edit_list(work.path(), &|_| "- c\n".to_string());
    assert!(list.is_dir());
}
