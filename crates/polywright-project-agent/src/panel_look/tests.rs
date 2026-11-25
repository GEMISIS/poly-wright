//! The visual check, with a fake camera and a scripted vision model: a look a
//! writer asks for is drawn with the project's items and with none, kept as
//! the preview and judged, and its verdict left on the look desk, always,
//! within its budget.

use std::sync::Mutex;

use polywright_backend::ReasonerError;
use polywright_context::testing::Seed;
use polywright_core::item::ItemRecord;
use tempfile::TempDir;

use super::*;
use crate::look_desk::{Judged, LOOK_DIR, read_verdict};
use crate::tests::kinds::{key, part, with_story};
use crate::tests::support::{
    Gate, Rig, Step, Unit, billed, call, calls, fails, one_call, panics, reply,
};

/// What one shot saw: how many of its components' bindings resolved to
/// items, and whether the shot's picture was there.
pub(crate) type Seen = (usize, bool);

/// A camera that draws `bytes` for every panel, or fails, and keeps what
/// each shot saw.
pub(crate) struct FakeCamera {
    picture: Result<Vec<u8>, String>,
    pub(crate) seen: Mutex<Vec<Seen>>,
    /// The agents each shot's model said can't run.
    blocked: Mutex<Vec<Vec<String>>>,
    /// The tabs each shot opened.
    tabs: Mutex<Vec<Vec<(String, usize)>>>,
    /// What every shot measures as cut off.
    cut: Mutex<Vec<Measured>>,
}

impl PanelCamera for FakeCamera {
    fn shoot(&self, scene: &Scene<'_>, size: [u32; 2]) -> Result<Shot, String> {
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
            true => Ok(Shot {
                png: b"png".to_vec(),
                screens: Vec::new(),
                height: 0,
                cut: self.cut.lock().unwrap().clone(),
                settled: true,
            }),
            false => self.picture.clone().map(|png| Shot {
                png,
                screens: Vec::new(),
                height: 0,
                cut: self.cut.lock().unwrap().clone(),
                settled: true,
            }),
        }
    }
}

/// A camera with a bug in it: it panics.
struct BrokenCamera;

impl PanelCamera for BrokenCamera {
    fn shoot(&self, _: &Scene<'_>, _: [u32; 2]) -> Result<Shot, String> {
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
/// draws `picture` and a vision model that plays `steps`.
pub(crate) fn story(picture: Result<Vec<u8>, String>, steps: Vec<Step>) -> (Unit, Arc<FakeCamera>) {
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
        cut: Mutex::default(),
    });
    rig.camera = Some(camera.clone());
    (rig.unit(), camera)
}

/// A writer's copy, holding the board panel's file when `file`, and its
/// look asked for.
fn asked(file: bool) -> (TempDir, LookRequest) {
    asked_of(file.then_some(BOARD))
}

