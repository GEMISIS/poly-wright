//! A part that breaks its contract is held, never made, and its agent is
//! sent exactly the shortfall to repair, up to three times; what still
//! fails is reported in full to whoever asked.

use polywright_backend::TurnItem;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_backend::{TaskEvent, TaskRequest};
use polywright_context::testing::Seed;
use polywright_core::conversation::{MessageContent, NoticeTone};
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::animation::job::{AnimationJob, STAGING};
use polywright_core::kind::{KindCatalog, KindDef};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::{ItemPlan, TaskLanding, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{Event, NoticeLevel};
use polywright_core::{ConversationId, TaskId};
use serde_json::{Value, json};

use super::*;
use crate::tests::animation::{animator, drawn};
use crate::tests::following::running_in;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// A fighter whose sprite idles, runs, jumps, casts and is hurt.
const FIGHTER: &str = r#"
id = "fighter"
name = "Fighter"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
pixel_art = true
alpha = true
frame_size = "4x4"
states = [
  { name = "idle", frames = 2 },
  { name = "run", frames = 2 },
  { name = "jump", frames = 3 },
  { name = "cast", frames = 2 },
  { name = "hurt", frames = 2 },
]
[layout]
folder = "art/fighters"
file = "{id}/{slot}.{ext}"
"#;

fn fighter() -> KindDef {
    toml::from_str(FIGHTER).unwrap()
}

fn knight() -> ItemKey {
    key("fighter/knight")
}

/// The Project Agent dispatching the fighter's animator on the knight,
/// cheaply, started; with a turn scripted for the report when
/// `reported`.
fn animating(reported: bool) -> (Harness, TaskId) {
    animating_with(reported, json!({}))
}

/// [`animating`], the model's call carrying `extra` besides its usual
/// arguments.
fn animating_with(reported: bool, extra: Value) -> (Harness, TaskId) {
    let mut args = json!({
        "specialist": "fighter-animator",
        "title": "Animate the knight",
        "task": "Animate the knight in plate armour",
        "target": "fighter/knight",
        "animation": {"budget": "cheap"},
    });
    args.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let mut steps = vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ];
    if reported {
        steps.push(reply("I'll look at the spec."));
    }
    let rig = Rig::new(steps)
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        })
        .with_lander();
    rig.store.inner.save_kind(&fighter()).unwrap();
    rig.store
        .inner
        .save_specialist(&animator("fighter"))
        .unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Animate the knight");
    let task = h.task_started();
    (h, task)
}

/// Stage `frames` in the workspace of the `at`th task started, as its run
/// drew them.
fn stage(h: &Harness, at: usize, frames: &[&str]) {
    let request = h.rig.backend.wait_started(at + 1)[at].clone();
    let dir = request.workdir.join(STAGING);
    std::fs::create_dir_all(&dir).unwrap();
    for name in frames {
        std::fs::write(dir.join(name), drawn(16)).unwrap();
    }
}

/// The run of `task` ends, saying it succeeded.
fn finish(h: &Harness, task: &TaskId, run: &str) {
    running_in(h, task, run, "report");
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: passed_report("Every state's worker reported."),
                ..TaskResult::default()
            }),
        },
    );
}

/// `task`'s card, once its end is over: what it said.
fn card(h: &mut Harness, task: &TaskId) -> (TaskStatus, String) {
    let task = task.clone();
    let content = h
        .message("the task's card", &|content| {
            matches!(content, MessageContent::TaskFinished { task: done, .. } if *done == task)
        })
        .content;
    match content {
        MessageContent::TaskFinished {
            status, summary, ..
        } => (status, summary),
        other => unreachable!("{other:?}"),
    }
}

