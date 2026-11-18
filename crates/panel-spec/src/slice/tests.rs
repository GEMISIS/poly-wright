//! Tests for slices, view state and mutations: their JSON forms are the
//! wire format, so they are pinned here.

use serde_json::json;

use super::*;

/// Every mutation, one of each kind, in [`MutationKind::ALL`] order.
fn every_mutation() -> Vec<Mutation> {
    let item = || "k/1".to_owned();
    let slot = || "content".to_owned();
    vec![
        Mutation::CreateItem {
            kind: "k".into(),
            id: Some("1".into()),
            fields: Map::new(),
        },
        Mutation::SetField {
            item: item(),
            path: "/a".into(),
            value: json!(1),
        },
        Mutation::SetAsset {
            item: item(),
            slot: slot(),
            path: "a.png".into(),
        },
        Mutation::SetPartValue {
            item: item(),
            slot: slot(),
            path: "/tiles/0".into(),
            value: json!("GG.G"),
        },
        Mutation::StartPart {
            item: item(),
            slot: slot(),
            value: json!({"cells": [["empty"]]}),
        },
        Mutation::SetFileText {
            item: item(),
            text: "extends Node\n".into(),
            base_sha256: "ab".into(),
        },
        Mutation::AddLink {
            from: item(),
            link: "l".into(),
            to: "k/2".into(),
        },
        Mutation::RemoveLink {
            from: item(),
            link: "l".into(),
            to: "k/2".into(),
        },
        Mutation::DeleteItem { item: item() },
        Mutation::Annotate {
            item: item(),
            note: "n".into(),
            region: Some(Region::TextRange { start: 0, end: 2 }),
        },
        Mutation::RegisterType {
            kind: "k".into(),
            definition: json!({}),
        },
        Mutation::MergeItems {
            survivor: item(),
            duplicate: "k/2".into(),
        },
        Mutation::MarkDuplicate {
            item: "k/2".into(),
            of: item(),
        },
        Mutation::AddEditLayer {
            item: item(),
            slot: slot(),
            layer: EditLayer {
                id: "l1".into(),
                kind: LayerKind::Strokes,
                payload: json!([]),
                visible: true,
            },
        },
        Mutation::UpdateLayer {
            item: item(),
            slot: slot(),
            layer: "l1".into(),
            payload: json!([1]),
        },
        Mutation::RemoveLayer {
            item: item(),
            slot: slot(),
            layer: "l1".into(),
        },
        Mutation::SetLayerVisibility {
            item: item(),
            slot: slot(),
            layer: "l1".into(),
            visible: false,
        },
        Mutation::CommitAsset {
            item: item(),
            slot: slot(),
        },
        Mutation::DiscardWorkingCopy {
            item: item(),
            slot: slot(),
        },
        Mutation::ExternalEdit {
            item: item(),
            path: "a.png".into(),
            sha256: "ab".into(),
        },
        Mutation::RebaseWorkingCopy {
            item: item(),
            slot: slot(),
        },
        Mutation::ForkWorkingCopy {
            item: item(),
            slot: slot(),
            id: Some("2".into()),
        },
        Mutation::Rebind {
            item: item(),
            field: "speed".into(),
            name: "SPEED".into(),
            path: Some("a.gd".into()),
        },
        Mutation::CopyItem {
            from: item(),
            onto: None,
            kind: Some("k".into()),
            id: Some("3".into()),
            fields: Some(vec!["title".into()]),
            parts: Some(vec!["*".into()]),
            links: Some(Vec::new()),
            map: CopyMap {
                fields: [("title".to_owned(), "name".to_owned())].into(),
                ..CopyMap::default()
            },
            set: [("speed".to_owned(), json!(2))].into_iter().collect(),
        },
    ]
}

#[test]
fn a_copy_is_about_the_item_copied_onto_else_the_one_copied() {
    let copy = |onto: Option<&str>| Mutation::CopyItem {
        from: "k/1".into(),
        onto: onto.map(str::to_owned),
        kind: None,
        id: None,
        fields: None,
        parts: None,
        links: None,
        map: CopyMap::default(),
        set: serde_json::Map::new(),
    };
    assert_eq!(copy(None).subject(), "k/1");
    assert_eq!(copy(Some("k/2")).subject(), "k/2");
    // What it leaves out is left out of its JSON too.
    assert_eq!(
        serde_json::to_value(copy(None)).unwrap(),
        json!({"op": "CopyItem", "from": "k/1"})
    );
    assert!(CopyMap::default().is_empty());
    let parts = CopyMap {
        parts: [("sprite".to_owned(), "body".to_owned())].into(),
        ..CopyMap::default()
    };
    let links = CopyMap {
        links: [("lair".to_owned(), "home".to_owned())].into(),
        ..CopyMap::default()
    };
    assert!(!parts.is_empty() && !links.is_empty());
    // A copy edits what an item's author wrote.
    assert!(MutationKind::CopyItem.edits_authored());
}

