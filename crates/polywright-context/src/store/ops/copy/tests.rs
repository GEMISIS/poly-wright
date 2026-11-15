//! Copying an item, through the store.

use panel_spec::error::ErrorCode;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, CopyMap, EditLayer, LayerKind, Mutation, Origin};
use serde_json::{Value, json};

use crate::backend::FsItems;
use crate::bound::VALUES_SLOT;
use crate::fixture_tests::{Project, agent, character, create, env, fields, project};
use crate::item::{ItemKey, ItemRecord, ItemRef, PartRef};
use crate::kind::KindId;
use crate::store::{Applied, Copied, CopyPart, Envelope, Refusal, RunScope};
use crate::testing::Seed;
use crate::working::tests::png;

const MIRA: &str = "character/mira";
const TOMAS: &str = "character/tomas";
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// A copy, as a test writes it.
#[derive(Default, Clone)]
struct Copy {
    from: &'static str,
    onto: Option<&'static str>,
    kind: Option<&'static str>,
    id: Option<&'static str>,
    fields: Option<Vec<&'static str>>,
    parts: Option<Vec<&'static str>>,
    links: Option<Vec<&'static str>>,
    map: CopyMap,
    set: Value,
}

impl Copy {
    fn of(from: &'static str) -> Self {
        Self {
            from,
            ..Self::default()
        }
    }

    fn onto(from: &'static str, onto: &'static str) -> Self {
        Self {
            onto: Some(onto),
            ..Self::of(from)
        }
    }

    fn mutation(self) -> Mutation {
        let list = |names: Option<Vec<&str>>| {
            names.map(|names| names.into_iter().map(str::to_owned).collect())
        };
        Mutation::CopyItem {
            from: self.from.to_owned(),
            onto: self.onto.map(str::to_owned),
            kind: self.kind.map(str::to_owned),
            id: self.id.map(str::to_owned),
            fields: list(self.fields),
            parts: list(self.parts),
            links: list(self.links),
            map: self.map,
            set: fields(self.set),
        }
    }

    fn apply(self, p: &Project) -> Result<Applied, Refusal> {
        p.store.apply(env(self.mutation()))
    }

    /// What it carried and left out.
    fn done(self, p: &Project) -> Copied {
        *self.apply(p).unwrap().copied.unwrap()
    }

    /// The code it is refused with.
    fn refused(self, p: &Project) -> ErrorCode {
        self.apply(p).unwrap_err().code()
    }
}

/// `pairs` as a map of names.
fn names(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
        .collect()
}

/// The record of `key`, which must be there.
fn item(p: &Project, key: &str) -> ItemRecord {
    let key = ItemKey::parse(key).unwrap();
    p.store.backend().load_item(&key).unwrap().unwrap()
}

/// Whether `key` has a record.
fn exists(p: &Project, key: &str) -> bool {
    let key = ItemKey::parse(key).unwrap();
    p.store.backend().load_item(&key).unwrap().is_some()
}

/// The bytes of the project file `path`, when it is there.
fn file(p: &Project, path: &str) -> Option<Vec<u8>> {
    std::fs::read(p.root().join(path)).ok()
}

/// Why `copied` left `name` out.
fn why<'a>(copied: &'a Copied, name: &str) -> &'a str {
    let skip = copied.skipped.iter().find(|skip| skip.name == name);
    &skip
        .unwrap_or_else(|| panic!("{name} was not skipped: {copied:?}"))
        .why
}

/// Point `item`'s `slot` at `path`, holding `bytes`.
fn asset(p: &Project, item: &str, slot: &str, path: &str, bytes: &[u8]) {
    p.file(path, bytes);
    p.store
        .apply(env(Mutation::SetAsset {
            item: item.into(),
            slot: slot.into(),
            path: path.into(),
        }))
        .unwrap();
}

/// Link `from` to `to` through `link`.
fn link(p: &Project, from: &str, link: &str, to: &str) {
    p.store
        .apply(env(Mutation::AddLink {
            from: from.into(),
            link: link.into(),
            to: to.into(),
        }))
        .unwrap();
}

/// Save `record` whole, as PolyWright itself.
fn save(p: &Project, record: ItemRecord) {
    p.store
        .apply_record(record, Actor::User, Origin::System, None)
        .unwrap();
}

/// A part of `slot` at `path`, holding `bytes`, its file written.
fn part(p: &Project, slot: &str, path: &str, bytes: &[u8]) -> PartRef {
    p.file(path, bytes);
    let registry = leviath_core::mime::MimeRegistry::builtin();
    PartRef::detect(
        slot,
        ProjectPath::new(path).unwrap(),
        bytes.to_vec(),
        &registry,
    )
}

/// Add the kind `yaml` describes to the project.
fn kind(p: &Project, yaml: &str) {
    let def: crate::kind::KindDef = panel_spec::yaml::from_yaml(yaml).unwrap();
    let items = FsItems::new(p.root());
    items.save_kind(&def).unwrap();
    let kinds = crate::backend::ItemStore::load_kinds(&items).unwrap();
    let (_, problems) = crate::kind::KindCatalog::with_project(kinds);
    assert_eq!(problems, [], "{yaml}");
}

/// Mira the lead, with a sheet, a friend and a rival in Tomas.
fn cast(p: &Project) {
    create(
        &p.store,
        "character",
        "mira",
        json!({"name": "Mira", "role": "lead", "age": 30}),
    )
    .unwrap();
    character(&p.store, "tomas", "Tomas");
    asset(p, MIRA, "sheet", "art/mira.png", &png(4, 4, WHITE));
    link(p, MIRA, "friends", TOMAS);
    link(p, MIRA, "rival", TOMAS);
}

