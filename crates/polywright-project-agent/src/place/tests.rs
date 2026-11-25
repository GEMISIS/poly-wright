//! Placing a run's staged outputs: directly, through the inbox, under the
//! duplicate protocol, or held; whole records merged with what changed
//! meanwhile; and undone with the task.

use panel_spec::slice::{Actor, Mutation, MutationKind, Region};
use polywright_context::stage::Staged;
use polywright_context::testing::Seed;
use polywright_core::conversation::Answer;
use polywright_core::kind::KindDef;
use polywright_core::store::ItemStore;
use serde_json::json;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

const RUN: &str = "task_9";

/// An agent's internal kind, beside the story's.
const MEMO: &str = r#"
id = "memo"
name = "Memo"
internal = true
fields = { type = "object", properties = { title = { type = "string" } } }
"#;

fn unit() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let memo: KindDef = toml::from_str(MEMO).unwrap();
    rig.store.inner.save_kind(&memo).unwrap();
    rig.unit()
}

fn agent() -> Actor {
    Actor::Agent {
        id: "artist".to_owned(),
        run: Some(RUN.to_owned()),
    }
}

fn proposal(mutation: Mutation) -> Envelope {
    Envelope::new(mutation, agent(), Origin::Run { id: RUN.to_owned() })
}

fn stage(unit: &Unit, staged: Staged) {
    StagedRun::new(&unit.service.project.root, RUN)
        .stage(&staged)
        .unwrap();
}

fn propose(unit: &Unit, envelope: Envelope, placement: Placement) {
    stage(
        unit,
        Staged::Proposal {
            envelope: Box::new(envelope),
            placement,
            note: String::new(),
            selection: None,
        },
    );
}

fn create(kind: &str, id: Option<&str>, title: &str) -> Mutation {
    Mutation::CreateItem {
        kind: kind.to_owned(),
        id: id.map(str::to_owned),
        fields: json!({"title": title}).as_object().cloned().unwrap(),
    }
}

fn title(item: &str, value: &str) -> Mutation {
    Mutation::SetField {
        item: item.to_owned(),
        path: "/title".to_owned(),
        value: json!(value),
    }
}

fn load(unit: &Unit, text: &str) -> Option<ItemRecord> {
    unit.rig.store.inner.load_item(&key(text)).unwrap()
}

#[test]
fn direct_proposals_land_and_judgments_wait_in_the_inbox() {
    let unit = unit();
    propose(
        &unit,
        proposal(title("shot/opening", "Dawn")).base(1),
        Placement::Direct,
    );
    // Its own second change to the item is guarded by the first's version.
    propose(
        &unit,
        proposal(title("shot/opening", "Dusk")).base(1),
        Placement::Direct,
    );
    propose(
        &unit,
        proposal(create("shot", Some("close"), "Close")),
        Placement::Review,
    );
    stage(
        &unit,
        Staged::Proposal {
            envelope: Box::new(proposal(Mutation::Annotate {
                item: "shot/opening".to_owned(),
                note: "darker".to_owned(),
                region: Some(Region::Subset { items: vec![] }),
            })),
            placement: Placement::Review,
            note: "the user asked".to_owned(),
            selection: None,
        },
    );
    let settled = unit.service.place_run(RUN, None);
    assert_eq!(settled.notes, Vec::<String>::new());
    assert_eq!(settled.inbox, 2);
    assert!(settled.applied.contains("shot/opening"));
    assert_eq!(load(&unit, "shot/opening").unwrap().fields["title"], "Dusk");
    let entries = inbox::read(&unit.service.project.root).unwrap();
    assert_eq!(entries[0].target, None, "a create names no target");
    assert!(entries[0].diff.starts_with("new shot: "));
    assert_eq!(entries[1].target.as_deref(), Some("shot/opening"));
    assert_eq!(
        entries[1].diff,
        "the user asked\nshot/opening: note \"darker\""
    );
    assert_eq!(entries[1].run, RUN);
    // The run's folder is cleared: placing again places nothing.
    let again = unit.service.place_run(RUN, None);
    assert!(again.applied.is_empty() && again.inbox == 0);
    assert!(unit.service.place_run("../x", None).applied.is_empty());
}

