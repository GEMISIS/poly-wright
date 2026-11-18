use std::collections::BTreeMap;

use panel_spec::slice::{Actor, EditLayer, LayerKind};
use polywright_context::log::{LandedEntry, LandingUndoneEntry, MutationEntry};
use serde_json::{Map, json};

use super::*;

fn mutation(seq: u64, mutation: Mutation, origin: Origin, effects: usize) -> Entry {
    Entry::Mutation(Box::new(MutationEntry {
        seq,
        at: Timestamp::now(),
        actor: Actor::User,
        origin,
        effects: vec![mutation.clone(); effects],
        mutation,
        commit: None,
        inverse: Vec::new(),
        keys: vec!["note/a".to_owned()],
        kinds: Vec::new(),
        after_versions: BTreeMap::new(),
    }))
}

fn set(seq: u64, origin: Origin) -> Entry {
    let change = Mutation::SetField {
        item: "note/a".to_owned(),
        path: "/title".to_owned(),
        value: json!("A"),
    };
    mutation(seq, change, origin, 0)
}

#[test]
fn an_undo_undone_puts_back_what_it_undid() {
    let panel = Origin::Panel {
        id: "notes".to_owned(),
    };
    // #5 undone by #9, #9 undone by #10: #5 is back.
    let mut entries = vec![
        set(5, panel.clone()),
        set(9, Origin::Undo { seq: 5 }),
        set(10, Origin::Undo { seq: 9 }),
    ];
    let line = timeline(&entries);
    let state = |line: &[TimelineEntry], seq: u64| {
        line.iter().find(|entry| entry.seq == seq).unwrap().undone
    };
    assert!(!state(&line, 5), "back in effect");
    assert!(line.iter().find(|e| e.seq == 5).unwrap().undoable());
    assert!(state(&line, 9));
    assert!(!state(&line, 10));
    // Undoing #10 takes #9's undo back, so #5 is out again.
    entries.push(set(11, Origin::Undo { seq: 10 }));
    let line = timeline(&entries);
    assert!(state(&line, 5));
    assert!(!state(&line, 9));
    assert!(state(&line, 10));
    assert_eq!(undone(&entries), HashSet::from([5, 10]));
}

#[test]
fn the_timeline_is_newest_first_and_knows_what_was_undone() {
    let panel = Origin::Panel {
        id: "notes".to_owned(),
    };
    let entries = vec![
        set(1, panel.clone()),
        Entry::Landed(LandedEntry {
            seq: 2,
            at: Timestamp::now(),
            actor: Actor::Agent {
                id: "writer".to_owned(),
                run: None,
            },
            task: "task_1".to_owned(),
            lander_record: json!({}),
        }),
        set(3, Origin::Undo { seq: 1 }),
        Entry::LandingUndone(LandingUndoneEntry {
            seq: 4,
            at: Timestamp::now(),
            actor: Actor::User,
            of: 2,
        }),
        set(5, Origin::Watcher),
    ];
    let line = timeline(&entries);
    let seqs: Vec<u64> = line.iter().map(|entry| entry.seq).collect();
    assert_eq!(seqs, [5, 4, 3, 2, 1]);
    let first = &line[4];
    assert_eq!(first.summary, "Set /title of note/a");
    assert_eq!(first.origin, "panel notes");
    assert_eq!(first.actor, "user");
    assert!(first.undone && !first.undoable());
    assert_eq!(first.keys, ["note/a"]);
    let landed = &line[3];
    assert_eq!(
        landed.kind,
        TimelineKind::Landed {
            task: "task_1".to_owned()
        }
    );
    assert_eq!(landed.summary, "Landed the changes of task_1");
    assert_eq!(landed.origin, "task task_1");
    assert_eq!(landed.actor, "writer");
    assert!(landed.undone);
    assert!(landed.keys.is_empty());
    assert_eq!(line[2].origin, "undo of #1");
    assert!(line[2].undoable());
    assert_eq!(line[1].kind, TimelineKind::LandingUndone { of: 2 });
    assert_eq!(line[1].summary, "Undid landing #2");
    assert_eq!(line[1].origin, "undo of #2");
    assert!(!line[1].undoable());
    assert_eq!(line[0].origin, "a file changed");
    assert!(timeline(&[]).is_empty());
}