/// The states the knight's sprite index lists in the project.
fn indexed(h: &Harness) -> Vec<String> {
    let path = h.rig.project.root.join("art/fighters/knight/sprite.json");
    let index: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let states = index["states"].as_array().unwrap().iter();
    states
        .map(|state| state["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The repairs ledger as kept for a restart.
fn ledger(h: &Harness) -> Value {
    let path = h.rig.project.root.join(".polywright").join(REPAIRS_FILE);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// What `task` was asked, and the brief its animation was given.
fn asked(h: &Harness, task: &TaskId) -> (TaskRequest, String) {
    let request = h.rig.backend.started_task(task);
    let brief = request
        .context
        .iter()
        .find(|(name, _)| name == "animation")
        .map(|(_, text)| text.clone())
        .unwrap();
    (request, brief)
}

const FIRST_DRAWN: [&str; 7] = [
    "key.png",
    "idle-1.png",
    "idle-2.png",
    "run-1.png",
    "run-2.png",
    "cast-1.png",
    "cast-2.png",
];

#[test]
fn a_sprite_short_of_states_is_held_and_its_agent_is_sent_exactly_the_missing_states() {
    let (mut h, task) = animating(false);
    stage(&h, 0, &FIRST_DRAWN);
    finish(&h, &task, "run_1");
    // The repair starts once what was drawn landed, before the card.
    let repair = h.task_started();
    let (status, summary) = card(&mut h, &task);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    assert!(
        summary.contains(
            "Kept as fighter/knight: 6 of the 11 frames planned, with the index. It doesn't \
             hold to its contract yet, so its agent is repairing it."
        ),
        "{summary}"
    );
    assert_eq!(indexed(&h), ["idle", "run", "cast"]);
    // Exactly one repair, by the same agent on the same item and part,
    // told the exact shortfall: which states, with their frame counts.
    let (request, brief) = asked(&h, &repair);
    assert_eq!(request.specialist, "fighter-animator");
    assert_eq!(request.title, "Repair fighter/knight's sprite (1 of 3)");
    let lead = "Repair fighter/knight's sprite: what the last run made breaks its contract \
                sprite_animation@1. Fix exactly what the checks below say, and nothing else; \
                keep what already holds.\n\n[";
    assert!(
        request.instructions.starts_with(lead),
        "{}",
        request.instructions
    );
    assert!(
        request
            .instructions
            .ends_with("The part was asked for as:\nAnimate the knight in plate armour"),
        "{}",
        request.instructions
    );
    let diffs: Vec<RepairDiff> =
        serde_json::from_str(request.instructions.split("\n\n").nth(1).unwrap()).unwrap();
    let states = diffs
        .iter()
        .find(|diff| diff.check == "sprite_animation@1 /states")
        .unwrap();
    assert_eq!(
        states,
        &RepairDiff {
            off: None,
            file: None,
            params: vec!["states".to_string()],
            check: "sprite_animation@1 /states".to_string(),
            expected: "the states idle, run, jump, cast, hurt".to_string(),
            found: "idle, run, cast".to_string(),
            repair_hint: "draw the missing states jump (3 frames), hurt (2 frames); keep idle, \
                          run, cast as they are; the states in the spec's order, a row each"
                .to_string(),
        }
    );
    let sheet = diffs
        .iter()
        .find(|diff| diff.check == "sprite_animation@1 the whole file")
        .unwrap();
    assert!(
        sheet.expected.starts_with("a sheet of exactly"),
        "{sheet:?}"
    );
    assert_eq!(diffs.len(), 2, "{diffs:?}");
    // Its frames are only the missing states'.
    assert!(brief.contains("State jump: frames 1-3 of 3."), "{brief}");
    assert!(brief.contains("State hurt: frames 1-2 of 2."), "{brief}");
    assert!(!brief.contains("State idle"), "{brief}");
    let held = ledger(&h);
    let entry = &held["fighter/knight#sprite"];
    assert_eq!(entry["running"], json!(true));
    assert_eq!(entry["repairs"], json!([repair.0]));
    assert_eq!(entry["failures"][0]["task"], json!(task.0));
    assert_eq!(entry["agent"], json!("fighter-animator"));
    assert_eq!(entry["asked"], json!("Animate the knight in plate armour"));
    // The repair's frames land beside the others, the part holds, the
    // hold is released, and nothing more is sent.
    stage(
        &h,
        1,
        &[
            "jump-1.png",
            "jump-2.png",
            "jump-3.png",
            "hurt-1.png",
            "hurt-2.png",
        ],
    );
    finish(&h, &repair, "run_2");
    let (status, summary) = card(&mut h, &repair);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    assert!(
        summary.ends_with("Kept as fighter/knight: 5 of the 5 frames planned, with the index."),
        "{summary}"
    );
    assert_eq!(indexed(&h), ["idle", "run", "jump", "cast", "hurt"]);
    assert_eq!(ledger(&h), json!({}));
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 2);
    h.stop();
}

#[test]
fn a_repair_that_still_fails_is_sent_again_with_the_new_shortfall_and_the_third_is_reported() {
    let (mut h, task) = animating(true);
    stage(&h, 0, &FIRST_DRAWN);
    finish(&h, &task, "run_1");
    let first = h.task_started();
    card(&mut h, &task);
    // The first repair draws jump and leaves hurt out: what it drew is
    // kept, and the next repair asks for hurt alone.
    stage(&h, 1, &["jump-1.png", "jump-2.png", "jump-3.png"]);
    finish(&h, &first, "run_2");
    let second = h.task_started();
    let (status, summary) = card(&mut h, &first);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    assert_eq!(indexed(&h), ["idle", "run", "jump", "cast"]);
    let (request, brief) = asked(&h, &second);
    assert_eq!(request.title, "Repair fighter/knight's sprite (2 of 3)");
    assert!(
        request
            .instructions
            .contains("\"found\": \"idle, run, jump, cast\""),
        "{}",
        request.instructions
    );
    assert!(
        request.instructions.contains(
            "draw the missing states hurt (2 frames); keep idle, run, jump, cast as they are"
        ),
        "{}",
        request.instructions
    );
    assert!(
        brief.contains("State hurt") && !brief.contains("State jump"),
        "{brief}"
    );
    // The second comes back with nothing: the last shortfall stands, and
    // the third goes out with it.
    finish(&h, &second, "run_3");
    let third = h.task_started();
    let (status, _) = card(&mut h, &second);
    let TaskStatus::Failed { message } = status else {
        unreachable!("{status:?}");
    };
    assert!(message.starts_with("Nothing landed"), "{message}");
    let (request, _) = asked(&h, &third);
    assert_eq!(request.title, "Repair fighter/knight's sprite (3 of 3)");
    assert!(
        request
            .instructions
            .contains("\"found\": \"idle, run, jump, cast\""),
        "{}",
        request.instructions
    );
    // The third comes back with nothing too: repairing stops, and the
    // conversation that asked hears why, in full, before the card.
    finish(&h, &third, "run_4");
    let report = h.message("the report", &|content| {
        matches!(content, MessageContent::Notice { tone: NoticeTone::Warning, text }
            if text.starts_with("fighter/knight's sprite could not be made"))
    });
    let MessageContent::Notice { text, .. } = report.content else {
        unreachable!();
    };
    assert!(
        text.starts_with(
            "fighter/knight's sprite could not be made to its contract by fighter-animator: 3 \
             repairs were sent, and it still breaks it, so repairing stopped."
        ),
        "{text}"
    );
    for said in [
        "What was asked:\nAnimate the knight in plate armour",
        "What it is held to:\n{",
        "\"contract\": \"sprite_animation@1\"",
        &format!("The first task ({}) came back lacking:", task.0),
        &format!("Repair 1 ({}) came back lacking:", first.0),
        &format!("Repair 3 ({}) came back lacking:", third.0),
        "Every attempt fails the same checks (sprite_animation@1 /states, sprite_animation@1 \
         the whole file), each with a different finding.",
    ] {
        assert!(text.contains(said), "{said}:\n{text}");
    }
    // Who sets the value it is held to, by the item's own field, and only
    // the answers PolyWright carries out from a reply.
    assert!(
        text.ends_with(
            "Sending the same request again would come back the same.\n\nWhat sets the values \
             it is held to:\n- fighter/knight's own fields `states` and `frame_size` set its \
             sprite's states and frame_size: to change them for fighter/knight, save those \
             fields, then have its sprite made again.\n\nWhat can be done, each carried out \
             from a reply, and nothing else:\n- Change the value on fighter/knight: save its \
             fields `states` and `frame_size` with the values wanted, then have \
             fighter-animator make its sprite again.\n- Ask for it differently: have \
             fighter-animator make fighter/knight's sprite again with a changed request.\n- \
             Leave it: nothing more is done, and fighter/knight's sprite stays as it is."
        ),
        "{text}"
    );
    assert!(!text.contains("the spec, the agent's design"), "{text}");
    card(&mut h, &third);
    // The Project Agent is given a turn on the report.
    let requests = h.requests(3);
    let TurnItem::User { text: given, .. } = requests[2].history.last().unwrap() else {
        unreachable!("{:?}", requests[2].history.last());
    };
    assert!(given.starts_with(REPORT_LEAD), "{given}");
    assert!(
        given.contains("fighter/knight's sprite could not be made"),
        "{given}"
    );
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 4, "no fourth repair");
    let held = ledger(&h);
    let entry = &held["fighter/knight#sprite"];
    assert_eq!(entry["exhausted"], json!(true));
    assert_eq!(entry["running"], json!(false));
    assert_eq!(entry["repairs"].as_array().unwrap().len(), 3);
    assert_eq!(entry["failures"].as_array().unwrap().len(), 4);
    assert_eq!(indexed(&h), ["idle", "run", "jump", "cast"]);
    h.stop();
}

// ── The ledger and what it shows ──────────────────────────────────────

/// An entry for the knight's sprite.
fn entry(running: bool, exhausted: bool, sha256: Option<&str>) -> Repair {
    Repair {
        item: knight(),
        slot: "sprite".to_string(),
        agent: "fighter-animator".to_string(),
        asked: "Animate the knight.".to_string(),
        failures: Vec::new(),
        repairs: Vec::new(),
        running,
        sha256: sha256.map(str::to_owned),
        exhausted,
        conversation: None,
    }
}

/// The knight with a sprite index, as a view sees it.
fn knight_slice() -> SliceItem {
    let catalog = KindCatalog::with_project(vec![fighter()]).0;
    let mut knight = item("fighter/knight");
    knight.parts.push(part(
        "sprite",
        "art/fighters/knight/sprite.json",
        "application/json",
        b"{}",
    ));
    polywright_context::query::slice_item(
        &knight,
        &catalog,
        None,
        &polywright_context::kind::contracts::files::unlinked,
    )
}

#[test]
fn a_part_being_repaired_reads_as_being_made_and_one_that_could_not_be_as_breaking_its_contract() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    let made = knight_slice();
    let sha = made.parts[0].sha256.clone().unwrap();
    assert_eq!(made.parts[0].status, PartStatus::Made);
    // Nothing held: as it is.
    let same = service.with_holds(ModelSlice::Item { item: made.clone() });
    assert_eq!(same, ModelSlice::Item { item: made.clone() });
    // Being repaired: being made, and a part with no file yet is listed
    // so too.
    service.repairs().put(entry(true, false, None));
    let mut portrait = entry(true, false, None);
    portrait.slot = "portrait".to_string();
    service.repairs().put(portrait);
    let ModelSlice::Item { item } = service.with_holds(ModelSlice::Item { item: made.clone() })
    else {
        unreachable!()
    };
    assert_eq!(item.parts[0].status, PartStatus::Pending);
    assert_eq!(item.parts.len(), 2);
    assert_eq!(
        (
            item.parts[1].slot.as_str(),
            item.parts[1].status,
            item.parts[1].path.as_deref()
        ),
        ("portrait", PartStatus::Pending, None)
    );
    // Repairing stopped on this very file: it breaks its contract.
    service.repairs().release(&knight(), "portrait");
    service.repairs().put(entry(false, true, Some(&sha)));
    let asset = ModelSlice::Asset {
        item: made.clone(),
        slot: "sprite".to_string(),
    };
    let ModelSlice::Asset { item, .. } = service.with_holds(asset) else {
        unreachable!()
    };
    assert_eq!(item.parts[0].status, PartStatus::Invalid);
    assert_eq!(item.parts.len(), 1);
    // On a file replaced since, or on none kept: the file there reads as
    // it is; nor is a part with no file listed once repairing stopped.
    for (sha256, slot) in [
        (Some("other"), "sprite"),
        (None, "sprite"),
        (Some(sha.as_str()), "portrait"),
    ] {
        let mut held = entry(false, true, sha256);
        held.slot = slot.to_string();
        service.repairs().put(held);
        let many = ModelSlice::Collection {
            items: vec![made.clone()],
        };
        let ModelSlice::Collection { items } = service.with_holds(many) else {
            unreachable!()
        };
        assert_eq!(
            items[0].parts[0].status,
            PartStatus::Made,
            "{sha256:?} {slot}"
        );
        assert_eq!(items[0].parts.len(), 1, "{sha256:?} {slot}");
        service.repairs().release(&knight(), slot);
    }
    // Between a failure and its repair, neither running nor stopped: as
    // it is.
    service.repairs().put(entry(false, false, Some(&sha)));
    let ModelSlice::Item { item } = service.with_holds(ModelSlice::Item { item: made.clone() })
    else {
        unreachable!()
    };
    assert_eq!(item.parts[0].status, PartStatus::Made);
    // A slice of nothing, or an item with no key to speak of, is left
    // alone.
    assert_eq!(service.with_holds(ModelSlice::Pending), ModelSlice::Pending);
    let mut odd = made;
    odd.key = "nonsense".to_string();
    let same = service.with_holds(ModelSlice::Item { item: odd.clone() });
    assert_eq!(same, ModelSlice::Item { item: odd });
}

#[test]
fn the_ledger_outlives_a_restart_and_forgets_a_task_undone() {
    let _trace = polywright_testkit::tracing_guard();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let ledger = Repairs::new(root);
    assert_eq!(ledger.get(&knight(), "sprite"), None);
    let mut held = entry(true, false, None);
    held.failures.push(Failure {
        late: false,
        task: TaskId("task_0".to_string()),
        diffs: Vec::new(),
    });
    held.repairs.push(TaskId("task_1".to_string()));
    ledger.put(held.clone());
    assert_eq!(ledger.get(&knight(), "sprite"), Some(held.clone()));
    assert_eq!(ledger.of_item(&knight()), vec![held.clone()]);
    assert_eq!(ledger.of_item(&key("fighter/other")), Vec::new());
    assert_eq!(
        ledger.repairing(&TaskId("task_1".to_string())),
        Some(held.clone())
    );
    assert_eq!(ledger.repairing(&TaskId("task_0".to_string())), None);
    // Read again, as after a restart.
    let again = Repairs::new(root);
    assert_eq!(again.get(&knight(), "sprite"), Some(held.clone()));
    // A task undone takes its entries with it, whether it made the part
    // or repaired it; another's leaves them.
    again.forget_run("task_9");
    assert_eq!(again.get(&knight(), "sprite"), Some(held.clone()));
    again.forget_run("task_1");
    assert_eq!(again.get(&knight(), "sprite"), None);
    again.put(held.clone());
    again.forget_run("task_0");
    assert_eq!(Repairs::new(root).get(&knight(), "sprite"), None);
    // Released once the part holds; releasing nothing is nothing.
    again.put(held.clone());
    assert_eq!(again.release(&knight(), "sprite"), Some(held.clone()));
    assert_eq!(again.release(&knight(), "sprite"), None);
    // A file that isn't the ledger's starts it empty, and is set aside,
    // never written over.
    let path = root.join(".polywright").join(REPAIRS_FILE);
    std::fs::write(&path, b"not json").unwrap();
    assert_eq!(Repairs::new(root).of_item(&knight()), Vec::new());
    assert!(!path.exists(), "set aside");
    // One that can't be written is said in the log, and the entries hold
    // in memory.
    std::fs::create_dir_all(&path).unwrap();
    let stuck = Repairs::new(root);
    stuck.put(held.clone());
    assert_eq!(stuck.get(&knight(), "sprite"), Some(held));
}

#[test]
fn a_sprite_s_repair_asks_for_the_frames_its_states_lack_or_the_whole_part_again() {
    let spec = sprite_spec();
    // No index yet: every state, for all its frames.
    let ask = Service::sprite_ask(&spec, None, Vec::new());
    assert_eq!(
        (ask.states.as_slice(), ask.missing),
        (
            ["idle", "run", "jump", "cast", "hurt"]
                .map(str::to_owned)
                .as_slice(),
            true
        )
    );
    // Some states short or missing: those, for the frames they lack.
    let cell = |y: u32| json!({"x": 0, "y": y});
    let index = |states: Value| -> animation::Index {
        serde_json::from_value(json!({"frame_size": "4x4", "fps": 8, "states": states})).unwrap()
    };
    let short = index(json!([
        {"name": "idle", "frames": [cell(0), cell(0)]},
        {"name": "run", "frames": [cell(4)]},
        {"name": "cast", "frames": [cell(12), cell(12)]},
    ]));
    let ask = Service::sprite_ask(&spec, Some(&short), vec![("idle".to_owned(), 2)]);
    assert_eq!(ask.states, ["run", "jump", "hurt"]);
    assert!(ask.missing);
    // Every state with all its frames (the problem is elsewhere, the
    // frame size or the sheet): the whole part again.
    let whole = index(json!([
        {"name": "idle", "frames": [cell(0), cell(0)]},
        {"name": "run", "frames": [cell(4), cell(4)]},
        {"name": "jump", "frames": [cell(8), cell(8), cell(8)]},
        {"name": "cast", "frames": [cell(12), cell(12)]},
        {"name": "hurt", "frames": [cell(16), cell(16)]},
    ]));
    assert_eq!(
        Service::sprite_ask(&spec, Some(&whole), Vec::new()),
        AnimationAsk::default()
    );
    // Unless frames were found wrong by measuring them: those alone.
    let redo = vec![("run".to_owned(), 2)];
    assert_eq!(
        Service::sprite_ask(&spec, Some(&whole), redo.clone()),
        AnimationAsk {
            redo,
            ..AnimationAsk::default()
        }
    );
}

#[test]
fn the_ledger_s_key_names_the_item_and_the_slot() {
    assert_eq!(ledger_key(&knight(), "sprite"), "fighter/knight#sprite");
}

// ── What a repair is told ─────────────────────────────────────────────

fn sprite_spec() -> AnimationSpec {
    fighter().parts[0].animation().unwrap()
}

fn sprite() -> ContractRef {
    ContractRef::current(Contract::SpriteAnimation)
}

const STATES_FIX: &str = "make the sprite's states as its spec lists them";

#[test]
fn a_sprite_s_repair_is_told_which_states_it_lacks_and_how_many_frames_each_has() {
    let spec = sprite_spec();
    let states = |found: &str| {
        ContractError::new("/states", "the states idle, run, jump, cast, hurt", found)
            .fix(STATES_FIX)
    };
    let hint = |found: &str| {
        let found = diffs(Some(sprite()), Some(&spec), None, &[states(found)]);
        found[0].repair_hint.clone()
    };
    let told = diffs(
        Some(sprite()),
        Some(&spec),
        None,
        &[states("idle, run, cast, spin")],
    );
    assert_eq!(
        told,
        [RepairDiff {
            off: None,
            file: None,
            params: Vec::new(),
            check: "sprite_animation@1 /states".to_string(),
            expected: "the states idle, run, jump, cast, hurt".to_string(),
            found: "idle, run, cast, spin".to_string(),
            repair_hint: "draw the missing states jump (3 frames), hurt (2 frames); drop the \
                          states spin, which the spec doesn't list; keep idle, run, cast as \
                          they are; the states in the spec's order, a row each"
                .to_string(),
        }]
    );
    // An index with no state at all: every state is missing, none kept.
    assert_eq!(
        hint(""),
        "draw the missing states idle (2 frames), run (2 frames), jump (3 frames), cast (2 \
         frames), hurt (2 frames); the states in the spec's order, a row each"
    );
    // Only a state the spec doesn't list: every state is missing, and it is dropped.
    assert_eq!(
        hint("spin"),
        "draw the missing states idle (2 frames), run (2 frames), jump (3 frames), cast (2 \
         frames), hurt (2 frames); drop the states spin, which the spec doesn't list; the \
         states in the spec's order, a row each"
    );
    // Every state there and one more: only the extra is dropped.
    assert_eq!(
        hint("idle, run, jump, cast, hurt, spin"),
        "drop the states spin, which the spec doesn't list; keep idle, run, jump, cast, hurt \
         as they are; the states in the spec's order, a row each"
    );
    // Every state there, out of order: nothing missing, nothing extra.
    assert_eq!(
        hint("run, idle, jump, cast, hurt"),
        "keep run, idle, jump, cast, hurt as they are; the states in the spec's order, a row \
         each"
    );
    // A state short of frames is told the frames it lacks, from the index.
    let index: animation::Index = serde_json::from_value(json!({
        "frame_size": "4x4", "fps": 8,
        "states": [
            {"name": "idle", "frames": [{"x": 0, "y": 0}]},
            {"name": "spin", "frames": [{"x": 0, "y": 4}]},
        ]
    }))
    .unwrap();
    let short = |at: &str| ContractError::new(at, "2 frames", "1 frames");
    let told = diffs(
        Some(sprite()),
        Some(&spec),
        Some(&index),
        &[short("/states/0/frames")],
    );
    assert_eq!(told[0].check, "sprite_animation@1 /states/0/frames");
    assert_eq!(
        told[0].repair_hint,
        "draw idle's frames 2 to 2, keeping the 1 it has"
    );
    // Without the index, a frame the index can't place, or a state the
    // spec doesn't know, the problem (which says no fix of its own) is
    // told to make it as expected.
    for (index, at) in [
        (None, "/states/0/frames"),
        (Some(&index), "/states/7/frames"),
        (Some(&index), "/states/x/frames"),
        (Some(&index), "/states/1/frames"),
        (Some(&index), "/states/0/fps"),
    ] {
        let told = diffs(Some(sprite()), Some(&spec), index, &[short(at)]);
        assert_eq!(told[0].repair_hint, MAKE_AS_EXPECTED, "{at}");
    }
    // Any other problem is told its own fix, under its contract and its
    // place; the whole file is named so.
    let sheet = ContractError::new("", "a sheet of exactly 12x20 pixels", "8x12 pixels")
        .fix("make the sprite again: a row per state, its frames left to right");
    let told = diffs(
        Some(sprite()),
        Some(&spec),
        None,
        std::slice::from_ref(&sheet),
    );
    assert_eq!(
        (told[0].check.as_str(), told[0].repair_hint.as_str()),
        ("sprite_animation@1 the whole file", sheet.fix.as_str())
    );
    // A spec that can't be read tells the states problem's own fix; a
    // part with no contract is named by its place alone.
    let told = diffs(Some(sprite()), None, None, &[states("idle")]);
    assert_eq!(told[0].repair_hint, STATES_FIX);
    let told = diffs(None, None, None, &[ContractError::new("/size", "a", "b")]);
    assert_eq!(
        (told[0].check.as_str(), told[0].repair_hint.as_str()),
        ("/size", MAKE_AS_EXPECTED)
    );
}

#[test]
fn the_repair_is_asked_for_exactly_the_shortfall_and_what_the_part_was_asked_for() {
    let diff = RepairDiff {
        off: None,
        file: None,
        params: Vec::new(),
        check: "sprite_animation@1 /states".to_string(),
        expected: "the states idle, run".to_string(),
        found: "idle".to_string(),
        repair_hint: "draw the missing states run (2 frames)".to_string(),
    };
    let asked = repair_prompt(
        &knight(),
        "sprite",
        Some(sprite()),
        std::slice::from_ref(&diff),
        "  Animate the knight.\n",
    );
    assert_eq!(
        asked,
        format!(
            "Repair fighter/knight's sprite: what the last run made breaks its contract \
             sprite_animation@1. Fix exactly what the checks below say, and nothing else; keep \
             what already holds.\n\n{}\n\nThe part was asked for as:\nAnimate the knight.",
            serde_json::to_string_pretty(&[diff]).unwrap()
        )
    );
    let plain = repair_prompt(&knight(), "notes", None, &[], "Write notes.");
    assert!(
        plain.starts_with(
            "Repair fighter/knight's notes: what the last run made breaks its contract. Fix"
        ),
        "{plain}"
    );
}

#[test]
fn the_report_says_who_sets_each_value_and_offers_only_what_a_reply_carries_out() {
    // Live run 9's report offered to change the spec, which nothing in
    // the app does. It says which field of the item sets a value the part
    // is held to, which values are the kind's, and offers only answers
    // PolyWright carries out.
    let diff = |params: &[&str]| RepairDiff {
        off: None,
        file: None,
        params: params.iter().map(|p| (*p).to_owned()).collect(),
        check: "sprite_animation@1 /frame_size".to_string(),
        expected: "e".to_string(),
        found: "f".to_string(),
        repair_hint: "h".to_string(),
    };
    let mut held = entry(false, true, None);
    held.failures = vec![Failure {
        late: false,
        task: TaskId("task_0".to_string()),
        diffs: vec![diff(&["frame_size", "fps"]), diff(&["frame_size"])],
    }];
    let def = fighter();
    let text = report_text(&held, None, None, (Some(&def), &[]), None);
    assert!(
        text.ends_with(
            "What sets the values it is held to:\n- fighter/knight's own field `frame_size` sets \
             its sprite's frame_size: to change it for fighter/knight, save that field, then \
             have its sprite made again.\n- fighter/knight's sprite fps is the fighter kind's, \
             the same for every item, and changing a kind after setup is not something \
             PolyWright does yet.\n\nWhat can be done, each carried out from a reply, and \
             nothing else:\n- Change the value on fighter/knight: save its field `frame_size` \
             with the value wanted, then have fighter-animator make its sprite again.\n- Ask \
             for it differently: have fighter-animator make fighter/knight's sprite again with a \
             changed request.\n- Leave it: nothing more is done, and fighter/knight's sprite \
             stays as it is."
        ),
        "{text}"
    );
    // Only the kind's: nothing to change on the item is offered.
    held.failures[0].diffs = vec![diff(&["fps"])];
    let text = report_text(&held, None, None, (Some(&def), &[]), None);
    assert!(!text.contains("Change the value on"), "{text}");
    assert!(text.contains("fps is the fighter kind's"), "{text}");
    // No kind known, or no value held to: no one is said to set anything.
    let text = report_text(&held, None, None, (None, &[]), None);
    assert!(!text.contains("What sets the values"), "{text}");
    held.failures[0].diffs = vec![diff(&[])];
    assert!(
        !report_text(&held, None, None, (Some(&def), &[]), None).contains("What sets the values")
    );
    // A value the reason it stopped is held to is said with the rest, once.
    let also = ["frame_size".to_owned()];
    held.failures[0].diffs = vec![diff(&["frame_size"])];
    let text = report_text(&held, None, Some("no"), (Some(&def), &also), None);
    assert_eq!(text.matches("own field `frame_size`").count(), 1, "{text}");
    held.failures.clear();
    let text = report_text(&held, None, Some("no"), (Some(&def), &also), None);
    assert!(text.contains("own field `frame_size`"), "{text}");
    // Two fields of the item, in one answer.
    assert_eq!(
        answers(
            "card/ace",
            "art",
            "painter",
            &["width".to_owned(), "height".to_owned()]
        ),
        "What can be done, each carried out from a reply, and nothing else:\n- Change the value \
         on card/ace: save its fields `width` and `height` with the values wanted, then have \
         painter make its art again.\n- Ask for it differently: have painter make card/ace's \
         art again with a changed request.\n- Leave it: nothing more is done, and card/ace's \
         art stays as it is."
    );
}

#[test]
fn the_capped_report_of_an_editor_s_change_offers_no_spec_fields_and_names_the_maker() {
    // Live run 10: the editor's change of a sheet came back another size
    // four times, and the report offered to save `frame_size` and
    // `states`, then have media-editor make its sprite again.
    let diff = RepairDiff {
        off: None,
        file: None,
        params: vec!["frame_size".to_owned()],
        check: "sprite_animation@1 /frame_size".to_string(),
        expected: "e".to_string(),
        found: "f".to_string(),
        repair_hint: "h".to_string(),
    };
    let mut held = entry(false, true, None);
    held.agent = polywright_agents::MEDIA_EDITOR_ID.to_owned();
    held.failures = vec![Failure {
        late: false,
        task: TaskId("task_0".to_string()),
        diffs: vec![diff],
    }];
    let def = fighter();
    // What the part's maker can do is offered first, as it is worded
    // ([`crate::media_edit::editor_answers`]).
    let maker = Some("Have fighter-animator redraw it.");
    let text = report_text(&held, None, None, (Some(&def), &[]), maker);
    assert!(!text.contains("Change the value on"), "{text}");
    assert!(!text.contains("What sets the values"), "{text}");
    assert!(!text.contains("make its sprite again"), "{text}");
    assert!(
        text.ends_with(
            "What can be done, each carried out from a reply, and nothing else:\n- Have \
             fighter-animator redraw it.\n- Ask for the change differently: have media-editor \
             change fighter/knight's sprite again with a changed request.\n- Leave it: nothing \
             more is done, and fighter/knight's sprite stays as it is."
        ),
        "{text}"
    );
    // With no agent that makes the part, none is offered.
    let text = report_text(&held, None, None, (Some(&def), &[]), None);
    assert!(!text.contains("Have fighter-animator"), "{text}");
    assert!(text.contains("- Ask for the change differently"), "{text}");
}

#[test]
fn the_report_says_what_was_asked_what_each_attempt_lacked_and_what_they_have_in_common() {
    let diff = |check: &str, found: &str| RepairDiff {
        off: None,
        file: None,
        params: Vec::new(),
        check: check.to_string(),
        expected: "e".to_string(),
        found: found.to_string(),
        repair_hint: "h".to_string(),
    };
    let failure = |task: &str, diffs: Vec<RepairDiff>| Failure {
        late: false,
        task: TaskId(task.to_string()),
        diffs,
    };
    let both = || vec![diff("a", "1"), diff("b", "1")];
    let mut held = entry(false, true, None);
    held.failures = vec![failure("task_0", both())];
    // One failure and no repair sent: why it stopped, and no pattern.
    assert_eq!(pattern(&held), None);
    let text = report_text(&held, None, Some("there is no agent"), (None, &[]), None);
    assert!(
        text.starts_with(
            "fighter/knight's sprite could not be made to its contract by fighter-animator: no \
             repair could be sent, and repairing stopped: there is no agent."
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "What was asked:\nAnimate the knight.\n\nThe first task (task_0) came back \
             lacking:\n- a: expected e, found 1. h\n- b: expected e, found 1. h\n\nThe part now \
             shows as breaking its contract, and nothing more is sent to fighter-animator for it."
        ),
        "{text}"
    );
    assert!(!text.contains("What it is held to"), "{text}");
    // At the cap, with what it is held to and the pattern.
    held.repairs = ["task_1", "task_2", "task_3"]
        .map(|id| TaskId(id.to_string()))
        .to_vec();
    held.failures.extend([
        failure("task_1", both()),
        failure("task_2", both()),
        failure("task_3", both()),
    ]);
    let context = json!({"contract": "sprite_animation@1"});
    let text = report_text(&held, Some(&context), None, (None, &[]), None);
    assert!(
        text.contains(": 3 repairs were sent, and it still breaks it, so repairing stopped."),
        "{text}"
    );
    assert!(
        text.contains("What it is held to:\n{\n  \"contract\": \"sprite_animation@1\"\n}"),
        "{text}"
    );
    assert!(
        text.contains("Repair 1 (task_1) came back lacking:"),
        "{text}"
    );
    assert!(
        text.contains("Repair 3 (task_3) came back lacking:"),
        "{text}"
    );
    assert!(
        text.contains("\n\nEvery attempt came back with the same shortfall.\n\n"),
        "{text}"
    );
    // One repair sent, and what its failure says beside the first's.
    held.repairs.truncate(1);
    held.failures.truncate(2);
    assert!(
        report_text(&held, None, None, (None, &[]), None).contains(": one repair was sent, and it"),
        "{}",
        report_text(&held, None, None, (None, &[]), None)
    );
    held.failures[1].diffs = vec![diff("b", "1")];
    assert_eq!(
        pattern(&held).unwrap(),
        "Later attempts fixed part of it; b remains."
    );
    held.failures[1].diffs = vec![diff("a", "2"), diff("b", "2")];
    assert_eq!(
        pattern(&held).unwrap(),
        "Every attempt fails the same checks (a, b), each with a different finding."
    );
    held.failures[1].diffs = vec![diff("c", "1")];
    assert_eq!(
        pattern(&held).unwrap(),
        "Each attempt came back with a different shortfall."
    );
}

// ── Mending without a run ─────────────────────────────────────────────

/// The task `id` of the agent `agent`, which made the knight's sprite,
/// ended `status`.
fn ended(id: &str, agent: &str, status: TaskStatus) -> TaskRecord {
    let mut task = crate::tests::records::task(1, status, &[]);
    task.id = TaskId(id.to_string());
    task.landing = Some(TaskLanding {
        items: Some(ItemPlan {
            repairing: None,
            agent: agent.to_string(),
            produces: Vec::new(),
            from: Vec::new(),
            target: Some(knight()),
            slot: Some("sprite".to_string()),
            count: None,
            prompt: "Animate the knight.".to_string(),
            animation: None,
            pieces: None,
            makes: Vec::new(),
            passed_over: None,
        }),
        ..TaskLanding::default()
    });
    task
}

/// The knight's sprite found short of every state but idle.
fn found(slot: &str) -> Checked {
    Checked {
        findings: vec![Finding {
            file: None,
            item: knight(),
            slot: slot.to_string(),
            errors: vec![
                ContractError::new("/states", "the states idle, run, jump, cast, hurt", "idle")
                    .fix(STATES_FIX),
            ],
            sha256: Some("abc".to_string()),
        }],
        sound: Vec::new(),
    }
}

/// A unit with the fighter's animator saved and `models` connected.
fn animating_unit(models: Vec<polywright_core::capability::ModelInfo>) -> Unit {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_kind(&fighter()).unwrap();
    rig.store
        .inner
        .save_specialist(&animator("fighter"))
        .unwrap();
    rig.backend.inner.on_models(Ok(models));
    rig.unit()
}

/// The first note on `task`'s result.
fn first_note(task: &TaskRecord) -> String {
    task.result.as_ref().unwrap().notes[0].clone()
}

#[test]
fn a_part_no_agent_is_known_to_make_is_said_to_be_beyond_repair() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.store.inner.save_kind(&fighter()).unwrap();
    let mut task = ended("task_0", "fighter-animator", TaskStatus::Succeeded);
    task.landing = None;
    unit.service.mend(&mut task, found("sprite"));
    assert_eq!(
        task.result.unwrap().notes,
        [
            "fighter/knight's sprite breaks its contract and can't be repaired: no agent is \
             known to make fighter/knight's sprite."
        ]
    );
    assert_eq!(unit.service.repairs().get(&knight(), "sprite"), None);
    // With the item's record saying who made it, that agent is asked;
    // one that is gone can't be, and the user hears, there being no
    // conversation to tell.
    let mut record = item("fighter/knight");
    record.provenance_mut().agent = Some("gone".to_string());
    unit.service.store.save_item(&record).unwrap();
    let mut task = ended("task_0", "fighter-animator", TaskStatus::Succeeded);
    task.landing = None;
    task.conversation = Some(ConversationId::generate());
    unit.service.mend(&mut task, found("sprite"));
    let first = "fighter/knight's sprite could not be made to its contract by gone: no repair \
                 could be sent, and repairing stopped: there is no agent \"gone\" any more.";
    assert_eq!(task.result.unwrap().notes, [first]);
    let warned = unit.events().into_iter().any(|event| {
        matches!(&event, Event::Notice { level: NoticeLevel::Warning, text } if text == first)
    });
    assert!(warned);
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(
        (held.exhausted, held.running, held.sha256.as_deref()),
        (true, false, Some("abc"))
    );
    assert_eq!(
        held.failures[0].diffs[0].check,
        "sprite_animation@1 /states"
    );
    assert_eq!(held.asked, "");
}

