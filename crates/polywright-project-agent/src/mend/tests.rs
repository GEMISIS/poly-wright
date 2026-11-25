//! A part that breaks its contract is held, never made, and its agent is
//! sent exactly the shortfall to repair, up to three times; what still
//! fails is reported in full to whoever asked.

use polywright_context::testing::Seed;
use polywright_core::kind::{KindCatalog, KindDef};
use polywright_core::store::StateStore;
use polywright_core::task::{ItemPlan, TaskLanding, TaskRecord, TaskStatus};
use polywright_core::worker::{Event, NoticeLevel};
use polywright_core::{ConversationId, TaskId};
use serde_json::{Value, json};

use super::*;
use crate::tests::animation::animator;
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
    // With the item's record saying who made it, that agent is named; no
    // agent but the media editor repairs, and the user hears, there being
    // no conversation to tell.
    let mut record = item("fighter/knight");
    record.provenance_mut().agent = Some("gone".to_string());
    unit.service.store.save_item(&record).unwrap();
    let mut task = ended("task_0", "fighter-animator", TaskStatus::Succeeded);
    task.landing = None;
    task.conversation = Some(ConversationId::generate());
    unit.service.mend(&mut task, found("sprite"));
    let first = "fighter/knight's sprite could not be made to its contract by gone: no repair \
                 could be sent, and it still breaks it, so repairing stopped.";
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
    // Only the media editor repairs, whatever file another's task changed.
    let unit = animating_unit(vec![muse()]);
    let mut task = edited(&unit, "gone");
    unit.service.mend(&mut task, found("sprite"));
    assert!(first_note(&task).ends_with("so repairing stopped."));
    // A task of no conversation has nowhere to say what its repair does.
    let unit = animating_unit(vec![muse(), crate::tests::media_edit::gpt_image()]);
    let root = &unit.rig.project.root;
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/knight.png"), &picture).unwrap();
    let mut task = edited(&unit, MEDIA_EDITOR_ID);
    task.conversation = None;
    unit.service.mend(&mut task, found("sprite"));
    assert!(
        first_note(&task).contains("its task belongs to no conversation"),
        "{}",
        first_note(&task)
    );
}

