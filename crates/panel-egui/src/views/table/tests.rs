use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::PartStatus;
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, brand_collection, item, view_harness};
use crate::view::ViewNeeds;

fn size() -> egui::Vec2 {
    egui::vec2(520.0, 400.0)
}

fn props(value: serde_json::Value) -> Props<'static> {
    // Leaked: a test's props live as long as the test.
    Props::new(Box::leak(Box::new(
        value.as_object().cloned().unwrap_or_default(),
    )))
}

fn items() -> Vec<SliceItem> {
    let ModelSlice::Collection { items } = brand_collection() else {
        unreachable!()
    };
    items
}

#[test]
fn cells_show_fields_keys_kinds_statuses_and_gaps() {
    let mut one = item(
        "brand_asset",
        "a",
        json!({"title": "A", "ok": true, "off": false, "n": 3, "tags": ["x", "y"]}),
    );
    assert_eq!(cell(&one, "title"), "A");
    assert_eq!(cell(&one, "ok"), "Yes");
    assert_eq!(cell(&one, "off"), "No");
    assert_eq!(cell(&one, "n"), "3");
    assert_eq!(cell(&one, "tags"), "x, y");
    assert_eq!(cell(&one, "absent"), "");
    assert_eq!(cell(&one, "key"), "brand_asset/a");
    assert_eq!(cell(&one, "kind"), "brand_asset");
    assert_eq!(cell(&one, "part_status:content"), "not made yet");
    one.parts.push(panel_spec::slice::SlicePart {
        slot: "content".into(),
        status: PartStatus::Made,
        ..Default::default()
    });
    assert_eq!(cell(&one, "part_status:content"), "made");
    // A title column of an item with no title field falls back to its name.
    let bare = item("brand_asset", "b", json!({"name": "Bee"}));
    assert_eq!(cell(&bare, "title"), "Bee");
}

#[test]
fn the_columns_come_from_the_prop_then_the_schema_then_the_values() {
    let host = crate::tests::FakeHost::brand();
    let theme = crate::theme::Theme::default();
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        linked: None,
        theme: &theme,
        host: &host,
        id: egui::Id::unique("t"),
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        fill: false,
        alone: false,
        screen: None,
        kind: None,
    };
    let items = items();
    let named = columns_for(
        &props(json!({"columns": ["title", "part_status:content"]})),
        &cx,
        &items,
    );
    assert_eq!(named[0].header, "Title");
    assert_eq!(named[1].header, "Content status");
    // Only statuses: which item each row is goes in front.
    let statuses = columns_for(
        &props(json!({"columns": ["part_status:content"]})),
        &cx,
        &items,
    );
    let specs: Vec<&str> = statuses.iter().map(|c| c.spec.as_str()).collect();
    assert_eq!(specs, ["title", "part_status:content"]);
    let keyed = columns_for(&props(json!({"columns": ["key", "type"]})), &cx, &items);
    assert_eq!(keyed[0].spec, "key");
    // From the schema: the title, then short fields (required first, then
    // by name; no prose); at most five.
    let auto = columns_for(&props(json!({})), &cx, &items);
    let specs: Vec<&str> = auto.iter().map(|c| c.spec.as_str()).collect();
    assert_eq!(specs, ["title", "type", "approved", "tags", "weight"]);
    // A kind whose title field is not first, with prose and a nested
    // object: the title still leads, once.
    let mut odd = crate::tests::FakeHost::brand();
    odd.schemas.insert(
        "brand_asset".into(),
        json!({"type": "object", "x-order": ["status", "notes", "name", "meta", "set", "size"],
        "properties": {
            "status": {"enum": ["open", "done"]},
            "set": {"type": "string", "format": "ref:tileset", "x-link": true},
            "notes": {"type": "string", "format": "textarea"},
            "name": {"type": "string"},
            "meta": {"type": "object", "properties": {"a": {"type": "string"}}},
            "size": {"type": "number"}
        }}),
    );
    let odd_cx = ViewCx { host: &odd, ..cx };
    let auto = columns_for(&props(json!({})), &odd_cx, &items);
    let specs: Vec<&str> = auto.iter().map(|c| c.spec.as_str()).collect();
    assert_eq!(specs, ["title", "status", "size"]);
    // From the values when the kind has no schema.
    let mut bare = crate::tests::FakeHost::brand();
    bare.schemas.clear();
    let cx = ViewCx { host: &bare, ..cx };
    let auto = columns_for(&props(json!({})), &cx, &items);
    assert_eq!(auto[0].spec, "title");
    assert_eq!(auto.iter().filter(|c| c.spec == "title").count(), 1);
    // Nothing to go on: the title, which falls back to the item's name.
    let blank = vec![item("brand_asset", "z", json!({}))];
    let auto = columns_for(&props(json!({})), &cx, &blank);
    assert_eq!(auto.len(), 1);
    assert_eq!(cell(&blank[0], &auto[0].spec), "z");
    assert!(columns_for(&props(json!({})), &cx, &[]).is_empty());
}

/// Files with a path and a size, of `kind`.
fn files(kind: &str) -> Vec<SliceItem> {
    ["src/main.rs", "README.md"]
        .iter()
        .map(|path| item(kind, path, json!({"path": path, "name": path, "size": 120})))
        .collect()
}

#[test]
fn a_files_path_says_which_file_a_row_is_when_the_binding_lists_files() {
    let mut host = crate::tests::FakeHost::default();
    host.extends.insert("script".into(), "file".into());
    let theme = crate::theme::Theme::default();
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        linked: None,
        theme: &theme,
        host: &host,
        id: egui::Id::unique("files"),
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        fill: false,
        alone: false,
        screen: None,
        kind: Some("file"),
    };
    let named = props(json!({"columns": ["path", "size"]}));
    let specs = |cx: &ViewCx<'_>, items: &[SliceItem]| -> Vec<String> {
        columns_for(&named, cx, items)
            .into_iter()
            .map(|column| column.spec)
            .collect()
    };
    // The binding lists files: no title in front, full or empty alike.
    assert_eq!(specs(&cx, &files("file")), ["path", "size"]);
    assert_eq!(specs(&cx, &[]), ["path", "size"]);
    // A kind that extends file is a file too.
    let scripts = ViewCx {
        kind: Some("script"),
        ..cx
    };
    assert_eq!(specs(&scripts, &files("script")), ["path", "size"]);
    assert_eq!(specs(&scripts, &[]), ["path", "size"]);
    // Any other binding keeps the title in front, whatever the rows are:
    // the columns never follow the rows.
    for kind in [Some("brand_asset"), None] {
        let other = ViewCx { kind, ..cx };
        assert_eq!(specs(&other, &files("file")), ["title", "path", "size"]);
        assert_eq!(specs(&other, &[]), ["title", "path", "size"]);
    }
}