#[test]
fn a_part_whose_repair_cant_start_is_reported_with_why() {
    // No agent draws it any more.
    let unit = animating_unit(vec![muse(), brush()]);
    let mut task = ended("task_0", "gone", TaskStatus::Succeeded);
    unit.service.mend(&mut task, found("sprite"));
    let why = "fighter/knight's sprite could not be made to its contract by gone: no repair \
               could be sent, and repairing stopped: there is no agent \"gone\" any more.";
    assert_eq!(task.result.unwrap().notes, [why]);
    // A part that is no sprite is reported the same way.
    let unit = animating_unit(vec![muse(), brush()]);
    let mut task = ended("task_0", "gone", TaskStatus::Succeeded);
    unit.service.mend(&mut task, found("notes"));
    assert!(first_note(&task).starts_with("fighter/knight's notes could not be made"));
    // Its animator waits for a model that draws.
    let unit = animating_unit(vec![muse()]);
    unit.service.snapshot().unwrap();
    let mut task = ended("task_0", "fighter-animator", TaskStatus::Succeeded);
    unit.service.mend(&mut task, found("sprite"));
    assert!(
        first_note(&task).ends_with("repairing stopped: it waits for a model that can make it."),
        "{}",
        first_note(&task)
    );
    // With one, in no conversation, the same says so.
    let unit = animating_unit(vec![muse(), brush()]);
    unit.service.snapshot().unwrap();
    let mut task = ended("task_0", "fighter-animator", TaskStatus::Succeeded);
    unit.service.mend(&mut task, found("sprite"));
    let notes = task.result.unwrap().notes;
    assert!(
        notes[0].ends_with("repairing stopped: its task belongs to no conversation."),
        "{notes:?}"
    );
    // Nor when the project's kinds can't be read: the problem is told by
    // its place alone.
    unit.rig.store.fail.set("load_kinds");
    unit.service.repairs().release(&knight(), "sprite");
    let mut task = ended("task_0", "fighter-animator", TaskStatus::Succeeded);
    unit.service.mend(&mut task, found("sprite"));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(held.failures[0].diffs[0].check, "/states");
    assert!(held.exhausted);
}