#[test]
fn a_change_to_an_item_that_changed_is_held_and_a_refused_one_is_a_note() {
    let unit = unit();
    propose(
        &unit,
        proposal(title("shot/opening", "Late")).base(0),
        Placement::Direct,
    );
    propose(
        &unit,
        proposal(title("shot/ghost", "Gone")).base(1),
        Placement::Direct,
    );
    propose(
        &unit,
        proposal(title("shot/opening", "Late")).base(9),
        Placement::Direct,
    );
    let settled = unit.service.place_run(RUN, None);
    assert_eq!(settled.held.len(), 2);
    assert_eq!(settled.held[0].key, "shot/opening");
    assert_eq!(settled.held[0].fed_version, 0);
    assert_eq!(settled.held[0].current.as_ref().unwrap().version, 1);
    assert_eq!(settled.notes.len(), 1);
    assert!(
        settled.notes[0].starts_with("A change to shot/ghost wasn't placed"),
        "{:?}",
        settled.notes
    );
    // A held item that is gone has no current record.
    let gone = "not a key";
    propose(&unit, proposal(title(gone, "x")).base(1), Placement::Direct);
    let settled = unit.service.place_run(RUN, None);
    assert!(settled.held.is_empty(), "a bad key is refused, not held");
}

#[test]
fn possible_duplicates_ask_the_user_or_are_decided_for_internal_kinds() {
    let unit = unit();
    let memo = |id: &str, name: &str| {
        let memo: KindDef = toml::from_str(MEMO).unwrap();
        let mut record = ItemRecord::new(memo.id, polywright_core::ItemId(id.to_owned()));
        record.fields.insert("title".to_owned(), json!(name));
        unit.rig.store.inner.save_item(&record).unwrap();
    };
    memo("plan", "The spring plan for all");
    // An internal kind: an exact one is reused, a near one made anyway.
    propose(
        &unit,
        proposal(create("memo", Some("plan"), "x")),
        Placement::Direct,
    );
    propose(
        &unit,
        proposal(create("memo", Some("plan-2"), "The spring plan for all!")),
        Placement::Direct,
    );
    // A kind the user sees, with nowhere to ask: the inbox.
    propose(
        &unit,
        proposal(create("character", Some("mira"), "x")),
        Placement::Direct,
    );
    let settled = unit.service.place_run(RUN, None);
    assert_eq!(settled.notes, Vec::<String>::new());
    assert!(load(&unit, "memo/plan-2").is_some());
    assert_eq!(
        load(&unit, "memo/plan").unwrap().fields["title"],
        "The spring plan for all"
    );
    assert_eq!(settled.inbox, 1);
    // With a conversation, a decision card.
    let conversation = unit.service.open_conversation();
    let _ = unit.events();
    propose(
        &unit,
        proposal(create("character", Some("mira"), "x")),
        Placement::Direct,
    );
    propose(
        &unit,
        proposal(create("character", Some("mira"), "y")),
        Placement::Direct,
    );
    propose(
        &unit,
        proposal(create("character", Some("mira"), "z")),
        Placement::Direct,
    );
    let settled = unit.service.place_run(RUN, Some(&conversation));
    assert_eq!(settled.asked.len(), 3);
    let asked: Vec<Question> = unit.events().iter().filter_map(question_of).collect();
    assert_eq!(asked.len(), 3);
    assert!(
        asked[0].prompt.contains("character/mira"),
        "{}",
        asked[0].prompt
    );
    assert!(unit.service.duplicates().asks(&asked[0].id));
    // The cards outlive a restart.
    let root = &unit.service.project.root;
    let reopened = Duplicates::new(root);
    assert!(asked.iter().all(|question| reopened.asks(&question.id)));
    // Reuse makes nothing; a variant and "anyway" can't take the same key,
    // so they say so.
    for (at, question) in asked.iter().enumerate() {
        unit.service
            .answer_question(&conversation, &question.id, &Answer::Option(at));
    }
    let _ = unit.events();
    assert!(
        !unit.service.duplicates().asks(&asked[0].id),
        "answered once"
    );
    assert!(!Duplicates::new(root).asks(&asked[0].id), "and forgotten");
    // A card answered again, or one placement no longer holds, does nothing.
    unit.service
        .duplicate_answered(&conversation, &asked[0], 0, "Use it");
    assert_eq!(load(&unit, "character/mira").unwrap().version, 1);
}