#[test]
fn a_copy_is_a_new_item_with_its_own_name_files_and_links() {
    let p = project();
    cast(&p);
    let source = item(&p, MIRA);
    let applied = Copy::of(MIRA).apply(&p).unwrap();
    assert_eq!(applied.created.as_deref(), Some("character/mira-copy"));
    let copied = applied.copied.clone().unwrap();
    assert_eq!(copied.from, MIRA);
    assert_eq!(copied.to, "character/mira-copy");
    assert_eq!(copied.fields, ["age", "name", "role"]);
    assert_eq!(copied.parts, ["sheet"]);
    assert_eq!(copied.links, ["friends", "rival"]);
    assert_eq!(copied.skipped, []);
    assert!(copied.skipped_lines().is_empty());
    assert_eq!(
        copied.said(),
        "Copied character/mira to character/mira-copy: its fields age, name, role; its parts \
         sheet; its links friends, rival."
    );
    assert_eq!(
        [
            CopyPart::Field.word(),
            CopyPart::Part.word(),
            CopyPart::Link.word()
        ],
        ["field", "part", "link"]
    );
    let copy = item(&p, "character/mira-copy");
    assert_eq!(copy.fields["name"], "Mira copy");
    assert_eq!(copy.fields["role"], "lead");
    // Its file is its own, with the same picture.
    assert_eq!(copy.parts.len(), 1);
    assert_eq!(copy.parts[0].path.as_str(), "character/mira-copy-sheet.png");
    assert_eq!(copy.parts[0].blob.sha256, source.parts[0].blob.sha256);
    assert_eq!(
        file(&p, "character/mira-copy-sheet.png"),
        file(&p, "art/mira.png")
    );
    // It links what Mira links, and nothing to Mira: it records her.
    let linked: Vec<String> = copy.refs.iter().map(|r| r.name.clone()).collect();
    assert_eq!(linked, ["friends", "rival"]);
    let provenance = copy.provenance.clone().unwrap();
    assert_eq!(provenance.from, [ItemKey::parse(MIRA).unwrap()]);
    assert_eq!(provenance.created_by, Some(Actor::User));
    assert_eq!(copy.version, 1);
    // Mira is as she was.
    assert_eq!(item(&p, MIRA), source);
    // The next one is numbered, and so is its name.
    let again = Copy::of(MIRA).apply(&p).unwrap();
    assert_eq!(again.created.as_deref(), Some("character/mira-copy-2"));
    assert_eq!(
        item(&p, "character/mira-copy-2").fields["name"],
        "Mira copy 2"
    );
    // One undo takes the item and its file away.
    p.store
        .undo(applied.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert!(!exists(&p, "character/mira-copy"));
    assert_eq!(file(&p, "character/mira-copy-sheet.png"), None);
    assert!(file(&p, "art/mira.png").is_some());
}

#[test]
fn a_new_copys_id_is_one_no_item_has_and_no_file_is_in_the_way_of() {
    let p = project();
    cast(&p);
    // A copy deleted leaves its file, so the next takes another id.
    Copy::of(MIRA).apply(&p).unwrap();
    p.store
        .apply(env(Mutation::DeleteItem {
            item: "character/mira-copy".into(),
        }))
        .unwrap();
    let applied = Copy::of(MIRA).apply(&p).unwrap();
    assert_eq!(applied.created.as_deref(), Some("character/mira-copy-2"));
    // Asked for by id, it is made there, without the part a file is in
    // the way of.
    let named = Copy {
        id: Some("mira-copy"),
        ..Copy::of(MIRA)
    };
    let copied = named.clone().done(&p);
    assert_eq!(copied.parts, [] as [&str; 0]);
    assert!(why(&copied, "sheet").starts_with("a file is already at"));
    assert_eq!(
        copied.skipped_lines(),
        ["its part sheet: a file is already at character/mira-copy-sheet.png"]
    );
    assert!(item(&p, "character/mira-copy").parts.is_empty());
    // An id an item has, and one that names no item, are the asker's
    // mistake.
    assert_eq!(named.refused(&p), ErrorCode::SchemaViolation);
    let bad = Copy {
        id: Some("no/such"),
        ..Copy::of(MIRA)
    };
    assert_eq!(bad.refused(&p), ErrorCode::SchemaViolation);
}

#[test]
fn naming_what_to_carry_carries_only_that() {
    let p = project();
    cast(&p);
    let only = Copy {
        fields: Some(vec!["role", "mood"]),
        id: Some("a"),
        ..Copy::of(MIRA)
    };
    let copied = only.done(&p);
    assert_eq!(copied.fields, ["role"]);
    assert_eq!(why(&copied, "mood"), "character/mira has no field \"mood\"");
    let a = item(&p, "character/a");
    assert_eq!(a.fields, fields(json!({"role": "lead"})));
    assert!(a.parts.is_empty() && a.refs.is_empty());
    // `*` names all of a sort.
    let files = Copy {
        parts: Some(vec!["*", "portrait"]),
        links: Some(vec!["rival", "enemy"]),
        id: Some("b"),
        ..Copy::of(MIRA)
    };
    let copied = files.done(&p);
    assert_eq!(copied.fields, [] as [&str; 0]);
    assert_eq!(copied.parts, ["sheet"]);
    assert_eq!(copied.links, ["rival"]);
    assert_eq!(
        why(&copied, "portrait"),
        "character/mira has no part \"portrait\""
    );
    assert_eq!(
        why(&copied, "enemy"),
        "character/mira has no link \"enemy\""
    );
    assert_eq!(copied.skipped[0].what, CopyPart::Part);
    assert_eq!(copied.skipped[1].what, CopyPart::Link);
    assert_eq!(item(&p, "character/b").refs.len(), 1);
}

#[test]
fn values_set_on_top_are_the_copys() {
    let p = project();
    cast(&p);
    let set = Copy {
        set: json!({"name": "Mirabel", "town": "Oslo"}),
        ..Copy::of(MIRA)
    };
    let copied = set.done(&p);
    assert_eq!(copied.fields, ["age", "name", "role", "town"]);
    let copy = item(&p, "character/mira-copy");
    assert_eq!(copy.fields["name"], "Mirabel");
    assert_eq!(copy.fields["town"], "Oslo");
    // One the kind doesn't take is the asker's mistake.
    let wrong = Copy {
        set: json!({"age": "old"}),
        ..Copy::of(MIRA)
    };
    assert_eq!(wrong.refused(&p), ErrorCode::SchemaViolation);
    assert!(!exists(&p, "character/mira-copy-2"));
}

#[test]
fn a_copy_onto_an_item_replaces_what_it_carries_and_keeps_its_name() {
    let p = project();
    cast(&p);
    create(
        &p.store,
        "character",
        "ana",
        json!({"name": "Ana", "town": "Rome"}),
    )
    .unwrap();
    asset(
        &p,
        "character/ana",
        "sheet",
        "art/ana.png",
        &png(2, 2, BLUE),
    );
    link(&p, "character/ana", "friends", "character/ana");
    let before = item(&p, "character/ana");
    let applied = Copy::onto(MIRA, "character/ana").apply(&p).unwrap();
    assert_eq!(applied.created, None);
    let copied = applied.copied.clone().unwrap();
    assert_eq!(copied.to, "character/ana");
    assert_eq!(copied.fields, ["age", "role"]);
    assert_eq!(copied.parts, ["sheet"]);
    assert!(why(&copied, "name").contains("keeps what it is called"));
    let ana = item(&p, "character/ana");
    assert_eq!(ana.version, before.version + 1);
    assert_eq!(ana.fields["name"], "Ana");
    assert_eq!(ana.fields["town"], "Rome", "what Mira lacks stays");
    assert_eq!(ana.fields["role"], "lead");
    // Her sheet is Mira's picture now, in a file of her own; the one it
    // replaced, which nothing else holds, is gone.
    assert_eq!(ana.parts[0].path.as_str(), "character/ana-sheet.png");
    assert_eq!(
        file(&p, "character/ana-sheet.png"),
        file(&p, "art/mira.png")
    );
    assert_eq!(file(&p, "art/ana.png"), None);
    // Her friends are Mira's.
    let friends: Vec<String> = ana
        .refs
        .iter()
        .filter(|r| r.name == "friends")
        .map(|r| r.id.0.clone())
        .collect();
    assert_eq!(friends, ["tomas"]);
    assert!(
        ana.provenance
            .as_ref()
            .unwrap()
            .from
            .contains(&ItemKey::parse(MIRA).unwrap())
    );
    // Again, her own file is written over, and Mira is recorded once.
    Copy::onto(MIRA, "character/ana").apply(&p).unwrap();
    let again = item(&p, "character/ana");
    assert_eq!(again.parts.len(), 1);
    assert_eq!(again.provenance.unwrap().from.len(), 1);
    // Named, her name is copied too.
    let named = Copy {
        fields: Some(vec!["name"]),
        ..Copy::onto(MIRA, "character/ana")
    };
    assert_eq!(named.done(&p).fields, ["name"]);
    assert_eq!(item(&p, "character/ana").fields["name"], "Mira");
    // Undoing the first puts her file and record back.
    p.store
        .undo(applied.seq.unwrap(), Actor::User, true)
        .unwrap();
    assert_eq!(file(&p, "art/ana.png"), Some(png(2, 2, BLUE)));
}

#[test]
fn a_file_another_item_holds_is_kept_when_it_is_replaced() {
    let p = project();
    cast(&p);
    character(&p.store, "ana", "Ana");
    character(&p.store, "bo", "Bo");
    asset(
        &p,
        "character/ana",
        "sheet",
        "art/shared.png",
        &png(2, 2, BLUE),
    );
    asset(
        &p,
        "character/bo",
        "sheet",
        "art/shared.png",
        &png(2, 2, BLUE),
    );
    Copy::onto(MIRA, "character/ana").apply(&p).unwrap();
    assert_eq!(file(&p, "art/shared.png"), Some(png(2, 2, BLUE)));
    assert_eq!(
        item(&p, "character/bo").parts[0].path.as_str(),
        "art/shared.png"
    );
}

#[test]
fn a_copy_onto_an_item_is_refused_for_what_the_asker_got_wrong() {
    let p = project();
    cast(&p);
    assert_eq!(
        Copy::onto(MIRA, MIRA).refused(&p),
        ErrorCode::SchemaViolation
    );
    let kind = Copy {
        kind: Some("shot"),
        ..Copy::onto(MIRA, TOMAS)
    };
    assert_eq!(kind.refused(&p), ErrorCode::SchemaViolation);
    let id = Copy {
        id: Some("x"),
        ..Copy::onto(MIRA, TOMAS)
    };
    assert_eq!(id.refused(&p), ErrorCode::SchemaViolation);
    assert_eq!(
        Copy::onto(MIRA, "character/zed").refused(&p),
        ErrorCode::BindingUnresolvable
    );
    assert_eq!(
        Copy::of("character/zed").refused(&p),
        ErrorCode::BindingUnresolvable
    );
    // A kind there is none of, and a project file, are no targets.
    let unknown = Copy {
        kind: Some("ghost"),
        ..Copy::of(MIRA)
    };
    assert_eq!(unknown.refused(&p), ErrorCode::SchemaViolation);
    let as_file = Copy {
        kind: Some("file"),
        ..Copy::of(MIRA)
    };
    assert_eq!(as_file.refused(&p), ErrorCode::SchemaViolation);
    // A locked kind takes no new item, and a derived item no copy.
    create(&p.store, "digest", "d", json!({"text": "t"})).unwrap();
    let sealed = Copy {
        kind: Some("sealed"),
        ..Copy::of(MIRA)
    };
    assert_eq!(sealed.refused(&p), ErrorCode::MutationNotPermitted);
    assert_eq!(
        Copy::onto(MIRA, "digest/d").refused(&p),
        ErrorCode::MutationNotPermitted
    );
}

#[test]
fn a_copy_that_carries_nothing_onto_an_item_writes_nothing() {
    let p = project();
    cast(&p);
    let nothing = Copy {
        fields: Some(vec!["mood"]),
        ..Copy::onto(MIRA, TOMAS)
    };
    let before = item(&p, TOMAS);
    let applied = nothing.apply(&p).unwrap();
    assert_eq!(applied.seq, None);
    assert_eq!(
        applied.copied.unwrap().said(),
        "Copied nothing from character/mira to character/tomas.\nLeft out its field mood: \
         character/mira has no field \"mood\"."
    );
    assert_eq!(item(&p, TOMAS), before);
}

#[test]
fn a_copy_into_another_kind_carries_what_that_kind_takes() {
    let p = project();
    cast(&p);
    link(&p, MIRA, "related_to", TOMAS);
    // Unmapped, a shot takes nothing of a character but the relation.
    let plain = Copy {
        kind: Some("shot"),
        id: Some("plain"),
        ..Copy::of(MIRA)
    };
    let copied = plain.done(&p);
    assert_eq!(copied.fields, [] as [&str; 0]);
    assert_eq!(copied.parts, [] as [&str; 0]);
    assert_eq!(copied.links, ["related_to"]);
    assert_eq!(why(&copied, "role"), "a shot has no field \"role\"");
    assert_eq!(why(&copied, "sheet"), "a shot has no part \"sheet\"");
    assert_eq!(why(&copied, "friends"), "a shot has no link \"friends\"");
    // Mapped, each goes where the shot keeps it. Its name is free among
    // the shots, so it keeps it.
    let mapped = Copy {
        kind: Some("shot"),
        map: CopyMap {
            fields: names(&[("name", "title")]),
            parts: names(&[("sheet", "frame")]),
            links: names(&[("friends", "cast")]),
        },
        ..Copy::of(MIRA)
    };
    let applied = mapped.apply(&p).unwrap();
    assert_eq!(applied.created.as_deref(), Some("shot/mira-copy"));
    let copied = applied.copied.unwrap();
    assert_eq!(copied.fields, ["title"]);
    assert_eq!(copied.parts, ["frame"]);
    assert_eq!(copied.links, ["cast", "related_to"]);
    let shot = item(&p, "shot/mira-copy");
    assert_eq!(shot.fields, fields(json!({"title": "Mira"})));
    assert_eq!(shot.parts[0].slot, "frame");
    assert_eq!(shot.parts[0].path.as_str(), "shot/mira-copy-frame.png");
    assert_eq!(shot.refs[0].name, "cast");
}

#[test]
fn a_value_or_a_link_the_target_does_not_take_is_left_out() {
    let p = project();
    cast(&p);
    character(&p.store, "ana", "Ana");
    link(&p, MIRA, "friends", "character/ana");
    create(&p.store, "shot", "s1", json!({"title": "One"})).unwrap();
    link(&p, MIRA, "related_to", "shot/s1");
    let copy = Copy {
        id: Some("c"),
        map: CopyMap {
            // Text is no age; two friends are one rival too many; a shot
            // is no character.
            fields: names(&[("role", "age")]),
            links: names(&[("friends", "rival"), ("related_to", "friends")]),
            ..CopyMap::default()
        },
        fields: Some(vec!["role"]),
        links: Some(vec!["friends", "related_to"]),
        ..Copy::of(MIRA)
    };
    let copied = copy.done(&p);
    assert_eq!(copied.fields, [] as [&str; 0]);
    assert!(
        why(&copied, "role").starts_with("a character's age "),
        "{copied:?}"
    );
    assert_eq!(copied.links, ["rival"]);
    assert_eq!(
        why(&copied, "friends"),
        "a character's rival takes one item, so character/ana is left out"
    );
    assert_eq!(
        why(&copied, "related_to"),
        "a character's friends links to a character, not a shot"
    );
    assert_eq!(item(&p, "character/c").refs[0].id.0, "tomas");
    // A link to an item that is gone is left out.
    p.store
        .apply(env(Mutation::DeleteItem {
            item: "character/ana".into(),
        }))
        .unwrap();
    let gone = Copy {
        links: Some(vec!["friends"]),
        id: Some("d"),
        ..Copy::of(MIRA)
    };
    let copied = gone.done(&p);
    assert_eq!(why(&copied, "friends"), "character/ana is not there");
    assert_eq!(item(&p, "character/d").refs.len(), 1);
}

#[test]
fn a_part_the_target_can_not_hold_is_left_out() {
    let p = project();
    cast(&p);
    asset(&p, MIRA, "extras", "notes/a.json", b"{}");
    let mut mira = item(&p, MIRA);
    mira.parts.push(part(&p, "extras", "notes/b.txt", b"hello"));
    save(&p, mira);
    create(&p.store, "shot", "s1", json!({"title": "One"})).unwrap();
    // Notes are no picture, and two files are one too many for a slot
    // that takes one.
    kind(
        &p,
        "id: card\nname: Card\nparts:\n  - { name: back, accepts: [\"*/*\"] }\n",
    );
    let copy = Copy {
        kind: Some("card"),
        parts: Some(vec!["*"]),
        map: CopyMap {
            parts: names(&[("extras", "back"), ("sheet", "values")]),
            ..CopyMap::default()
        },
        ..Copy::of(MIRA)
    };
    let copied = copy.done(&p);
    assert_eq!(
        why(&copied, "extras"),
        "it holds 2 files, and a card's back takes one"
    );
    assert!(why(&copied, "sheet").contains("values file is its own"));
    let wrong = Copy {
        parts: Some(vec!["extras"]),
        map: CopyMap {
            parts: names(&[("extras", "frame")]),
            ..CopyMap::default()
        },
        ..Copy::onto(MIRA, "shot/s1")
    };
    let copied = wrong.done(&p);
    assert_eq!(
        why(&copied, "extras"),
        "notes/a.json is application/json, which a shot's frame does not take"
    );
    // Both go into a slot that holds many, each numbered.
    let both = Copy {
        parts: Some(vec!["extras"]),
        id: Some("twin"),
        ..Copy::of(MIRA)
    };
    assert_eq!(both.done(&p).parts, ["extras"]);
    let paths: Vec<String> = item(&p, "character/twin")
        .parts
        .iter()
        .map(|part| part.path.to_string())
        .collect();
    assert_eq!(
        paths,
        ["character/twin-extras.json", "character/twin-extras-2.txt"]
    );
    // A file that is gone can't be copied.
    std::fs::remove_file(p.root().join("art/mira.png")).unwrap();
    let lost = Copy {
        parts: Some(vec!["sheet"]),
        ..Copy::of(MIRA)
    };
    assert_eq!(why(&lost.done(&p), "sheet"), "art/mira.png is not there");
}

#[test]
fn a_part_with_edits_not_saved_is_not_copied_over() {
    let p = project();
    crate::fixture_tests::drawn(&p);
    character(&p.store, "tomas", "Tomas");
    asset(&p, TOMAS, "sheet", "art/tomas.png", &png(4, 4, BLUE));
    let copied = Copy::onto(TOMAS, MIRA).done(&p);
    assert!(why(&copied, "sheet").contains("has edits not saved yet"));
    assert_eq!(item(&p, MIRA).parts[0].path.as_str(), "art/mira.png");
    // A layer added after is still there to save.
    p.store
        .apply(env(Mutation::AddEditLayer {
            item: MIRA.into(),
            slot: "sheet".into(),
            layer: EditLayer {
                id: "s2".into(),
                kind: LayerKind::Strokes,
                payload: json!({"ops": []}),
                visible: true,
            },
        }))
        .unwrap();
}

/// Tomas in Oslo, aged 40, his town and age in a values file, his age a
/// constant in code too.
fn valued(p: &Project) {
    create(
        &p.store,
        "character",
        "tomas",
        json!({"name": "Tomas", "town": "Oslo", "age": 40}),
    )
    .unwrap();
    let mut tomas = item(p, TOMAS);
    let values = b"{\n  \"age\": 40,\n  \"town\": \"Oslo\",\n  \"score\": 1\n}\n";
    tomas
        .parts
        .push(part(p, VALUES_SLOT, "data/character/tomas.json", values));
    p.file("c.gd", b"const AGE = 40\n");
    tomas.constants.push(crate::bound::ConstantBinding {
        field: "age".into(),
        path: ProjectPath::new("c.gd").unwrap(),
        name: "AGE".into(),
    });
    save(p, tomas);
}

#[test]
fn a_new_copy_gets_a_values_file_of_its_own_and_no_constants() {
    let p = project();
    valued(&p);
    let set = Copy {
        set: json!({"town": "Rome"}),
        ..Copy::of(TOMAS)
    };
    let copied = set.done(&p);
    assert_eq!(copied.skipped, []);
    let copy = item(&p, "character/tomas-copy");
    assert!(
        copy.constants.is_empty(),
        "two items never drive one constant"
    );
    assert_eq!(copy.parts.len(), 1);
    assert_eq!(copy.parts[0].slot, VALUES_SLOT);
    assert_eq!(
        copy.parts[0].path.as_str(),
        "data/character/tomas-copy.json"
    );
    // It keeps the members Tomas's keeps that the copy has, at its values.
    let text = file(&p, "data/character/tomas-copy.json").unwrap();
    let values: Value = serde_json::from_slice(&text).unwrap();
    assert_eq!(values, json!({"age": 40, "town": "Rome"}));
    // Tomas's file and constant are as they were.
    assert_eq!(file(&p, "c.gd").unwrap(), b"const AGE = 40\n");
    assert!(
        String::from_utf8(file(&p, "data/character/tomas.json").unwrap())
            .unwrap()
            .contains("Oslo")
    );
    // A file where the next one's goes moves it on to another id; asked
    // for by id, it is made without one.
    p.file("data/character/tomas-copy-2.json", b"{}");
    let next = Copy::of(TOMAS).apply(&p).unwrap();
    assert_eq!(next.created.as_deref(), Some("character/tomas-copy-3"));
    let named = Copy {
        id: Some("tomas-copy-2"),
        ..Copy::of(TOMAS)
    };
    let copied = named.done(&p);
    assert!(why(&copied, VALUES_SLOT).starts_with("a file is already at"));
    assert!(item(&p, "character/tomas-copy-2").parts.is_empty());
    // One that can't be read as values is left out.
    p.file("data/character/tomas.json", b"[1, 2]");
    let copied = Copy::of(TOMAS).done(&p);
    assert!(why(&copied, VALUES_SLOT).ends_with("can't be read as a values file"));
}

#[test]
fn a_copy_onto_an_item_with_bound_values_rewrites_its_files() {
    let p = project();
    valued(&p);
    create(
        &p.store,
        "character",
        "mira",
        json!({"name": "Mira", "town": "Bergen", "age": 30}),
    )
    .unwrap();
    let copied = Copy::onto(MIRA, TOMAS).done(&p);
    assert_eq!(copied.fields, ["age", "town"]);
    let tomas = item(&p, TOMAS);
    assert_eq!(tomas.fields["town"], "Bergen");
    assert_eq!(tomas.constants.len(), 1, "its own bindings stay");
    assert_eq!(file(&p, "c.gd").unwrap(), b"const AGE = 30\n");
    let text = String::from_utf8(file(&p, "data/character/tomas.json").unwrap()).unwrap();
    assert!(text.contains("Bergen") && text.contains("30"), "{text}");
    // Mira gets no values file from Tomas: an item's is its own.
    let back = Copy {
        parts: Some(vec!["values"]),
        ..Copy::onto(TOMAS, MIRA)
    };
    let copied = back.done(&p);
    assert_eq!(
        why(&copied, "values"),
        "character/tomas has no part \"values\""
    );
    assert!(item(&p, MIRA).parts.is_empty());
}

/// A scope that may create `kinds` and change `items`.
fn scope(kinds: &[&str], items: &[&str]) -> RunScope {
    RunScope {
        create_kinds: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
        mutate_items: items.iter().map(|item| (*item).to_owned()).collect(),
        ..RunScope::default()
    }
}

/// `copy` by an agent's run, held to `scope`.
fn run(copy: Copy, scope: RunScope) -> Envelope {
    Envelope::new(copy.mutation(), agent("r1"), Origin::System).scope(scope)
}

#[test]
fn a_run_copies_only_into_what_its_scope_reaches() {
    let p = project();
    cast(&p);
    let refused = |envelope: Envelope| p.store.apply(envelope).unwrap_err().code();
    // The item copied only has to be read.
    let made = p
        .store
        .apply(run(Copy::of(MIRA), scope(&["character"], &[])))
        .unwrap();
    assert_eq!(made.created.as_deref(), Some("character/mira-copy"));
    assert_eq!(
        refused(run(Copy::of(MIRA), scope(&["shot"], &[]))),
        ErrorCode::OutOfScope
    );
    assert_eq!(
        refused(run(Copy::onto(MIRA, TOMAS), scope(&["character"], &[]))),
        ErrorCode::OutOfScope
    );
    p.store
        .apply(run(Copy::onto(MIRA, TOMAS), scope(&[], &[TOMAS])))
        .unwrap();
    // A field the kind does not name is refused of an agent.
    let unknown = Copy {
        set: json!({"mood": "glad"}),
        ..Copy::of(MIRA)
    };
    assert_eq!(
        refused(run(unknown, scope(&["character"], &[]))),
        ErrorCode::SchemaViolation
    );
}

/// Two kinds whose items have an animated sprite, a portrait held to a
/// contract, and a map read through a link to a tile set.
const ANIMATED: [&str; 3] = [
    r#"
id: tileset
name: Tile set
fields: { type: object, properties: { name: { type: string } } }
parts:
  - { name: sheet, accepts: ["image/*"], contract: tile_sheet@1, spec: { tile_size: 16 } }
"#,
    r#"
id: monster
name: Monster
fields:
  type: object
  properties:
    name: { type: string }
    hp: { type: integer }
    rank_number: { type: integer, maximum: 3 }
    tags: { type: array, items: { type: string } }
layout: { folder: art/monsters }
parts:
  - name: sprite
    accepts: ["image/*", "application/json"]
    contract: sprite_animation@1
    spec: { frame_size: "2x2", fps: 8, states: [{ name: idle, frames: 2 }] }
  - name: portrait
    accepts: ["image/*"]
  - name: map
    accepts: ["application/json"]
    contract: tile_map@1
    spec: { width: 2, height: 2, tileset: tiles }
refs:
  - { name: tiles, kind: tileset }
"#,
    r#"
id: boss
name: Boss
fields:
  type: object
  properties:
    name: { type: string }
    hp: { type: integer }
    tags: { type: array, items: { type: integer } }
layout: { folder: art/bosses, file: "{id}/{slot}.{ext}" }
parts:
  - name: body
    accepts: ["image/*", "application/json"]
    contract: sprite_animation@1
    spec: { frame_size: "2x2", fps: 8, states: [{ name: idle, frames: 2 }] }
  - name: portrait
    accepts: ["image/*"]
    contract: image@1
    spec: { width: 2, height: 2 }
"#,
];

/// The index of a slime's sprite, its sheet and key pose named beside it.
const INDEX: &str = r#"{"frame_size": "2x2", "fps": 8, "sheet": "slime-sprite.png",
 "key": "slime-sprite-key.png",
 "states": [{"name": "idle", "frames": [{"x": 0, "y": 0}, {"file": "slime-sprite-idle-2.png"}]}]}"#;