#[test]
fn a_files_table_in_a_panel_shows_no_title_column() {
    const FILES: &str = r#"
panel_id: files
title: Files
layout: { single: files }
components:
  - slot: files
    component: view.table
    bind: { items: [file] }
    props: { columns: [path, size] }
"#;
    let mut host = crate::tests::FakeHost::default();
    for file in files("file") {
        host.items.insert(file.key.clone(), file);
    }
    let harness = crate::tests::panel_harness(
        crate::tests::view_of(FILES, None),
        host,
        egui::vec2(600.0, 400.0),
    );
    assert!(harness.query_by_label("Path").is_some());
    assert!(harness.query_by_label("Title").is_none());
}

#[test]
fn rows_sort_by_a_column_texts_or_numbers() {
    let rows = vec![
        item("k", "a", json!({"n": 10, "t": "banana"})),
        item("k", "b", json!({"n": 9, "t": "Apple"})),
        item("k", "c", json!({"n": 100, "t": "cherry"})),
    ];
    let columns = vec![
        Column {
            spec: "n".into(),
            header: "N".into(),
            unit: None,
            numeric: false,
            size_unit: None,
            files: false,
            default: None,
            lead: false,
            own: false,
            said: BTreeMap::new(),
            held: Held::Plain,
        },
        Column {
            spec: "t".into(),
            header: "T".into(),
            unit: None,
            numeric: false,
            size_unit: None,
            files: false,
            default: None,
            lead: false,
            own: false,
            said: BTreeMap::new(),
            held: Held::Plain,
        },
    ];
    assert_eq!(sorted(&rows, &columns, None, false), [0, 1, 2]);
    assert_eq!(sorted(&rows, &columns, Some((9, false)), false), [0, 1, 2]);
    assert_eq!(sorted(&rows, &columns, Some((0, false)), false), [1, 0, 2]);
    assert_eq!(sorted(&rows, &columns, Some((0, true)), false), [2, 0, 1]);
    assert_eq!(sorted(&rows, &columns, Some((1, false)), false), [1, 0, 2]);
    assert_eq!(sorted(&rows, &columns, Some((1, true)), false), [2, 0, 1]);
}

#[test]
fn a_table_shows_its_rows_and_reports_a_click() {
    let mut harness = view_harness(Table, ViewBench::new(brand_collection()), size());
    for title in ["Honolulu shoreline reference", "App icon", "Primary logo"] {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, title)
                .is_some()
        );
    }
    harness
        .get_by_role_and_label(Role::Button, "App icon")
        .click();
    harness.run_ok();
    let clicked: Vec<_> = harness
        .state()
        .responses
        .iter()
        .filter_map(|r| r.clicked.clone())
        .collect();
    assert_eq!(clicked, ["brand_asset/icon"]);
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.hovered.as_deref() == Some("brand_asset/icon"))
    );
}

#[test]
fn a_garbled_saved_sort_is_no_sort() {
    for garbled in [
        json!([]),
        json!(["not a column"]),
        json!([0]),
        json!([0, "up"]),
    ] {
        let mut bench = ViewBench::new(brand_collection());
        bench.state = json!({ "sort": garbled });
        let harness = view_harness(Table, bench, size());
        assert!(
            harness
                .query_by_role_and_label(Role::Button, "App icon")
                .is_some()
        );
    }
}

#[test]
fn dropping_a_dragged_row_over_nothing_reorders_nothing() {
    let mut bench = ViewBench::new(brand_collection());
    bench.needs.reorder = true;
    let mut harness = view_harness(Table, bench, size());
    let from = harness
        .get_by_role_and_label(Role::Button, "Honolulu shoreline reference")
        .rect()
        .center();
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_ok();
    // Away from every row, then released.
    let away = egui::pos2(from.x, from.y + 300.0);
    for step in 1..=4 {
        harness.hover_at(from + (away - from) * (step as f32 / 4.0));
        harness.run_ok();
    }
    harness.drop_at(away);
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .all(|response| response.reorder.is_none())
    );
}

#[test]
fn the_selected_rows_are_marked() {
    let mut bench = ViewBench::new(brand_collection());
    bench.selected = vec!["brand_asset/logo".into()];
    let harness = view_harness(Table, bench, size());
    let on = harness.get_by_role_and_label(Role::Button, "Primary logo");
    assert_eq!(
        on.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
}

#[test]
fn a_header_click_sorts_and_a_second_click_reverses() {
    let bench = ViewBench::new(brand_collection()).props(json!({"columns": ["title"]}));
    let mut harness = view_harness(Table, bench, size());
    let first_row = |harness: &egui_kittest::Harness<'static, ViewBench>| {
        let mut rows: Vec<_> = harness
            .query_all_by_role(Role::Button)
            .filter(|node| node.accesskit_node().toggled().is_some())
            .map(|node| {
                (
                    node.rect().top() as i32,
                    node.accesskit_node().label().unwrap(),
                )
            })
            .collect();
        rows.sort();
        rows[0].1.clone()
    };
    assert_eq!(first_row(&harness), "Honolulu shoreline reference");
    harness.get_by_role_and_label(Role::Button, "Title").click();
    harness.run_ok();
    assert_eq!(first_row(&harness), "App icon");
    harness.get_by_role_and_label(Role::Button, "Title").click();
    harness.run_ok();
    assert_eq!(first_row(&harness), "Primary logo");
}

