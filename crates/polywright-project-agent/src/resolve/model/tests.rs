//! Model conflicts on the service: settled by code when safe, badged when
//! not, sent to the resolver only as part of something the user started,
//! its choices carried out once they are checked again, and the user's
//! own choices from the card.

use std::sync::Arc;

use panel_spec::slice::{EditLayer, LayerKind};
use polywright_context::{FsItems, Refusal};
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::tests::support::{Rig, Unit};

const HERO: &str = "sprite/hero";
const PICTURE: &str = "picture";
const PATH: &str = "art/hero.png";
const WHITE: [u8; 4] = [255; 4];

/// A 4 by 4 picture of `color`, with the pixel `dot` blue when given.
pub(crate) fn png(color: [u8; 4], dot: Option<[u32; 2]>) -> Vec<u8> {
    let mut picture = image::RgbaImage::from_pixel(4, 4, image::Rgba(color));
    if let Some([x, y]) = dot {
        picture.put_pixel(x, y, image::Rgba([0, 0, 255, 255]));
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(picture)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// A user's change.
fn user(mutation: Mutation) -> Envelope {
    Envelope::new(mutation, Actor::User, Origin::System)
}

/// A unit whose model is on disk, with a sprite `hero` whose picture is a
/// white 4 by 4 at `art/hero.png`, and a red dot drawn over it.
pub(crate) fn disk_unit(rig: Rig) -> Unit {
    let unit = rig.unit();
    let root = unit.rig.project.root.clone();
    std::fs::create_dir_all(root.join(".polywright")).unwrap();
    let store = Store::new(Arc::new(FsItems::new(&root)));
    assert!(unit.service.panels.store.set(store).is_ok());
    let model = unit.service.model();
    model
        .apply(user(Mutation::RegisterType {
            kind: "sprite".to_owned(),
            definition: json!({
                "name": "Sprite",
                "fields": {"type": "object", "properties": {"title": {"type": "string"}}},
                "parts": [{"name": PICTURE, "accepts": ["image/*"]}],
            }),
        }))
        .unwrap();
    model
        .apply(user(Mutation::CreateItem {
            kind: "sprite".to_owned(),
            id: Some("hero".to_owned()),
            fields: json!({"title": "Hero"}).as_object().cloned().unwrap(),
        }))
        .unwrap();
    write(&unit, &png(WHITE, None));
    model
        .apply(user(Mutation::SetAsset {
            item: HERO.to_owned(),
            slot: PICTURE.to_owned(),
            path: PATH.to_owned(),
        }))
        .unwrap();
    model
        .apply(user(Mutation::AddEditLayer {
            item: HERO.to_owned(),
            slot: PICTURE.to_owned(),
            layer: EditLayer {
                id: "s1".to_owned(),
                kind: LayerKind::Strokes,
                payload: json!({"ops": [{"op": "set", "points": [[0, 0]], "color": "#ff0000"}]}),
                visible: true,
            },
        }))
        .unwrap();
    unit
}

/// Write the hero's picture outside PolyWright, and let the store see it.
fn write(unit: &Unit, bytes: &[u8]) {
    let file = unit.rig.project.root.join(PATH);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, bytes).unwrap();
    unit.service.model().check_files();
}

/// The hero's stale copy, as a conflict.
fn stale(unit: &Unit) -> ModelConflict {
    ModelConflict::StaleWorkingCopy(unit.service.model().stale_conflict(HERO, PICTURE).unwrap())
}

/// The resolver run working on model conflicts, last started.
fn batch_run(unit: &Unit) -> TaskRecord {
    unit.rig
        .store
        .inner
        .load_tasks()
        .unwrap()
        .into_iter()
        .rfind(|record| record.resolves.as_ref().is_some_and(is_batch))
        .expect("a resolver run")
}

/// Finish `run` as `status`, answering `files`.
fn finish(unit: &Unit, mut run: TaskRecord, status: TaskStatus, files: Vec<FileResolved>) {
    run.status = status;
    let answer = polywright_backend::tools::ConflictsResolved { files };
    let result = TaskResult {
        summary: serde_json::to_string(&answer).unwrap(),
        ..TaskResult::default()
    };
    unit.service.resolver_finished(run, &result);
}

/// The resolver's answer for `id`.
fn said(id: &str, outcome: Resolution, value: Option<Value>) -> FileResolved {
    FileResolved {
        path: id.to_owned(),
        outcome,
        why: "because".to_owned(),
        loses: String::new(),
        value,
    }
}

/// The ids still open.
fn open(unit: &Unit) -> Vec<String> {
    unit.service
        .pending_conflicts()
        .into_iter()
        .map(|pending| pending.id)
        .collect()
}

#[test]
fn a_safe_stale_copy_is_moved_by_code_and_nothing_stays_open() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([3, 3])));
    unit.service.resolve_stale(HERO, PICTURE, true);
    assert!(open(&unit).is_empty());
    assert!(unit.rig.backend.started().is_empty(), "no agent for that");
    // Not stale at all: nothing to do.
    unit.service.resolve_stale(HERO, PICTURE, true);
    assert!(open(&unit).is_empty());
}