#[test]
fn a_card_that_cant_be_kept_for_a_restart_still_waits_until_answered() {
    let project = polywright_testkit::TempProject::new();
    let file = project
        .path()
        .join(polywright_core::MARKER_DIR)
        .join(DUPLICATES_FILE);
    std::fs::create_dir_all(&file).unwrap();
    let duplicates = Duplicates::new(project.path());
    let question = QuestionId("q_1".to_owned());
    let envelope = proposal(create("character", Some("mira"), "x"));
    duplicates.ask(question.clone(), envelope.clone());
    assert!(duplicates.asks(&question));
    assert_eq!(duplicates.take(&question), Some(envelope));
    assert_eq!(duplicates.take(&question), None);
    assert!(file.is_dir(), "nothing was written over the folder");
}

#[test]
fn an_answered_card_makes_what_the_user_chose() {
    let unit = unit();
    let conversation = unit.service.open_conversation();
    // A new id whose name matches: near, so each choice can be made.
    let mut mira = load(&unit, "character/mira").unwrap();
    mira.fields.insert("name".to_owned(), json!("Mira Vale"));
    unit.rig.store.inner.save_item(&mira).unwrap();
    let near = |id: &str| Mutation::CreateItem {
        kind: "character".to_owned(),
        id: Some(id.to_owned()),
        fields: json!({"name": "Mira Vale"}).as_object().cloned().unwrap(),
    };
    for id in ["a", "b", "c"] {
        propose(&unit, proposal(near(id)), Placement::Direct);
    }
    let settled = unit.service.place_run(RUN, Some(&conversation));
    let _ = unit.events();
    assert_eq!(settled.asked.len(), 3, "{:?}", settled.notes);
    for (at, question) in settled.asked.iter().enumerate() {
        unit.service
            .answer_question(&conversation, &question.id, &Answer::Option(at));
    }
    let _ = unit.events();
    assert!(load(&unit, "character/a").is_none(), "reused");
    let variant = load(&unit, "character/b").unwrap();
    assert_eq!(variant.refs[0].name, "variant_of");
    let anyway = load(&unit, "character/c").unwrap();
    assert!(!anyway.provenance.unwrap().overrode.is_empty());
    assert_eq!(choice_of(7), OnDuplicate::CreateAnyway);
}

