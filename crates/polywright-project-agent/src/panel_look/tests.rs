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
    /// The agents each shot's model said can't run.
    blocked: Mutex<Vec<Vec<String>>>,
    /// The tabs each shot opened.
    tabs: Mutex<Vec<Vec<(String, usize)>>>,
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
        let picture = scene.media.picture("character/mira", "sheet").is_some();
        let first = self.seen.lock().unwrap().is_empty();
        self.seen.lock().unwrap().push((resolved, picture));
        let blocked = scene.model.unavailable.keys().cloned().collect();
        self.blocked.lock().unwrap().push(blocked);
        self.tabs.lock().unwrap().push(scene.tabs.to_vec());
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
        blocked: Mutex::default(),
        tabs: Mutex::default(),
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
        round: 1,
        repairing: Vec::new(),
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

/// A request to look at the file `hash`, as a first look.
fn at(hash: &str) -> LookRequest {
    LookRequest {
        hash: hash.to_owned(),
        title: "Board".to_owned(),
        description: String::new(),
        brief: String::new(),
        round: 1,
        repairing: Vec::new(),
    }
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
    // With items both bindings resolve, and Mira's sheet is read from its
    // file; empty, neither.
    assert_eq!(*camera.seen.lock().unwrap(), [(2, true), (0, false)]);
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
fn a_look_sees_which_of_its_agents_can_t_run_as_the_app_shows_them() {
    // Live run 6's previews showed "Sound Designer: ready" for an agent no
    // model could run.
    let (unit, camera) = story(Ok(b"png".to_vec()), vec![reply(REPAIR)]);
    *unit.service.backend_status.lock().unwrap() =
        polywright_backend::BackendStatus::NotInstalled {
            hint: "brew install leviath".to_owned(),
        };
    let (work, request) = asked(true);
    let with_agents = BOARD.replace(
        "header:\n",
        "header:\n  - component: view.agent_status\n    bind: { item: agent/coder }\n",
    );
    let path = panel_path(work.path(), PanelStorage::Committed, "board");
    std::fs::write(path, with_agents).unwrap();
    judged(&unit, work.path(), &request);
    let blocked = camera.blocked.lock().unwrap();
    assert_eq!(blocked[0], ["coder"]);
}

#[test]
fn the_agents_a_spec_names_are_its_buttons_and_its_status_views_once_each() {
    let spec = panel_spec::yaml::parse_panel(
        "panel_id: p
title: P
description: d
layout: { single: main }
header:
  - component: view.agent_status
    bind: { item: agent/painter }
  - controllers: [{ pack: ctl.invoke, agent: painter }, { pack: ctl.invoke, agent: singer }]
components:
  - slot: main
    component: view.field_grid
    bind: { item: shot/opening }
    controllers: [ctl.field_edit]
",
    )
    .unwrap();
    assert_eq!(named_agents(&spec), ["painter", "singer"]);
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
        LookVerdict::unjudged("b", "Muse's answer wasn't a critique: \"I can't tell.\"")
            .answering(&again("b"))
    );
    let down = judged(&unit, work.path(), &again("c"));
    assert_eq!(down.judged, Judged::Unjudged);
    assert!(
        down.summary
            .starts_with("couldn't judge: Muse couldn't be asked: "),
        "{}",
        down.summary
    );
    assert!(down.summary.contains("down"), "{}", down.summary);
    assert_eq!(unit.rig.reasoner.request_count(), 3);
    // A Muse that doesn't answer within the budget is given up on.
    unit.rig.reasoner.push(Step {
        gate: Gate::Cancel,
        ..reply(REPAIR)
    });
    unit.service.look_budget_ms.store(20, Ordering::SeqCst);
    assert_eq!(
        judged(&unit, work.path(), &again("d")),
        LookVerdict::unjudged("d", TOO_SLOW).answering(&again("d"))
    );
    assert_eq!(
        LookVerdict::unjudged("d", TOO_SLOW).summary,
        "couldn't judge: Muse didn't answer in time"
    );
}