#[test]
fn an_unsafe_stale_copy_is_badged_with_its_choices_until_the_user_picks() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, false);
    assert!(unit.rig.backend.started().is_empty(), "nobody asked");
    let cards = unit.service.conflict_cards();
    assert_eq!(cards.len(), 1);
    let card = &cards[0];
    assert_eq!(card.id, "stale:sprite/hero#picture");
    assert_eq!(card.item, HERO);
    assert!(card.title.contains("changed outside"), "{}", card.title);
    assert!(card.why.contains("pixels"), "{}", card.why);
    let choices: Vec<&str> = card.options.iter().map(|o| o.choice.as_str()).collect();
    assert_eq!(choices, ["rebase", "fork", "discard"]);
    assert!(card.options.iter().all(|o| !o.loses.is_empty()));
    // A choice that isn't one, or for nothing open, changes nothing.
    unit.service.settle_by_user(&card.id, "both");
    assert_eq!(open(&unit), std::slice::from_ref(&card.id));
    assert_eq!(unit.service.pending_conflicts()[0].why, NOT_SAID);
    unit.service.settle_by_user("stale:nothing#here", "fork");
    unit.service.settle_by_user(&card.id, "theirs");
    assert_eq!(unit.service.pending_conflicts()[0].why, NOT_A_CHOICE);
    // Keep the edits as a variant.
    unit.service.settle_by_user(&card.id, "fork");
    assert!(open(&unit).is_empty());
    let key = ItemKey::parse("sprite/hero-variant").unwrap();
    assert!(
        unit.service
            .model()
            .backend()
            .load_item(&key)
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_copy_settled_from_its_panel_is_no_longer_open() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, false);
    assert_eq!(open(&unit).len(), 1);
    unit.service
        .model()
        .apply(user(Mutation::DiscardWorkingCopy {
            item: HERO.to_owned(),
            slot: PICTURE.to_owned(),
        }))
        .unwrap();
    assert!(open(&unit).is_empty());
}

#[test]
fn the_resolver_prepares_the_choices_when_the_user_s_save_found_it() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, true);
    let request = unit.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.specialist, CONFLICT_RESOLVER);
    assert_eq!(request.title, "Settle 1 conflict");
    let conflicts = &request
        .context
        .iter()
        .find(|(name, _)| name == "conflicts")
        .unwrap()
        .1;
    assert!(
        conflicts.contains("--- conflict: stale:sprite/hero#picture ---\nkind: stale_working_copy")
    );
    assert!(
        conflicts.contains("s1 | Strokes | by user | shown"),
        "{conflicts}"
    );
    // Already being worked on: not sent again.
    unit.service.settle_conflicts(vec![stale(&unit)], true);
    let run = batch_run(&unit);
    let id = "stale:sprite/hero#picture";
    finish(
        &unit,
        run,
        TaskStatus::Succeeded,
        vec![said(id, Resolution::Rebase, None)],
    );
    // Moving the user's edits is theirs to choose: the resolver's choice
    // is only its recommendation, on the card.
    assert_eq!(open(&unit), [id]);
    let card = &unit.service.conflict_cards()[0];
    assert_eq!(
        card.why,
        "The conflict resolver suggests \"Move my edits onto the new version\": because"
    );
    let run = batch_run(&unit);
    assert_eq!(run.disposition, TaskDisposition::Landed);
    assert!(run.landing.unwrap().files.is_empty());
    unit.service.settle_by_user(id, "rebase");
    assert!(open(&unit).is_empty());
    let copy = unit
        .service
        .model()
        .working_copy(HERO, PICTURE)
        .unwrap()
        .unwrap();
    assert!(!copy.stale);
}