#[test]
fn records_land_whole_or_merge_with_what_changed_meanwhile() {
    let unit = unit();
    let root = unit.service.project.root.clone();
    let staged = StagedRun::new(&root, RUN);
    let by = || {
        (
            agent(),
            Origin::Placement {
                run: RUN.to_owned(),
            },
        )
    };
    let fed = load(&unit, "shot/opening").unwrap();
    // Unchanged since: saved whole.
    let mut ours = fed.clone();
    ours.fields.insert("title".to_owned(), json!("Ours"));
    staged
        .stage_record(ours, Some(fed.clone()), by().0, by().1)
        .unwrap();
    // A new one.
    let fresh = ItemRecord::new(kind("location"), polywright_core::ItemId("dock".to_owned()));
    staged.stage_record(fresh, None, by().0, by().1).unwrap();
    let settled = unit.service.place_run(RUN, None);
    assert_eq!(settled.notes, Vec::<String>::new());
    assert_eq!(load(&unit, "shot/opening").unwrap().fields["title"], "Ours");
    assert!(load(&unit, "location/dock").is_some());

    // Changed meanwhile where the run didn't: both kept.
    let fed = load(&unit, "shot/opening").unwrap();
    let mut ours = fed.clone();
    ours.parts
        .push(part("frame", "art/shots/a.png", "image/png", b"a"));
    ours.refs.retain(|link| link.name != "location");
    staged
        .stage_record(ours, Some(fed.clone()), by().0, by().1)
        .unwrap();
    let mut theirs = fed.clone();
    theirs.fields.insert("title".to_owned(), json!("Theirs"));
    theirs.version += 1;
    unit.rig.store.inner.save_item(&theirs).unwrap();
    let settled = unit.service.place_run(RUN, None);
    assert!(settled.held.is_empty(), "{:?}", settled.held);
    let now = load(&unit, "shot/opening").unwrap();
    assert_eq!(now.fields["title"], "Theirs");
    assert_eq!(now.parts.len(), 1);
    assert!(now.refs.iter().all(|link| link.name != "location"));

    // Changed the same way by both: one is held per field, slot and link.
    let fed = load(&unit, "shot/opening").unwrap();
    let mut ours = fed.clone();
    ours.fields.insert("title".to_owned(), json!("Mine"));
    ours.parts = vec![part("frame", "art/shots/b.png", "image/png", b"b")];
    ours.refs.push(link("location", "location/dock"));
    staged
        .stage_record(ours, Some(fed.clone()), by().0, by().1)
        .unwrap();
    let mut theirs = fed.clone();
    theirs.fields.insert("title".to_owned(), json!("Yours"));
    theirs.parts = vec![part("frame", "art/shots/c.png", "image/png", b"c")];
    theirs.refs.push(link("location", "location/pier"));
    theirs.version += 1;
    unit.rig.store.inner.save_item(&theirs).unwrap();
    let settled = unit.service.place_run(RUN, None);
    let kinds: Vec<MutationKind> = settled
        .held
        .iter()
        .map(|held| held.proposal.mutation.kind())
        .collect();
    assert_eq!(
        kinds,
        [
            MutationKind::SetField,
            MutationKind::SetAsset,
            MutationKind::AddLink
        ]
    );
    assert_eq!(settled.held[0].fed_version, fed.version);
    assert_eq!(load(&unit, "shot/opening").unwrap(), theirs, "untouched");

    // A new item someone else made meanwhile, and one that breaks its kind.
    let mut late = ItemRecord::new(kind("location"), polywright_core::ItemId("dock".to_owned()));
    late.fields.insert("x".to_owned(), json!(1));
    staged.stage_record(late, None, by().0, by().1).unwrap();
    let mut broken = load(&unit, "shot/opening").unwrap();
    broken.fields.insert("title".to_owned(), json!(5));
    staged
        .stage_record(broken.clone(), Some(broken), by().0, by().1)
        .unwrap();
    let settled = unit.service.place_run(RUN, None);
    assert_eq!(settled.held.len(), 1);
    assert!(matches!(
        settled.held[0].proposal.mutation,
        Mutation::CreateItem { .. }
    ));
    assert_eq!(settled.held[0].fed_version, 0);
    assert_eq!(settled.notes.len(), 1);
    assert!(
        settled.notes[0].starts_with("shot/opening wasn't recorded"),
        "{:?}",
        settled.notes
    );
}

#[test]
fn a_merged_record_that_cant_be_saved_is_a_note() {
    let unit = unit();
    let staged = StagedRun::new(&unit.service.project.root, RUN);
    let fed = load(&unit, "shot/opening").unwrap();
    let mut ours = fed.clone();
    ours.fields.insert("title".to_owned(), json!(5));
    staged
        .stage_record(ours, Some(fed.clone()), agent(), Origin::System)
        .unwrap();
    let mut theirs = fed;
    theirs.refs.clear();
    theirs.version += 1;
    unit.rig.store.inner.save_item(&theirs).unwrap();
    let settled = unit.service.place_run(RUN, None);
    assert_eq!(settled.notes.len(), 1);
    assert!(settled.notes[0].starts_with("shot/opening wasn't recorded"));
}

#[test]
fn the_three_way_merge_keeps_each_sides_own_changes() {
    let mut base = load(&unit(), "shot/opening").unwrap();
    base.parts
        .push(part("frame", "art/shots/a.png", "image/png", b"a"));
    // Ours removes a field theirs left alone; both change nothing else.
    let mut ours = base.clone();
    ours.fields.remove("title");
    let (out, conflicts) = merged(&base, &ours, &base);
    assert!(out.fields.is_empty() && conflicts.is_empty());
    // Both made the same change: nothing to do.
    let (out, conflicts) = merged(&base, &ours, &ours);
    assert_eq!(out, ours);
    assert!(conflicts.is_empty());
    // Ours redrew a slot theirs left alone: ours replaces it.
    let mut redrawn = base.clone();
    redrawn.parts = vec![part("frame", "art/shots/b.png", "image/png", b"b")];
    let (out, conflicts) = merged(&base, &redrawn, &base);
    assert_eq!(out.parts, redrawn.parts);
    assert!(conflicts.is_empty());
}