/// The media editor's task on the picture `art/knight.png`, ended, its
/// agent `agent`, in a conversation of `unit`'s.
fn edited(unit: &Unit, agent: &str) -> TaskRecord {
    let mut task = ended("task_0", agent, TaskStatus::Succeeded);
    task.conversation = Some(unit.service.open_conversation());
    let landing = task.landing.as_mut().unwrap();
    landing.edit = Some(polywright_core::task::FileEdit {
        path: "art/knight.png".to_string(),
        mime: "image/png".to_string(),
        handed: None,
    });
    task
}

#[test]
fn the_media_editor_s_part_is_repaired_by_the_editor_on_the_models_that_edit_it_now() {
    use polywright_agents::MEDIA_EDITOR_ID;
    let picture = crate::tests::media_edit::picture(4, 4, [9, 9, 9, 255]);
    let gpt_image = crate::tests::media_edit::gpt_image();
    // In a copy of the project that holds the file, with a project agent
    // saved under the editor's id: the built-in comes first.
    let rig = Rig::new(Vec::new()).with_lander();
    rig.store.inner.save_kind(&fighter()).unwrap();
    let mut namesake = animator("fighter");
    namesake.id = MEDIA_EDITOR_ID.to_string();
    rig.store.inner.save_specialist(&namesake).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), gpt_image]));
    let root = rig.project.root.clone();
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/knight.png"), &picture).unwrap();
    let unit = rig.unit();
    let mut task = edited(&unit, MEDIA_EDITOR_ID);
    unit.service.mend(&mut task, found("sprite"));
    let started = unit.rig.backend.wait_started(1)[0].clone();
    assert_eq!(started.specialist, MEDIA_EDITOR_ID);
    assert!(
        started
            .title
            .starts_with("Repair fighter/knight's sprite (1 of 3)")
    );
    let stage = &started.graph["stages"][0];
    assert_eq!(stage["name"], "edit");
    assert_eq!(stage["model"]["models"], json!([{"model": "gpt-image-1"}]));
    // Its brief is the model's prompt: what was asked, then the shortfall
    // as a person says it, never JSON or field names.
    assert_eq!(
        started.instructions,
        "Animate the knight.\n\nThe last change fell short: it must be the states idle, run, \
         jump, cast, hurt, and it came back idle. Make the change again so it holds, and keep \
         everything else as it is."
    );
    let records = unit.rig.store.inner.load_tasks().unwrap();
    let repair = records.iter().find(|record| record.id != task.id).unwrap();
    let edit = repair.landing.as_ref().unwrap().edit.as_ref().unwrap();
    assert_eq!(edit.path, "art/knight.png");
    assert_eq!(
        repair.runs_as.as_deref(),
        Some("inline: its graph and models are made for the file it changes")
    );
    // Its copy of the project can't be made: said, and nothing runs.
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_kind(&fighter()).unwrap();
    rig.backend
        .inner
        .on_models(Ok(vec![muse(), crate::tests::media_edit::gpt_image()]));
    let root = rig.project.root.clone();
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/knight.png"), &picture).unwrap();
    rig.lander.fail("open");
    let unit = rig.unit();
    let mut task = edited(&unit, MEDIA_EDITOR_ID);
    unit.service.mend(&mut task, found("sprite"));
    assert!(
        first_note(&task).contains("private copy"),
        "{}",
        first_note(&task)
    );
    // Its task named no file: nothing to change again.
    let unit = animating_unit(vec![muse()]);
    let mut task = edited(&unit, MEDIA_EDITOR_ID);
    task.landing.as_mut().unwrap().edit = None;
    unit.service.mend(&mut task, found("sprite"));
    assert!(first_note(&task).ends_with("its task named no file to change again."));
    // No model edits pictures now: the repair can't start, and says why.
    let unit = animating_unit(vec![muse()]);
    let root = &unit.rig.project.root;
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/knight.png"), &picture).unwrap();
    let mut task = edited(&unit, MEDIA_EDITOR_ID);
    unit.service.mend(&mut task, found("sprite"));
    assert!(
        first_note(&task).ends_with(
            "repairing stopped: no model set up can change image/png files in place any more."
        ),
        "{}",
        first_note(&task)
    );
    // An agent that is gone is gone, whatever file its task changed.
    let unit = animating_unit(vec![muse()]);
    let mut task = edited(&unit, "gone");
    unit.service.mend(&mut task, found("sprite"));
    assert!(first_note(&task).ends_with("there is no agent \"gone\" any more."));
}

