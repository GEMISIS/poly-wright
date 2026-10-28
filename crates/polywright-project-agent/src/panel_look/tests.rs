//! The visual check, with a fake camera and a scripted Muse: a look a
//! writer asks for is drawn with the project's items and with none, kept as
//! the preview and judged, and its verdict left on the look desk, always,
//! within its budget.

use std::sync::Mutex;

use polywright_backend::ReasonerError;
use polywright_context::testing::Seed;
use polywright_core::item::ItemRecord;
use tempfile::TempDir;

use super::*;
use crate::look_desk::{LOOK_DIR, read_verdict};
use crate::tests::kinds::{key, part, with_story};
use crate::tests::support::{Gate, Rig, Step, Unit, fails, panics, reply};

/// What one shot saw: how many of its components' bindings resolved to
/// items, and whether the shot's picture was there.
type Seen = (usize, bool);

/// A camera that draws `bytes` for every panel, or fails, and keeps what
/// each shot saw.
struct FakeCamera {
    picture: Result<Vec<u8>, String>,
    seen: Mutex<Vec<Seen>>,
}

impl PanelCamera for FakeCamera {
    fn shoot(&self, scene: &Scene<'_>, size: [u32; 2]) -> Result<Vec<u8>, String> {
        assert_eq!(size, SHOT_SIZE);
        let state = ViewState::default();
        let resolved = scene
            .spec
            .components
            .iter()
            .filter_map(|instance| instance.bind.as_ref())
            .map(|binding| (scene.slices)(binding, &state))
            .filter(|slice| !matches!(slice, ModelSlice::Empty { .. }))
            .count();
        let picture = (scene.pictures)("character/mira", "sheet").is_some();
        let first = self.seen.lock().unwrap().is_empty();
        self.seen.lock().unwrap().push((resolved, picture));
        // A failing camera still draws the panel with items.
        match first {
            true => Ok(b"png".to_vec()),
            false => self.picture.clone(),
        }
    }
}

/// A camera with a bug in it: it panics.
struct BrokenCamera;

impl PanelCamera for BrokenCamera {
    fn shoot(&self, _: &Scene<'_>, _: [u32; 2]) -> Result<Vec<u8>, String> {
        panic!("a bug in the camera")
    }
}

/// The board panel: the opening shot's fields, every shot, and New.
const BOARD: &str = "panel_id: board
title: Board
description: Every shot.
layout: { template: editor, main: main, side: side }
header:
  - controllers: [{ pack: ctl.create, kind: shot }]
components:
  - slot: main
    component: view.field_grid
    bind: { item: \"shot/opening\" }
  - slot: side
    component: view.table
    bind: { items: [shot] }
";

/// The board panel's spec.
fn board() -> PanelSpec {
    panel_spec::yaml::parse_panel(BOARD).unwrap()
}

/// The story's project, Mira's sheet a real picture, with a camera that
/// draws `picture` and a Muse that plays `steps`.
fn story(picture: Result<Vec<u8>, String>, steps: Vec<Step>) -> (Unit, Arc<FakeCamera>) {
    let mut rig = Rig::new(steps);
    with_story(&rig);
    let mut png = Vec::new();
    image::RgbaImage::new(2, 2)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(rig.project.root.join("art/mira.png"), &png).unwrap();
    let mut mira = ItemRecord::new(key("character/mira").kind, key("character/mira").id);
    mira.parts
        .push(part("sheet", "art/mira.png", "image/png", &png));
    rig.store.inner.save_item(&mira).unwrap();
    let camera = Arc::new(FakeCamera {
        picture,
        seen: Mutex::default(),
    });
    rig.camera = Some(camera.clone());
    (rig.unit(), camera)
}

/// A writer's copy, holding the board panel's file when `file`, and its
/// look asked for.
fn asked(file: bool) -> (TempDir, LookRequest) {
    let work = tempfile::tempdir().unwrap();
    if file {
        let path = panel_path(work.path(), PanelStorage::Committed, "board");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, BOARD).unwrap();
    }
    let request = LookRequest {
        hash: look_desk::panel_hash(BOARD),
        title: "Board".to_owned(),
        description: "Every shot.".to_owned(),
        brief: "Show every shot, with New.".to_owned(),
    };
    let dir = work.path().join(LOOK_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("board.request.json"),
        serde_json::to_string(&request).unwrap(),
    )
    .unwrap();
    (work, request)
}