#[test]
fn a_reply_that_is_no_critique_is_quoted_in_why() {
    assert_eq!(
        unparsed("  "),
        format!(
            "Muse answered with no text: its {LOOK_TOKENS} tokens may have gone to its reasoning"
        )
    );
    let long = "é".repeat(QUOTED + 5);
    let said = unparsed(&long);
    assert!(
        said.ends_with(&format!("{}...\"", "é".repeat(QUOTED))),
        "{said}"
    );
}

#[test]
fn the_judge_is_told_runtime_and_empty_states_are_not_the_specs_to_fix() {
    for words in [
        "\"Loading...\"",
        "\"Nothing here to ask about yet\"",
        "runtime and empty states",
        "which shows the project's real data",
        "Never ask for such a state's words to be changed",
    ] {
        assert!(RUBRIC.contains(words), "{words}");
    }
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
        LookVerdict::unjudged(&request.hash, "it couldn't be drawn: no GPU").answering(&request)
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
        shouted.verdict(&at("h"), &board()),
        LookVerdict {
            hash: "h".to_owned(),
            judged: Judged::Repair,
            problems: vec!["Wider.".to_owned()],
            polish: Vec::new(),
            summary: "Cramped.".to_owned(),
            round: 1,
            repairing: Vec::new(),
        }
    );
    let fine = critique_of(r#"{"verdict": "good", "problems": ["Tighter."]}"#).unwrap();
    assert_eq!(fine.verdict(&at("h"), &board()).judged, Judged::Good);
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
    let polish = critique_of(POLISH_ONLY)
        .unwrap()
        .verdict(&at("h"), &board());
    assert_eq!(polish.judged, Judged::Good);
    assert!(polish.problems.is_empty());
    assert_eq!(polish.polish.len(), 2);
    assert!(polish.polish[0].starts_with("heading: `summary` duplicates"));
    assert!(polish.polish[1].starts_with("emphasis: `open-social-posts-button`"));
    assert_eq!(polish.polish_notes(), polish.polish.as_slice());
    // A blank area or missing content: sent back for those alone, with the
    // polish (and a finding that names no category) beside them.
    let blocked = critique_of(BLOCKED).unwrap().verdict(&at("h"), &board());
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
    assert_eq!(blank.verdict(&at("h"), &board()).judged, Judged::Good);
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

/// Live run 5's Level Maps panel, as its writer wrote it.
const LEVEL_MAPS: &str = r#"panel_id: level-maps
title: Level Maps
description: Pick a level, paint its tile map, place enemies and flies, edit its fields, or ask Level Designer to relayout.
layout:
  template: editor
  bottom:
    - fields
  main:
    - map
  side:
    - levels
selections:
  level:
    kind: level
    default: first
header:
  - component: view.agent_status
    bind:
      item: agent/level-designer
  - controllers:
      - pack: ctl.invoke
        agent: level-designer
        item: $level
        label: Relayout route
        slot: tilemap
components:
  - slot: levels
    component: view.table
    bind:
      items:
        - level
    controllers:
      - pack: ctl.select
        into: level
  - slot: map
    component: view.tile_grid
    bind:
      item: $level
    props:
      part: tilemap
      tile_asset: art
      tiles_via_link: tiles
    controllers:
      - ctl.tile_paint
      - ctl.arrange
      - ctl.navigate
  - slot: fields
    component: view.field_grid
    bind:
      item: $level
    controllers:
      - ctl.field_edit
"#;

/// What Muse said of it, word for word, in live run 5.
const LEVEL_MAPS_LOOK: &str = r#"{"findings": [
    {"category": "empty", "problem": "`map` shows \"Nothing to show yet\" instead of the level map: bind `view.tile_grid` to the `$level` asset tilemap for pond-hop so the reachable hop route is painted"},
    {"category": "wrong", "problem": "`header` shows Level Designer unknown: bind `view.agent_status` to the live agent/level-designer status instead of the static unknown placeholder"},
    {"category": "controls", "problem": "`map` shows only Erase/Select paint tools: add `ctl.arrange` and `ctl.navigate` to `view.tile_grid` so the map can be arranged and navigated"},
    {"category": "missing", "problem": "`fields` has no description field: add it to its fields"}
], "summary": "The tile map never renders and the designer status is stuck."}"#;