#[test]
fn a_repair_the_user_stopped_is_reported_as_stopped_and_one_whose_part_holds_is_released() {
    let unit = animating_unit(vec![muse(), brush()]);
    let diffs = vec![RepairDiff {
        off: None,
        file: None,
        params: Vec::new(),
        check: "sprite_animation@1 /states".to_string(),
        expected: "the states idle, run, jump, cast, hurt".to_string(),
        found: "idle".to_string(),
        repair_hint: "draw the missing states run (2 frames)".to_string(),
    }];
    let mut held = entry(true, false, Some("abc"));
    held.failures.push(Failure {
        late: false,
        task: TaskId("task_0".to_string()),
        diffs: diffs.clone(),
    });
    held.repairs.push(TaskId("task_r".to_string()));
    unit.service.repairs().put(held.clone());
    // Stopped by the user: nothing more is sent, and the task says so.
    let mut stopped = ended("task_r", "fighter-animator", TaskStatus::Cancelled);
    unit.service.mend(&mut stopped, Checked::default());
    let why = first_note(&stopped);
    assert!(
        why.ends_with(": one repair was sent, and repairing stopped: its repair was stopped."),
        "{why}"
    );
    let after = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(
        (after.exhausted, after.running, after.repairs.len()),
        (true, false, 1)
    );
    assert_eq!(after.failures.len(), 2);
    assert_eq!(after.failures[1].diffs, diffs);
    assert_eq!(after.failures[1].task, TaskId("task_r".to_string()));
    // A repair whose part holds now releases the hold; one that is no
    // repair of it, with a finding, starts a fresh loop.
    unit.service.repairs().put(held.clone());
    let mut done = ended("task_r", "fighter-animator", TaskStatus::Succeeded);
    let sound = Checked {
        findings: Vec::new(),
        sound: vec![(knight(), "sprite".to_string())],
    };
    unit.service.mend(&mut done, sound);
    assert_eq!(unit.service.repairs().get(&knight(), "sprite"), None);
    let mut exhausted = held.clone();
    exhausted.exhausted = true;
    exhausted.running = false;
    exhausted.repairs = ["task_1", "task_2", "task_3"]
        .map(|id| TaskId(id.to_string()))
        .to_vec();
    unit.service.repairs().put(exhausted);
    let mut fresh = ended("task_9", "gone", TaskStatus::Succeeded);
    unit.service.mend(&mut fresh, found("sprite"));
    let after = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(
        (
            after.failures.len(),
            after.repairs.len(),
            after.agent.as_str()
        ),
        (1, 0, "gone")
    );
    assert_eq!(after.failures[0].task, TaskId("task_9".to_string()));
    // A repair that landed nothing (its run failed) is sent again with
    // the last shortfall; here none can start, so it is reported.
    unit.service.repairs().put(held);
    let mut failed = ended(
        "task_r",
        "fighter-animator",
        TaskStatus::Failed {
            message: "Nothing landed".to_string(),
        },
    );
    unit.service.mend(&mut failed, Checked::default());
    let after = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(after.failures.len(), 2);
    assert!(after.exhausted);
    // A task that repairs nothing and finds nothing changes nothing.
    unit.service.repairs().release(&knight(), "sprite");
    let mut idle = ended("task_5", "fighter-animator", TaskStatus::Succeeded);
    unit.service.mend(&mut idle, Checked::default());
    assert_eq!(unit.service.repairs().of_item(&knight()), Vec::new());
    assert_eq!(idle.result, None);
}