#[test]
fn staged_changes_that_cant_be_read_or_cleared_are_said() {
    use std::os::unix::fs::PermissionsExt;
    let unit = unit();
    let staged = StagedRun::new(&unit.service.project.root, RUN);
    std::fs::create_dir_all(staged.dir().join("proposals.jsonl")).unwrap();
    let settled = unit.service.place_run(RUN, None);
    assert!(settled.notes[0].starts_with("PolyWright couldn't read what the run staged"));
    std::fs::remove_dir_all(staged.dir()).unwrap();
    // An inbox that can't be written, and a folder that can't be removed.
    propose(
        &unit,
        proposal(title("shot/opening", "x")),
        Placement::Review,
    );
    let inbox = unit
        .service
        .project
        .root
        .join(".polywright/local/inbox.jsonl");
    std::fs::create_dir_all(&inbox).unwrap();
    let parent = staged.dir().parent().unwrap().to_path_buf();
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).unwrap();
    let settled = unit.service.place_run(RUN, None);
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(settled.notes[0].starts_with("PolyWright couldn't add to the inbox"));
    assert!(staged.dir().exists());
}

#[test]
fn every_change_reads_as_a_line_in_the_inbox() {
    let to = |mutation: Mutation| diff(&proposal(mutation));
    let link = |remove: bool| {
        let (from, link, to) = ("a/b".to_owned(), "cast".to_owned(), "c/d".to_owned());
        match remove {
            false => Mutation::AddLink { from, link, to },
            true => Mutation::RemoveLink { from, link, to },
        }
    };
    assert_eq!(to(link(false)), "a/b cast -> c/d");
    assert_eq!(to(link(true)), "a/b cast -/-> c/d");
    let asset = Mutation::SetAsset {
        item: "a/b".to_owned(),
        slot: "frame".to_owned(),
        path: "x.png".to_owned(),
    };
    assert_eq!(to(asset), "a/b frame: x.png");
    assert_eq!(to(title("a/b", "T")), "a/b /title: \"T\"");
    let commit = Mutation::CommitAsset {
        item: "a/b".to_owned(),
        slot: "frame".to_owned(),
    };
    assert_eq!(to(commit), "CommitAsset on a/b");
    let question = duplicate_question(&proposal(create("memo", None, "x")), &[]);
    assert!(question.prompt.contains("a new memo"));
    let question = duplicate_question(&proposal(title("a/b", "x")), &["a/c".to_owned()]);
    assert!(question.prompt.contains("a/b"));
    assert!(!internal(unit().service.model(), "ghost"));
}

#[test]
fn a_task_s_undo_takes_back_what_it_placed_and_what_its_run_wrote_straight_to_the_items() {
    let unit = unit();
    let mut record = task_record("task_9");
    let run = Origin::Run {
        id: "task_9".to_owned(),
    };
    let wrote = Envelope::new(title("shot/opening", "Resolved"), Actor::User, run);
    unit.service.model().apply(wrote).unwrap();
    let placement = Origin::Placement {
        run: "task_9".to_owned(),
    };
    let placed = Envelope::new(title("shot/opening", "Placed"), Actor::User, placement);
    unit.service.model().apply(placed).unwrap();
    // What another run wrote stays.
    let other = Origin::Run {
        id: "task_8".to_owned(),
    };
    let theirs = Envelope::new(title("character/mira", "Theirs"), Actor::User, other);
    unit.service.model().apply(theirs).unwrap();
    unit.service.unplace_task(&mut record);
    assert_eq!(
        load(&unit, "shot/opening").unwrap().fields["title"],
        "The opening"
    );
    assert_eq!(
        load(&unit, "character/mira").unwrap().fields["title"],
        "Theirs"
    );
}