#[test]
fn a_conflict_that_changed_meanwhile_goes_round_again_then_waits() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, true);
    unit.rig.backend.wait_started(1);
    let id = "stale:sprite/hero#picture";
    // The file changes again while the resolver works.
    write(&unit, &png([0, 255, 0, 255], None));
    let run = batch_run(&unit);
    finish(
        &unit,
        run,
        TaskStatus::Succeeded,
        vec![said(id, Resolution::Unresolved, None)],
    );
    assert_eq!(open(&unit), [id], "looked at again, still open");
    unit.rig.backend.wait_started(2);
    let pending = unit.service.pending_conflicts();
    assert_eq!(pending[0].rounds, 2);
    // Out of rounds: what it can't settle waits for the user.
    let run = batch_run(&unit);
    let failed = TaskStatus::Failed {
        message: "it stopped".to_owned(),
    };
    finish(&unit, run, failed, Vec::new());
    assert_eq!(open(&unit), [id]);
    assert_eq!(unit.service.pending_conflicts()[0].why, NOT_SAID);
    unit.service.settle_conflicts(vec![stale(&unit)], true);
    assert_eq!(unit.rig.backend.started().len(), 2, "no third round");
}

#[test]
fn a_resolver_that_cannot_start_leaves_the_conflict_to_the_user() {
    let rig = Rig::with(
        Vec::new(),
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_owned(),
        },
    );
    let unit = disk_unit(rig);
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, true);
    assert_eq!(open(&unit).len(), 1);
    assert!(unit.service.pending_conflicts()[0].batch.is_none());

    // Or when its workspace can't be made.
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.rig.lander.fail("open");
    unit.service.resolve_stale(HERO, PICTURE, true);
    assert!(unit.service.pending_conflicts()[0].batch.is_none());
    // A run that never started used none of its rounds: it can go again.
    assert_eq!(unit.service.pending_conflicts()[0].rounds, 0);
    unit.service.resolve_stale(HERO, PICTURE, true);
    unit.service.resolve_stale(HERO, PICTURE, true);
    unit.rig.lander.clear("open");
    unit.service.resolve_stale(HERO, PICTURE, true);
    assert!(unit.service.pending_conflicts()[0].batch.is_some());
}

#[test]
fn a_resolver_runs_workspace_closes_when_it_ends() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, true);
    unit.rig.backend.wait_started(1);
    let run = batch_run(&unit);
    assert!(unit.rig.lander.open_workspaces().contains(&run.id));
    let id = run.id.clone();
    finish(&unit, run, TaskStatus::Succeeded, Vec::new());
    assert!(!unit.rig.lander.open_workspaces().contains(&id));
    // One whose workspace can't be removed is logged; nothing else changes.
    let _t = polywright_testkit::tracing_guard();
    unit.service.resolve_stale(HERO, PICTURE, true);
    unit.rig.backend.wait_started(2);
    let run = batch_run(&unit);
    unit.rig.lander.fail("close");
    finish(&unit, run, TaskStatus::Succeeded, Vec::new());
    assert_eq!(open(&unit).len(), 1);
}

#[test]
fn a_batch_left_by_a_restart_waits_for_the_user_and_can_go_again() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, true);
    unit.rig.backend.wait_started(1);
    assert!(unit.service.pending_conflicts()[0].batch.is_some());
    // Its run still going, it keeps it.
    unit.service.tidy();
    assert!(unit.service.pending_conflicts()[0].batch.is_some());
    // A stale copy stays when a task's held changes are forgotten.
    unit.service.forget_held("task_9");
    assert_eq!(open(&unit).len(), 1);
    // PolyWright closed: the run is gone from the records.
    let mut run = batch_run(&unit);
    run.status = TaskStatus::Failed {
        message: "PolyWright closed".to_owned(),
    };
    unit.rig.store.inner.save_task(&run).unwrap();
    unit.service.tidy();
    let pending = unit.service.pending_conflicts();
    assert!(pending[0].batch.is_none());
    assert_eq!(pending[0].why, crate::restart::INTERRUPTED);
    // Nothing more to release.
    unit.service.tidy();
    unit.service.resolve_stale(HERO, PICTURE, true);
    assert_eq!(unit.rig.backend.wait_started(2).len(), 2, "picked again");
}