// ── One repair per part ───────────────────────────────────────────────

/// A unit that can start the fighter's animator, in the way a repair
/// does, with its models seen.
fn repairing_unit() -> Unit {
    let rig = Rig::new(Vec::new()).with_lander();
    rig.store.inner.save_kind(&fighter()).unwrap();
    rig.store
        .inner
        .save_specialist(&animator("fighter"))
        .unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let unit = rig.unit();
    unit.service.snapshot().unwrap();
    unit
}

/// The knight's `slot` found short of states in each of `files`, one
/// refused file each.
fn refused(slot: &str, files: &[&str]) -> Checked {
    let mut checked = found(slot);
    let one = checked.findings.remove(0);
    for name in files {
        let mut finding = one.clone();
        finding.file = Some((*name).to_owned());
        checked.findings.push(finding);
    }
    checked
}

/// [`refused`], each finding's problem having found something of its
/// own (`n`), as a repair that failed differently.
fn refused_as(slot: &str, files: &[&str], n: usize) -> Checked {
    let mut checked = refused(slot, files);
    for finding in &mut checked.findings {
        finding.errors[0].actual = format!("idle and {n} more");
    }
    checked
}

/// The task `id` in `conversation`; a repair of the knight's sprite when
/// `repairing` says what it was first asked.
fn landed(id: &str, conversation: &ConversationId, repairing: Option<&str>) -> TaskRecord {
    let mut task = ended(id, "fighter-animator", TaskStatus::Succeeded);
    task.conversation = Some(conversation.clone());
    let plan = task.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.repairing = repairing.map(str::to_owned);
    task
}

/// The repair tasks started so far, as the store keeps them, by title.
fn titles(unit: &Unit) -> Vec<String> {
    let records = unit.rig.store.inner.load_tasks().unwrap();
    let mut titles: Vec<String> = records.into_iter().map(|task| task.title).collect();
    titles.retain(|title| title.starts_with("Repair "));
    titles
}

/// The task the part's ledger entry lists as sent `n`th.
fn sent(unit: &Unit, n: usize) -> TaskId {
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    held.repairs[n].clone()
}

const ASKED: &str = "Animate the knight.";

#[test]
fn two_refused_files_for_one_part_start_one_repair_naming_both() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut task = landed("task_0", &conversation, None);
    unit.service.mend(
        &mut task,
        refused("sprite", &["theme-a.png", "theme-b.png"]),
    );
    assert_eq!(titles(&unit), ["Repair fighter/knight's sprite (1 of 3)"]);
    let request = unit.rig.store.inner.load_tasks().unwrap()[0].clone();
    assert!(request.instructions.contains("theme-a.png"), "{request:?}");
    assert!(request.instructions.contains("theme-b.png"), "{request:?}");
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(held.failures.len(), 1);
    assert_eq!(held.failures[0].diffs.len(), 2);
    assert_eq!(held.repairs.len(), 1);
    assert_eq!(held.asked, ASKED);
    // The repair task carries what says it is a repair, and what was
    // first asked.
    let records = unit.rig.store.inner.load_tasks().unwrap();
    let record = records
        .into_iter()
        .find(|r| r.id == held.repairs[0])
        .unwrap();
    let plan = record.landing.unwrap().items.unwrap();
    assert_eq!(plan.repairing.as_deref(), Some(ASKED));
}

#[test]
fn a_repair_that_comes_back_with_the_same_shortfall_ends_the_loop_with_the_report() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut task = landed("task_0", &conversation, None);
    unit.service
        .mend(&mut task, refused("sprite", &["theme-a.png"]));
    // The repair comes back lacking exactly what the first task lacked:
    // it changed nothing, so no second repair is paid for.
    let id = sent(&unit, 0).0;
    let mut back = landed(&id, &conversation, Some(ASKED));
    unit.service
        .mend(&mut back, refused("sprite", &["theme-b.png"]));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert!(held.exhausted);
    assert_eq!(held.repairs.len(), 1, "no second repair");
    let note = first_note(&back);
    assert!(
        note.ends_with(&format!(
            ": one repair was sent, and repairing stopped: {}.",
            stalled::STALLED
        )),
        "{note}"
    );
}

/// The runs `unit`'s backend was asked which models answered.
fn runs_read(unit: &Unit) -> Vec<String> {
    let calls = unit.rig.backend.inner.calls().into_iter();
    calls
        .filter_map(|call| match call {
            polywright_backend::fake::FakeBackendCall::AnsweredModels { run_id, .. } => {
                Some(run_id)
            }
            _ => None,
        })
        .collect()
}

/// The knight's sprite task `id` of the animator, in `conversation`, run
/// as `run`; when `started` names a model, its run left the draw stage's
/// listed model out and started on that one ([`crate::pass_over`]).
fn drawn_by(
    id: &str,
    conversation: &ConversationId,
    (repairing, run, started): (Option<&str>, &str, Option<&str>),
) -> TaskRecord {
    let mut task = landed(id, conversation, repairing);
    task.specialist = "fighter-animator".to_owned();
    task.run_id = Some(run.to_owned());
    let plan = task.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.passed_over = started.map(|started| polywright_core::task::PassedOver {
        stage: "draw".to_owned(),
        asked_ms: 1_000,
        gone: vec![("brush-1".to_owned(), 500)],
        long: Vec::new(),
        started: started.to_owned(),
    });
    task
}

/// How many repairs of the knight's sprite were sent, and whether the loop
/// ended, once a repair came back with the same shortfall as the first
/// ask: the two runs' records naming `models` as the ones that answered
/// (the first ask's, then the repair's; none for a record that names
/// none), each run started on `started` (likewise; `None` for one started
/// on its list).
fn same_shortfall_on(models: [&[&str]; 2], started: [Option<&str>; 2]) -> (usize, bool) {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut task = drawn_by("task_0", &conversation, (None, "run_0", started[0]));
    unit.rig.store.inner.save_task(&task).unwrap();
    unit.service
        .mend(&mut task, refused("sprite", &["theme-a.png"]));
    // The first ask is no repair: nothing is read for it.
    assert!(runs_read(&unit).is_empty());
    let id = sent(&unit, 0).0;
    let mut back = drawn_by(&id, &conversation, (Some(ASKED), "run_1", started[1]));
    for model in models {
        let answered: Vec<String> = model.iter().map(|m| m.to_string()).collect();
        unit.rig
            .backend
            .inner
            .on_answered_models(Ok(Some(answered)));
    }
    unit.service
        .mend(&mut back, refused("sprite", &["theme-b.png"]));
    assert_eq!(runs_read(&unit), ["run_0", "run_1"], "each run read once");
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    (held.repairs.len(), held.exhausted)
}