#[test]
fn mutations_know_their_kind_and_subject() {
    let all = every_mutation();
    let kinds: Vec<MutationKind> = all.iter().map(Mutation::kind).collect();
    assert_eq!(kinds, MutationKind::ALL.to_vec());
    let subjects: Vec<&str> = all.iter().map(Mutation::subject).collect();
    assert_eq!(subjects[0], "k");
    assert_eq!(subjects[10], "k");
    assert_eq!(subjects[12], "k/2");
    assert!(
        subjects
            .iter()
            .enumerate()
            .all(|(i, s)| matches!(i, 0 | 10 | 12) || *s == "k/1")
    );
    for (mutation, kind) in all.iter().zip(MutationKind::ALL) {
        let value = serde_json::to_value(mutation).unwrap();
        assert_eq!(value["op"], json!(kind), "{value}");
        assert_eq!(
            serde_json::from_value::<Mutation>(value).unwrap(),
            *mutation
        );
    }
    let authored: Vec<MutationKind> = MutationKind::ALL
        .into_iter()
        .filter(|k| k.edits_authored())
        .collect();
    assert_eq!(authored.len(), 15);
}

#[test]
fn the_wire_format_is_pinned() {
    let set = Mutation::SetField {
        item: "k/1".into(),
        path: "/a".into(),
        value: json!(true),
    };
    assert_eq!(
        serde_json::to_value(&set).unwrap(),
        json!({"op": "SetField", "item": "k/1", "path": "/a", "value": true})
    );
    let layer: EditLayer =
        serde_json::from_value(json!({"id": "l", "kind": "transform_op"})).unwrap();
    assert!(layer.visible);
    assert_eq!(layer.payload, Value::Null);
    assert_eq!(
        json!(Actor::Agent {
            id: "a".into(),
            run: None
        }),
        json!({"type": "agent", "id": "a"})
    );
    for actor in [
        Actor::User,
        Actor::External,
        Actor::System,
        Actor::Agent {
            id: "a".into(),
            run: Some("r".into()),
        },
    ] {
        let value = json!(actor);
        assert_eq!(serde_json::from_value::<Actor>(value).unwrap(), actor);
    }
    for origin in [
        Origin::Panel { id: "p".into() },
        Origin::Run { id: "r".into() },
        Origin::Watcher,
        Origin::Placement { run: "r".into() },
        Origin::Undo { seq: 7 },
        Origin::System,
    ] {
        let value = json!(origin);
        assert_eq!(serde_json::from_value::<Origin>(value).unwrap(), origin);
    }
    assert_eq!(json!(Origin::Watcher), json!({"type": "watcher"}));
}

#[test]
fn slices() {
    let mut item = SliceItem::new("k", "1");
    item.parts
        .push(SlicePart::made("content", "a.png", "image/png"));
    assert_eq!(item.key, "k/1");
    assert_eq!(item.first_part("content").unwrap().status, PartStatus::Made);
    assert!(item.first_part("nope").is_none());
    let entry = LogEntry {
        seq: 1,
        at: "2026-10-27T00:00:00Z".into(),
        actor: Actor::User,
        origin: Origin::Panel { id: "p".into() },
        mutation: Mutation::DeleteItem { item: "k/1".into() },
    };
    for slice in [
        ModelSlice::Empty {
            hint: "Select an asset".into(),
        },
        ModelSlice::Pending,
        ModelSlice::Item { item: item.clone() },
        ModelSlice::Asset {
            item: item.clone(),
            slot: "content".into(),
        },
        ModelSlice::Collection {
            items: vec![item.clone()],
        },
        ModelSlice::Field {
            item: "k/1".into(),
            path: "/a".into(),
            value: json!(1),
        },
        ModelSlice::Log {
            entries: vec![entry],
        },
        ModelSlice::Value { value: json!([1]) },
    ] {
        let value = serde_json::to_value(&slice).unwrap();
        assert_eq!(serde_json::from_value::<ModelSlice>(value).unwrap(), slice);
    }
    let derived: SliceItem = serde_json::from_value(json!({
        "key": "k/2", "kind": "k", "version": 3, "policy": "derived", "derived": true, "pending": true,
        "parts": [{"slot": "s"}]
    }))
    .unwrap();
    assert_eq!(derived.policy, EditPolicy::Derived);
    assert_eq!(derived.parts[0].status, PartStatus::Missing);
    assert_eq!(json!(PartStatus::Pending), json!("pending"));
    assert_eq!(json!(PartStatus::Stale), json!("stale"));
    assert_eq!(json!(PartStatus::Invalid), json!("invalid"));
}