#[test]
fn a_finding_the_catalog_can_t_do_never_sends_a_panel_back() {
    // Live run 5: each of the three was what the validator refuses or
    // the runtime decides, so the writer could do none of them, and the
    // panel was added flagged as unrepaired.
    let spec = panel_spec::yaml::parse_panel(LEVEL_MAPS).unwrap();
    let verdict = critique_of(LEVEL_MAPS_LOOK)
        .unwrap()
        .verdict(&at("h"), &spec);
    assert_eq!(
        verdict.problems,
        ["missing: `fields` has no description field: add it to its fields"],
        "only what can be done blocks it"
    );
    assert_eq!(verdict.polish.len(), 3, "{:?}", verdict.polish);
    assert!(
        verdict.polish[0].starts_with(
            "not doable as asked (`view.tile_grid` takes one_of(grid | record{}), never a file"
        ),
        "{}",
        verdict.polish[0]
    );
    assert!(verdict.polish[1].contains("`view.agent_status` shows the agent's state"));
    assert!(
        verdict.polish[2].contains("`view.tile_grid` carries ctl.arrange and ctl.navigate already"),
        "{}",
        verdict.polish[2]
    );
    // What can be done stays blocking: a picture bound to a file it takes,
    // or a pack it doesn't carry.
    for doable in [
        "`map` shows nothing: add `ctl.select_region` to it",
        "`levels` shows no rows: bind it to every level",
        "`fields` is cut off: give it more room",
        "`ghost` shows nothing: bind it to the asset",
    ] {
        assert_eq!(
            undoable(doable, &spec, &Catalog::builtin()),
            None,
            "{doable}"
        );
    }
    let mut canvas = spec.clone();
    canvas.components[1].component = Some("view.image_canvas".to_owned());
    let picture = "`map` shows nothing: bind it to the asset art/map.png";
    assert_eq!(undoable(picture, &canvas, &Catalog::builtin()), None);
    // A component the catalog doesn't know, or none, is no reason.
    canvas.components[1].component = Some("view.nothing".to_owned());
    assert_eq!(undoable(picture, &canvas, &Catalog::builtin()), None);
    canvas.components[1].component = None;
    assert_eq!(undoable(picture, &canvas, &Catalog::builtin()), None);
}

#[test]
fn the_judge_is_told_what_each_component_takes_and_what_a_repair_was_to_fix() {
    let spec = panel_spec::yaml::parse_panel(LEVEL_MAPS).unwrap();
    let said = shapes(&spec, &Catalog::builtin());
    assert!(
        said.contains("- map (view.tile_grid): takes one_of(grid | record{}); props: "),
        "{said}"
    );
    assert!(
        said.contains("packs on it: ctl.tile_paint, ctl.arrange, ctl.navigate"),
        "{said}"
    );
    assert!(
        said.contains(
            "- header (view.agent_status): takes record{}; props: none; packs on it: none"
        ),
        "{said}"
    );
    // A component the catalog doesn't know is not described.
    let mut odd = spec.clone();
    odd.components[0].component = Some("view.nothing".to_owned());
    assert!(!shapes(&odd, &Catalog::builtin()).contains("view.nothing"));
    assert!(RUBRIC.contains("never ask for it to be made live"));
    assert!(RUBRIC.contains("never to add a pack it carries already"));
}