#[test]
fn a_part_of_a_project_whose_kinds_can_t_be_read_has_no_shape() {
    let unit = animating_unit(vec![muse()]);
    unit.rig.store.fail.set("load_kinds");
    assert!(matches!(
        unit.service.part_shape(&knight(), "sprite"),
        (None, None, None)
    ));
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

/// The task `id` in `conversation`; a repair of the knight's sprite when
/// `repairing` says what it was first asked.
fn landed(id: &str, conversation: &ConversationId, repairing: Option<&str>) -> TaskRecord {
    let mut task = ended(id, "fighter-animator", TaskStatus::Succeeded);
    task.conversation = Some(conversation.clone());
    let plan = task.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.repairing = repairing.map(str::to_owned);
    task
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

// ── A repair loop, its tasks landing ──────────────────────────────────

#[test]
fn a_part_that_keeps_one_file_and_holds_one_that_passes_is_sound() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut task = landed("task_0", &conversation, None);
    let mut checked = found("sprite");
    checked.sound.push((knight(), "sprite".to_owned()));
    unit.service.mend(&mut task, checked);
    assert_eq!(unit.service.repairs().get(&knight(), "sprite"), None);
    assert_eq!(task.result, None);
}

#[test]
fn a_part_that_keeps_many_files_is_still_short_of_the_one_refused() {
    let unit = repairing_unit();
    let deck: KindDef = toml::from_str(
        "id = \"deck\"\nname = \"Deck\"\ndescription = \"Cards.\"\n[[parts]]\nname = \
         \"cards\"\naccepts = [\"image/png\"]\ndescription = \"Its cards.\"\nmany = true\n",
    )
    .unwrap();
    unit.rig.store.inner.save_kind(&deck).unwrap();
    let conversation = unit.service.open_conversation();
    let mut task = landed("task_0", &conversation, None);
    let mut checked = found("cards");
    checked.findings[0].item = key("deck/one");
    checked.sound.push((key("deck/one"), "cards".to_owned()));
    unit.service.mend(&mut task, checked);
    let held = unit
        .service
        .repairs()
        .get(&key("deck/one"), "cards")
        .unwrap();
    assert_eq!(held.failures.len(), 1);
}

#[test]
fn a_repair_task_landing_is_counted_on_its_part_s_entry_however_the_entry_stands() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    // A repair of an ask since replaced changes nothing, and says so.
    unit.service.repairs().put(entry(false, false, None));
    let mut task = landed("task_r", &conversation, Some("Draw it bigger."));
    unit.service.mend(&mut task, found("sprite"));
    assert!(first_note(&task).contains("was asked for again since this repair began"));
    // One whose entry is exhausted adds nothing to say.
    let mut spent = entry(false, true, None);
    spent.repairs.push(TaskId("task_r".to_owned()));
    unit.service.repairs().put(spent);
    let mut task = landed("task_r", &conversation, Some("Animate the knight."));
    unit.service.mend(&mut task, found("sprite"));
    assert_eq!(task.result, None);
    // One the entry doesn't list yet is counted as the first repair sent.
    unit.service.repairs().put(entry(false, false, None));
    let mut task = landed("task_s", &conversation, Some("Animate the knight."));
    unit.service.mend(&mut task, found("sprite"));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(held.repairs.first(), Some(&TaskId("task_s".to_owned())));
    // One whose entry is gone starts from what was asked first.
    unit.service.repairs().release(&knight(), "sprite");
    let mut task = landed("task_t", &conversation, Some("Animate the knight."));
    unit.service.mend(&mut task, found("sprite"));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert_eq!(
        (held.asked.as_str(), held.repairs.clone()),
        ("Animate the knight.", vec![TaskId("task_t".to_owned())])
    );
    // One that is not the repair still out is recorded, and starts nothing.
    let mut out = entry(true, false, None);
    out.repairs = vec![TaskId("task_a".to_owned()), TaskId("task_b".to_owned())];
    unit.service.repairs().put(out);
    let mut task = landed("task_a", &conversation, Some("Animate the knight."));
    unit.service.mend(&mut task, found("sprite"));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert!(held.running && held.failures[0].late);
}

/// A failure of `task` whose one problem is `check`, expecting `expected`.
fn failed_as(task: &str, check: &str, expected: &str) -> Failure {
    Failure {
        late: false,
        task: TaskId(task.to_owned()),
        diffs: vec![RepairDiff {
            off: None,
            file: None,
            params: Vec::new(),
            check: check.to_owned(),
            expected: expected.to_owned(),
            found: "f".to_owned(),
            repair_hint: "h".to_owned(),
        }],
    }
}

#[test]
fn a_review_or_a_picture_like_another_has_one_round_of_repair_then_reports() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let reviewed = crate::sheet_look::REVIEWED;
    let mut held = entry(false, false, None);
    held.failures = vec![failed_as("task_0", "review", reviewed)];
    held.repairs.push(TaskId("task_r".to_owned()));
    unit.service.repairs().put(held);
    let mut task = landed("task_r", &conversation, Some("Animate the knight."));
    let mut checked = found("sprite");
    checked.findings[0].errors[0].expected = reviewed.to_owned();
    unit.service.mend(&mut task, checked);
    let note = first_note(&task);
    assert!(note.contains(crate::sheet_look::REVIEW_SPENT), "{note}");
    // A picture that came back as one already made, after a repair.
    let mut held = entry(false, false, None);
    held.repairs.push(TaskId("task_r".to_owned()));
    unit.service.repairs().put(held);
    let mut task = landed("task_r", &conversation, Some("Animate the knight."));
    let mut checked = found("sprite");
    checked.findings[0].errors[0].pointer = crate::outputs::alike::POINTER.to_owned();
    unit.service.mend(&mut task, checked);
    let note = first_note(&task);
    assert!(note.contains(crate::outputs::alike::SPENT), "{note}");
}

// ── After a change ────────────────────────────────────────────────────

mod alike;
mod redo;
