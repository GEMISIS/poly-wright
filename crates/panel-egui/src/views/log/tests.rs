use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{EditLayer, LayerKind, Region};
use serde_json::{Map, json};

use super::*;
use crate::tests::{ViewBench, entry, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(640.0, 400.0)
}

#[test]
fn times_read_short_and_odd_ones_as_they_are() {
    assert_eq!(when("2026-10-28T05:21:22.099845+00:00"), "Oct 28 05:21");
    assert_eq!(when("2026-01-02T23:59:00Z"), "Jan 2 23:59");
    assert_eq!(when("2026-13-02T23:59:00Z"), "2026-13-02T23:59:00Z");
    assert_eq!(when("2026-1x-02T23:59:00Z"), "2026-1x-02T23:59:00Z");
    assert_eq!(when("2026-10-xxT23:59:00Z"), "2026-10-xxT23:59:00Z");
    assert_eq!(when("2026-10-28 05:21"), "2026-10-28 05:21");
    assert_eq!(when("soon"), "soon");
}

#[test]
fn every_actor_has_a_name() {
    assert_eq!(actor_name(&Actor::User), "You");
    assert_eq!(
        actor_name(&Actor::Agent {
            id: "maker".into(),
            run: None
        }),
        "maker"
    );
    assert_eq!(actor_name(&Actor::External), "Outside edit");
    assert_eq!(actor_name(&Actor::System), "PolyWright");
}