#[test]
fn an_empty_table_unsupported_pending_and_empty_slices_say_so() {
    let harness = view_harness(
        Table,
        ViewBench::new(ModelSlice::Collection { items: Vec::new() }),
        size(),
    );
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = view_harness(
        Table,
        ViewBench::new(ModelSlice::Value { value: json!(1) }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.table cannot show a value")
            .is_some()
    );
    let harness = view_harness(Table, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
}

#[test]
fn a_row_drags_to_a_new_place_when_arranging_is_attached() {
    let mut bench = ViewBench::new(brand_collection());
    bench.needs.reorder = true;
    let mut harness = view_harness(Table, bench, size());
    let from = harness
        .get_by_role_and_label(Role::Button, "Honolulu shoreline reference")
        .rect()
        .center();
    let to = harness
        .get_by_role_and_label(Role::Button, "Primary logo")
        .rect()
        .center();
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_ok();
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_ok();
    }
    harness.drop_at(to);
    harness.run_ok();
    let reorder = harness
        .state()
        .responses
        .iter()
        .find_map(|response| response.reorder.clone())
        .expect("a reorder was reported");
    assert_eq!(reorder.key, "brand_asset/honolulu");
    assert_eq!(reorder.to, 2);
}

#[test]
fn a_narrow_table_cuts_its_cells_instead_of_overflowing() {
    let bench = ViewBench::new(brand_collection());
    let harness = view_harness(Table, bench, egui::vec2(180.0, 300.0));
    let right = harness
        .query_all_by_role(Role::Button)
        .map(|node| node.rect().right())
        .fold(0.0_f32, f32::max);
    assert!(right <= 181.0, "{right}");
}

#[test]
fn a_table_filling_its_pane_runs_to_the_bottom_and_others_stop_at_their_rows() {
    // Filling a room with an end: as tall as the room, however few rows.
    assert_eq!(rows_height(true, 500.0, 3), (500.0, 500.0));
    assert_eq!(rows_height(true, 10.0, 3), (ROW, ROW));
    // Not filling, or no end to the room: its rows, up to the most.
    assert_eq!(rows_height(false, 500.0, 3), (MAX_ROWS_HEIGHT, 3.0 * ROW));
    assert_eq!(
        rows_height(true, f32::INFINITY, 100),
        (MAX_ROWS_HEIGHT, MAX_ROWS_HEIGHT)
    );
    // Drawn filling, it still shows its rows from the top.
    let mut bench = ViewBench::new(brand_collection());
    bench.fill = true;
    let harness = view_harness(Table, bench, egui::vec2(520.0, 400.0));
    assert!(harness.query_by_label("App icon").is_some());
}

#[test]
fn headers_keep_their_width_when_the_others_can_spare_it() {
    // The second column is under its header's width: the first, with
    // room to spare, gives it what it lacks.
    let widths = keep_floors(&[200.0, 30.0], &[50.0, 60.0]);
    assert_eq!(widths, vec![170.0, 60.0]);
    // Nothing short: as they were.
    assert_eq!(
        keep_floors(&[100.0, 80.0], &[50.0, 60.0]),
        vec![100.0, 80.0]
    );
    // Not enough to spare: as they were.
    assert_eq!(keep_floors(&[55.0, 30.0], &[50.0, 60.0]), vec![55.0, 30.0]);
}

#[test]
fn a_table_needs_its_cells_whole_within_reason_and_its_columns_readable_at_least() {
    let frame = 2.0 * (INSET + 1.0) + 1.0;
    // Narrow columns: what keeps them all readable.
    assert_eq!(least_width(&[10.0]), MIN_LEAD + frame);
    assert_eq!(least_width(&[]), MIN_LEAD + frame);
    assert_eq!(
        least_width(&[10.0; 5]) - least_width(&[10.0]),
        4.0 * MIN_COLUMN
    );
    // Wide ones: their texts whole, each up to FULL_COLUMN.
    assert_eq!(least_width(&[150.0, 90.0]), 240.0 + frame);
    assert_eq!(least_width(&[1000.0, 90.0]), FULL_COLUMN + 90.0 + frame);
}

#[test]
fn a_narrow_table_shrinks_its_columns_and_leaves_out_the_last_only_when_unreadable() {
    // Room for all at their least: all show, cut short.
    assert_eq!(columns_that_fit(4, MIN_LEAD + 3.0 * MIN_COLUMN), 4);
    // Less: the last go first.
    assert_eq!(columns_that_fit(4, MIN_LEAD + 2.5 * MIN_COLUMN), 3);
    assert_eq!(columns_that_fit(4, MIN_LEAD + 10.0), 1);
    // The first always shows; no columns is none.
    assert_eq!(columns_that_fit(4, 10.0), 1);
    assert_eq!(columns_that_fit(0, 500.0), 0);
    // A side pane's list of four keeps all four, headers cut short.
    let bench = || {
        ViewBench::new(brand_collection()).props(json!({
            "columns": ["title", "type", "rights_notes", "part_status:content"]
        }))
    };
    let harness = view_harness(Table, bench(), egui::vec2(300.0, 300.0));
    assert!(harness.query_by_label("Title").is_some());
    assert!(harness.query_by_label("Content status").is_some());
    // Too narrow to read four: what each row is and where it stands are
    // kept, the rest left out, and said when a row is hovered.
    let mut harness = view_harness(Table, bench(), egui::vec2(200.0, 300.0));
    assert!(harness.query_by_label("Title").is_some());
    assert!(harness.query_by_label("Content status").is_some());
    assert!(harness.query_by_label("Rights notes").is_none());
    harness.get_by_label("Primary logo").hover();
    harness.run_ok();
    assert!(harness.query_by_label_contains("Rights notes: ").is_some());
    // What the hover tells is the row's value too, for a reader or a
    // headless listing; a row showing whole has none.
    let value = |harness: &egui_kittest::Harness<'static, ViewBench>, row: &str| {
        harness.get_by_label(row).accesskit_node().value()
    };
    let told = value(&harness, "Primary logo").unwrap_or_default();
    assert!(told.ends_with("Rights notes: Ours"), "{told:?}");
    let wide = view_harness(Table, bench(), egui::vec2(900.0, 300.0));
    assert_eq!(value(&wide, "Primary logo"), None);
    // Sorted by a column left out: sorted still, no header marked.
    let mut sorted = bench();
    sorted.state = json!({"sort": [2, true]});
    let shown = view_harness(Table, sorted, egui::vec2(200.0, 300.0));
    assert!(shown.query_by_label("Content status").is_some());
    // A click on a kept header sorts by that column, as all columns count.
    harness.get_by_label("Content status").click();
    harness.run_ok();
    assert_eq!(harness.state().state["sort"], json!([3, false]));
}

#[test]
fn a_narrow_table_keeps_what_a_row_is_then_where_it_stands() {
    let columns: Vec<Column> = [
        "title",
        "theme",
        "order",
        "fly_goal",
        "part_status:tilemap",
        "status",
    ]
    .iter()
    .map(|spec| Column {
        spec: (*spec).to_owned(),
        header: (*spec).to_owned(),
        unit: None,
        numeric: false,
        size_unit: None,
        files: false,
        default: None,
        lead: false,
        own: false,
        said: BTreeMap::new(),
        held: Held::Plain,
    })
    .collect();
    assert_eq!(kept_columns(&columns, 3), [0, 4, 5]);
    assert_eq!(kept_columns(&columns, 4), [0, 1, 4, 5]);
    assert_eq!(kept_columns(&columns, 9), [0, 1, 2, 3, 4, 5]);
    assert_eq!(kept_columns(&columns, 1), [0]);
    assert!(kept_columns(&[], 3).is_empty());
    let item = crate::tests::item("level", "one", json!({"title": "One", "fly_goal": 3}));
    assert_eq!(
        rest_of(&item, &columns[3..5]),
        "fly_goal: 3\npart_status:tilemap: not made yet"
    );
}