#[test]
fn the_judge_is_told_which_parts_are_not_made_yet() {
    // Live run 12's tile set had no tiles yet, and both looks at the level
    // editor sent it back for a tile gallery showing one card with the
    // set's initial: the runtime's placeholder, which no binding fixes.
    let (unit, _) = story(Ok(b"png".to_vec()), vec![reply(REPAIR)]);
    let (work, request) = asked(true);
    judged(&unit, work.path(), &request);
    let asked = unit.rig.reasoner.requests();
    let text = match &asked[0].history[0] {
        TurnItem::User { text, .. } => text.clone(),
        _ => String::new(),
    };
    assert!(
        text.contains("Not made yet (no file, so a view bound to one shows the runtime's"),
        "{text}"
    );
    assert!(
        text.contains("shot/opening's frame, shot/opening's boards."),
        "{text}"
    );
    // Mira's sheet is made, and an attachment is no kind of the project's.
    assert!(!text.contains("mira's sheet"), "{text}");
    assert!(!text.contains("attachment/"), "{text}");
    // Every part made says nothing; a long list is cut, with how many more.
    assert_eq!(unmade_words(&[]), None);
    let many: Vec<String> = (1..=23).map(|n| format!("level/l{n}'s layout")).collect();
    let said = unmade_words(&many).unwrap();
    assert!(said.ends_with("level/l20's layout, and 3 more."), "{said}");
    // Kinds that can't be read leave nothing to tell.
    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.unmade_parts().is_empty());
}

#[test]
fn a_second_look_is_told_what_the_first_found_and_answers_its_round() {
    let (unit, _) = story(Ok(b"png".to_vec()), vec![reply(REPAIR)]);
    let (work, mut request) = asked(true);
    request.round = 2;
    request.repairing = vec!["empty: `main` shows nothing.".to_owned()];
    let verdict = judged(&unit, work.path(), &request);
    assert_eq!((verdict.judged, verdict.round), (Judged::Repair, 2));
    assert_eq!(verdict.repairing, request.repairing);
    let asked = unit.rig.reasoner.requests();
    let text = match &asked[0].history[0] {
        TurnItem::User { text, .. } => text.clone(),
        _ => String::new(),
    };
    assert!(
        text.contains("written again to fix what its last look found blocking:\n- empty: `main` shows nothing."),
        "{text}"
    );
    assert!(text.contains("What each takes, by the catalog"), "{text}");
}

/// Live run 8's music-and-sfx panel: two tabs, each with its agent's
/// status and buttons in the header.
const MUSIC_AND_SFX: &str = "panel_id: board
title: Music & Sound Effects
description: Audition the loop and the effects.
layout:
  tabs:
    - title: Music
      content: { template: browser, list: tracks, detail: [track_fields] }
    - title: Sound Effects
      content: { template: browser, list: effects, detail: [effect_fields] }
selections:
  track: { kind: shot, default: first }
  effect: { kind: shot, default: first }
header:
  - component: view.agent_status
    bind: { item: agent/composer }
  - controllers: [{ pack: ctl.invoke, agent: composer, item: $track, label: Compose loop }]
  - component: view.agent_status
    bind: { item: agent/designer }
  - controllers: [{ pack: ctl.invoke, agent: designer, item: $effect, label: Make clip }]
components:
  - slot: tracks
    component: view.table
    bind: { items: [shot] }
    controllers: [{ pack: ctl.select, into: track }]
  - slot: track_fields
    component: view.field_grid
    bind: { item: $track }
  - slot: effects
    component: view.table
    bind: { items: [shot] }
    controllers: [{ pack: ctl.select, into: effect }]
  - slot: effect_fields
    component: view.field_grid
    bind: { item: $effect }
";

/// One way a layout is drawn: the open tabs' titles and paths.
type Way = (Vec<String>, Vec<(String, usize)>);

/// The ways the layout `yaml` is drawn for its look.
fn ways(yaml: &str) -> Vec<Way> {
    let value: serde_json::Value = panel_spec::yaml::from_yaml(yaml).unwrap();
    let layout = Layout::from_value(value).unwrap();
    let layout = PresetLayers::builtin_ref().expand_layout(&layout).unwrap();
    tab_views(&layout)
        .into_iter()
        .map(|view| (view.titles, view.open))
        .collect()
}

/// A way: the open tabs' titles, and their `(path, at)` pairs.
fn way(titles: &[&str], pairs: &[(&str, usize)]) -> Way {
    (
        titles.iter().map(|title| (*title).to_owned()).collect(),
        open(pairs),
    )
}