#[test]
fn view_state() {
    let mut state = ViewState::default();
    assert_eq!(state.selected("asset"), &[] as &[String]);
    state.select("asset", vec!["k/1".into()]);
    assert_eq!(state.selected("asset"), &["k/1".to_owned()]);
    assert_eq!(state.region("asset"), None);
    state.selections.insert(
        "region".into(),
        SelectionValue::Region(Region::Rect {
            x: 1.0,
            y: 2.0,
            w: 3.0,
            h: 4.0,
        }),
    );
    assert_eq!(state.region("region").unwrap().shape(), RegionShape::Rect);
    assert_eq!(state.selected("region"), &[] as &[String]);
    assert_eq!(state.region("nope"), None);
    state.scroll.insert("main".into(), [0.0, 10.0]);
    state.playback.insert(
        "main".into(),
        Playback {
            position_ms: 5,
            playing: true,
        },
    );
    state.components.insert("main".into(), json!({"zoom": 2}));
    let value = serde_json::to_value(&state).unwrap();
    assert_eq!(value["selections"]["asset"], json!({"items": ["k/1"]}));
    assert_eq!(value["selections"]["region"]["shape"], json!("rect"));
    assert_eq!(serde_json::from_value::<ViewState>(value).unwrap(), state);
    let regions = [
        Region::Mask {
            width: 2,
            height: 1,
            runs: vec![1, 1],
        },
        Region::CellRange {
            row0: 0,
            col0: 0,
            row1: 1,
            col1: 1,
        },
        Region::TextRange { start: 0, end: 1 },
        Region::TimeRange {
            start_ms: 0,
            end_ms: 1,
        },
        Region::Subset {
            items: vec!["k/1".into()],
        },
        Region::NodeSet {
            nodes: vec!["n".into()],
        },
    ];
    let shapes: Vec<RegionShape> = regions.iter().map(Region::shape).collect();
    assert_eq!(
        shapes,
        [
            RegionShape::Mask,
            RegionShape::CellRange,
            RegionShape::TextRange,
            RegionShape::TimeRange,
            RegionShape::Subset,
            RegionShape::NodeSet
        ]
    );
    for region in regions {
        let value = SelectionValue::Region(region);
        let json = serde_json::to_value(&value).unwrap();
        assert_eq!(
            serde_json::from_value::<SelectionValue>(json).unwrap(),
            value
        );
    }
}

#[test]
fn working_copies() {
    let mut part = SlicePart::made("content", "a.png", "image/png");
    assert!(!part.is_stale());
    let layer: LayerInfo =
        serde_json::from_value(json!({"id": "user-1", "kind": "strokes"})).unwrap();
    assert_eq!(layer.actor, Actor::User);
    assert!(layer.visible);
    assert_eq!(
        json!(layer),
        json!({"id": "user-1", "kind": "strokes", "actor": {"type": "user"}, "visible": true})
    );
    let hidden = LayerInfo {
        id: "agent-1".into(),
        visible: false,
        ..layer.clone()
    };
    part.working = Some(WorkingInfo {
        base_sha256: Some("abc".into()),
        layers: vec![layer.clone(), hidden],
        stale: false,
    });
    let working = part.working.as_ref().unwrap();
    assert_eq!(working.visible().count(), 1);
    assert_eq!(working.layer("agent-1").unwrap().id, "agent-1");
    assert!(working.layer("nope").is_none());
    let back: SlicePart = serde_json::from_value(json!(part)).unwrap();
    assert_eq!(back, part);
    part.working.as_mut().unwrap().stale = true;
    assert!(part.is_stale());
    part.working = None;
    part.status = PartStatus::Stale;
    assert!(part.is_stale());
    assert_eq!(json!(WorkingInfo::default()), json!({}));
}