#[test]
fn a_cell_cut_short_shows_whole_on_hover() {
    // Live run 11's Build Progress Decisions: "One setup note before I
    // propose: Godot isn't in the installed tools check_envir..." could not
    // be read anywhere.
    let long = "One setup note before I propose: Godot isn't in the installed tools \
                check_environment knows, so I will ask before running it.";
    let decision = item(
        "decision",
        "d1",
        json!({"summary": long, "status": "accepted"}),
    );
    let bench = ViewBench::new(ModelSlice::Collection {
        items: vec![decision.clone()],
    })
    .props(json!({"columns": ["summary", "status"]}));
    let mut harness = view_harness(Table, bench, egui::vec2(420.0, 300.0));
    let row = harness.get_by_role_and_label(Role::Button, long).rect();
    harness.hover_at(row.center());
    for _ in 0..90 {
        harness.step();
    }
    assert!(
        harness.query_by_role_and_label(Role::Label, long).is_some(),
        "the whole summary on hover"
    );
    // A cell that fits says nothing more.
    let columns = columns_of(&["summary", "status"]);
    assert_eq!(row_hover(&decision, &[], &columns[2..]), None);
    assert_eq!(
        row_hover(&decision, &[&columns[0]], &columns[1..]).as_deref(),
        Some(format!("{long}\nstatus: accepted").as_str())
    );
}

#[test]
fn a_title_an_item_shortened_shows_its_whole_line_on_hover() {
    // Live run 16's Decisions & Chats: a conversation's opening message,
    // cut in its title, could be read nowhere.
    let whole = "One setup note before I propose: Godot isn't in the installed tools.";
    let chat = item(
        "conversation",
        "c1",
        json!({"title": "\u{201c}One setup note before I propose:\u{2026}\u{201d}", "opening": whole}),
    );
    let columns = columns_of(&["title"]);
    assert_eq!(row_hover(&chat, &[], &columns[1..]).as_deref(), Some(whole));
    // Once, even when its cell is the one cut.
    let bare = item(
        "conversation",
        "c2",
        json!({"title": whole, "opening": whole}),
    );
    assert_eq!(
        row_hover(&bare, &[&columns[0]], &columns[1..]).as_deref(),
        Some(whole)
    );
}

/// A theme whose sound, there as made, no longer meets the 4 s its item
/// asks now.
fn out_of_date_theme() -> SliceItem {
    let mut theme = item("tune", "theme", json!({"title": "Theme", "seconds": 4}));
    let mut sound = panel_spec::slice::SlicePart::made("sound", "music/theme.wav", "audio/wav");
    sound.status = PartStatus::Stale;
    theme.parts.push(sound);
    let mut spec =
        crate::tests::contracts::spec(panel_spec::contract::Contract::Audio, json!({"seconds": 4}));
    spec.unmet = vec![
        panel_spec::contract::ContractError::new(
            "",
            "a sound of about 4 s (within 10%, 3.6-4.4 s)",
            "one of 2.0 s",
        )
        .fix("make it again at the spec's length"),
    ];
    theme.specs.insert("sound".to_owned(), spec);
    theme
}

#[test]
fn a_row_s_hover_says_where_in_the_file_each_problem_is() {
    let mut theme = out_of_date_theme();
    let spec = theme.specs.get_mut("sound").unwrap();
    spec.unmet.push(panel_spec::contract::ContractError::new(
        "/grid/0/1",
        "a tile of the set",
        "\"lava\"",
    ));
    let columns = columns_of(&["title", "part_status:sound"]);
    let said = out_of_date(&theme, &columns);
    assert_eq!(said.len(), 1, "{said:?}");
    // About the whole file: as it reads now; about a place: the place.
    assert!(
        said[0].ends_with(
            "found one of 2.0 s; at /grid/0/1: expected a tile of the set, found \"lava\""
        ),
        "{said:?}"
    );
}

#[test]
fn a_row_out_of_date_says_why_on_hover() {
    let theme = out_of_date_theme();
    let columns = columns_of(&["title", "part_status:sound", "part_status:art"]);
    let why = "Sound is out of date: expected a sound of about 4 s (within 10%, 3.6-4.4 s), \
               found one of 2.0 s";
    assert_eq!(out_of_date(&theme, &columns), [why]);
    assert_eq!(cell(&theme, "part_status:sound"), "out of date");
    // A part that reads otherwise, a slot with no spec, or none shown:
    // nothing.
    let mut being_made = theme.clone();
    being_made.parts[0].status = PartStatus::Pending;
    assert!(out_of_date(&being_made, &columns).is_empty());
    let mut no_spec = theme.clone();
    no_spec.specs.clear();
    assert!(out_of_date(&no_spec, &columns).is_empty());
    assert!(out_of_date(&theme, &columns[..1]).is_empty());
    let bench = ViewBench::new(ModelSlice::Collection { items: vec![theme] })
        .props(json!({"columns": ["title", "part_status:sound"]}));
    let mut harness = view_harness(Table, bench, egui::vec2(700.0, 300.0));
    let row = harness.get_by_role_and_label(Role::Button, "Theme").rect();
    harness.hover_at(row.center());
    for _ in 0..90 {
        harness.step();
    }
    assert!(
        harness.query_by_role_and_label(Role::Label, why).is_some(),
        "why, on hover"
    );
}

/// Columns of `specs`, each headed by its spec.
fn columns_of(specs: &[&str]) -> Vec<Column> {
    specs
        .iter()
        .map(|spec| Column {
            spec: (*spec).to_owned(),
            header: (*spec).to_owned(),
            unit: None,
            numeric: false,
            size_unit: None,
            files: false,
            default: None,
            lead: false,
            own: false,
            said: BTreeMap::new(),
            held: Held::Plain,
        })
        .collect()
}