#[test]
fn the_open_conflicts_are_changed_under_one_lock() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    let service = Arc::clone(&unit.service);
    let locked = unit.service.pending_locked();
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        service.resolve_stale(HERO, PICTURE, false);
        done.send(()).unwrap();
    });
    let waited = finished.recv_timeout(std::time::Duration::from_millis(200));
    assert!(waited.is_err(), "it waits while another settles");
    drop(locked);
    finished
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    assert_eq!(open(&unit).len(), 1);
}

/// A held proposal from an agent fed the hero at its version then, after
/// the user set the title to `title`.
fn held_after(unit: &Unit, mutation: Mutation, title: &str) -> HeldPlacement {
    let model = unit.service.model();
    let key = ItemKey::parse(HERO).unwrap();
    let fed = model.backend().load_item(&key).unwrap().unwrap().version;
    model
        .apply(user(Mutation::SetField {
            item: HERO.to_owned(),
            path: "/title".to_owned(),
            value: json!(title),
        }))
        .unwrap();
    let agent = Actor::Agent {
        id: "maker".to_owned(),
        run: Some("r1".to_owned()),
    };
    let proposal = Envelope::new(mutation, agent, Origin::Run { id: "r1".into() }).base(fed);
    let refusal: Refusal = model.apply(proposal.clone()).unwrap_err();
    HeldPlacement::from_refusal(model, proposal, &refusal).unwrap()
}

/// Set the hero's title to `title`.
fn title(title: &str) -> Mutation {
    Mutation::SetField {
        item: HERO.to_owned(),
        path: "/title".to_owned(),
        value: json!(title),
    }
}

/// The hero's title now.
fn hero_title(unit: &Unit) -> Value {
    let key = ItemKey::parse(HERO).unwrap();
    let record = unit
        .service
        .model()
        .backend()
        .load_item(&key)
        .unwrap()
        .unwrap();
    record.fields["title"].clone()
}

#[test]
fn held_changes_merge_by_code_or_go_to_the_resolver_and_land_as_it_chose() {
    let unit = disk_unit(Rig::new(Vec::new()));
    // Safe: annotating is merged by code.
    let note = Mutation::Annotate {
        item: HERO.to_owned(),
        note: "n".to_owned(),
        region: None,
    };
    let held = held_after(&unit, note, "Hero 2");
    assert!(unit.service.resolve_held(vec![held]).is_empty());
    // Both changed the title: the resolver merges it.
    let held = held_after(&unit, title("Agent's"), "User's");
    let ids = unit.service.resolve_held(vec![held]);
    assert_eq!(ids.len(), 1);
    let id = ids[0].clone();
    assert!(id.starts_with("held:sprite/hero@"), "{id}");
    let request = unit.rig.backend.wait_started(1)[0].clone();
    let conflicts = &request
        .context
        .iter()
        .find(|(n, _)| n == "conflicts")
        .unwrap()
        .1;
    assert!(conflicts.contains("kind: held_placement"));
    assert!(
        conflicts.contains("[current: the item now]\nversion"),
        "{conflicts}"
    );
    let card = &unit.service.conflict_cards()[0];
    assert!(card.title.contains("was held"));
    let choices: Vec<&str> = card.options.iter().map(|o| o.choice.as_str()).collect();
    assert_eq!(choices, ["theirs", "discard"]);
    let run = batch_run(&unit);
    let merged = said(&id, Resolution::Merged, Some(json!("Both")));
    finish(&unit, run, TaskStatus::Succeeded, vec![merged]);
    assert!(open(&unit).is_empty());
    assert_eq!(hero_title(&unit), "Both");
    assert_eq!(batch_run(&unit).landing.unwrap().files, [id]);
}