#[test]
fn a_landed_task_places_what_it_staged_and_its_undo_puts_it_back() {
    let unit = unit();
    let mut record = task_record("task_9");
    propose(
        &unit,
        proposal(title("shot/opening", "Placed")).base(1),
        Placement::Direct,
    );
    let name = Mutation::SetField {
        item: "character/mira".to_owned(),
        path: "/name".to_owned(),
        value: json!("Mira"),
    };
    propose(&unit, proposal(name).base(0), Placement::Direct);
    propose(
        &unit,
        proposal(title("shot/opening", "Waiting")),
        Placement::Review,
    );
    unit.service.place_task(&mut record);
    let notes = &record.result.as_ref().unwrap().notes;
    assert!(
        notes[0].contains("character/mira changed while the task ran"),
        "{notes:?}"
    );
    assert_eq!(
        load(&unit, "shot/opening").unwrap().fields["title"],
        "Placed"
    );
    // Undone: back as it was.
    unit.service.unplace_task(&mut record);
    assert_eq!(
        load(&unit, "shot/opening").unwrap().fields["title"],
        "The opening"
    );
    // Undone again, nothing is left to undo.
    unit.service.unplace_task(&mut record);
    assert_eq!(record.result.as_ref().unwrap().notes.len(), 1);
    // Held, but on a field nobody else changed: code settles it.
    let store = unit.service.model();
    let now = load(&unit, "character/mira").unwrap().version;
    store
        .apply(Envelope::new(
            Mutation::SetField {
                item: "character/mira".to_owned(),
                path: "/role".to_owned(),
                value: json!("lead"),
            },
            Actor::User,
            Origin::System,
        ))
        .unwrap();
    let age = Mutation::SetField {
        item: "character/mira".to_owned(),
        path: "/age".to_owned(),
        value: json!(9),
    };
    propose(&unit, proposal(age).base(now), Placement::Direct);
    let before = record.result.as_ref().unwrap().notes.len();
    unit.service.place_task(&mut record);
    assert_eq!(
        record.result.as_ref().unwrap().notes.len(),
        before,
        "settled by code"
    );
    assert_eq!(load(&unit, "character/mira").unwrap().fields["age"], 9);
    // A placement changed again since stays, and says so.
    propose(
        &unit,
        proposal(title("shot/opening", "Again")),
        Placement::Direct,
    );
    unit.service.place_task(&mut record);
    unit.service
        .model()
        .apply(Envelope::new(
            title("shot/opening", "Mine"),
            Actor::User,
            Origin::System,
        ))
        .unwrap();
    unit.service.unplace_task(&mut record);
    let notes = &record.result.as_ref().unwrap().notes;
    assert!(
        notes
            .last()
            .unwrap()
            .starts_with("Some of what it made for its items stayed")
    );
}