/// A writer's copy, holding the board panel's file as `yaml` says when
/// there is one, and its look asked for.
fn asked_of(yaml: Option<&str>) -> (TempDir, LookRequest) {
    let work = tempfile::tempdir().unwrap();
    if let Some(yaml) = yaml {
        let path = panel_path(work.path(), PanelStorage::Committed, "board");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, yaml).unwrap();
    }
    let request = LookRequest {
        hash: crate::run_docs::panel_hash(yaml.unwrap_or(BOARD)),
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

/// Judge the board in `work`, as `request` asks, and the verdict left.
fn judged(unit: &Unit, work: &Path, request: &LookRequest) -> LookVerdict {
    let task = polywright_core::TaskId("task_look".to_string());
    unit.service
        .judge_panel((&task, work), PanelStorage::Committed, "board", request);
    unit.events();
    read_verdict(work, "board").unwrap()
}

/// The vision model's call of submit_critique with `arguments`.
pub(crate) fn critiqued(arguments: serde_json::Value) -> Step {
    calls(vec![call("look", SUBMIT_CRITIQUE, arguments)])
}

/// The vision model's critique sending the board back for its badge.
pub(crate) fn repair() -> Step {
    critiqued(serde_json::json!({
        "ok": false,
        "findings": [{
            "severity": "blocking",
            "component": "main",
            "action": "rearrange",
            "problem": "The badge fills the panel's height.",
            "fix": "Put it in the header."
        }],
        "summary": "The toolbar is stretched."
    }))
}

/// The vision model's critique finding nothing.
pub(crate) fn good() -> serde_json::Value {
    serde_json::json!({"ok": true, "findings": [], "summary": "Clear."})
}

#[test]
fn a_look_a_writer_asks_for_is_drawn_with_items_and_without_kept_and_judged() {
    let (unit, camera) = story(Ok(b"empty".to_vec()), vec![repair()]);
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
    assert_eq!(verdict.problems.len(), 1);
    assert_eq!(
        verdict.problems[0].said(),
        "`main`: The badge fills the panel's height. Fix: Put it in the header."
    );
    assert_eq!(verdict.summary, "The toolbar is stretched.");
    // The vision model saw both pictures, the rubric, the brief and the components.
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].instructions, RUBRIC);
    // It answers through the tool whose schema closes its fields.
    assert_eq!(asked[0].tools.len(), 1);
    assert_eq!(asked[0].tools[0].name, SUBMIT_CRITIQUE);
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
    let (unit, camera) = story(Ok(b"png".to_vec()), vec![repair()]);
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
  - controllers: [{ pack: ctl.invoke, agent: painter, prompt: Go }, { pack: ctl.invoke, agent: singer, prompt: Go }]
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
    // A reply may carry reasoning items beside its call.
    let reasoned = Step {
        gate: Gate::Open,
        events: Vec::new(),
        outcome: crate::tests::support::outcome(
            vec![
                TurnItem::Opaque {
                    item: serde_json::json!({"type": "reasoning"}),
                },
                call("look", SUBMIT_CRITIQUE, good()),
            ],
            polywright_backend::StopReason::EndTurn,
        ),
    };
    let steps = vec![
        reasoned,
        reply("I can't tell."),
        reply("I can't tell."),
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
        LookVerdict::unjudged(
            "b",
            "The vision model's answer wasn't a critique: \"I can't tell.\""
        )
        .answering(&again("b"))
    );
    let down = judged(&unit, work.path(), &again("c"));
    assert_eq!(down.judged, Judged::Unjudged);
    assert!(
        down.summary
            .starts_with("couldn't judge: The vision model couldn't be asked: "),
        "{}",
        down.summary
    );
    assert!(down.summary.contains("down"), "{}", down.summary);
    assert_eq!(unit.rig.reasoner.request_count(), 1 + CRITIQUE_TRIES + 1);
    // Calls that never reached a provider cost nothing and aren't counted.
    let look =
        polywright_core::spend::CallFor::Task(polywright_core::TaskId("task_look".to_string()));
    assert!(unit.service.calls_of(&look).is_empty());
    // A vision model that doesn't answer within the budget is stopped
    // through its cancel token and waited for, so what the provider billed
    // for the call is counted on the look's task. A critique that came
    // back as the budget ran out is used.
    unit.service.look_budget_ms.store(20, Ordering::SeqCst);
    let stopped = |step: Step| Step {
        gate: Gate::Cancel,
        ..step
    };
    unit.rig
        .reasoner
        .push(billed(stopped(repair()), one_call(Some(5))));
    assert_eq!(
        judged(&unit, work.path(), &again("d")).judged,
        Judged::Repair
    );
    assert!(
        unit.rig.reasoner.requests()[CRITIQUE_TRIES + 2]
            .cancel
            .is_cancelled()
    );
    let counted = unit.service.calls_of(&look);
    assert_eq!((counted.calls, counted.priced_micros), (1, 5));
    // A call the stop ended in a failure is the budget's: too slow.
    let failed = fails(ReasonerError::Transport("stopped".to_owned()));
    unit.rig
        .reasoner
        .push(billed(stopped(failed), one_call(None)));
    let too_slow = LookVerdict::unjudged("e", TOO_SLOW).answering(&again("e"));
    assert_eq!(judged(&unit, work.path(), &again("e")), too_slow);
    // An answer that was no critique is not asked again once stopped.
    unit.rig.reasoner.push(stopped(reply("I can't tell.")));
    let sent = unit.rig.reasoner.request_count();
    let too_slow = LookVerdict::unjudged("f", TOO_SLOW).answering(&again("f"));
    assert_eq!(judged(&unit, work.path(), &again("f")), too_slow);
    assert_eq!(unit.rig.reasoner.request_count(), sent + 1);
    let counted = unit.service.calls_of(&look);
    assert_eq!((counted.calls, counted.unpriced), (2, true));
    // A reasoner that ignores the stop is given up on after a short grace:
    // the look ends, and the call it sent counts as made, its cost unknown.
    unit.service.look_grace_ms.store(20, Ordering::SeqCst);
    unit.rig
        .reasoner
        .push(crate::tests::support::gated(repair()));
    let too_slow = LookVerdict::unjudged("g", TOO_SLOW).answering(&again("g"));
    assert_eq!(judged(&unit, work.path(), &again("g")), too_slow);
    let counted = unit.service.calls_of(&look);
    assert_eq!((counted.calls, counted.priced_micros), (3, 5));
    assert_eq!(
        LookVerdict::unjudged("d", TOO_SLOW).summary,
        "couldn't judge: The vision model didn't answer in time"
    );
}