#[test]
fn the_resolver_never_overrides_the_users_change_by_itself() {
    let unit = disk_unit(Rig::new(Vec::new()));
    let held = held_after(&unit, title("Agent's"), "User's");
    let id = unit.service.resolve_held(vec![held])[0].clone();
    unit.rig.backend.wait_started(1);
    let run = batch_run(&unit);
    finish(
        &unit,
        run,
        TaskStatus::Succeeded,
        vec![said(&id, Resolution::Theirs, None)],
    );
    // The user's edit stays; the card recommends the agent's.
    assert_eq!(hero_title(&unit), "User's");
    assert_eq!(open(&unit), std::slice::from_ref(&id));
    let card = &unit.service.conflict_cards()[0];
    assert_eq!(
        card.why,
        "The conflict resolver suggests \"Use the agent's change\": because"
    );
    // A choice with no why says so plainly; one the card doesn't offer is
    // no choice at all.
    let pending = unit.service.pending_conflicts();
    let mut quiet = said(&id, Resolution::Discard, None);
    quiet.why = " ".to_owned();
    assert_eq!(
        recommended(&pending[0].conflict, &quiet),
        "The conflict resolver suggests \"Keep it as it is\"."
    );
    let fork = said(&id, Resolution::Fork, None);
    assert_eq!(recommended(&pending[0].conflict, &fork), NOT_A_CHOICE);
    // Only the user carries it out.
    unit.service.settle_by_user(&id, "theirs");
    assert_eq!(hero_title(&unit), "Agent's");
}

#[test]
fn a_held_change_is_kept_or_dropped_as_the_user_chooses() {
    let unit = disk_unit(Rig::new(Vec::new()));
    let held = held_after(&unit, title("Agent's"), "User's");
    let id = unit
        .service
        .settle_conflicts(vec![ModelConflict::HeldPlacement(Box::new(held))], false)[0]
        .clone();
    unit.service.settle_by_user(&id, "theirs");
    assert_eq!(hero_title(&unit), "Agent's");
    assert!(open(&unit).is_empty());
    let held = held_after(&unit, title("Agent's 2"), "User's 2");
    let id = unit
        .service
        .settle_conflicts(vec![ModelConflict::HeldPlacement(Box::new(held))], false)[0]
        .clone();
    unit.service.settle_by_user(&id, "discard");
    assert_eq!(hero_title(&unit), "User's 2");
    assert!(open(&unit).is_empty());
}

#[test]
fn a_held_change_that_moved_on_or_cannot_be_carried_out_stays_open() {
    let unit = disk_unit(Rig::new(Vec::new()));
    let held = held_after(&unit, title("Agent's"), "User's");
    let id = unit
        .service
        .settle_conflicts(vec![ModelConflict::HeldPlacement(Box::new(held))], false)[0]
        .clone();
    // A merge without its value isn't a way to settle it.
    let mut pending = unit.service.pending_conflicts();
    let without = said(&id, Resolution::Merged, None);
    let refused =
        unit.service
            .carry_out(&pending[0], Some(&without), &Actor::User, &Origin::System);
    assert_eq!(refused.unwrap_err(), NOT_A_CHOICE);
    let unresolved = said(&id, Resolution::Unresolved, None);
    let refused = unit.service.carry_out(
        &pending[0],
        Some(&unresolved),
        &Actor::User,
        &Origin::System,
    );
    assert_eq!(refused.unwrap_err(), "because");
    let mut quiet = unresolved.clone();
    quiet.why = String::new();
    let refused = unit
        .service
        .carry_out(&pending[0], Some(&quiet), &Actor::User, &Origin::System);
    assert_eq!(refused.unwrap_err(), NOT_SAID);
    // A merged value the kind refuses.
    let bad = said(&id, Resolution::Merged, Some(json!(7)));
    let refused = unit
        .service
        .carry_out(&pending[0], Some(&bad), &Actor::User, &Origin::System);
    assert!(refused.is_err());
    // The item moved on since: it changed again.
    unit.service.model().apply(user(title("Later"))).unwrap();
    let theirs = said(&id, Resolution::Theirs, None);
    let refused = unit
        .service
        .carry_out(&pending[0], Some(&theirs), &Actor::User, &Origin::System);
    assert_eq!(refused.unwrap_err(), CHANGED_AGAIN);
    // A forced change the store refuses.
    if let ModelConflict::HeldPlacement(held) = &mut pending[0].conflict {
        let key = ItemKey::parse(HERO).unwrap();
        held.current = unit.service.model().backend().load_item(&key).unwrap();
        held.proposal.mutation = Mutation::SetField {
            item: HERO.to_owned(),
            path: "/title".to_owned(),
            value: json!(9),
        };
    }
    let refused = unit
        .service
        .carry_out(&pending[0], Some(&theirs), &Actor::User, &Origin::System);
    assert!(refused.is_err());
}