/// A slime with an animated sprite (its index, sheet, key pose, a frame
/// of its own and a stray file), a portrait, and its own fps.
fn slime(p: &Project) {
    for yaml in ANIMATED {
        kind(p, yaml);
    }
    create(
        &p.store,
        "monster",
        "slime",
        json!({"name": "Slime", "hp": 30, "rank_number": 1, "fps": 12, "tags": ["wet"]}),
    )
    .unwrap();
    let mut slime = item(p, "monster/slime");
    let picture = png(4, 2, WHITE);
    for (slot, path, bytes) in [
        ("sprite", "art/monsters/slime-sprite.json", INDEX.as_bytes()),
        ("sprite", "art/monsters/slime-sprite.png", &picture[..]),
        ("sprite", "art/monsters/slime-sprite-key.png", &picture[..]),
        (
            "sprite",
            "art/monsters/slime-sprite-idle-2.png",
            &picture[..],
        ),
        ("sprite", "art/monsters/pose.png", &picture[..]),
        ("portrait", "art/monsters/slime-portrait.png", &picture[..]),
    ] {
        slime.parts.push(part(p, slot, path, bytes));
    }
    save(p, slime);
}

#[test]
fn an_animated_parts_index_names_its_files_as_the_copy_has_them() {
    let p = project();
    slime(&p);
    let copied = Copy::of("monster/slime").done(&p);
    assert_eq!(copied.parts, ["sprite", "portrait"]);
    assert_eq!(copied.skipped, []);
    let copy = item(&p, "monster/slime-copy");
    assert_eq!(copy.fields["name"], "Slime copy");
    assert_eq!(copy.fields["rank_number"], 2, "it takes the next rank");
    let paths: Vec<&str> = copy.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "art/monsters/slime-copy-sprite.json",
            "art/monsters/slime-copy-sprite.png",
            "art/monsters/slime-copy-sprite-key.png",
            "art/monsters/slime-copy-sprite-idle-2.png",
            "art/monsters/slime-copy-sprite-pose.png",
            "art/monsters/slime-copy-portrait.png",
        ]
    );
    let index: Value =
        serde_json::from_slice(&file(&p, "art/monsters/slime-copy-sprite.json").unwrap()).unwrap();
    assert_eq!(index["sheet"], "slime-copy-sprite.png");
    assert_eq!(index["key"], "slime-copy-sprite-key.png");
    assert_eq!(
        index["states"][0]["frames"],
        json!([{"x": 0, "y": 0}, {"file": "slime-copy-sprite-idle-2.png"}])
    );
    // The slime's own index is as it was.
    assert_eq!(
        file(&p, "art/monsters/slime-sprite.json").unwrap(),
        INDEX.as_bytes()
    );
    // With no rank left, the copy keeps the one it has.
    Copy::of("monster/slime").apply(&p).unwrap();
    let last = Copy::of("monster/slime").apply(&p).unwrap();
    assert_eq!(item(&p, &last.created.unwrap()).fields["rank_number"], 1);
}