#[test]
fn a_part_out_of_date_for_what_its_item_asks_did_not_change_outside() {
    let mut item = SliceItem::new("tune", "theme");
    let mut part = SlicePart::made("sound", "music/theme.wav", "audio/wav");
    item.parts.push(part.clone());
    assert!(!item.changed_outside(&part));
    // Changed since it was recorded: changed outside.
    part.status = PartStatus::Stale;
    assert!(item.changed_outside(&part));
    // Out of date only because the item asks another value now: not.
    let unmet = crate::contract::ContractError::new("", "a sound of about 4 s", "one of 2.0 s");
    item.specs.insert(
        "sound".to_owned(),
        SliceSpec {
            contract: crate::contract::ContractRef::current(crate::contract::Contract::Audio),
            spec: json!({"seconds": 4}),
            problems: Vec::new(),
            unmet: vec![unmet],
        },
    );
    assert!(!item.changed_outside(&part));
    // A working copy whose base moved has changed under it, whatever.
    part.working = Some(WorkingInfo {
        stale: true,
        ..WorkingInfo::default()
    });
    assert!(item.changed_outside(&part));
    let json = json!(item.specs["sound"]);
    assert_eq!(json["unmet"][0]["expected"], "a sound of about 4 s");
    let back: SliceSpec = serde_json::from_value(json).unwrap();
    assert_eq!(back, item.specs["sound"]);
}

#[test]
fn a_slot_of_many_files_shows_its_picture_not_its_index() {
    let mut item = SliceItem::new("character", "frog");
    item.parts.push(SlicePart::made(
        "sprite",
        "art/frog.json",
        "application/json",
    ));
    let mut unknown = SlicePart::made("sprite", "art/frog.bin", "x/y");
    unknown.mime = None;
    item.parts.push(unknown);
    item.parts
        .push(SlicePart::made("sprite", "art/frog.png", "image/png"));
    item.parts
        .push(SlicePart::made("song", "audio/frog.ogg", "audio/ogg"));
    let path = |part: Option<&SlicePart>| part.and_then(|part| part.path.clone());
    assert_eq!(
        path(item.first_part("sprite")),
        Some("art/frog.json".into())
    );
    assert_eq!(
        path(item.part_of_type("sprite", "image/")),
        Some("art/frog.png".into())
    );
    assert_eq!(
        path(item.part_of_type("sprite", "video/")),
        Some("art/frog.json".into())
    );
    assert_eq!(path(item.media_part("sprite")), Some("art/frog.png".into()));
    assert_eq!(path(item.media_part("song")), Some("audio/frog.ogg".into()));
    item.parts
        .retain(|part| part.slot == "song" || part.mime.is_none());
    assert_eq!(path(item.media_part("sprite")), Some("art/frog.bin".into()));
    assert!(item.media_part("none").is_none());
    assert!(item.part_of_type("none", "image/").is_none());
}

#[test]
fn a_sprites_picture_is_the_sheet_its_index_names_not_its_key_pose() {
    let mut item = SliceItem::new("hero", "frog");
    let mut index = SlicePart::made("sprite", "art/frog-sprite.json", "application/json");
    index.value = Some(json!({
        "sheet": "frog-sprite.png",
        "key": "frog-sprite-key.png",
        "states": [],
    }));
    item.parts.push(index);
    item.parts.push(SlicePart::made(
        "sprite",
        "art/frog-sprite-key.png",
        "image/png",
    ));
    item.parts.push(SlicePart::made(
        "sprite",
        "art/frog-sprite.png",
        "image/png",
    ));
    let path = |part: Option<&SlicePart>| part.and_then(|part| part.path.clone());
    let sheet = Some("art/frog-sprite.png".to_owned());
    assert_eq!(path(item.media_part("sprite")), sheet);
    assert_eq!(path(item.part_of_type("sprite", "image/")), sheet);
    assert_eq!(path(item.sheet("sprite")), sheet);
    assert_eq!(item.index("sprite").unwrap()["key"], "frog-sprite-key.png");
    // Asked for the index, the index.
    assert_eq!(
        path(item.part_of_type("sprite", "application/json")),
        Some("art/frog-sprite.json".to_owned())
    );
    // An index naming a sheet that isn't there: the first picture.
    item.parts.pop();
    assert_eq!(
        path(item.media_part("sprite")),
        Some("art/frog-sprite-key.png".to_owned())
    );
    assert!(item.sheet("sprite").is_none());
    assert!(item.index("other").is_none());
    // A slot whose JSON names no sheet and no states has neither.
    let mut level = SliceItem::new("level", "one");
    let mut map = SlicePart::made("map", "levels/one.json", "application/json");
    map.value = Some(json!({"tiles": ["G."]}));
    level.parts.push(map);
    assert!(level.sheet("map").is_none());
    assert!(level.index("map").is_none());
}