#[test]
fn a_reply_that_is_no_critique_is_quoted_in_why() {
    assert_eq!(
        unparsed("  "),
        format!(
            "The vision model answered with no text: its {LOOK_TOKENS} tokens may have gone to its reasoning"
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
fn a_look_draws_a_document_the_run_wrote_from_its_copy() {
    // #263: a diagram's document is in the writer's copy until the task
    // lands, so its look reads it there, not from the project.
    let yaml = "panel_id: board\ntitle: Board\nlayout: map\ncomponents:\n  - slot: map\n    component: view.diagram\n    bind: { item: file/docs/map.md, asset: content }\n";
    let (unit, camera) = story(Ok(b"empty".to_vec()), vec![critiqued(good())]);
    let (work, request) = asked_of(Some(yaml));
    std::fs::create_dir_all(work.path().join("docs")).unwrap();
    let doc = "# Map\n\n```mermaid\nflowchart TD\n  a --> b\n```\n";
    std::fs::write(work.path().join("docs/map.md"), doc).unwrap();
    judged(&unit, work.path(), &request);
    assert_eq!(camera.seen.lock().unwrap()[0].0, 1);
    assert!(!unit.rig.project.root.join("docs/map.md").exists());
}

#[test]
fn a_look_without_a_camera_or_a_spec_is_answered_at_once() {
    let unit = Rig::new(Vec::new()).unit();
    let (work, request) = asked(true);
    assert_eq!(
        judged(&unit, work.path(), &request),
        LookVerdict::unjudged(&request.hash, NO_CAMERA).answering(&request)
    );
    // A panel file that isn't there, or isn't a spec, can't be drawn.
    let (unit, camera) = unit_with_camera();
    let (work, request) = asked(false);
    assert_eq!(
        judged(&unit, work.path(), &request),
        LookVerdict::unjudged(&request.hash, UNREADABLE).answering(&request)
    );
    assert!(camera.seen.lock().unwrap().is_empty());
}

/// A unit whose camera draws, and whose vision model says nothing.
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
    let (unit, _) = story(Ok(b"png".to_vec()), vec![repair()]);
    let local = unit.rig.project.root.join(".polywright/local");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("panel-previews"), "in the way").unwrap();
    let (work, request) = asked(true);
    assert_eq!(judged(&unit, work.path(), &request).judged, Judged::Repair);
}

/// A bug while looking at a panel, in drawing it or in asking the vision model, still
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
        .answering(&request)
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
fn a_critique_that_breaks_its_fields_is_refused_with_why_and_asked_again() {
    let _t = polywright_testkit::tracing_guard();
    let mut wrong = good();
    wrong["ok"] = serde_json::json!(false);
    let steps = vec![
        reply("Looks fine to me."),
        critiqued(wrong),
        critiqued(good()),
    ];
    let (unit, _) = story(Ok(b"png".to_vec()), steps);
    let (work, request) = asked(true);
    let verdict = judged(&unit, work.path(), &request);
    assert_eq!(verdict.judged, Judged::Good);
    let requests = unit.rig.reasoner.requests();
    assert_eq!(requests.len(), 3);
    // Prose is no answer: it is asked for the tool.
    assert_eq!(
        requests[1].history.last(),
        Some(&TurnItem::user(CALL_THE_TOOL))
    );
    // A call that breaks its fields is refused with why.
    let Some(TurnItem::ToolResult {
        id,
        output,
        is_error,
    }) = requests[2].history.last()
    else {
        panic!("a refusal: {:?}", requests[2].history.last());
    };
    assert_eq!((id.as_str(), *is_error), ("look", true));
    assert!(
        output.contains("`ok` is false, but no finding is blocking"),
        "{output}"
    );
    // Wrong every time, the look is left unjudged with the last why.
    let mut wrong = good();
    wrong["verdict"] = serde_json::json!("good");
    let steps: Vec<Step> = (0..CRITIQUE_TRIES)
        .map(|_| critiqued(wrong.clone()))
        .collect();
    let (unit, _) = story(Ok(b"png".to_vec()), steps);
    let (work, request) = asked(true);
    let verdict = judged(&unit, work.path(), &request);
    assert_eq!(verdict.judged, Judged::Unjudged);
    assert!(
        verdict.summary.contains(
            "The vision model's critique didn't hold to its fields: unknown field `verdict`"
        ),
        "{}",
        verdict.summary
    );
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
    assert!(RUBRIC.contains("the component it is about by its slot"));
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
        prompt: "Lay out {{item.title}}'s route again"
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
    // Live run A's look argued with a size column's unit, which the table
    // picks from its largest value on purpose.
    assert!(RUBRIC.contains("A size column reads in one unit for all its rows"));
}

#[test]
fn the_judge_is_told_which_parts_are_not_made_yet() {
    // Live run 12's tile set had no tiles yet, and both looks at the level
    // editor sent it back for a tile gallery showing one card with the
    // set's initial: the runtime's placeholder, which no binding fixes.
    let (unit, _) = story(Ok(b"png".to_vec()), vec![repair()]);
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

/// What the vision model was told in its `at`th request.
fn told(unit: &Unit, at: usize) -> String {
    match &unit.rig.reasoner.requests()[at].history[0] {
        TurnItem::User { text, .. } => text.clone(),
        _ => String::new(),
    }
}

#[test]
fn the_judge_is_told_which_lists_resolved_to_no_items() {
    // Live run B1's Levels panel, over a level kind just added, was sent
    // back for showing "No levels yet" and no rows: the empty state, right
    // for a list with no items. Said of a list as it resolved when drawn.
    let steps = vec![critiqued(good()), critiqued(good()), critiqued(good())];
    let (unit, _) = story(Ok(b"png".to_vec()), steps);
    // The board lists the shots, and the opening shot is one: nothing said.
    let (work, request) = asked(true);
    judged(&unit, work.path(), &request);
    assert!(
        !told(&unit, 0).contains("No items yet"),
        "{}",
        told(&unit, 0)
    );
    // Listing the locations, of which the story keeps none, inline and
    // through a named binding: said, once.
    let docks = BOARD.replace("items: [shot]", "items: [location]");
    let named = format!(
        "bindings:\n  all: {{ items: [location] }}\n{}",
        docks.replace("bind: { items: [location] }", "bind: all")
    );
    for (at, yaml) in [(1, docks.as_str()), (2, named.as_str())] {
        let (work, request) = asked_of(Some(yaml));
        judged(&unit, work.path(), &request);
        let text = told(&unit, at);
        assert!(
            text.contains("No items yet: the panel's list of location items has none to show"),
            "{text}"
        );
        assert!(
            text.contains("never ask for a binding or columns to change"),
            "{text}"
        );
        assert_eq!(text.matches("No items yet").count(), 1, "{text}");
    }
    // Two kinds, in a phrase; none, nothing.
    assert_eq!(itemless_words(&[]), None);
    let two = itemless_words(&["level".to_owned(), "enemy".to_owned()]).unwrap();
    assert!(two.contains("list of level and enemy items"), "{two}");
}

#[test]
fn the_judge_is_told_each_caption_the_panel_sets_and_where_it_sits() {
    // In the live recheck of #184 the Enemies panel had no enemies; its look took the caption
    // under "No enemies yet" for part of the empty state and reported the
    // table as having none.
    let steps = vec![critiqued(good()), critiqued(good())];
    let (unit, _) = story(Ok(b"png".to_vec()), steps);
    let (work, request) = asked(true);
    judged(&unit, work.path(), &request);
    assert!(!told(&unit, 0).contains("Captions"), "{}", told(&unit, 0));
    let captioned = BOARD.replace(
        "bind: { items: [shot] }",
        "bind: { items: [shot] }\n    props: { caption: \"Boards are kept as files.\" }",
    );
    let (work, request) = asked_of(Some(&captioned));
    judged(&unit, work.path(), &request);
    let text = told(&unit, 1);
    assert!(
        text.contains("Captions the panel sets, each expected as a small line of secondary text"),
        "{text}"
    );
    assert!(
        text.contains("- side: \"Boards are kept as files.\""),
        "{text}"
    );
    assert!(RUBRIC.contains("under its empty-state line when it has none"));
    assert!(RUBRIC.contains("look for it there before calling it missing"));
    // Expected, never excused: a caption really clipped is still reported.
    assert!(RUBRIC.contains("report one that is not drawn whole"));
    assert!(!text.contains("never report one as missing"), "{text}");
    // A blank caption, or one that is no text, is none.
    let blank = BOARD.replace(
        "bind: { items: [shot] }",
        "bind: { items: [shot] }\n    props: { caption: \" \" }",
    );
    let spec = panel_spec::yaml::parse_panel(&blank).unwrap();
    assert_eq!(caption_words(&spec), None);
    let mut spec = board();
    spec.header[0]
        .props
        .insert("caption".into(), serde_json::json!(3));
    assert_eq!(caption_words(&spec), None);
    spec.header[0]
        .props
        .insert("caption".into(), serde_json::json!("New makes a shot."));
    assert!(
        caption_words(&spec)
            .unwrap()
            .ends_with("- header: \"New makes a shot.\"")
    );
}

#[test]
fn only_a_list_of_a_kind_s_items_that_resolved_to_none_is_noted() {
    let itemless = Mutex::new(Vec::new());
    let mut named = std::collections::BTreeMap::new();
    let all: Binding = serde_json::from_value(serde_json::json!({"items": ["level"]})).unwrap();
    named.insert("all".to_owned(), all.clone());
    let by_name: Binding = serde_json::from_value(serde_json::json!("all")).unwrap();
    let one: Binding = serde_json::from_value(serde_json::json!({"item": "level/a"})).unwrap();
    let ghost: Binding = serde_json::from_value(serde_json::json!("ghost")).unwrap();
    let none = ModelSlice::Collection { items: Vec::new() };
    let some = ModelSlice::Collection {
        items: vec![panel_spec::slice::SliceItem::new("level", "a")],
    };
    note_itemless(&itemless, &all, &named, &ModelSlice::Pending);
    note_itemless(&itemless, &all, &named, &some);
    note_itemless(&itemless, &one, &named, &none);
    note_itemless(&itemless, &ghost, &named, &none);
    assert!(itemless.lock().unwrap().is_empty());
    note_itemless(&itemless, &by_name, &named, &none);
    note_itemless(&itemless, &all, &named, &none);
    assert_eq!(*itemless.lock().unwrap(), ["level"]);
}

#[test]
fn a_second_look_is_told_what_the_first_found_and_answers_its_round() {
    let (unit, _) = story(Ok(b"png".to_vec()), vec![repair()]);
    let (work, mut request) = asked(true);
    request.round = 2;
    request.repairing = vec![crate::look_desk::LookFinding {
        component: "main".to_owned(),
        action: crate::look_desk::Action::BindItem,
        pack: None,
        problem: "It shows nothing.".to_owned(),
        fix: "Bind it to every shot.".to_owned(),
        not_doable: None,
    }];
    let verdict = judged(&unit, work.path(), &request);
    assert_eq!((verdict.judged, verdict.round), (Judged::Repair, 2));
    assert_eq!(verdict.repairing, request.repairing);
    let asked = unit.rig.reasoner.requests();
    let text = match &asked[0].history[0] {
        TurnItem::User { text, .. } => text.clone(),
        _ => String::new(),
    };
    assert!(
        text.contains("written again to fix what its last look found blocking:\n- `main`: It shows nothing. Fix: Bind it to every shot."),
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
  - controllers: [{ pack: ctl.invoke, agent: composer, item: $track, label: Compose loop, prompt: Go }]
  - component: view.agent_status
    bind: { item: agent/designer }
  - controllers: [{ pack: ctl.invoke, agent: designer, item: $effect, label: Make clip, prompt: Go }]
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
    let (unit, camera) = story(Ok(b"empty".to_vec()), vec![repair()]);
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
            "one view of it with items for each, in this order:\ntab view 1: the tab Music\n\
             tab view 2: the tab Sound Effects\nthen one empty, on its first tab. A view \
             longer than one screen comes as several screens, in order, as listed below."
        ),
        "{text}"
    );
    assert!(text.contains("what any tab shows is not missing"), "{text}");
    // The preview is the first tab's.
    let previews = unit.rig.project.root.join(PREVIEWS_DIR);
    assert_eq!(std::fs::read(previews.join("board.png")).unwrap(), b"png");
}

/// A cut of `fields` measured as `words`, blocking or not.
pub(super) fn measured(words: &str, blocks: bool) -> Measured {
    Measured {
        component: "fields".to_owned(),
        words: words.to_owned(),
        fix: None,
        blocks,
    }
}

/// A shot of `png` with `cut` measured, each blocking.
fn shot(cut: &[&str]) -> Shot {
    Shot {
        png: b"png".to_vec(),
        screens: Vec::new(),
        height: 0,
        cut: cut.iter().map(|cut| measured(cut, true)).collect(),
        settled: true,
    }
}

#[test]
fn what_was_measured_as_cut_off_is_told_beside_its_screenshot() {
    let cut = "Fields (`fields`) is cut off: 120 points of it don't show.";
    let accepted = "The chart in Map (`fields`) is cut off: it is accepted as it is.";
    let mut both = shot(&[cut]);
    both.cut.push(measured(accepted, false));
    let shots = Shots {
        populated: vec![(TabView::default(), both), (TabView::default(), shot(&[]))],
        itemless: Vec::new(),
        empty: shot(&[]),
    };
    let words = shots.cut_words().expect("a cut is told");
    assert!(
        words.contains(&format!("- with-items-1.png: {cut}\nReport each")),
        "{words}"
    );
    assert!(words.contains("blocking finding"), "{words}");
    // What is accepted is told apart, never to be reported.
    assert!(
        words.contains(&format!(
            "accepted as they are (no layout of the panel shows them whole at a readable \
             size): never report these, nor ask for them to fit:\n- with-items-1.png: {accepted}"
        )),
        "{words}"
    );
    assert_eq!(shots.measured().len(), 2);
    assert_eq!(shots.named().len(), 3);
    let whole = Shots {
        populated: vec![(TabView::default(), shot(&[]))],
        itemless: Vec::new(),
        empty: shot(&[]),
    };
    assert_eq!(whole.cut_words(), None);
    // A shot whose layout never settled measured nothing: it is said so,
    // and nothing in it is asked to be reported.
    let moving = Shots {
        populated: vec![(TabView::default(), shot(&[]))],
        itemless: Vec::new(),
        empty: Shot {
            settled: false,
            ..shot(&[])
        },
    };
    let words = moving.cut_words().expect("an unsettled shot is told");
    assert!(
        words.contains("In empty.png the layout was still moving"),
        "{words}"
    );
    assert!(!words.contains("blocking finding"), "{words}");
}

#[test]
fn the_rubric_says_what_scrolls_and_what_a_screen_is() {
    for words in [
        "A panel may be longer than one screen: the page scrolls as a whole",
        "a longer panel is sent as consecutive screens of its page from the top",
        "The screens are one page cut at the window's height: a part that runs across a join \
         continues on the next screen and is whole on the page, never a finding by itself.",
        "A part below the first screen is there, not missing",
        "A diagram never scrolls inside its part: it takes the height its chart needs, and the \
         page scrolls.",
        "A long list (table rows, a log, a file tree, long text, a gallery) scrolls inside its \
         own part, and so does a pane beside another: that is right and never a finding; a \
         part too small to show a useful amount of what it holds is.",
        "The screenshots come first with the project's items, then with no items.",
    ] {
        assert!(RUBRIC.contains(words), "{words}");
    }
    // What was never so, or stopped being so with #338, is not said.
    assert!(!RUBRIC.contains("Nothing scrolls inside a part"));
    assert!(!RUBRIC.contains("scrolls inside its component."));
    assert!(!RUBRIC.contains("which the panel fits"));
}

#[test]
fn the_rubric_keeps_a_diagram_s_height_out_of_what_the_writer_must_fix() {
    for words in [
        "A diagram's height, and which way its chart flows, are the diagram view's",
        "Never report a diagram as too tall",
        "as pushing what is under it below the first screen",
        "no change to the panel's file changes that",
        "Only a chart cut across, behind \"Show all\", is the panel's to fix",
    ] {
        assert!(RUBRIC.contains(words), "{words}");
    }
}

#[test]
fn the_rubric_has_a_control_under_a_diagram_named_as_the_control() {
    assert!(RUBRIC.contains(
        "What sits under a diagram and must be reached first (the panel's main buttons, its \
         picker) is the writer's: name that control as the finding's component, with a fix \
         that moves it above or beside the diagram; name the diagram only for its own drawing."
    ));
}

#[test]
fn a_chart_cut_off_sends_its_panel_back_though_the_vision_model_calls_it_polish() {
    // #315: the look saw the diagram cut and filed it as polish, and the
    // panel landed with it. The first write is sent back by the measure;
    // rewritten so the chart shows whole, the second lands.
    let as_polish = critiqued(serde_json::json!({
        "ok": true,
        "findings": [{
            "severity": "polish",
            "component": "main",
            "action": "rearrange",
            "problem": "The diagram is wider than its pane.",
            "fix": "Make the diagram fit the pane on first view."
        }],
        "summary": "Usable."
    }));
    let (unit, camera) = story(Ok(b"png".to_vec()), vec![as_polish, critiqued(good())]);
    let chart = Measured {
        component: "main".to_owned(),
        words: "The chart in Main (`main`) is cut off: 38% of its width doesn't show across \
                when it opens."
            .to_owned(),
        fix: Some("Give `main` the width its chart needs.".to_owned()),
        blocks: true,
    };
    *camera.cut.lock().unwrap() = vec![chart.clone()];
    let (work, request) = asked(true);
    let first = judged(&unit, work.path(), &request);
    assert_eq!(first.judged, Judged::Repair);
    assert_eq!(
        first.problems[0].said(),
        format!(
            "`main`: {} Fix: Give `main` the width its chart needs.",
            chart.words
        )
    );
    assert!(told(&unit, 0).contains(&format!("- with-items.png: {}", chart.words)));
    // Written again, its chart whole.
    camera.cut.lock().unwrap().clear();
    let mut again = request.clone();
    again.round = 2;
    again.repairing = first.problems.clone();
    let second = judged(&unit, work.path(), &again);
    assert_eq!((second.judged, second.round), (Judged::Good, 2));
    assert!(second.problems.is_empty());
    assert!(told(&unit, 1).contains("written again to fix what its last look found blocking"));
}

#[test]
fn a_look_the_vision_model_never_answered_still_sends_a_measured_cut_back() {
    let down = fails(ReasonerError::Transport("down".to_owned()));
    let (unit, camera) = story(Ok(b"png".to_vec()), vec![down]);
    let chart = Measured {
        component: "main".to_owned(),
        words: "The chart in Main (`main`) is cut off: 38% of its width doesn't show.".to_owned(),
        fix: None,
        blocks: true,
    };
    *camera.cut.lock().unwrap() = vec![chart.clone()];
    let (work, request) = asked(true);
    let verdict = judged(&unit, work.path(), &request);
    assert_eq!(verdict.judged, Judged::Repair);
    assert_eq!(verdict.problems.len(), 1);
    assert_eq!(verdict.problems[0].problem, chart.words);
    // Its summary still says why the look itself wasn't judged.
    assert!(
        verdict.summary.starts_with(crate::look_desk::UNJUDGED),
        "{}",
        verdict.summary
    );
}