#[test]
fn a_number_in_a_unit_reads_in_it_and_bytes_as_a_size() {
    // Live run 10's Godot table listed files' sizes as bare byte counts.
    let files = vec![
        item(
            "file",
            "a.gd",
            json!({"title": "a.gd", "size": 2752, "speed": 4}),
        ),
        item(
            "file",
            "b.gd",
            json!({"title": "b.gd", "size": 417, "speed": 2}),
        ),
    ];
    let schema = json!({"type": "object", "properties": {
        "title": {"type": "string"},
        "size": {"type": "integer", "format": "unit:bytes"},
        "speed": {"type": "number", "format": "unit:tiles per second"},
    }});
    let columns = with_units(
        ["title", "size", "speed"]
            .map(|spec| Column {
                spec: spec.to_owned(),
                header: humanize(spec),
                unit: None,
                numeric: false,
                size_unit: None,
                files: false,
                default: None,
                lead: false,
                own: false,
                said: BTreeMap::new(),
                held: Held::Plain,
            })
            .to_vec(),
        Some(&schema),
    );
    let texts: Vec<String> = columns.iter().map(|c| shown(&files[0], c)).collect();
    assert_eq!(texts, ["a.gd", "2.7 KB", "4 tiles per second"]);
    assert_eq!(shown(&files[1], &columns[1]), "417 bytes");
    // Sorting is by the number still.
    assert_eq!(sorted(&files, &columns, Some((1, false)), false), [1, 0]);
    // A unit on a value that is not a number is left out.
    let odd = item("file", "c", json!({"size": "big"}));
    assert_eq!(shown(&odd, &columns[1]), "big");
    assert_eq!(with_units(columns.clone(), None), columns);
    assert_eq!(human_size(1_500_000), "1.4 MB");
    assert_eq!(human_size(1), "1 byte");
    assert_eq!(human_size(3_000_000_000), "2.8 GB");
}

#[test]
fn a_files_name_says_its_folder() {
    // Live run 12's Playtest list read "player.gd", "level_1.tscn": which
    // folder each was in, it never said.
    let player = item(
        "file",
        "scripts/player.gd",
        json!({"name": "player.gd", "path": "scripts/player.gd"}),
    );
    assert_eq!(cell(&player, "name"), "scripts/player.gd");
    let top = item(
        "file",
        "project.godot",
        json!({"name": "project.godot", "path": "project.godot"}),
    );
    assert_eq!(cell(&top, "name"), "project.godot");
    // Another kind's name, or a name that isn't its path's, is as it is.
    let other = item("doc", "a", json!({"name": "a.md", "path": "docs/a.md"}));
    assert_eq!(cell(&other, "name"), "a.md");
    let renamed = item("file", "x", json!({"name": "Main", "path": "src/main.rs"}));
    assert_eq!(cell(&renamed, "name"), "Main");
}

#[test]
fn tasks_are_listed_newest_first_until_sorted() {
    // Live run 12's Playtest task list led with its setup's "Design the
    // ... agent" tasks, the oldest. Task ids are made in time order.
    let tasks = vec![
        item(
            "task",
            "task_0001",
            json!({"title": "Design the Pixel Artist agent"}),
        ),
        item("task", "task_0002", json!({"title": "Build scenes"})),
        item("task", "task_0003", json!({"title": "Fix the hop"})),
    ];
    let columns = columns_of(&["title"]);
    assert_eq!(sorted(&tasks, &columns, None, false), [2, 1, 0]);
    assert_eq!(sorted(&tasks, &columns, Some((0, false)), false), [1, 0, 2]);
    // Other kinds keep the order given.
    let mut mixed = tasks.clone();
    mixed.push(item("file", "a", json!({"title": "A"})));
    assert_eq!(sorted(&mixed, &columns, None, false), [0, 1, 2, 3]);
}

fn files_table() -> ModelSlice {
    ModelSlice::Collection {
        items: vec![
            item("file", "a", json!({"title": "main.gd", "size": 2752})),
            item("file", "b", json!({"title": "player.gd", "size": 417})),
        ],
    }
}

#[test]
fn a_number_or_size_column_is_numeric_by_its_field_or_its_values() {
    let schema = json!({"type": "object", "properties": {
        "title": {"type": "string"},
        "size": {"type": "integer", "format": "unit:bytes"},
        "speed": {"type": "number"},
        "owner": {"type": "string"},
    }});
    let columns = with_units(
        columns_of(&["title", "size", "speed", "owner"]),
        Some(&schema),
    );
    let flags: Vec<bool> = columns.iter().map(|c| c.numeric).collect();
    assert_eq!(flags, [false, true, true, false]);
    // With no schema, a column of numbers only is numeric; a gap is not.
    let ModelSlice::Collection { items } = files_table() else {
        unreachable!()
    };
    let marked = with_numbers(columns_of(&["title", "size", "gone"]), &items);
    let flags: Vec<bool> = marked.iter().map(|c| c.numeric).collect();
    assert_eq!(flags, [false, true, false]);
}

#[test]
fn numeric_columns_keep_their_width_and_text_takes_the_rest() {
    // Name 100 and size 60 in 400: the size stays 60.
    let widths = share_numeric(&[100.0, 60.0], &[false, true], 400.0, 56.0);
    assert_eq!(widths, [340.0, 60.0]);
    // All text, or all numbers: shared as before.
    assert_eq!(
        share_numeric(&[100.0, 100.0], &[false, false], 400.0, 56.0),
        [200.0, 200.0]
    );
    assert_eq!(
        share_numeric(&[100.0, 100.0], &[true, true], 400.0, 56.0),
        [200.0, 200.0]
    );
    // Crowded: the usual sharing.
    assert_eq!(
        share_numeric(&[300.0, 60.0], &[false, true], 200.0, 56.0),
        share_leading(&[300.0, 60.0], 200.0, 56.0)
    );
}

#[test]
fn a_numeric_cell_is_flush_right_and_a_text_cell_after_its_padding() {
    let mut column = columns_of(&["size"]).remove(0);
    assert_eq!(aligned(&column, 10.0, 100.0, 30.0, 0.0), 10.0 + PAD);
    column.numeric = true;
    assert_eq!(
        aligned(&column, 10.0, 100.0, 30.0, 0.0),
        10.0 + 100.0 - PAD - 30.0
    );
    // A gutter keeps it clear of the scroll bar.
    assert_eq!(
        aligned(&column, 10.0, 100.0, 30.0, GUTTER),
        10.0 + 100.0 - PAD - GUTTER - 30.0
    );
    // Wider than the cell: no further left than its padding.
    assert_eq!(aligned(&column, 10.0, 100.0, 300.0, GUTTER), 10.0 + PAD);
}

#[test]
fn a_files_table_shows_a_narrow_right_aligned_size_column_and_its_caption() {
    let bench = ViewBench::new(files_table()).props(json!({
        "columns": ["title", "size"],
        "caption": "Owner unavailable: the file kind has no owner field"
    }));
    let harness = view_harness(Table, bench, size());
    let name = harness
        .get_by_role_and_label(Role::Button, "main.gd")
        .rect();
    let header = harness.get_by_role_and_label(Role::Button, "Size").rect();
    // The size column is narrow: it starts well right of the middle, and
    // the name column is the wide one.
    assert!(header.left() > name.left() + 300.0, "{header:?}");
    assert!(header.width() < 120.0, "{header:?}");
    assert!(
        harness
            .query_by_label_contains("Owner unavailable: the file kind has no owner field")
            .is_some()
    );
    // Without a caption, no note.
    let bare = ViewBench::new(files_table()).props(json!({"columns": ["title", "size"]}));
    let harness = view_harness(Table, bare, size());
    assert!(
        harness
            .query_by_label_contains("Owner unavailable")
            .is_none()
    );
}