#[test]
fn every_mutation_reads_in_words() {
    let layer = EditLayer {
        id: "l".into(),
        kind: LayerKind::Strokes,
        payload: json!(null),
        visible: true,
    };
    let cases: Vec<(Mutation, &str)> = vec![
        (
            Mutation::CreateItem {
                kind: "k".into(),
                id: Some("a".into()),
                fields: Map::new(),
            },
            "created k/a",
        ),
        (
            Mutation::CreateItem {
                kind: "k".into(),
                id: None,
                fields: Map::new(),
            },
            "created a k",
        ),
        (
            Mutation::CreateItem {
                kind: "enemy".into(),
                id: None,
                fields: Map::new(),
            },
            "created an enemy",
        ),
        (
            Mutation::CreateItem {
                kind: "brand_asset".into(),
                id: None,
                fields: Map::new(),
            },
            "created a brand asset",
        ),
        (
            Mutation::SetField {
                item: "k/a".into(),
                path: "/t".into(),
                value: json!(1),
            },
            "set /t of k/a",
        ),
        (
            Mutation::SetAsset {
                item: "k/a".into(),
                slot: "s".into(),
                path: "p".into(),
            },
            "set the s file of k/a",
        ),
        (
            Mutation::AddLink {
                from: "k/a".into(),
                link: "l".into(),
                to: "k/b".into(),
            },
            "linked k/a l k/b",
        ),
        (
            Mutation::RemoveLink {
                from: "k/a".into(),
                link: "l".into(),
                to: "k/b".into(),
            },
            "unlinked k/a l k/b",
        ),
        (Mutation::DeleteItem { item: "k/a".into() }, "deleted k/a"),
        (
            Mutation::Annotate {
                item: "k/a".into(),
                note: "hi".into(),
                region: Some(Region::TextRange { start: 0, end: 1 }),
            },
            "noted on k/a: hi",
        ),
        (
            Mutation::RegisterType {
                kind: "k".into(),
                definition: json!({}),
            },
            "registered the k type",
        ),
        (
            Mutation::MergeItems {
                survivor: "k/a".into(),
                duplicate: "k/b".into(),
            },
            "merged k/b into k/a",
        ),
        (
            Mutation::MarkDuplicate {
                item: "k/a".into(),
                of: "k/b".into(),
            },
            "marked k/a a duplicate of k/b",
        ),
        (
            Mutation::AddEditLayer {
                item: "k/a".into(),
                slot: "s".into(),
                layer,
            },
            "added a layer to s of k/a",
        ),
        (
            Mutation::UpdateLayer {
                item: "k/a".into(),
                slot: "s".into(),
                layer: "l".into(),
                payload: json!(null),
            },
            "changed a layer of s of k/a",
        ),
        (
            Mutation::RemoveLayer {
                item: "k/a".into(),
                slot: "s".into(),
                layer: "l".into(),
            },
            "removed a layer from s of k/a",
        ),
        (
            Mutation::SetLayerVisibility {
                item: "k/a".into(),
                slot: "s".into(),
                layer: "l".into(),
                visible: false,
            },
            "toggled a layer of s of k/a",
        ),
        (
            Mutation::CommitAsset {
                item: "k/a".into(),
                slot: "s".into(),
            },
            "saved s of k/a to its file",
        ),
        (
            Mutation::DiscardWorkingCopy {
                item: "k/a".into(),
                slot: "s".into(),
            },
            "discarded the edits to s of k/a",
        ),
        (
            Mutation::ExternalEdit {
                item: "k/a".into(),
                path: "a.png".into(),
                sha256: "ab".into(),
            },
            "a.png of k/a changed outside PolyWright",
        ),
        (
            Mutation::RebaseWorkingCopy {
                item: "k/a".into(),
                slot: "s".into(),
            },
            "moved the edits to s of k/a onto its new file",
        ),
        (
            Mutation::ForkWorkingCopy {
                item: "k/a".into(),
                slot: "s".into(),
                id: None,
            },
            "kept the edits to s of k/a as a variant",
        ),
        (
            Mutation::Rebind {
                item: "k/a".into(),
                field: "speed".into(),
                name: "SPEED".into(),
                path: Some("a.gd".into()),
            },
            "made speed of k/a follow SPEED in a.gd",
        ),
        (
            Mutation::Rebind {
                item: "k/a".into(),
                field: "speed".into(),
                name: "SPEED".into(),
                path: None,
            },
            "unbound speed of k/a from SPEED",
        ),
        (
            Mutation::CopyItem {
                from: "k/a".into(),
                onto: None,
                kind: None,
                id: None,
                fields: None,
                parts: None,
                links: None,
                map: Default::default(),
                set: Default::default(),
            },
            "copied k/a",
        ),
        (
            Mutation::CopyItem {
                from: "k/a".into(),
                onto: Some("k/b".into()),
                kind: None,
                id: None,
                fields: None,
                parts: None,
                links: None,
                map: Default::default(),
                set: Default::default(),
            },
            "copied k/a onto k/b",
        ),
        (
            Mutation::SetPartValue {
                item: "k/a".into(),
                slot: "layout".into(),
                path: "/tiles/0".into(),
                value: serde_json::json!("G."),
            },
            "set /tiles/0 in the layout file of k/a",
        ),
        (
            Mutation::SetFileText {
                item: "file/scripts/hop.gd".into(),
                text: "extends Node".into(),
                base_sha256: "ab".into(),
            },
            "edited scripts/hop.gd",
        ),
        // A command's run, as its log (the check-runner's) lists it.
        (
            Mutation::SetField {
                item: "command/check".into(),
                path: "/last_run".into(),
                value: serde_json::json!({"status": "failed", "exit": 1, "errors": ["a", "b"]}),
            },
            "ran command/check: failed, exit 1, 2 errors",
        ),
        (
            Mutation::SetField {
                item: "command/check".into(),
                path: "/last_run".into(),
                value: serde_json::json!({"status": "succeeded", "exit": 0, "errors": []}),
            },
            "ran command/check: succeeded, exit 0",
        ),
        (
            Mutation::SetField {
                item: "command/check".into(),
                path: "/last_run".into(),
                value: serde_json::json!({"status": "failed", "errors": ["could not start"]}),
            },
            "ran command/check: failed, 1 error",
        ),
        (
            Mutation::SetField {
                item: "command/check".into(),
                path: "/last_run".into(),
                value: serde_json::json!({}),
            },
            "ran command/check: ended",
        ),
        (
            Mutation::StartPart {
                item: "level/a".into(),
                slot: "tile_map".into(),
                value: serde_json::json!({}),
            },
            "started the tile_map of level/a empty",
        ),
    ];
    for (mutation, words) in cases {
        assert_eq!(describe(&mutation), words);
    }
}