#[test]
fn each_file_of_a_slot_that_holds_many_has_its_own_address() {
    assert_eq!(slot_at("tiles", 3), "tiles#3");
    assert_eq!(split_slot("tiles#3"), ("tiles", Some(3)));
    assert_eq!(split_slot("tiles"), ("tiles", None));
    // Not a place from 1: part of the name.
    assert_eq!(split_slot("tiles#0"), ("tiles#0", None));
    assert_eq!(split_slot("tiles#x"), ("tiles#x", None));
    let mut set = SliceItem::new("tileset", "pond");
    set.parts
        .push(SlicePart::made("tiles", "art/a.png", "image/png"));
    set.parts
        .push(SlicePart::made("notes", "art/n.txt", "text/plain"));
    set.parts
        .push(SlicePart::made("tiles", "art/b.png", "image/png"));
    set.parts
        .push(SlicePart::made("tiles", "art/c.json", "application/json"));
    let path = |part: Option<&SlicePart>| part.and_then(|part| part.path.clone());
    assert_eq!(path(set.first_part("tiles#2")), Some("art/b.png".into()));
    assert_eq!(path(set.media_part("tiles#2")), Some("art/b.png".into()));
    assert_eq!(
        path(set.part_of_type("tiles#3", "image/")),
        Some("art/c.json".into())
    );
    assert!(set.first_part("tiles#4").is_none());
    // The slot alone names its first picture: that one's address is the
    // slot; the others' their place.
    assert_eq!(set.address(0), Some("tiles".into()));
    assert_eq!(set.address(1), Some("notes".into()));
    assert_eq!(set.address(2), Some("tiles#2".into()));
    assert_eq!(set.address(3), Some("tiles#3".into()));
    assert_eq!(set.address(4), None);
    assert_eq!(set.addresses(), ["tiles", "notes", "tiles#2", "tiles#3"]);
    let pictures: Vec<String> = set
        .pictures("tiles")
        .into_iter()
        .map(|(address, _)| address)
        .collect();
    assert_eq!(pictures, ["tiles", "tiles#2"]);
}

#[test]
fn a_region_or_a_layer_with_a_key_it_doesnt_take_is_refused() {
    let rect = json!({"shape": "rect", "x": 0, "y": 0, "w": 1, "h": 1});
    assert!(serde_json::from_value::<Region>(rect.clone()).is_ok());
    let mut typo = rect;
    typo["wdith"] = json!(1);
    assert!(serde_json::from_value::<Region>(typo).is_err());
    let layer = json!({"id": "l", "kind": "image"});
    assert!(serde_json::from_value::<EditLayer>(layer.clone()).is_ok());
    let mut typo = layer;
    typo["visble"] = json!(false);
    assert!(serde_json::from_value::<EditLayer>(typo).is_err());
}

#[test]
fn a_part_s_address_names_exactly_it_whatever_the_order_of_types() {
    for sound_first in [true, false] {
        let mut item = SliceItem::new("voice", "a");
        let sound = SlicePart::made("take", "a.wav", "audio/wav");
        let cover = SlicePart::made("take", "a.png", "image/png");
        let (first, second) = match sound_first {
            true => (sound, cover),
            false => (cover, sound),
        };
        item.parts = vec![first, second];
        // The bare slot is the picture; the sound is named by its place.
        let at = |mime: &str| item.part_of_type("take", mime).unwrap();
        let sound_at = if sound_first { "take#1" } else { "take#2" };
        assert_eq!(item.address_of_part(at("audio/")), sound_at);
        assert_eq!(item.address_of_part(at("image/")), "take");
        // Each opens the file it was made from.
        for mime in ["audio/", "image/"] {
            let part = at(mime);
            let address = item.address_of_part(part);
            let opened = item.media_part(&address).map(|opened| opened.path.clone());
            assert_eq!(opened, Some(part.path.clone()));
        }
    }
    // A part made up for a slot not made yet is its own slot.
    let item = SliceItem::new("voice", "a");
    let made_up = SlicePart {
        slot: "take".into(),
        ..SlicePart::default()
    };
    assert_eq!(item.address_of_part(&made_up), "take");
}