/// A task record with the id `id`, by the artist.
fn task_record(id: &str) -> TaskRecord {
    TaskRecord {
        id: polywright_core::TaskId(id.to_owned()),
        conversation: None,
        specialist: "artist".to_owned(),
        title: "Draw".to_owned(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: polywright_core::task::TaskStatus::Succeeded,
        run_id: None,
        result: None,
        disposition: polywright_core::task::TaskDisposition::Landed,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

#[cfg(unix)]
#[test]
fn a_closed_tasks_staged_outputs_go_with_it() {
    use std::os::unix::fs::PermissionsExt;
    let unit = unit();
    let record = task_record(RUN);
    propose(
        &unit,
        proposal(title("shot/opening", "x")),
        Placement::Direct,
    );
    let staged = StagedRun::new(&unit.service.project.root, RUN);
    let parent = staged.dir().parent().unwrap().to_path_buf();
    // One that can't be removed is only logged.
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).unwrap();
    unit.service.close_workspace(&record);
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(staged.dir().exists());
    unit.service.close_workspace(&record);
    assert!(!staged.dir().exists());
}

#[test]
fn items_the_project_cannot_list_are_an_error_not_a_guess() {
    let unit = unit();
    let staged = StagedRun::new(&unit.service.project.root, RUN);
    unit.rig.store.fail.set("load_all_items");
    let said = overlaid(unit.rig.store.as_ref(), &unit.rig.store.inner, &staged).unwrap_err();
    assert!(said.contains("a test failure"), "{said}");
}

#[test]
fn a_link_removed_here_and_changed_there_conflicts_as_the_removal() {
    let base = load(&unit(), "shot/opening").unwrap();
    let mut ours = base.clone();
    ours.refs.clear();
    let mut theirs = base.clone();
    let mut other = base.refs[0].clone();
    other.id = polywright_context::ids::ItemId("zed".to_owned());
    theirs.refs.push(other);
    let (_, conflicts) = merged(&base, &ours, &theirs);
    let kinds: Vec<MutationKind> = conflicts.iter().map(Mutation::kind).collect();
    assert_eq!(kinds, [MutationKind::RemoveLink]);
}

/// The changes still staged for the run.
fn still_staged(unit: &Unit) -> Vec<Staged> {
    StagedRun::new(&unit.service.project.root, RUN)
        .entries()
        .unwrap()
}

#[test]
fn each_change_leaves_the_staged_list_as_it_is_placed_and_a_failed_one_stays() {
    let _t = polywright_testkit::tracing_guard();
    let unit = unit();
    propose(
        &unit,
        proposal(title("shot/opening", "Parked")),
        Placement::Review,
    );
    propose(
        &unit,
        proposal(title("shot/opening", "Direct")).base(1),
        Placement::Direct,
    );
    // The project can't be written: the direct change waits, the parked
    // one is in the inbox and off the list.
    unit.rig.store.fail.set("save_item");
    let settled = unit.service.place_run(RUN, None);
    assert_eq!(settled.inbox, 1);
    assert!(
        settled.notes[0].contains("wasn't placed yet"),
        "{:?}",
        settled.notes
    );
    let left = still_staged(&unit);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].key(), "shot/opening");
    // Placed again, only what waited is placed: nothing twice.
    unit.rig.store.fail.clear("save_item");
    let settled = unit.service.place_run(RUN, None);
    assert_eq!(settled.inbox, 0);
    assert!(settled.applied.contains("shot/opening"));
    assert_eq!(inbox::read(&unit.service.project.root).unwrap().len(), 1);
    assert!(
        !StagedRun::new(&unit.service.project.root, RUN)
            .dir()
            .exists()
    );
    // A record that can't be saved waits the same way.
    let mut record = load(&unit, "shot/opening").unwrap();
    record.fields.insert("title".to_owned(), json!("Whole"));
    let fed = load(&unit, "shot/opening").unwrap();
    StagedRun::new(&unit.service.project.root, RUN)
        .stage_record(
            record,
            Some(fed),
            agent(),
            Origin::Run { id: RUN.to_owned() },
        )
        .unwrap();
    unit.rig.store.fail.set("save_item");
    unit.service.place_run(RUN, None);
    assert_eq!(still_staged(&unit).len(), 1);
    unit.rig.store.fail.clear("save_item");
    unit.service.place_run(RUN, None);
    assert_eq!(
        load(&unit, "shot/opening").unwrap().fields["title"],
        "Whole"
    );
    // A staged list that can't be rewritten is logged; placing goes on.
    use std::os::unix::fs::PermissionsExt;
    propose(
        &unit,
        proposal(title("shot/opening", "x")),
        Placement::Review,
    );
    let dir = StagedRun::new(&unit.service.project.root, RUN)
        .dir()
        .to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let settled = unit.service.place_run(RUN, None);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(settled.inbox, 1);
}

#[test]
fn an_agents_duplicate_choice_for_a_kind_the_user_sees_is_only_the_cards_advice() {
    let unit = unit();
    let conversation = unit.service.open_conversation();
    let _ = unit.events();
    let anyway =
        proposal(create("character", Some("mira"), "x")).on_duplicate(OnDuplicate::CreateAnyway);
    propose(&unit, anyway, Placement::Direct);
    let settled = unit.service.place_run(RUN, Some(&conversation));
    assert_eq!(settled.asked.len(), 1, "{:?}", settled.notes);
    assert_eq!(settled.asked[0].recommended, Some(2), "its advice");
    assert_eq!(
        load(&unit, "character/mira").unwrap().version,
        1,
        "nothing made"
    );
    assert_eq!(hinted(OnDuplicate::Reuse), Some(0));
    assert_eq!(
        hinted(OnDuplicate::Link {
            rel: Relation::VariantOf
        }),
        Some(1)
    );
    assert_eq!(hinted(OnDuplicate::Ask), None);
}