#[test]
fn a_numeric_last_column_keeps_a_gutter_and_the_badge_goes_left_of_it() {
    let mut columns = columns_of(&["title", "size"]);
    columns[1].numeric = true;
    assert_eq!(right_gutter(&columns, 0), 0.0);
    assert_eq!(right_gutter(&columns, 1), GUTTER);
    // A numeric column that is not last keeps none.
    columns.push(columns_of(&["status"]).remove(0));
    assert_eq!(right_gutter(&columns, 1), 0.0);
    // The running badge sits left of a numeric last column, never on it.
    assert_eq!(badge_inset(&columns, &[200.0, 80.0, 90.0]), 0.0);
    assert_eq!(badge_column(&columns), 2);
    columns.pop();
    assert_eq!(badge_inset(&columns, &[200.0, 80.0]), 80.0);
    assert_eq!(badge_inset(&[], &[]), 0.0);
    // Its column's text stops short of it: the one before the number.
    assert_eq!(badge_column(&columns), 0);
    assert_eq!(badge_column(&columns[1..]), 0);
    assert_eq!(badge_column(&[]), 0);
}

#[test]
fn a_column_of_sizes_reads_in_one_unit() {
    let files = vec![
        item("file", "a", json!({"title": "a", "size": 2_752_000})),
        item("file", "b", json!({"title": "b", "size": 417})),
        item("file", "c", json!({"title": "c", "size": 18_874_368})),
        item("file", "d", json!({"title": "d"})),
    ];
    let mut columns = columns_of(&["title", "size"]);
    columns[1].unit = Some("bytes".to_owned());
    let columns = with_sizes(columns, &files);
    assert_eq!(columns[0].size_unit, None);
    assert_eq!(columns[1].size_unit, Some(2));
    let texts: Vec<String> = files.iter().map(|f| shown(f, &columns[1])).collect();
    assert_eq!(texts, ["2.6 MB", "<0.1 MB", "18.0 MB", ""]);
    // Small files stay in bytes, mid-size in KB.
    let few = [
        item("file", "x", json!({"size": 1})),
        item("file", "y", json!({"size": 900})),
    ];
    let mut one = columns_of(&["size"]);
    one[0].unit = Some("bytes".to_owned());
    let one = with_sizes(one, &few);
    assert_eq!(shown(&few[0], &one[0]), "1 byte");
    assert_eq!(shown(&few[1], &one[0]), "900 bytes");
    assert_eq!(in_unit(2048.0, 1), "2.0 KB");
    assert_eq!(in_unit(3.0 * 1024.0 * 1024.0 * 1024.0, 3), "3.0 GB");
    assert_eq!(unit_of(0.0), 0);
    assert_eq!(unit_of(5_000_000_000_000.0), 3);
    // No data: bytes.
    let none = with_sizes(columns_of(&["size"]), &[]);
    assert_eq!(none[0].size_unit, None);
}

const NOTE: &str = "Owner unavailable: the file kind has no owner field";

#[test]
fn a_caption_of_a_filling_table_stays_inside_its_pane() {
    let mut bench = ViewBench::new(files_table()).props(json!({
        "columns": ["title", "size"],
        "caption": NOTE
    }));
    bench.fill = true;
    let harness = view_harness(Table, bench, size());
    let note = harness.get_by_label_contains(NOTE).rect();
    assert!(note.bottom() <= size().y + 0.5, "{note:?}");
    let row = harness
        .get_by_role_and_label(Role::Button, "main.gd")
        .rect();
    assert!(note.top() >= row.bottom(), "{note:?} {row:?}");
}

#[test]
fn a_caption_shows_with_no_rows_and_in_every_state() {
    let props = json!({"columns": ["title"], "caption": NOTE});
    let states = [
        ModelSlice::Collection { items: Vec::new() },
        ModelSlice::Pending,
        ModelSlice::Empty {
            hint: "Nothing here".to_owned(),
        },
        ModelSlice::Collection { items: items() },
    ];
    for slice in states {
        let harness = view_harness(Table, ViewBench::new(slice).props(props.clone()), size());
        assert!(harness.query_by_label_contains(NOTE).is_some());
    }
    // All rows filtered out by `extensions` is an empty table, with its note.
    let filtered = json!({"extensions": ["zzz"], "caption": NOTE});
    let bench = ViewBench::new(files_table()).props(filtered);
    let harness = view_harness(Table, bench, size());
    assert!(harness.query_by_label_contains(NOTE).is_some());
    // A blank caption draws nothing, and takes no room.
    let blank = ViewBench::new(files_table()).props(json!({"caption": "   "}));
    let harness = view_harness(Table, blank, size());
    assert!(harness.query_by_label_contains("   ").is_none());
}

#[test]
fn an_empty_tables_caption_is_drawn_under_its_empty_state_in_the_window() {
    // The look's screenshot is a 1200x800 window: the caption under "No
    // enemies yet" is in it, whole, alone in its pane or beside another.
    const ENEMIES: &str = r#"
panel_id: enemies
title: Enemies
layout: { split: { direction: horizontal, ratio: 0.5, a: list, b: notes } }
components:
  - slot: list
    component: view.table
    bind: { items: [enemy] }
    props: { columns: [name, speed], caption: "Speeds are in tiles per second." }
  - slot: notes
    component: view.table
    bind: { items: [enemy] }
    props: { caption: "Every enemy, as the game loads it." }
"#;
    let size = egui::vec2(1200.0, 800.0);
    let harness = crate::tests::panel_harness(
        crate::tests::view_of(ENEMIES, None),
        crate::tests::FakeHost::default(),
        size,
    );
    let empty: Vec<egui::Rect> = harness
        .get_all_by_label("No enemies yet")
        .map(|node| node.rect())
        .collect();
    assert_eq!(empty.len(), 2);
    for (caption, hint) in [
        ("Speeds are in tiles per second.", empty[0]),
        ("Every enemy, as the game loads it.", empty[1]),
    ] {
        let note = harness.get_by_label(caption).rect();
        assert!(note.top() >= hint.bottom(), "{note:?} under {hint:?}");
        assert!(
            note.bottom() <= size.y && note.right() <= size.x,
            "{note:?}"
        );
    }
}

