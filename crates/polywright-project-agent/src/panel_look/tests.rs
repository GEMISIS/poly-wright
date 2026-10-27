//! The visual check, with a fake camera and a scripted Muse: a look a
//! builder's check asks for is drawn, kept as the preview and judged, and
//! its verdict left on the look desk, always, within its budget; an
//! accepted panel is only drawn.

use std::sync::Mutex;
use std::time::Duration;

use pipeui_core::compile;
use polywright_backend::ReasonerError;
use polywright_core::pipe_catalog::catalog;
use tempfile::TempDir;

use super::*;
use crate::look_desk::{LOOK_DIR, read_verdict};
use crate::tests::support::{Gate, Rig, Step, fails, panics, reply};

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

/// A camera with a bug in it: it panics.
struct BrokenCamera;

impl PanelCamera for BrokenCamera {
    fn shoot(
        &self,
        _: &Compiled,
        _: &[Update],
        _: [u32; 2],
        _: &ProjectFiles,
    ) -> Result<Vec<u8>, String> {
        panic!("a bug in the camera")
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

/// The board panel's document.
fn board() -> serde_json::Value {
    json!({"pipeui": 1, "id": "board", "title": "Board",
           "ui": {"kind": "column", "children": [{"kind": "text", "text": "Hi"}]}})
}

/// A small panel, and what its smoke test left it showing.
fn panel() -> (PanelFile, Smoke) {
    let doc = board();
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

/// A builder's check of the board panel, asking for its look, as the
/// workspace `work` holds it, with its file there when `file`.
fn asked(work: &Path, file: bool) -> LookRequest {
    let text = board().to_string();
    if file {
        let panels = work.join(".polywright/panels");
        std::fs::create_dir_all(&panels).unwrap();
        std::fs::write(panels.join("board.json"), &text).unwrap();
    }
    let request = LookRequest {
        hash: look_desk::panel_hash(&text),
        title: "Board".to_owned(),
        description: "Every card.".to_owned(),
    };
    let dir = work.join(LOOK_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("board.request.json"),
        serde_json::to_string(&request).unwrap(),
    )
    .unwrap();
    request
}

const REPAIR: &str = r#"Here: {"verdict": "repair", "problems": ["The badge fills the panel's height."], "summary": "The toolbar is stretched."}"#;

#[test]
fn a_look_a_check_asks_for_is_drawn_kept_and_judged_once() {
    let (rig, camera) = rig(Ok(b"png".to_vec()), vec![reply(REPAIR)]);
    let unit = rig.unit();
    let work = workspace();
    // The panel's picture, as the builder's workspace has it.
    std::fs::create_dir_all(work.path().join("art")).unwrap();
    std::fs::write(work.path().join("art/look.png"), b"pixels").unwrap();
    let request = asked(work.path(), true);
    let mut looking = BTreeSet::new();
    let storage = PanelStorage::Committed;
    unit.service
        .answer_looks(work.path(), storage, &mut looking);
    unit.events();
    // Asked again before the verdict is read, it is not looked at twice.
    std::fs::write(
        work.path().join(LOOK_DIR).join("board.request.json"),
        serde_json::to_string(&request).unwrap(),
    )
    .unwrap();
    unit.service
        .answer_looks(work.path(), storage, &mut looking);
    unit.events();
    assert_eq!(camera.shots.lock().unwrap().len(), 2);
    let seen = camera.seen.lock().unwrap().clone();
    assert_eq!(seen, [Some(b"pixels".to_vec()), Some(b"pixels".to_vec())]);
    let previews = unit.rig.project.root.join(PREVIEWS_DIR);
    assert_eq!(std::fs::read(previews.join("board.png")).unwrap(), b"png");
    assert!(previews.join("board-empty.png").exists());
    let verdict = read_verdict(work.path(), "board").unwrap();
    assert_eq!(verdict.hash, request.hash);
    assert_eq!(verdict.judged, Judged::Repair);
    assert_eq!(verdict.problems, ["The badge fills the panel's height."]);
    assert_eq!(verdict.summary, "The toolbar is stretched.");
    // Muse saw both pictures, the rubric and the brief.
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked.len(), 1);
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
fn a_look_that_can_t_be_had_is_still_answered_so_no_check_waits_on_it() {
    let _t = polywright_testkit::tracing_guard();
    let good = r#"{"verdict": "good", "problems": [], "summary": "Clear."}"#;
    // A reply may carry reasoning items beside its text.
    let reasoned = Step {
        gate: Gate::Open,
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
    let judged = |hash: &str| {
        let (panel, smoke) = panel();
        let camera = unit.rig.camera.clone().unwrap();
        unit.service
            .look(camera, work.path(), panel, smoke, Some(hash.to_owned()));
        unit.events();
        read_verdict(work.path(), "board").unwrap()
    };
    assert_eq!(judged("a").judged, Judged::Good);
    assert_eq!(
        judged("b"),
        LookVerdict::unjudged("b", "Muse didn't judge it")
    );
    assert_eq!(
        judged("c"),
        LookVerdict::unjudged("c", "Muse didn't judge it")
    );
    assert_eq!(unit.rig.reasoner.request_count(), 3);
    // A Muse that doesn't answer within the budget is given up on.
    unit.rig.reasoner.push(Step {
        gate: Gate::Cancel,
        ..reply(REPAIR)
    });
    unit.service.look_budget_ms.store(20, Ordering::SeqCst);
    assert_eq!(
        judged("d"),
        LookVerdict::unjudged("d", "Muse didn't judge it in time")
    );
}

#[test]
fn a_look_without_a_camera_or_a_usable_panel_is_answered_at_once() {
    let unit = Rig::new(Vec::new()).unit();
    let work = workspace();
    let request = asked(work.path(), true);
    let mut looking = BTreeSet::new();
    let storage = PanelStorage::Committed;
    unit.service
        .answer_looks(work.path(), storage, &mut looking);
    assert_eq!(
        read_verdict(work.path(), "board"),
        Some(LookVerdict::unjudged(&request.hash, NO_CAMERA))
    );
    // A panel file that isn't there can't be used.
    let (rig, camera) = rig(Ok(b"png".to_vec()), Vec::new());
    let unit = rig.unit();
    let work = workspace();
    asked(work.path(), false);
    unit.service
        .answer_looks(work.path(), storage, &mut BTreeSet::new());
    let verdict = read_verdict(work.path(), "board").unwrap();
    assert_eq!(verdict.judged, Judged::Unjudged);
    assert!(
        verdict.summary.starts_with("it couldn't be used: "),
        "{}",
        verdict.summary
    );
    // Nor one that doesn't work when used.
    let stuck = json!({"pipeui": 1, "id": "board", "title": "Board", "ui": {"kind": "row", "children": [
        {"kind": "text", "text": "Cards"},
        {"kind": "badge", "text": "Being set up", "level": "pending"}
    ]}});
    let work = workspace();
    let request = asked(work.path(), false);
    let panels = work.path().join(".polywright/panels");
    std::fs::create_dir_all(&panels).unwrap();
    std::fs::write(panels.join("board.json"), stuck.to_string()).unwrap();
    // A look already being answered is not asked again.
    let mut looking = BTreeSet::from([format!("board {}", request.hash)]);
    unit.service
        .answer_looks(work.path(), storage, &mut looking);
    assert_eq!(read_verdict(work.path(), "board"), None);
    unit.service
        .answer_looks(work.path(), storage, &mut BTreeSet::new());
    let verdict = read_verdict(work.path(), "board").unwrap();
    assert!(
        verdict.summary.contains("smoke test"),
        "{}",
        verdict.summary
    );
    assert!(camera.shots.lock().unwrap().is_empty());
}

#[test]
fn an_accepted_panel_is_only_drawn_and_one_that_can_t_be_is_left_alone() {
    let _t = polywright_testkit::tracing_guard();
    let (rig, camera) = rig(Ok(b"png".to_vec()), Vec::new());
    let unit = rig.unit();
    let work = workspace();
    let (panel, smoke) = panel();
    unit.service
        .preview_panel(work.path(), &panel, smoke.clone());
    unit.events();
    assert_eq!(camera.shots.lock().unwrap().len(), 2);
    assert_eq!(unit.rig.reasoner.request_count(), 0);
    assert_eq!(read_verdict(work.path(), "board"), None);
    // A smoke test that never compiled it leaves nothing to draw, and a
    // look asked for says so.
    let camera_now = unit.rig.camera.clone().unwrap();
    unit.service.look(
        camera_now,
        work.path(),
        panel.clone(),
        Smoke::default(),
        Some("h".to_owned()),
    );
    unit.events();
    assert_eq!(camera.shots.lock().unwrap().len(), 2);
    assert_eq!(
        read_verdict(work.path(), "board"),
        Some(LookVerdict::unjudged("h", UNCOMPILED))
    );

    let (rig, camera) = rig_failing();
    let unit = rig.unit();
    unit.service
        .preview_panel(work.path(), &panel, smoke.clone());
    unit.events();
    assert!(!unit.rig.project.root.join(PREVIEWS_DIR).exists());
    // Drawn with items, but not empty: still nothing is kept, and a look
    // asked for says it couldn't be drawn.
    let mut drawn = smoke.clone();
    drawn.populated = vec![Update::State {
        node: "n".to_owned(),
        state: pipeui_core::engine::NodeState::Idle,
    }];
    let failing = unit.rig.camera.clone().unwrap();
    unit.service.look(
        failing,
        work.path(),
        panel.clone(),
        drawn,
        Some("h".to_owned()),
    );
    unit.events();
    assert_eq!(camera.shots.lock().unwrap().len(), 3);
    assert!(!unit.rig.project.root.join(PREVIEWS_DIR).exists());
    assert_eq!(
        read_verdict(work.path(), "board"),
        Some(LookVerdict::unjudged("h", "it couldn't be drawn: no GPU"))
    );
    // With no camera, nothing is drawn at all.
    let unit = Rig::new(Vec::new()).unit();
    unit.service.preview_panel(work.path(), &panel, smoke);
    unit.events();
    assert!(!unit.rig.project.root.join(PREVIEWS_DIR).exists());
}

fn rig_failing() -> (Rig, Arc<FakeCamera>) {
    rig(Err("no GPU".to_owned()), Vec::new())
}

#[test]
fn a_preview_that_can_t_be_written_is_only_logged() {
    let _t = polywright_testkit::tracing_guard();
    let (rig, _) = rig(Ok(b"png".to_vec()), vec![reply(REPAIR)]);
    let unit = rig.unit();
    // A file where the folders go.
    let local = unit.rig.project.root.join(".polywright/local");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("panel-previews"), "in the way").unwrap();
    let work = workspace();
    let (panel, smoke) = panel();
    let camera = unit.rig.camera.clone().unwrap();
    unit.service
        .look(camera, work.path(), panel, smoke, Some("h".to_owned()));
    unit.events();
    assert_eq!(unit.rig.reasoner.request_count(), 1);
    let verdict = read_verdict(work.path(), "board").unwrap();
    assert_eq!(verdict.judged, Judged::Repair);
}

/// A bug while looking at a panel, in drawing it or in asking Muse, still
/// answers the check that asked, so it never waits on it; a preview's is
/// only logged.
#[test]
fn a_bug_in_a_look_still_answers_its_check() {
    let _t = polywright_testkit::tracing_guard();
    let (rig, _) = rig(Ok(b"png".to_vec()), vec![panics()]);
    let unit = rig.unit();
    let work = workspace();
    let (board, smoke) = panel();
    let camera = unit.rig.camera.clone().unwrap();
    unit.service
        .look(camera, work.path(), board, smoke, Some("h".to_owned()));
    unit.events();
    let verdict = read_verdict(work.path(), "board").unwrap();
    assert_eq!(
        verdict,
        LookVerdict::unjudged(
            "h",
            "PolyWright hit a bug looking at it: a bug while the model was called"
        )
    );
    let (board, smoke) = panel();
    let work = workspace();
    unit.service
        .look(Arc::new(BrokenCamera), work.path(), board, smoke, None);
    unit.events();
    assert_eq!(read_verdict(work.path(), "board"), None);
}

#[test]
fn critiques_are_read_from_the_reply_s_json() {
    let critique = critique_of(REPAIR).unwrap();
    assert_eq!(critique.sorted().0.len(), 1);
    assert!(critique_of("no json").is_none());
    assert!(critique_of("} backwards {").is_none());
    assert!(critique_of("{ never closed").is_none());
    assert_eq!(
        critique_of("{}").unwrap().sorted(),
        (Vec::new(), Vec::new())
    );
    // An answer in the older shape: its verdict says how severe it is.
    let shouted = Critique {
        verdict: "REPAIR".to_owned(),
        problems: vec!["Wider.".to_owned()],
        summary: "Cramped.".to_owned(),
        ..Critique::default()
    };
    assert_eq!(
        shouted.verdict("h"),
        LookVerdict {
            hash: "h".to_owned(),
            judged: Judged::Repair,
            problems: vec!["Wider.".to_owned()],
            polish: Vec::new(),
            summary: "Cramped.".to_owned(),
        }
    );
    let fine = critique_of(r#"{"verdict": "good", "problems": ["Tighter."]}"#).unwrap();
    assert_eq!(fine.verdict("h").judged, Judged::Good);
    // Within the budget the check waits.
    assert!(Duration::from_millis(look_desk::LOOK_BUDGET_MS) < look_desk::LOOK_WAIT);
}

/// What Muse said of a live run's Overview: a working panel, refused twice
/// for a repeated heading and a button that didn't look primary, then lost.
const POLISH_ONLY: &str = r#"{"findings": [
    {"category": "heading", "problem": "`summary` duplicates its container title: change its `text` to start at the counts."},
    {"category": "Emphasis", "problem": "`open-social-posts-button` does not look primary: change its `variant` to `primary`."}
], "summary": "Overview content is correct and live but the summary heading is duplicated."}"#;

/// What Muse said of a live run's Docs: tabs over a blank area.
const BLOCKED: &str = r#"{"findings": [
    {"category": "empty", "problem": "the whole panel shows no markdown content: show the docs in the tabs."},
    {"category": "missing", "problem": "`index` table is not visible: show it beside the tabs."},
    {"category": "layout", "problem": "the whole panel has no heading row: add one."},
    "the tab labels could say the docs' own names"
], "summary": "Wrong tabs on a blank area."}"#;