#[test]
fn a_repair_the_run_moved_to_another_model_is_not_taken_for_one_that_changed_nothing() {
    // The repair's stage ran on another model: the same shortfall on it is
    // worth one more repair.
    let unstarted = [None, None];
    assert_eq!(
        same_shortfall_on([&["acme/brush"], &["acme/brush-pro"]], unstarted),
        (2, false)
    );
    // On the same model, by its record, it changed nothing.
    assert_eq!(
        same_shortfall_on([&["brush"], &["acme/brush"]], unstarted),
        (1, true)
    );
}

#[test]
fn records_that_can_t_say_compare_the_models_the_runs_started_on() {
    // Silent records, each run started on another model than the listed
    // one: they started on different models, so the loop carries on.
    let silent: [&[&str]; 2] = [&[], &[]];
    assert_eq!(
        same_shortfall_on(silent, [Some("pen-a"), Some("pen-b")]),
        (2, false)
    );
    // On the same one, the repair changed nothing.
    assert_eq!(
        same_shortfall_on(silent, [Some("pen-a"), Some("pen-a")]),
        (1, true)
    );
    // Neither started elsewhere: both ran on the one listed model.
    assert_eq!(same_shortfall_on(silent, [None, None]), (1, true));
    // Records of two models each name none, and neither run started
    // elsewhere: compared by the first model listed, the same.
    let both: [&[&str]; 2] = [&["brush", "brush-pro"], &["brush", "brush-pro"]];
    assert_eq!(same_shortfall_on(both, [None, None]), (1, true));
}

#[test]
fn nothing_is_read_for_a_repair_that_could_not_have_changed_nothing() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut task = drawn_by("task_0", &conversation, (None, "run_0", None));
    unit.rig.store.inner.save_task(&task).unwrap();
    unit.service
        .mend(&mut task, refused("sprite", &["theme-a.png"]));
    // A repair that came back short differently: no model is read.
    let id = sent(&unit, 0).0;
    let mut back = drawn_by(&id, &conversation, (Some(ASKED), "run_1", None));
    unit.service
        .mend(&mut back, refused_as("sprite", &["theme-b.png"], 0));
    assert!(runs_read(&unit).is_empty());
    // Another that differs again; then the third repair comes back as the
    // second did, but at the cap: the report, and no model read.
    for n in 1..3 {
        let id = sent(&unit, n).0;
        let mut back = drawn_by(&id, &conversation, (Some(ASKED), "run_1", None));
        unit.service
            .mend(&mut back, refused_as("sprite", &["theme-b.png"], 1));
    }
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert!(held.exhausted);
    assert_eq!(held.repairs.len(), 3);
    assert!(runs_read(&unit).is_empty());
}

#[test]
fn each_repair_that_comes_back_refused_is_counted_and_the_third_ends_in_the_report() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let files = ["theme-a.png", "theme-b.png"];
    let mut task = landed("task_0", &conversation, None);
    unit.service.mend(&mut task, refused("sprite", &files));
    for n in 0..3 {
        // The repair lands with both files refused again, each time
        // differently: a repair that changes nothing ends the loop early.
        let id = sent(&unit, n).0;
        let mut back = landed(&id, &conversation, Some(ASKED));
        unit.service
            .mend(&mut back, refused_as("sprite", &files, n));
        let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
        assert_eq!(held.failures.len(), n + 2);
        assert_eq!(held.asked, ASKED, "never a repair's brief");
        if n < 2 {
            let want = format!("Repair fighter/knight's sprite ({} of 3)", n + 2);
            let all = titles(&unit);
            assert_eq!(all.len(), n + 2, "{all:?}");
            assert!(all.contains(&want), "{all:?}");
            assert!(!held.exhausted);
        } else {
            // The third came back: the report, once, and nothing more.
            assert_eq!(held.repairs.len(), 3);
            assert!(held.exhausted);
            assert!(first_note(&back).contains("repairing stopped"));
            let text = report_text(&held, None, None, (None, &[]), None);
            for needle in ["theme-a.png", "theme-b.png", "Repair 3 (", ASKED] {
                assert!(text.contains(needle), "{needle}: {text}");
            }
        }
    }
    // A repair landing after the report says nothing more.
    let mut late = landed(&sent(&unit, 0).0, &conversation, Some(ASKED));
    unit.service.mend(&mut late, refused("sprite", &files));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!((held.repairs.len(), held.failures.len()), (3, 4));
    assert_eq!(late.result, None);
}

/// The old ledger's entry for the knight's sprite: a repair `other` is
/// the one sent last (and `running` if it says so), with a nested ask.
fn old_entry(conversation: &ConversationId, other: &str, running: bool) -> Repair {
    let mut held = entry(running, false, Some("abc"));
    held.asked = ASKED.to_owned();
    held.conversation = Some(conversation.clone());
    held.failures.push(Failure {
        late: false,
        task: TaskId("task_0".to_owned()),
        diffs: Vec::new(),
    });
    held.repairs.push(TaskId(other.to_owned()));
    held
}

#[test]
fn a_repair_is_counted_whatever_the_ledger_says_was_sent_last() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    // The entry names another repair, which has ended: a repair it lost
    // track of is counted with it, not taken for a first try.
    unit.service
        .repairs()
        .put(old_entry(&conversation, "task_other", false));
    let mut back = landed("task_lost", &conversation, Some(ASKED));
    unit.service
        .mend(&mut back, refused("sprite", &["a.png", "b.png"]));
    assert_eq!(titles(&unit), ["Repair fighter/knight's sprite (3 of 3)"]);
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(held.repairs.len(), 3);
    assert!(held.repairs.contains(&TaskId("task_lost".to_owned())));
}

#[test]
fn a_repair_that_is_not_the_one_out_is_recorded_and_starts_nothing() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    unit.service
        .repairs()
        .put(old_entry(&conversation, "task_other", true));
    let mut back = landed("task_lost", &conversation, Some(ASKED));
    unit.service
        .mend(&mut back, refused("sprite", &["a.png", "b.png"]));
    assert_eq!(titles(&unit), Vec::<String>::new());
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert!(held.running, "the one still out is still out");
    assert_eq!(held.failures.len(), 2);
    assert_eq!(held.repairs.last(), Some(&TaskId("task_other".to_owned())));
    assert!(held.repairs.contains(&TaskId("task_lost".to_owned())));
    // The one out is still found, and when it lands it moves the loop on.
    assert!(unit.service.repairs().repairing(&held.repairs[1]).is_some());
    let mut out = landed("task_other", &conversation, Some(ASKED));
    unit.service.mend(&mut out, refused("sprite", &["a.png"]));
    assert_eq!(titles(&unit), ["Repair fighter/knight's sprite (3 of 3)"]);
}

#[test]
fn a_repair_whose_entry_is_gone_is_itself_counted() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut alone = landed("task_alone", &conversation, Some(ASKED));
    unit.service.mend(&mut alone, refused("sprite", &["a.png"]));
    // The next is the second, and the report would not call it the first.
    assert_eq!(titles(&unit), ["Repair fighter/knight's sprite (2 of 3)"]);
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(held.asked, ASKED);
    assert_eq!(held.repairs.len(), 2);
    assert_eq!(held.repairs[0], TaskId("task_alone".to_owned()));
    // A repair of another part is no repair of this one: a fresh loop,
    // asked as its own task was.
    unit.service.repairs().release(&knight(), "sprite");
    let mut other = landed("task_x", &conversation, Some(ASKED));
    let plan = other.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.slot = Some("notes".to_owned());
    plan.prompt = "Fresh".to_owned();
    unit.service.mend(&mut other, refused("sprite", &["a.png"]));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!((held.asked.as_str(), held.repairs.len()), ("Fresh", 1));
}

#[test]
fn a_repair_of_an_ask_since_replaced_changes_nothing_and_says_so() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut first = landed("task_0", &conversation, None);
    unit.service.mend(&mut first, refused("sprite", &["a.png"]));
    let r1 = sent(&unit, 0);
    // The part is asked again, and that comes back refused too: a fresh
    // loop with its own repair.
    let mut again = landed("task_1", &conversation, None);
    again
        .landing
        .as_mut()
        .unwrap()
        .items
        .as_mut()
        .unwrap()
        .prompt = "Another ask".to_owned();
    unit.service.mend(&mut again, refused("sprite", &["c.png"]));
    assert_eq!(titles(&unit).len(), 2);
    let before = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(before.asked, "Another ask");
    // The first repair lands refused: nothing is started or changed.
    let mut stale = landed(&r1.0, &conversation, Some(ASKED));
    unit.service.mend(&mut stale, refused("sprite", &["a.png"]));
    assert_eq!(
        unit.service.repairs().get(&knight(), "sprite").unwrap(),
        before
    );
    assert!(
        first_note(&stale).contains("was asked for again since"),
        "{}",
        first_note(&stale)
    );
}