#[test]
fn a_stale_copy_no_longer_stale_or_a_refused_choice() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, false);
    let pending = unit.service.pending_conflicts();
    let id = pending[0].id.clone();
    // Not answered.
    let refused = unit
        .service
        .carry_out(&pending[0], None, &Actor::User, &Origin::System);
    assert_eq!(refused.unwrap_err(), NOT_SAID);
    // A choice the store refuses: the item was merged away meanwhile.
    {
        use polywright_context::testing::Seed;
        let key = ItemKey::parse(HERO).unwrap();
        let backend = unit.service.model().backend();
        let record = backend.load_item(&key).unwrap().unwrap();
        let mut merged = record.clone();
        merged.tombstone = Some(ItemKey::parse("sprite/other").unwrap());
        backend.save_item(&merged).unwrap();
        let rebase = said(&id, Resolution::Rebase, None);
        let refused =
            unit.service
                .carry_out(&pending[0], Some(&rebase), &Actor::User, &Origin::System);
        assert!(refused.unwrap_err().contains("merged into"));
        backend.save_item(&record).unwrap();
    }
    // A refused fork: the variant's name is taken by a file.
    let taken = unit.rig.project.root.join("art/hero-variant.png");
    std::fs::create_dir_all(taken.parent().unwrap()).unwrap();
    std::fs::write(&taken, b"x").unwrap();
    let mut fork = said(&id, Resolution::Fork, None);
    fork.path = id.clone();
    let blocked = unit
        .service
        .carry_out(&pending[0], Some(&fork), &Actor::User, &Origin::System);
    assert!(blocked.is_ok(), "the next free name is used: {blocked:?}");
    // Settled meanwhile: nothing to do.
    let rebase = said(&id, Resolution::Rebase, None);
    let done = unit
        .service
        .carry_out(&pending[0], Some(&rebase), &Actor::User, &Origin::System);
    assert_eq!(done, Ok(()));
}

#[test]
fn ids_kinds_and_blocks_describe_each_conflict() {
    let unit = disk_unit(Rig::new(Vec::new()));
    unit.service
        .model()
        .apply(user(Mutation::SetLayerVisibility {
            item: HERO.to_owned(),
            slot: PICTURE.to_owned(),
            layer: "s1".to_owned(),
            visible: false,
        }))
        .unwrap();
    std::fs::remove_file(unit.rig.project.root.join(PATH)).unwrap();
    let gone = stale(&unit);
    assert!(
        gone.block("x", "why", unit.service.model())
            .contains("| hidden |")
    );
    let block = gone.block("x", "why", unit.service.model());
    assert!(block.contains("(the file is gone)"), "{block}");
    assert_eq!(gone.item(), HERO);
    let held = HeldPlacement {
        key: HERO.to_owned(),
        fed_version: 99,
        proposal: user(title("t")),
        current: None,
    };
    let held = ModelConflict::HeldPlacement(Box::new(held));
    let block = held.block("y", "why", unit.service.model());
    assert!(
        block.contains("(no longer known)") && block.contains("(removed)"),
        "{block}"
    );
    assert_eq!(held.item(), HERO);
    assert_eq!(json_name(Resolution::Fork), "fork");
    assert!(!is_batch(&TaskId("task_x".to_owned())));
    // A pending list that doesn't read is none.
    let path = unit.service.pending_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "not json").unwrap();
    assert!(unit.service.pending_conflicts().is_empty());
}

#[test]
fn a_conflict_looked_at_again_unchanged_writes_and_sends_nothing() {
    let unit = disk_unit(Rig::new(Vec::new()));
    write(&unit, &png(WHITE, Some([0, 0])));
    unit.service.resolve_stale(HERO, PICTURE, false);
    assert_eq!(open(&unit).len(), 1);
    // Kept compact by hand: a write would make it pretty again.
    let file = unit.service.pending_path();
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let compact = serde_json::to_string(&kept).unwrap();
    std::fs::write(&file, &compact).unwrap();
    unit.link.drain();
    unit.service.resolve_stale(HERO, PICTURE, false);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), compact, "no write");
    let sent = unit.link.drain();
    let model = |event: &polywright_core::worker::Event| {
        matches!(
            event,
            polywright_core::worker::Event::Panel(polywright_core::worker::PanelEvent::Model(_))
        )
    };
    assert!(
        !sent.iter().any(model),
        "the same model is not sent again: {sent:?}"
    );
    assert_eq!(open(&unit).len(), 1);
}