/// The open tabs of a way, from `(path, at)` pairs.
fn open(pairs: &[(&str, usize)]) -> Vec<(String, usize)> {
    pairs
        .iter()
        .map(|(path, at)| ((*path).to_owned(), *at))
        .collect()
}

#[test]
fn every_tab_of_a_panel_is_open_in_one_of_the_ways_its_look_draws_it() {
    // Without tabs: once, as it opens.
    assert_eq!(
        ways("{ template: editor, main: m, side: s }"),
        [way(&[], &[])]
    );
    // Live run 8's panel: once per tab.
    let spec = panel_spec::yaml::parse_panel(MUSIC_AND_SFX).unwrap();
    let layout = PresetLayers::builtin_ref()
        .expand_layout(&spec.layout)
        .unwrap();
    assert_eq!(
        tab_views(&layout),
        [
            TabView {
                titles: vec!["Music".to_owned()],
                open: open(&[("root", 0)]),
            },
            TabView {
                titles: vec!["Sound Effects".to_owned()],
                open: open(&[("root", 1)]),
            },
        ]
    );
    // Tabs inside a tab, and tabs side by side: each tab once, the others
    // on their first.
    let nested = "tabs:
  - title: A
    content: { tabs: [{ title: A1, content: a1 }, { title: A2, content: a2 }] }
  - title: B
    content: b
";
    assert_eq!(
        ways(nested),
        [
            way(&["A", "A1"], &[("root", 0), ("root/tab0", 0)]),
            way(&["A", "A2"], &[("root", 0), ("root/tab0", 1)]),
            way(&["B"], &[("root", 1)]),
        ]
    );
    let beside = "split:
  direction: horizontal
  a: { tabs: [{ title: L1, content: l1 }, { title: L2, content: l2 }] }
  b:
    grid:
      rows: 1
      cols: 2
      cells: [c, { tabs: [{ title: R1, content: r1 }, { title: R2, content: r2 }] }]
";
    assert_eq!(
        ways(beside),
        [
            way(&["L1", "R1"], &[("root/a", 0), ("root/b/1", 0)]),
            way(&["R1", "L2"], &[("root/b/1", 0), ("root/a", 1)]),
            way(&["L1", "R2"], &[("root/a", 0), ("root/b/1", 1)]),
        ]
    );
    // A row of no tabs opens as it is; of many tabs, at most the cap.
    assert_eq!(ways("tabs: []"), [way(&[], &[])]);
    let many: Vec<String> = (0..9)
        .map(|at| format!("{{ title: T{at}, content: s{at} }}"))
        .collect();
    let many = ways(&format!("tabs: [{}]", many.join(", ")));
    assert_eq!(many.len(), MOST_TAB_VIEWS);
}

#[test]
fn a_look_at_a_panel_with_tabs_draws_and_shows_every_tab() {
    // Live run 8's look saw only the Music tab, and sent the panel back
    // for the Sound Designer's header its Sound Effects tab shows.
    let (unit, camera) = story(Ok(b"empty".to_vec()), vec![reply(REPAIR)]);
    let (work, request) = asked(true);
    let path = panel_path(work.path(), PanelStorage::Committed, "board");
    std::fs::write(path, MUSIC_AND_SFX).unwrap();
    judged(&unit, work.path(), &request);
    // Each tab with items, then empty as it opens.
    assert_eq!(
        *camera.tabs.lock().unwrap(),
        [open(&[("root", 0)]), open(&[("root", 1)]), vec![]]
    );
    let asked = unit.rig.reasoner.requests();
    let TurnItem::User { text, parts } = &asked[0].history[0] else {
        panic!("a user turn");
    };
    assert_eq!(parts.len(), 3);
    assert!(
        text.contains(
            "one screenshot with items for each, in this order:\n1. the tab Music\n2. the tab \
             Sound Effects\nthen one empty"
        ),
        "{text}"
    );
    assert!(text.contains("what any tab shows is not missing"), "{text}");
    // The preview is the first tab's.
    let previews = unit.rig.project.root.join(PREVIEWS_DIR);
    assert_eq!(std::fs::read(previews.join("board.png")).unwrap(), b"png");
}