#[test]
fn a_part_goes_to_the_slot_of_another_kind_with_its_spec_values() {
    let p = project();
    slime(&p);
    // A boss keeps its animation in `body`, laid out its own way, and its
    // portrait to a contract the slime's is not held to.
    let boss = Copy {
        kind: Some("boss"),
        map: CopyMap {
            parts: names(&[("sprite", "body")]),
            ..CopyMap::default()
        },
        ..Copy::of("monster/slime")
    };
    let copied = boss.done(&p);
    assert_eq!(copied.parts, ["body"]);
    assert_eq!(copied.fields, ["fps", "hp", "name"]);
    assert_eq!(
        why(&copied, "portrait"),
        "a boss's portrait holds to image@1, which monster/slime's portrait is not held to"
    );
    assert_eq!(
        why(&copied, "rank_number"),
        "a boss has no field \"rank_number\""
    );
    // A value wrong inside (a list's item) is its field's misfit too.
    assert!(
        why(&copied, "tags").starts_with("a boss's tags "),
        "{copied:?}"
    );
    let boss = item(&p, "boss/slime-copy");
    assert_eq!(boss.fields["name"], "Slime", "no boss is called that yet");
    assert_eq!(boss.fields["fps"], 12);
    assert_eq!(
        boss.parts[0].path.as_str(),
        "art/bosses/slime-copy/body.json"
    );
    let index: Value =
        serde_json::from_slice(&file(&p, "art/bosses/slime-copy/body.json").unwrap()).unwrap();
    assert_eq!(index["sheet"], "body.png");
    assert!(file(&p, "art/bosses/slime-copy/body-key.png").is_some());
    // Only the part named: its spec values go with it, nothing else.
    let part_only = Copy {
        kind: Some("boss"),
        id: Some("b2"),
        parts: Some(vec!["sprite"]),
        map: CopyMap {
            parts: names(&[("sprite", "body")]),
            ..CopyMap::default()
        },
        ..Copy::of("monster/slime")
    };
    let copied = part_only.done(&p);
    assert_eq!(copied.fields, ["fps"]);
    assert_eq!(item(&p, "boss/b2").fields, fields(json!({"fps": 12})));
    // A file the layout can't make a project path for leaves the part out.
    kind(
        &p,
        "id: ghost\nname: Ghost\nlayout: { folder: out, file: \"{id}/.{ext}/{slot}\" }\nparts:\n  - { name: portrait, accepts: [\"image/*\"] }\n",
    );
    create(&p.store, "monster", "odd", json!({"name": "Odd"})).unwrap();
    asset(
        &p,
        "monster/odd",
        "portrait",
        "art/odd.git",
        &png(2, 2, WHITE),
    );
    let out = Copy {
        kind: Some("ghost"),
        ..Copy::of("monster/odd")
    };
    let copied = out.done(&p);
    assert!(why(&copied, "portrait").contains(".git"), "{copied:?}");
    assert_eq!(copied.parts, [] as [&str; 0]);
    assert_eq!(copied.skipped.len(), 1);
}