/// Judge the board in `work`, as `request` asks, and the verdict left.
fn judged(unit: &Unit, work: &Path, request: &LookRequest) -> LookVerdict {
    unit.service
        .judge_panel(work, PanelStorage::Committed, "board", request);
    unit.events();
    read_verdict(work, "board").unwrap()
}

const REPAIR: &str = r#"Here: {"verdict": "repair", "problems": ["The badge fills the panel's height."], "summary": "The toolbar is stretched."}"#;

#[test]
fn a_look_a_writer_asks_for_is_drawn_with_items_and_without_kept_and_judged() {
    let (unit, camera) = story(Ok(b"empty".to_vec()), vec![reply(REPAIR)]);
    let (work, request) = asked(true);
    let verdict = judged(&unit, work.path(), &request);
    // With items both bindings resolve; empty, neither. (The rig's store
    // reads no files, so it has no pictures.)
    assert_eq!(*camera.seen.lock().unwrap(), [(2, false), (0, false)]);
    let previews = unit.rig.project.root.join(PREVIEWS_DIR);
    assert_eq!(std::fs::read(previews.join("board.png")).unwrap(), b"png");
    assert_eq!(
        std::fs::read(previews.join("board-empty.png")).unwrap(),
        b"empty"
    );
    assert_eq!(verdict.hash, request.hash);
    assert_eq!(verdict.judged, Judged::Repair);
    assert_eq!(verdict.problems, ["The badge fills the panel's height."]);
    assert_eq!(verdict.summary, "The toolbar is stretched.");
    // Muse saw both pictures, the rubric, the brief and the components.
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].instructions, RUBRIC);
    // Room to reason over two pictures and still answer.
    assert_eq!(asked[0].max_output_tokens, Some(LOOK_TOKENS));
    let TurnItem::User { text, parts } = &asked[0].history[0] else {
        panic!("a user turn");
    };
    assert!(text.contains("Show every shot, with New."), "{text}");
    assert!(text.contains("main (view.field_grid)"), "{text}");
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
fn a_look_that_can_t_be_had_is_still_answered_so_no_writer_waits_on_it() {
    let _t = polywright_testkit::tracing_guard();
    let good = r#"{"verdict": "good", "problems": [], "summary": "Clear."}"#;
    // A reply may carry reasoning items beside its text.
    let reasoned = Step {
        gate: Gate::Open,
        events: Vec::new(),
        outcome: crate::tests::support::outcome(
            vec![
                TurnItem::Opaque {
                    item: serde_json::json!({"type": "reasoning"}),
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
    let (unit, _) = story(Ok(b"png".to_vec()), steps);
    let (work, request) = asked(true);
    let again = |hash: &str| LookRequest {
        hash: hash.to_owned(),
        ..request.clone()
    };
    assert_eq!(judged(&unit, work.path(), &again("a")).judged, Judged::Good);
    assert_eq!(
        judged(&unit, work.path(), &again("b")),
        LookVerdict::unjudged("b", "Muse didn't judge it")
    );
    assert_eq!(
        judged(&unit, work.path(), &again("c")),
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
        judged(&unit, work.path(), &again("d")),
        LookVerdict::unjudged("d", "Muse didn't judge it in time")
    );
}

#[test]
fn a_look_without_a_camera_or_a_spec_is_answered_at_once() {
    let unit = Rig::new(Vec::new()).unit();
    let (work, request) = asked(true);
    assert_eq!(
        judged(&unit, work.path(), &request),
        LookVerdict::unjudged(&request.hash, NO_CAMERA)
    );
    // A panel file that isn't there, or isn't a spec, can't be drawn.
    let (unit, camera) = unit_with_camera();
    let (work, request) = asked(false);
    assert_eq!(
        judged(&unit, work.path(), &request),
        LookVerdict::unjudged(&request.hash, UNREADABLE)
    );
    assert!(camera.seen.lock().unwrap().is_empty());
}

/// A unit whose camera draws, and whose Muse says nothing.
fn unit_with_camera() -> (Unit, Arc<FakeCamera>) {
    story(Ok(b"png".to_vec()), Vec::new())
}

#[test]
fn a_panel_that_can_t_be_drawn_or_kept_says_so() {
    let _t = polywright_testkit::tracing_guard();
    // Drawn with items, but not empty: nothing is kept, and the look says
    // it couldn't be drawn.
    let (unit, camera) = story(Err("no GPU".to_owned()), Vec::new());
    let (work, request) = asked(true);
    assert_eq!(
        judged(&unit, work.path(), &request),
        LookVerdict::unjudged(&request.hash, "it couldn't be drawn: no GPU")
    );
    assert_eq!(camera.seen.lock().unwrap().len(), 2);
    assert!(!unit.rig.project.root.join(PREVIEWS_DIR).exists());
    // A preview that can't be written is only logged.
    let (unit, _) = story(Ok(b"png".to_vec()), vec![reply(REPAIR)]);
    let local = unit.rig.project.root.join(".polywright/local");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("panel-previews"), "in the way").unwrap();
    let (work, request) = asked(true);
    assert_eq!(judged(&unit, work.path(), &request).judged, Judged::Repair);
}

/// A bug while looking at a panel, in drawing it or in asking Muse, still
/// answers the writer that asked, so it never waits on it.
#[test]
fn a_bug_in_a_look_still_answers_its_writer() {
    let _t = polywright_testkit::tracing_guard();
    let (unit, _) = story(Ok(b"png".to_vec()), vec![panics()]);
    let (work, request) = asked(true);
    assert_eq!(
        judged(&unit, work.path(), &request),
        LookVerdict::unjudged(
            &request.hash,
            "PolyWright hit a bug looking at it: a bug while the model was called"
        )
    );
    let mut rig = Rig::new(Vec::new());
    rig.camera = Some(Arc::new(BrokenCamera));
    let unit = rig.unit();
    let (work, request) = asked(true);
    let verdict = judged(&unit, work.path(), &request);
    assert!(
        verdict.summary.contains("a bug in the camera"),
        "{}",
        verdict.summary
    );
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
fn the_look_is_told_which_components_the_panel_has() {
    let spec = board();
    assert_eq!(
        outline(&spec),
        "header (controls), main (view.field_grid), side (view.table)"
    );
    let mut many = spec.clone();
    many.components = (0..100)
        .map(|n| panel_spec::ComponentInstance {
            slot: Some(format!("s{n}")),
            component: Some("view.text_doc".to_owned()),
            ..Default::default()
        })
        .collect();
    assert_eq!(outline(&many).split(", ").count(), OUTLINE_CAP);
    // And is asked to name them.
    assert!(RUBRIC.contains("names the component it is about by its slot"));
}

#[test]
fn a_picture_is_read_from_its_item_s_part_as_it_shows_now() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".polywright")).unwrap();
    let items = polywright_context::backend::FsItems::new(dir.path());
    for kind in crate::tests::kinds::story_kinds() {
        items.save_kind(&kind).unwrap();
    }
    let mut png = Vec::new();
    image::RgbaImage::new(2, 2)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::create_dir_all(dir.path().join("art")).unwrap();
    std::fs::write(dir.path().join("art/mira.png"), &png).unwrap();
    let mut mira = ItemRecord::new(key("character/mira").kind, key("character/mira").id);
    mira.parts
        .push(part("sheet", "art/mira.png", "image/png", &png));
    items.save_item(&mira).unwrap();
    let store = polywright_context::Store::new(Arc::new(items));
    let shown = picture(&store, "character/mira", "sheet").unwrap();
    assert!(shown.starts_with(b"\x89PNG"));
    assert!(picture(&store, "character/nobody", "sheet").is_none());
}
