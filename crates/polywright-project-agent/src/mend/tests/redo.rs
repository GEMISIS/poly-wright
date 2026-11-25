//! A repair of pictures found wrong draws those pictures again, and no
//! others: a sprite's frames, a tile sheet's tiles.

use polywright_core::capability::ModelInfo;

use super::*;
use crate::outputs::pixels;
use crate::pieces::tests::{SHEET, hop_kinds, named_set, sheet_kind, sprite_artist};
use crate::tests::animation::{animated_kinds, knight_sheet};

/// Meta's image model, as Leviath's catalog lists it.
fn muse_image() -> ModelInfo {
    ModelInfo {
        model: "muse-image-1.0".to_string(),
        provider: "meta".to_string(),
        ..brush()
    }
}

/// The task `id` of `agent` that landed `item`'s `slot`, in
/// `conversation`.
fn landed_for(
    id: &str,
    agent: &str,
    (item, slot): (&str, &str),
    conversation: &ConversationId,
) -> TaskRecord {
    let mut task = ended(id, agent, TaskStatus::Succeeded);
    task.conversation = Some(conversation.clone());
    let plan = task.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.target = Some(key(item));
    plan.slot = Some(slot.to_owned());
    task
}

fn finding(item: &str, slot: &str, errors: Vec<ContractError>) -> Checked {
    Checked {
        findings: vec![Finding {
            file: None,
            item: key(item),
            slot: slot.to_owned(),
            errors,
            sha256: Some("abc".to_owned()),
        }],
        sound: Vec::new(),
    }
}

/// The plan of the one repair task started.
fn repair_plan(unit: &Unit) -> ItemPlan {
    let records = unit.rig.store.inner.load_tasks().unwrap();
    let repair = records
        .into_iter()
        .find(|task| task.title.starts_with("Repair "))
        .expect("a repair was started");
    repair.landing.unwrap().items.unwrap()
}

#[test]
fn frames_found_wrong_are_the_frames_their_repair_draws() {
    let rig = Rig::new(Vec::new()).with_lander();
    for kind in animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store.inner.save_specialist(&animator("hero")).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    // The knight has every frame its spec declares: nothing is missing.
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let unit = rig.unit();
    unit.service.snapshot().unwrap();
    let conversation = unit.service.open_conversation();
    let part = ("hero/knight", "sprite");
    let mut task = landed_for("task_0", "hero-animator", part, &conversation);
    let wrong = vec![pixels::still("walk", 3), pixels::oversized("idle", 2, 1.6)];
    unit.service
        .mend(&mut task, finding("hero/knight", "sprite", wrong));
    let job = repair_plan(&unit).animation.expect("an animation job");
    let planned: Vec<(&str, &[u32])> = job
        .states
        .iter()
        .map(|state| (state.name.as_str(), state.frames.as_slice()))
        .collect();
    assert_eq!(planned, [("walk", &[3][..]), ("idle", &[2][..])]);
    // The key pose and every other frame are kept.
    assert_eq!(
        job.key,
        polywright_core::kind::animation::job::KeyPose::Keep
    );
}

#[test]
fn tiles_found_wrong_are_the_tiles_their_repair_draws_into_the_sheet() {
    let rig = Rig::new(Vec::new()).with_lander();
    let mut kinds = hop_kinds();
    kinds[0] = sheet_kind(SHEET);
    for kind in kinds {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let set = named_set(&["grass-top", "dirt", "water"], None);
    rig.store.inner.save_item(&set).unwrap();
    rig.store.inner.save_specialist(&sprite_artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), muse_image()]));
    let unit = rig.unit();
    unit.service.snapshot().unwrap();
    let conversation = unit.service.open_conversation();
    let part = ("tileset/pond-tiles", "tiles");
    let mut task = landed_for("task_0", "sprite-artist", part, &conversation);
    let wrong = ContractError::new(
        &pixels::tile_pointer(2),
        "a surface with some texture to it",
        "tile 2 (dirt) is one flat color",
    );
    unit.service
        .mend(&mut task, finding(part.0, part.1, vec![wrong]));
    let job = repair_plan(&unit).pieces.expect("a pieces job");
    let drawn: Vec<u32> = job.pieces.iter().map(|piece| piece.n).collect();
    assert_eq!(drawn, [2]);
    // The sheet still has its three tiles: the other two are kept.
    assert_eq!(job.count, 3);
    assert!(job.brief().contains("Draw only these 1 of them"));
}

#[test]
fn a_review_that_still_finds_problems_after_its_one_repair_ends_in_the_report() {
    let rig = Rig::new(Vec::new()).with_lander();
    for kind in animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store.inner.save_specialist(&animator("hero")).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let unit = rig.unit();
    unit.service.snapshot().unwrap();
    let conversation = unit.service.open_conversation();
    let part = ("hero/knight", "sprite");
    let reviewed = |problem: &str| {
        let pointer = pixels::frame_pointer("walk", 2);
        let found = format!("walk frame 2: {problem}");
        let error = ContractError::new(&pointer, crate::sheet_look::REVIEWED, found);
        finding(part.0, part.1, vec![error.fix("draw walk frame 2 again")])
    };
    // The review finds a frame wrong: its repair is sent.
    let mut task = landed_for("task_0", "hero-animator", part, &conversation);
    unit.service
        .mend(&mut task, reviewed("a second knight stands behind"));
    assert_eq!(titles(&unit), ["Repair hero/knight's sprite (1 of 3)"]);
    let held = unit.service.repairs().get(&key(part.0), part.1).unwrap();
    assert!(!held.exhausted);
    // The repair lands, and its review finds the frame wrong still: no
    // second repair, but the report to whoever asked.
    let mut back = landed_for(&held.repairs[0].0, "hero-animator", part, &conversation);
    let plan = back.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.repairing = Some(held.asked.clone());
    unit.service
        .mend(&mut back, reviewed("the knight has three arms"));
    let held = unit.service.repairs().get(&key(part.0), part.1).unwrap();
    assert_eq!(held.repairs.len(), 1);
    assert!(held.exhausted);
    let note = first_note(&back);
    assert!(
        note.contains(
            "repairing stopped: its pictures were reviewed, those found wrong were drawn again \
             once, and the review of that still finds problems."
        ),
        "{note}"
    );
    // The report says what each attempt came back lacking, in full.
    let text = report_text(
        &held,
        None,
        Some(crate::sheet_look::REVIEW_SPENT),
        (None, &[]),
        None,
    );
    for needle in [
        "walk frame 2: a second knight stands behind",
        "walk frame 2: the knight has three arms",
        "What can be done",
    ] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
}