#[test]
fn a_parked_output_is_guarded_by_its_items_version_then() {
    let unit = unit();
    propose(
        &unit,
        proposal(title("shot/opening", "Parked")),
        Placement::Review,
    );
    // One the run pinned keeps the version it was given.
    propose(
        &unit,
        proposal(title("shot/opening", "Pinned")).base(0),
        Placement::Review,
    );
    unit.service.place_run(RUN, None);
    let entries = inbox::read(&unit.service.project.root).unwrap();
    let version = load(&unit, "shot/opening").unwrap().version;
    assert_eq!(entries[0].proposal.base_version, Some(version));
    assert_eq!(entries[1].proposal.base_version, Some(0));
    // A change placed from the run is the run's too.
    let placed = Envelope::new(
        title("shot/opening", "x"),
        Actor::System,
        Origin::Placement {
            run: RUN.to_owned(),
        },
    );
    assert!(from_run(&placed, RUN));
    assert!(!from_run(&placed, "other"));
}

#[test]
fn undoing_a_task_takes_what_still_waits_on_the_user_with_it() {
    let unit = unit();
    let conversation = unit.service.open_conversation();
    let _ = unit.events();
    let mut record = task_record(RUN);
    record.conversation = Some(conversation.clone());
    // One parked, one asked about, one held.
    propose(
        &unit,
        proposal(title("shot/opening", "Parked")),
        Placement::Review,
    );
    propose(
        &unit,
        proposal(create("character", Some("mira"), "x")),
        Placement::Direct,
    );
    let name = Mutation::SetField {
        item: "character/mira".to_owned(),
        path: "/name".to_owned(),
        value: json!("Mira"),
    };
    propose(&unit, proposal(name).base(0), Placement::Direct);
    unit.service.place_task(&mut record);
    let asked: Vec<Question> = unit.events().iter().filter_map(question_of).collect();
    assert_eq!(asked.len(), 1);
    let root = &unit.service.project.root;
    assert_eq!(inbox::read(root).unwrap().len(), 1);
    assert_eq!(unit.service.pending_conflicts().len(), 1);
    // Another run's held change stays.
    let mut other = unit.service.pending_conflicts();
    other[0].id = "held:other".to_owned();
    if let crate::resolve::model::ModelConflict::HeldPlacement(held) = &mut other[0].conflict {
        held.proposal.actor = Actor::User;
        held.proposal.origin = Origin::System;
    }
    let mut both = unit.service.pending_conflicts();
    both.extend(other);
    let path = root.join(".polywright/local/conflicts.json");
    std::fs::write(&path, serde_json::to_string(&both).unwrap()).unwrap();
    unit.service.unplace_task(&mut record);
    assert!(inbox::read(root).unwrap().is_empty());
    assert!(!unit.service.duplicates().asks(&asked[0].id));
    let left: Vec<String> = unit
        .service
        .pending_conflicts()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(left, ["held:other"]);
    // Nothing of its left: undoing again changes nothing.
    unit.service.unplace_task(&mut record);
    assert_eq!(unit.service.pending_conflicts().len(), 1);
    // Answering its card now makes nothing.
    unit.service
        .answer_question(&conversation, &asked[0].id, &Answer::Option(2));
    assert_eq!(load(&unit, "character/mira").unwrap().version, 1);
}

#[test]
fn what_a_run_made_cannot_be_read_when_the_workspaces_store_fails() {
    let unit = unit();
    let staged = StagedRun::new(&unit.service.project.root, RUN);
    let read = overlaid(&unit.rig.store.inner, unit.service.store.as_ref(), &staged);
    assert!(read.is_ok(), "{read:?}");
    unit.rig.store.fail.set("load_all_items");
    let read = overlaid(&unit.rig.store.inner, unit.service.store.as_ref(), &staged);
    assert!(read.is_err(), "{read:?}");
}