#[test]
fn every_origin_and_mutation_says_itself() {
    for (origin, said) in [
        (Origin::Run { id: "r".to_owned() }, "run r"),
        (
            Origin::Placement {
                run: "r".to_owned(),
            },
            "placed from run r",
        ),
        (Origin::System, "PolyWright"),
    ] {
        assert_eq!(origin_words(&origin), said);
    }
    let item = || "note/a".to_owned();
    let slot = || "content".to_owned();
    let layer = EditLayer {
        id: "l".to_owned(),
        kind: LayerKind::Strokes,
        payload: json!(null),
        visible: true,
    };
    let cases = [
        (
            Mutation::CreateItem {
                kind: "note".to_owned(),
                id: Some("a".to_owned()),
                fields: Map::new(),
            },
            "Created note/a",
        ),
        (
            Mutation::CreateItem {
                kind: "note".to_owned(),
                id: None,
                fields: Map::new(),
            },
            "Created a note",
        ),
        (
            Mutation::SetAsset {
                item: item(),
                slot: slot(),
                path: "a.png".to_owned(),
            },
            "Set content of note/a to a.png",
        ),
        (
            Mutation::SetPartValue {
                item: item(),
                slot: slot(),
                path: "/tiles/0".to_owned(),
                value: json!("G."),
            },
            "Set /tiles/0 in note/a's content",
        ),
        (
            Mutation::StartPart {
                item: item(),
                slot: slot(),
                value: json!({}),
            },
            "Started note/a's content empty",
        ),
        (
            Mutation::SetField {
                item: "command/check".to_owned(),
                path: "/last_run".to_owned(),
                value: json!({"status": "failed", "exit": 1}),
            },
            "Ran command/check: failed",
        ),
        (
            Mutation::SetField {
                item: "command/check".to_owned(),
                path: "/last_run".to_owned(),
                value: json!({}),
            },
            "Ran command/check",
        ),
        (
            Mutation::SetFileText {
                item: "file/scripts/hop.gd".to_owned(),
                text: "extends Node".to_owned(),
                base_sha256: "ab".to_owned(),
            },
            "Edited scripts/hop.gd",
        ),
        (
            Mutation::AddLink {
                from: item(),
                link: "tiles".to_owned(),
                to: "tile/b".to_owned(),
            },
            "Linked note/a to tile/b as tiles",
        ),
        (
            Mutation::RemoveLink {
                from: item(),
                link: "tiles".to_owned(),
                to: "tile/b".to_owned(),
            },
            "Unlinked tile/b from note/a's tiles",
        ),
        (Mutation::DeleteItem { item: item() }, "Deleted note/a"),
        (
            Mutation::Annotate {
                item: item(),
                note: "n".to_owned(),
                region: None,
            },
            "Noted on note/a",
        ),
        (
            Mutation::RegisterType {
                kind: "note".to_owned(),
                definition: json!({}),
            },
            "Registered the kind note",
        ),
        (
            Mutation::MergeItems {
                survivor: item(),
                duplicate: "note/b".to_owned(),
            },
            "Merged note/b into note/a",
        ),
        (
            Mutation::MarkDuplicate {
                item: "note/b".to_owned(),
                of: item(),
            },
            "Marked note/b a duplicate of note/a",
        ),
        (
            Mutation::AddEditLayer {
                item: item(),
                slot: slot(),
                layer,
            },
            "Added a layer to note/a's content",
        ),
        (
            Mutation::UpdateLayer {
                item: item(),
                slot: slot(),
                layer: "l".to_owned(),
                payload: json!(null),
            },
            "Changed a layer of note/a's content",
        ),
        (
            Mutation::RemoveLayer {
                item: item(),
                slot: slot(),
                layer: "l".to_owned(),
            },
            "Removed a layer of note/a's content",
        ),
        (
            Mutation::SetLayerVisibility {
                item: item(),
                slot: slot(),
                layer: "l".to_owned(),
                visible: false,
            },
            "Showed or hid a layer of note/a's content",
        ),
        (
            Mutation::CommitAsset {
                item: item(),
                slot: slot(),
            },
            "Saved note/a's content to its file",
        ),
        (
            Mutation::DiscardWorkingCopy {
                item: item(),
                slot: slot(),
            },
            "Discarded the edits to note/a's content",
        ),
        (
            Mutation::ExternalEdit {
                item: item(),
                path: "a.png".to_owned(),
                sha256: "ab".to_owned(),
            },
            "a.png of note/a changed outside PolyWright",
        ),
        (
            Mutation::RebaseWorkingCopy {
                item: item(),
                slot: slot(),
            },
            "Moved the edits to note/a's content onto its new file",
        ),
        (
            Mutation::ForkWorkingCopy {
                item: item(),
                slot: slot(),
                id: None,
            },
            "Kept the edits to note/a's content as a variant",
        ),
        (
            Mutation::Rebind {
                item: "character/beetle".to_owned(),
                field: "speed".to_owned(),
                name: "MOVE_SPEED".to_owned(),
                path: Some("scripts/tuning.gd".to_owned()),
            },
            "speed of character/beetle now follows MOVE_SPEED in scripts/tuning.gd",
        ),
        (
            Mutation::Rebind {
                item: "character/beetle".to_owned(),
                field: "speed".to_owned(),
                name: "MOVE_SPEED".to_owned(),
                path: None,
            },
            "speed of character/beetle no longer follows MOVE_SPEED",
        ),
        (
            Mutation::CopyItem {
                from: item(),
                onto: None,
                kind: None,
                id: None,
                fields: None,
                parts: None,
                links: None,
                map: Default::default(),
                set: Default::default(),
            },
            "Copied note/a",
        ),
        (
            Mutation::CopyItem {
                from: item(),
                onto: Some("note/b".to_owned()),
                kind: None,
                id: None,
                fields: None,
                parts: None,
                links: None,
                map: Default::default(),
                set: Default::default(),
            },
            "Copied note/a onto note/b",
        ),
    ];
    for (mutation, said) in cases {
        assert_eq!(summary(&mutation, 1), said);
    }
    let whole = mutation(1, Mutation::DeleteItem { item: item() }, Origin::System, 3);
    assert_eq!(timeline(&[whole])[0].summary, "Deleted note/a (3 changes)");
}