#[test]
fn only_a_blocking_finding_sends_a_panel_back_and_polish_is_kept() {
    // Polish alone: the panel is good, and what would polish it is kept.
    let polish = critique_of(POLISH_ONLY).unwrap().verdict("h");
    assert_eq!(polish.judged, Judged::Good);
    assert!(polish.problems.is_empty());
    assert_eq!(polish.polish.len(), 2);
    assert!(polish.polish[0].starts_with("heading: `summary` duplicates"));
    assert!(polish.polish[1].starts_with("emphasis: `open-social-posts-button`"));
    assert_eq!(polish.repair_text("campaign-overview"), None);
    assert_eq!(polish.polish_notes(), polish.polish.as_slice());
    // A blank area or missing content: sent back for those alone, with the
    // polish (and a finding that names no category) beside them.
    let blocked = critique_of(BLOCKED).unwrap().verdict("h");
    assert_eq!(blocked.judged, Judged::Repair);
    assert_eq!(
        blocked.problems,
        [
            "empty: the whole panel shows no markdown content: show the docs in the tabs.",
            "missing: `index` table is not visible: show it beside the tabs."
        ]
    );
    assert_eq!(
        blocked.polish,
        [
            "layout: the whole panel has no heading row: add one.",
            "the tab labels could say the docs' own names"
        ]
    );
    let text = blocked.repair_text("campaign-docs").unwrap();
    assert!(text.contains("- missing: `index` table"), "{text}");
    assert!(text.contains(look_desk::POLISH_TOO), "{text}");
    // A finding with no words is no finding.
    let blank = critique_of(r#"{"findings": [{"category": "empty"}, ""]}"#).unwrap();
    assert_eq!(blank.verdict("h").judged, Judged::Good);
    // Each category the rubric names sorts as it says.
    for category in BLOCKING {
        assert!(RUBRIC.contains(&format!("- {category}: ")), "{category}");
    }
    assert!(RUBRIC.contains("Polish (kept with the panel"));
}

#[test]
fn the_look_is_told_which_elements_the_panel_has() {
    let ui = serde_json::json!({"kind": "column", "children": [
        {"kind": "row", "children": [{"kind": "button", "id": "save"}]},
        {"kind": "text"},
        {"kind": "card", "id": "side", "children": [{"kind": "badge", "id": "state"}]}
    ]});
    assert_eq!(outline(&ui), "save (button), side (card), state (badge)");
    assert_eq!(outline(&serde_json::json!(null)), "");
    let many = serde_json::json!({"kind": "column", "children":
        (0..100).map(|n| serde_json::json!({"kind": "text", "id": format!("t{n}")})).collect::<Vec<_>>()});
    assert_eq!(outline(&many).split(", ").count(), OUTLINE_CAP);
    // And is asked to name them.
    assert!(RUBRIC.contains("names the element it is about by its id"));
}