#[test]
fn a_run_does_not_move_what_an_item_it_did_not_make_is_held_to() {
    let p = project();
    slime(&p);
    create(&p.store, "tileset", "grass", json!({"name": "Grass"})).unwrap();
    create(&p.store, "tileset", "sand", json!({"name": "Sand"})).unwrap();
    link(&p, "monster/slime", "tiles", "tileset/grass");
    create(
        &p.store,
        "monster",
        "bat",
        json!({"name": "Bat", "hp": 5, "fps": 6}),
    )
    .unwrap();
    link(&p, "monster/bat", "tiles", "tileset/sand");
    let onto = Copy {
        fields: Some(vec!["hp", "fps"]),
        links: Some(vec!["tiles"]),
        ..Copy::onto("monster/slime", "monster/bat")
    };
    let applied = p
        .store
        .apply(run(onto.clone(), scope(&[], &["monster/bat"])))
        .unwrap();
    let copied = applied.copied.unwrap();
    assert_eq!(copied.fields, ["hp"]);
    assert_eq!(copied.links, [] as [&str; 0]);
    assert!(
        why(&copied, "fps").contains("is the asker's to change"),
        "{copied:?}"
    );
    assert!(why(&copied, "tiles").contains("monster/bat's map is held to it"));
    let bat = item(&p, "monster/bat");
    assert_eq!(bat.fields["hp"], 30);
    assert_eq!(bat.fields["fps"], 6);
    assert_eq!(
        bat.refs,
        [ItemRef {
            name: "tiles".into(),
            kind: KindId::new("tileset").unwrap(),
            id: crate::ids::ItemId("sand".into()),
        }]
    );
    // The person's copy moves them.
    let copied = onto.done(&p);
    assert_eq!(copied.fields, ["fps", "hp"]);
    assert_eq!(copied.links, ["tiles"]);
    assert_eq!(item(&p, "monster/bat").refs[0].id.0, "grass");
}