#[test]
fn a_files_table_without_columns_leads_with_the_path_and_names_by_it() {
    let mut host = crate::tests::FakeHost::default();
    host.schemas.insert(
        "file".into(),
        json!({"type": "object", "properties": {
            "path": {"type": "string"},
            "name": {"type": "string"},
            "size": {"type": "integer", "format": "unit:bytes"}
        }}),
    );
    host.extends.insert("script".into(), "file".into());
    host.schemas
        .insert("script".into(), host.schemas["file"].clone());
    let theme = crate::theme::Theme::default();
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        linked: None,
        theme: &theme,
        host: &host,
        id: egui::Id::unique("auto files"),
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        fill: false,
        alone: false,
        screen: None,
        kind: Some("script"),
    };
    let scripts = vec![item(
        "script",
        "scripts/player.gd",
        json!({"path": "scripts/player.gd", "name": "player.gd", "size": 10}),
    )];
    // No columns named: the path leads, never a title beside it, and from
    // the binding, so an empty table has the same columns.
    let auto = columns_for(&props(json!({})), &cx, &scripts);
    let specs: Vec<&str> = auto.iter().map(|c| c.spec.as_str()).collect();
    assert_eq!(specs, ["path", "size"]);
    let empty = columns_for(&props(json!({})), &cx, &[]);
    assert_eq!(empty, auto);
    // A kind extending file names a file by its path, in cells and in
    // sorting.
    let named = columns_for(&props(json!({"columns": ["name", "size"]})), &cx, &scripts);
    assert!(named.iter().all(|column| column.files));
    assert_eq!(shown(&scripts[0], &named[0]), "scripts/player.gd");
    let both = vec![
        scripts[0].clone(),
        item(
            "script",
            "a/zed.gd",
            json!({"path": "a/zed.gd", "name": "zed.gd", "size": 5}),
        ),
    ];
    assert_eq!(sorted(&both, &named, Some((0, false)), false), [1, 0]);
}

#[test]
fn a_kind_extending_task_is_listed_newest_first() {
    let jobs = vec![
        item("job", "task_0001", json!({"title": "Old"})),
        item("job", "task_0002", json!({"title": "New"})),
    ];
    let columns = columns_of(&["title"]);
    assert_eq!(sorted(&jobs, &columns, None, false), [0, 1]);
    assert_eq!(sorted(&jobs, &columns, None, true), [1, 0]);
    let mut host = crate::tests::FakeHost::default();
    host.extends.insert("job".into(), "task".into());
    let theme = crate::theme::Theme::default();
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        linked: None,
        theme: &theme,
        host: &host,
        id: egui::Id::unique("jobs"),
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        fill: false,
        alone: false,
        screen: None,
        kind: Some("job"),
    };
    assert!(bound_to(&cx, TASK_KIND));
    assert!(!bound_to(&cx, FILE_KIND));
}

#[test]
fn a_caption_under_a_scrolled_table_in_a_vertical_split_stays_in_the_window() {
    // The third component of a vertical split, under a table long enough
    // to scroll: its caption is still drawn whole in the look's window.
    const STACKED: &str = r#"
panel_id: stacked
title: Stacked
layout:
  split:
    direction: vertical
    ratio: 0.5
    a: assets
    b: { split: { direction: vertical, ratio: 0.5, a: notes, b: enemies } }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
  - slot: notes
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title, type] }
  - slot: enemies
    component: view.table
    bind: { items: [enemy] }
    props: { columns: [name, speed], caption: "Speeds are in tiles per second." }
"#;
    let mut host = crate::tests::FakeHost::brand();
    for n in 0..60 {
        let more = item(
            "brand_asset",
            &format!("extra-{n:02}"),
            json!({"title": format!("Extra {n}"), "type": "photo"}),
        );
        host.items.insert(more.key.clone(), more);
    }
    let size = egui::vec2(1200.0, 800.0);
    let harness = crate::tests::panel_harness(crate::tests::view_of(STACKED, None), host, size);
    let note = harness
        .get_by_label("Speeds are in tiles per second.")
        .rect();
    let empty = harness.get_by_label("No enemies yet").rect();
    assert!(note.top() >= empty.bottom(), "{note:?} under {empty:?}");
    assert!(
        note.bottom() <= size.y && note.right() <= size.x,
        "the caption is pushed out of the window: {note:?}"
    );
}

#[test]
fn a_slots_status_is_that_of_the_part_a_view_of_it_shows() {
    use panel_spec::slice::SlicePart;
    // A sprite as recorded: the index and the key made, the sheet not.
    let mut sprite = item("character", "a", json!({}));
    let mut index = SlicePart::made("sprite", "a.json", "application/json");
    index.value = Some(json!({"sheet": "a.png"}));
    sprite.parts.push(index);
    sprite
        .parts
        .push(SlicePart::made("sprite", "a-key.png", "image/png"));
    let mut sheet = SlicePart::made("sprite", "a.png", "image/png");
    sheet.status = PartStatus::Missing;
    sprite.parts.push(sheet);
    let key = item("character", "b", json!({}));
    assert_eq!(cell(&key, "part_status:sprite"), "not made yet");
    // The sheet is what the slot shows, though two files before it are made.
    let shown = sprite.media_part("sprite").unwrap().status;
    assert_eq!(shown, PartStatus::Missing);
    assert_ne!(cell(&sprite, "part_status:sprite"), "made");
}

#[test]
fn a_row_with_nothing_in_its_leading_cell_is_called_by_its_title() {
    // A theme saved with a title and no name, under a table led by name.
    let theme = item("theme", "dusk", json!({"title": "Dusk", "mood": "calm"}));
    let bare = item("theme", "dawn", json!({"mood": "bright"}));
    let mut bench = ViewBench::new(ModelSlice::Collection {
        items: vec![theme, bare],
    });
    bench.props = json!({"columns": ["name", "mood"]})
        .as_object()
        .cloned()
        .unwrap();
    let harness = view_harness(Table, bench, size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Dusk")
            .is_some()
    );
    // With no title either, the id half of its key.
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "dawn")
            .is_some()
    );
}

#[test]
fn a_cell_of_an_unset_field_shows_what_the_form_shows() {
    let hero = item("hero", "ann", json!({"title": "Ann"}));
    let mut bench = ViewBench::new(ModelSlice::Item { item: hero.clone() });
    bench.host.schemas.insert(
        "hero".into(),
        json!({"type": "object", "properties": {
            "title": {"type": "string"},
            "hp": {"type": "integer", "default": 100, "format": "unit:hp"}
        }}),
    );
    let theme = crate::theme::Theme::default();
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        linked: None,
        theme: &theme,
        host: &bench.host,
        id: egui::Id::unique("t"),
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        fill: false,
        alone: false,
        screen: None,
        kind: Some("hero"),
    };
    let items = std::slice::from_ref(&hero);
    let columns = columns_for(&props(json!({"columns": ["title", "hp"]})), &cx, items);
    assert_eq!(shown(&hero, &columns[1]), "100 hp");
    let set = item("hero", "bob", json!({"title": "Bob", "hp": 7}));
    assert_eq!(shown(&set, &columns[1]), "7 hp");
    // The form beside it says the same.
    let harness = view_harness(crate::views::FieldGrid, bench, size());
    assert!(harness.query_by_label("100 hp").is_some());
}