#[test]
fn the_log_lists_newest_first_and_reports_the_item_clicked() {
    let entries = vec![
        entry(
            1,
            Mutation::SetField {
                item: "k/old".into(),
                path: "/t".into(),
                value: json!(1),
            },
        ),
        entry(
            2,
            Mutation::DeleteItem {
                item: "k/new".into(),
            },
        ),
        entry(
            3,
            Mutation::RegisterType {
                kind: "kind".into(),
                definition: json!({}),
            },
        ),
    ];
    let mut harness = view_harness(Log, ViewBench::new(ModelSlice::Log { entries }), size());
    let newest = harness
        .get_by_role_and_label(Role::ListItem, "10:03  You  registered the kind type")
        .rect()
        .top();
    let oldest = harness
        .get_by_role_and_label(Role::ListItem, "10:01  You  set /t of k/old")
        .rect()
        .top();
    assert!(newest < oldest);
    harness
        .get_by_role_and_label(Role::ListItem, "10:02  You  deleted k/new")
        .click();
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.clicked.as_deref() == Some("k/new"))
    );
    // An entry about no particular item reports nothing.
    harness
        .get_by_role_and_label(Role::ListItem, "10:03  You  registered the kind type")
        .click();
    harness.run_ok();
    assert_eq!(
        harness
            .state()
            .responses
            .iter()
            .filter(|r| r.clicked.is_some())
            .count(),
        1
    );
}

#[test]
fn a_narrow_log_shows_each_entry_whole() {
    // Live run 11's Playtest log, 260 points wide, read "Oct 29 10:30
    // PolyWright created co...".
    let entries = vec![entry(
        1,
        Mutation::CreateItem {
            kind: "command".into(),
            id: Some("playtest-pondside-level".into()),
            fields: Map::new(),
        },
    )];
    let harness = view_harness(
        Log,
        ViewBench::new(ModelSlice::Log { entries }),
        egui::vec2(260.0, 300.0),
    );
    let texts: Vec<(String, bool)> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.galley.elided)),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().all(|(_, elided)| !elided),
        "an entry was cut: {texts:?}"
    );
    let shown: String = texts.iter().map(|(text, _)| text.as_str()).collect();
    assert!(
        shown.contains("created command/playtest-pondside-level"),
        "{texts:?}"
    );
}

#[test]
fn an_entry_longer_than_its_lines_is_cut_and_whole_on_hover() {
    let note = "word ".repeat(60);
    let entries = vec![entry(
        1,
        Mutation::Annotate {
            item: "k/one".into(),
            note: note.clone(),
            region: None,
        },
    )];
    let mut harness = view_harness(
        Log,
        ViewBench::new(ModelSlice::Log { entries }),
        egui::vec2(260.0, 300.0),
    );
    let cut = harness
        .output()
        .shapes
        .iter()
        .any(|shape| match &shape.shape {
            egui::Shape::Text(text) => text.galley.elided,
            _ => false,
        });
    assert!(cut, "a long note is cut to its lines");
    let row = harness.get_by_role(Role::ListItem).rect();
    harness.hover_at(row.center());
    for _ in 0..90 {
        harness.step();
    }
    // The entry itself and, over it, the tip with the whole of it.
    let saying = harness.query_all_by_label_contains(note.trim_end()).count();
    assert_eq!(saying, 2, "the whole note shows on hover");
}

#[test]
fn an_empty_log_and_the_other_slices_say_so() {
    let harness = view_harness(
        Log,
        ViewBench::new(ModelSlice::Log {
            entries: Vec::new(),
        }),
        size(),
    );
    assert!(harness.query_by_label(NO_ENTRIES).is_some());
    let harness = view_harness(Log, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = view_harness(
        Log,
        ViewBench::new(ModelSlice::Value { value: json!(1) }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.log cannot show a value")
            .is_some()
    );
}