#[test]
fn a_run_takes_a_held_value_off_only_where_the_item_had_none() {
    let p = project();
    slime(&p);
    // The bat has no fps of its own: its sprite is held to the kind's, so
    // a run's copy leaves it without one.
    create(&p.store, "monster", "bat", json!({"name": "Bat"})).unwrap();
    let onto = Copy {
        fields: Some(vec!["fps"]),
        ..Copy::onto("monster/slime", "monster/bat")
    };
    let applied = p
        .store
        .apply(run(onto, scope(&[], &["monster/bat"])))
        .unwrap();
    assert_eq!(applied.seq, None);
    assert_eq!(item(&p, "monster/bat").fields.get("fps"), None);
}

#[test]
fn a_copy_of_an_item_merged_away_is_its_survivors() {
    let p = project();
    cast(&p);
    // A copy of an item merged away is its survivor's.
    character(&p.store, "old", "Old Mira");
    p.store
        .apply(env(Mutation::MergeItems {
            survivor: MIRA.into(),
            duplicate: "character/old".into(),
        }))
        .unwrap();
    let applied = Copy::of("character/old").apply(&p).unwrap();
    assert_eq!(applied.copied.unwrap().from, MIRA);
}

#[test]
fn a_rehearsed_copy_removes_no_file() {
    let p = project();
    cast(&p);
    asset(&p, TOMAS, "sheet", "art/tomas.png", &png(2, 2, BLUE));
    let onto = env(Copy::onto(MIRA, TOMAS).mutation());
    let again = env(Copy::of(TOMAS).mutation());
    let results = p.store.rehearse(Some(p.root()), &[onto, again]);
    assert_eq!(
        results[0].as_ref().unwrap().copied.as_ref().unwrap().parts,
        ["sheet"]
    );
    // The second copies the sheet the first one left Tomas with.
    assert_eq!(
        results[1].as_ref().unwrap().created.as_deref(),
        Some("character/tomas-copy")
    );
    // Nothing happened to the project: Tomas's file is there, and no
    // copy's is.
    assert_eq!(file(&p, "art/tomas.png"), Some(png(2, 2, BLUE)));
    assert_eq!(file(&p, "character/tomas-sheet.png"), None);
    assert_eq!(item(&p, TOMAS).parts[0].path.as_str(), "art/tomas.png");
}