#[test]
fn a_table_told_what_leads_it_puts_no_title_in_front_and_a_kinds_own_field_wins() {
    // A track's `key` is its musical key, and a finding is known by its
    // claim: the built-in columns of those names never stand in for them.
    let mut host = crate::tests::FakeHost::brand();
    host.schemas.insert(
        "track".into(),
        json!({"type": "object", "properties": {
            "claim": {"type": "string"},
            "key": {"enum": ["A minor", "C major"]},
            "kind": {"type": "string"}
        }}),
    );
    let theme = crate::theme::Theme::default();
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        linked: None,
        theme: &theme,
        host: &host,
        id: egui::Id::unique("t"),
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        fill: false,
        alone: false,
        screen: None,
        kind: Some("track"),
    };
    let bass = item(
        "track",
        "bass",
        json!({"claim": "Low end", "key": "A minor"}),
    );
    let unset = item("track", "keys", json!({"claim": "Chords"}));
    let items = [bass.clone(), unset.clone()];
    let specs = |columns: &[Column]| -> Vec<String> {
        columns.iter().map(|column| column.spec.clone()).collect()
    };
    // Led by its claim: no title in front. Told nothing, or a lead it
    // doesn't show, the title leads as ever.
    let led = columns_for(
        &props(json!({"columns": ["claim", "kind"], "lead": "claim"})),
        &cx,
        &items,
    );
    assert_eq!(specs(&led), ["claim", "kind"]);
    for told in [
        json!({"columns": ["claim", "kind"]}),
        json!({"columns": ["claim", "kind"], "lead": "mood"}),
    ] {
        let columns = columns_for(&props(told), &cx, &items);
        assert_eq!(specs(&columns), ["title", "claim", "kind"]);
    }
    // The kind's own key and kind are what their columns show: the value,
    // or nothing where it is unset, never the item's key or kind.
    let own = columns_for(
        &props(json!({"columns": ["claim", "key", "kind"], "lead": "claim"})),
        &cx,
        &items,
    );
    assert!(own[1].own && own[2].own);
    assert_eq!(shown(&bass, &own[1]), "A minor");
    assert_eq!(shown(&unset, &own[1]), "");
    assert_eq!(shown(&unset, &own[2]), "");
    // With no schema to say, an item that holds the field shows it, and
    // one that doesn't its key.
    assert_eq!(cell(&bass, "key"), "A minor");
    assert_eq!(cell(&unset, "key"), "track/keys");
    let kinded = item("track", "x", json!({"kind": "loop"}));
    assert_eq!(cell(&kinded, "kind"), "loop");
    assert_eq!(cell(&bass, "kind"), "track");
    // A kind with no such field keeps the built-in.
    let plain = ViewCx { kind: None, ..cx };
    let asset = item("brand_asset", "a", json!({"title": "A"}));
    let built_in = columns_for(
        &props(json!({"columns": ["key", "title"]})),
        &plain,
        std::slice::from_ref(&asset),
    );
    assert!(!built_in[0].own);
    assert_eq!(shown(&asset, &built_in[0]), "brand_asset/a");
}

/// Levels that link to a tile set and their music, as a list sees them.
fn levels() -> (ViewBench, Vec<SliceItem>) {
    let mut first = item("level", "first", json!({"name": "First Level"}));
    first.refs.insert(
        "tileset".into(),
        vec!["tileset/moonlit".into(), "tileset/gone".into()],
    );
    first.refs.insert("music".into(), vec!["loose".into()]);
    // A field of the link's name is what the row says itself.
    let mut second = item(
        "level",
        "second",
        json!({"name": "Second", "tileset": "Mine"}),
    );
    second
        .refs
        .insert("tileset".into(), vec!["tileset/moonlit".into()]);
    let third = item("level", "third", json!({"name": "Third"}));
    let items = vec![first, second, third];
    let mut bench = ViewBench::new(ModelSlice::Collection {
        items: items.clone(),
    })
    .props(json!({"columns": ["name", "tileset", "music", "part_length:audio"]}));
    let set = item("tileset", "moonlit", json!({"name": "Moonlit Forest"}));
    bench.host.items.insert(set.key.clone(), set);
    bench.host.durations.insert("level/first".into(), 30_640);
    (bench, items)
}

#[test]
fn a_link_s_column_says_the_linked_items_names_and_a_length_column_how_long() {
    // Live: a level's Tileset and Music columns were blank though the
    // level linked to both, and a list of tracks said nothing of how long
    // each runs.
    assert_eq!(length_text(30_640), "0:31");
    assert_eq!(length_text(725_000), "12:05");
    assert_eq!(length_text(3_723_400), "1:02:03");
    assert_eq!(length_text(0), "0:00");

    let (bench, items) = levels();
    let harness = view_harness(Table, bench, size());
    let state = harness.state();
    let theme = crate::theme::Theme::default();
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        linked: None,
        theme: &theme,
        host: &state.host,
        id: egui::Id::unique("t"),
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        fill: false,
        alone: false,
        screen: None,
        kind: None,
    };
    let columns = columns_for(
        &props(json!({"columns": ["name", "tileset", "music", "part_length:audio"]})),
        &cx,
        &items,
    );
    let headers: Vec<&str> = columns.iter().map(|c| c.header.as_str()).collect();
    assert_eq!(headers, ["Name", "Tileset", "Music", "Length"]);
    let row = |at: usize| -> Vec<String> {
        columns
            .iter()
            .map(|column| shown(&items[at], column))
            .collect()
    };
    // A linked item by what it is called; one that is gone, or whose key
    // names no kind, by its id.
    assert_eq!(
        row(0),
        ["First Level", "Moonlit Forest, gone", "loose", "0:31"]
    );
    assert_eq!(row(1), ["Second", "Mine", "", ""]);
    assert_eq!(row(2), ["Third", "", "", ""]);
    // A length is narrow, as a number is.
    assert!(columns[3].numeric && !columns[1].numeric);
    // The table says them.
    let painted: Vec<String> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(painted.iter().any(|text| text == "0:31"), "{painted:?}");
    assert!(
        painted.iter().any(|text| text.starts_with("Moonlit")),
        "{painted:?}"
    );
}