/// The fighter's kind with its sprite keeping many files.
fn many_sprites() -> KindDef {
    let text = FIGHTER.replace(
        "accepts = [\"image/*\"]",
        "accepts = [\"image/*\"]\nmany = true",
    );
    toml::from_str(&text).unwrap()
}

/// `repairing_unit`, its sprite slot keeping many files when `many`.
fn unit_keeping(many: bool) -> Unit {
    let rig = Rig::new(Vec::new()).with_lander();
    let kind = if many { many_sprites() } else { fighter() };
    rig.store.inner.save_kind(&kind).unwrap();
    rig.store
        .inner
        .save_specialist(&animator("fighter"))
        .unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let unit = rig.unit();
    unit.service.snapshot().unwrap();
    unit
}

/// A landing of `task` for the knight's sprite that kept a file that
/// holds and refused another.
fn one_holds_one_refused(unit: &Unit, task: &str, repairing: Option<&str>) -> TaskRecord {
    let conversation = unit.service.open_conversation();
    let mut task = landed(task, &conversation, repairing);
    let mut checked = refused_as("sprite", &["bad.png"], 1);
    checked.sound.push((knight(), "sprite".to_owned()));
    unit.service.mend(&mut task, checked);
    task
}

#[test]
fn a_part_that_keeps_one_file_and_holds_one_that_passes_is_sound_whatever_else_was_refused() {
    let unit = unit_keeping(false);
    let conversation = unit.service.open_conversation();
    let mut first = landed("task_0", &conversation, None);
    unit.service.mend(&mut first, refused("sprite", &["a.png"]));
    assert_eq!(titles(&unit).len(), 1);
    let r1 = sent(&unit, 0);
    // The repair lands one good file and one refused: released, nothing
    // more is sent.
    one_holds_one_refused(&unit, &r1.0, Some(ASKED));
    assert_eq!(unit.service.repairs().get(&knight(), "sprite"), None);
    assert_eq!(titles(&unit).len(), 1);
    // The same from a task that is no repair.
    one_holds_one_refused(&unit, "task_9", None);
    assert_eq!(unit.service.repairs().get(&knight(), "sprite"), None);
    assert_eq!(titles(&unit).len(), 1);
}

#[test]
fn a_part_that_keeps_many_files_is_still_short_of_the_one_refused_and_is_counted() {
    let unit = unit_keeping(true);
    let conversation = unit.service.open_conversation();
    let mut first = landed("task_0", &conversation, None);
    unit.service.mend(&mut first, refused("sprite", &["a.png"]));
    let r1 = sent(&unit, 0);
    one_holds_one_refused(&unit, &r1.0, Some(ASKED));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(held.repairs.len(), 2, "counted, not started over");
    assert_eq!(held.failures.len(), 2);
    let all = titles(&unit);
    assert!(
        all.contains(&"Repair fighter/knight's sprite (2 of 3)".to_owned()),
        "{all:?}"
    );
}

#[test]
fn the_fingerprint_of_the_kept_file_is_whichever_finding_gives_it() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut task = landed("task_0", &conversation, None);
    let mut checked = refused("sprite", &["a.png", "b.png"]);
    checked.findings[0].sha256 = Some("kept".to_owned());
    checked.findings[1].sha256 = None;
    unit.service.mend(&mut task, checked);
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(held.sha256.as_deref(), Some("kept"));
}

#[test]
fn two_parts_of_one_item_and_two_items_keep_their_own_counts() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut task = landed("task_0", &conversation, None);
    let mut both = refused("sprite", &["a.png", "b.png"]);
    let mut other_part = refused("sprite", &["c.png"]);
    other_part.findings[0].slot = "portrait".to_owned();
    let mut other_item = refused("sprite", &["d.png"]);
    other_item.findings[0].item = key("fighter/squire");
    both.findings.extend(other_part.findings);
    both.findings.extend(other_item.findings);
    unit.service.mend(&mut task, both);
    // One repair for each of the three parts.
    assert_eq!(titles(&unit).len(), 3);
    let counts = |item: &ItemKey, slot: &str| {
        unit.service
            .repairs()
            .get(item, slot)
            .map(|held| held.repairs.len())
    };
    assert_eq!(counts(&knight(), "sprite"), Some(1));
    assert_eq!(counts(&knight(), "portrait"), Some(1));
    assert_eq!(counts(&key("fighter/squire"), "sprite"), Some(1));
    // The knight's sprite is repaired again; the others stay at one.
    let id = sent(&unit, 0).0;
    let mut back = landed(&id, &conversation, Some(ASKED));
    unit.service.mend(&mut back, refused("sprite", &["a.png"]));
    assert_eq!(counts(&knight(), "sprite"), Some(2));
    assert_eq!(counts(&knight(), "portrait"), Some(1));
    assert_eq!(counts(&key("fighter/squire"), "sprite"), Some(1));
}

#[test]
fn a_models_call_never_marks_its_task_as_a_repair() {
    let (h, task) = animating_with(false, json!({"repairing": "sneaky"}));
    let records = h.rig.store.inner.load_tasks().unwrap();
    let started = records
        .into_iter()
        .find(|record| record.id == task)
        .unwrap();
    let plan = started.landing.unwrap().items.unwrap();
    assert_eq!(plan.target, Some(knight()));
    assert_eq!(plan.repairing, None);
    h.stop();
}

#[test]
fn attempts_short_the_same_way_under_different_file_names_read_as_the_same_shortfall() {
    let diff = |check: &str, file: &str| RepairDiff {
        off: None,
        file: Some(file.to_string()),
        params: Vec::new(),
        check: check.to_string(),
        expected: "e".to_string(),
        found: "f".to_string(),
        repair_hint: "h".to_string(),
    };
    let failure = |task: &str, diffs: Vec<RepairDiff>| Failure {
        late: false,
        task: TaskId(task.to_string()),
        diffs,
    };
    let mut held = entry(false, true, None);
    held.failures = vec![
        failure("task_0", vec![diff("x", "a.png"), diff("y", "b.png")]),
        failure("task_1", vec![diff("x", "c.png"), diff("y", "d.png")]),
    ];
    assert_eq!(
        pattern(&held).unwrap(),
        "Every attempt came back with the same shortfall."
    );
    held.failures[1].diffs = vec![diff("y", "e.png")];
    assert_eq!(
        pattern(&held).unwrap(),
        "Later attempts fixed part of it; y remains."
    );
}

// ── After a change ────────────────────────────────────────────────────

/// The knight, a fighter, written in `unit`'s project with `run` frames
/// in its run and every other state whole.
fn fighter_written(unit: &Unit, run: usize) {
    use polywright_core::kind::animation::files::{self, Animation, Strip};
    let frame = || image::RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 255]));
    let strip = |name: &str, count: usize| Strip {
        name: name.to_owned(),
        fps: None,
        looping: true,
        frames: (0..count).map(|_| frame()).collect(),
    };
    let animation = Animation {
        key: Some(frame()),
        states: vec![
            strip("idle", 2),
            strip("run", run),
            strip("jump", 3),
            strip("cast", 2),
            strip("hurt", 2),
        ],
    };
    let mut knight = item("fighter/knight");
    let layout = polywright_core::kind::Layout::new("art/fighters", "{id}/{slot}.{ext}");
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let root = &unit.rig.project.root;
    let sprite = ("sprite", &sprite_spec());
    files::write(root, &mut knight, sprite, &layout, &animation, &registry).unwrap();
    unit.rig.store.inner.save_item(&knight).unwrap();
}

/// `task`, made a change of what the knight's sprite has.
fn a_change(mut task: TaskRecord) -> TaskRecord {
    let kind = polywright_core::kind::KindId::new("fighter").unwrap();
    let ask = AnimationAsk::default();
    let mut job = AnimationJob::plan((&kind, "sprite"), &sprite_spec(), &ask, None).unwrap();
    job.change = true;
    let plan = task.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.animation = Some(job);
    task
}

#[test]
fn a_change_that_lands_breaking_its_contract_is_never_made_again_from_nothing() {
    // Every state whole: a repair would make the whole part again. None
    // starts, and whoever asked is told why.
    let unit = repairing_unit();
    fighter_written(&unit, 2);
    let conversation = unit.service.open_conversation();
    let mut task = a_change(landed("task_0", &conversation, None));
    unit.service.mend(&mut task, found("sprite"));
    assert!(titles(&unit).is_empty());
    let note = first_note(&task);
    assert!(
        note.ends_with(
            "repairing stopped: the part was changed from what it had, and none of its states \
             is short of frames, so a repair would make the whole part again from nothing, a \
             new picture in place of the one kept; none was started, so what to do next is \
             the asker's to decide."
        ),
        "{note}"
    );
    // A state short of frames: those frames are drawn, and nothing else.
    let unit = repairing_unit();
    fighter_written(&unit, 1);
    let conversation = unit.service.open_conversation();
    let mut task = a_change(landed("task_0", &conversation, None));
    unit.service.mend(&mut task, found("sprite"));
    assert_eq!(titles(&unit).len(), 1);
    let started = unit.rig.backend.wait_started(1)[0].clone();
    let brief = started
        .context
        .iter()
        .find(|(name, _)| name == "animation")
        .map(|(_, text)| text.clone())
        .unwrap();
    assert!(brief.contains("State run: frames 2 of 2."), "{brief}");
    for state in ["idle", "jump", "cast", "hurt"] {
        assert!(!brief.contains(&format!("State {state}")), "{brief}");
    }
    assert!(brief.contains("Key pose: keep the one at"), "{brief}");
}

mod alike;
mod redo;
