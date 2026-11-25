use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::EditPolicy;
use serde_json::json;

use super::*;
use crate::tests::{Inputs, ViewBench, item, view_harness};
use crate::view::ViewNeeds;

fn size() -> egui::Vec2 {
    egui::vec2(480.0, 600.0)
}

fn doc(fields: Value) -> ModelSlice {
    ModelSlice::Item {
        item: item("doc", "readme", fields),
    }
}

fn editable(slice: ModelSlice) -> ViewBench {
    let mut bench = ViewBench::new(slice);
    bench.needs = ViewNeeds {
        edits: true,
        ..ViewNeeds::default()
    };
    bench
}

fn edits(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<crate::view::FieldEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.edits.clone())
        .collect()
}

#[test]
fn the_text_is_a_named_field_the_usual_one_or_the_first_string() {
    let props = serde_json::Map::new();
    let none = Props::new(&props);
    assert_eq!(
        text_of(&doc(json!({"body": "B", "text": "T"})), &none).unwrap(),
        "T"
    );
    assert_eq!(text_of(&doc(json!({"notes": "N"})), &none).unwrap(), "N");
    assert_eq!(
        text_of(&doc(json!({"zzz": 1, "other": "O"})), &none).unwrap(),
        "O"
    );
    assert!(text_of(&doc(json!({"zzz": 1})), &none).is_none());
    let mut named = serde_json::Map::new();
    named.insert("field".into(), json!("title"));
    assert_eq!(
        text_of(
            &doc(json!({"title": "Hi", "text": "T"})),
            &Props::new(&named)
        )
        .unwrap(),
        "Hi"
    );
    // A named field the item lacks is empty text.
    named.insert("field".into(), json!("missing"));
    assert_eq!(
        text_of(&doc(json!({"a": "b"})), &Props::new(&named)).unwrap(),
        ""
    );
    assert_eq!(
        text_of(
            &ModelSlice::Field {
                item: "doc/x".into(),
                path: "/body".into(),
                value: json!("from a field"),
            },
            &none
        )
        .unwrap(),
        "from a field"
    );
    assert_eq!(
        text_of(&ModelSlice::Value { value: json!(5) }, &none).unwrap(),
        "5"
    );
    assert_eq!(
        text_of(&ModelSlice::Value { value: json!("v") }, &none).unwrap(),
        "v"
    );
    assert!(text_of(&ModelSlice::Pending, &none).is_none());
}

#[test]
fn markdown_blocks_draw_and_code_draws_as_code() {
    let text = "# Title\n\n## Sub\n\n### Third\n\nSome **bold**, *slanted*, `code`, [a link](http://x) and ![alt](a.png).\n\n- one\n- two\n\n1. first\n\n> quoted\n\n---\n\n```rust\nlet x = 1;\n```\n\n```mermaid\nflowchart LR\n A-->B\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
    let bench = ViewBench::new(doc(json!({"body": text})));
    let harness = view_harness(TextDoc, bench, size());
    assert!(harness.query_by_label("Title").is_some());
    assert!(harness.query_by_label("one").is_some());
    assert!(harness.query_by_label("first").is_some());
    assert!(harness.query_by_label("quoted").is_some());
    assert!(harness.query_by_label("let x = 1;").is_some());
    assert!(
        harness.query_by_label("[alt]").is_some()
            || harness.query_by_label_contains("[alt]").is_some()
    );
    assert!(harness.query_by_label("b").is_some());
    assert!(harness.query_by_label("2").is_some());
    // As code: verbatim, no Markdown.
    let bench =
        ViewBench::new(doc(json!({"body": "# not a heading"}))).props(json!({"language": "rust"}));
    let harness = view_harness(TextDoc, bench, size());
    assert!(harness.query_by_label("# not a heading").is_some());
}

#[test]
fn an_asset_slice_shows_its_items_text_and_a_field_that_is_not_text_shows_as_json() {
    let asset = ModelSlice::Asset {
        item: item("doc", "readme", json!({"body": "From the asset"})),
        slot: "text".into(),
    };
    let harness = view_harness(TextDoc, ViewBench::new(asset), size());
    assert!(harness.query_by_label("From the asset").is_some());
    let number = ModelSlice::Field {
        item: "doc/x".into(),
        path: "/n".into(),
        value: json!(42),
    };
    let harness = view_harness(TextDoc, ViewBench::new(number), size());
    assert!(harness.query_by_label("42").is_some());
}

#[test]
fn a_read_only_document_has_no_tabs_or_inputs() {
    let harness = view_harness(
        TextDoc,
        ViewBench::new(doc(json!({"body": "Words"}))),
        size(),
    );
    assert!(harness.query_by_label("Write").is_none());
    assert!(harness.query_by_role(Role::MultilineTextInput).is_none());
}

#[test]
fn an_editable_document_edits_and_previews() {
    let mut harness = view_harness(TextDoc, editable(doc(json!({"body": "Words"}))), size());
    assert!(harness.query_by_label("Write").is_some());
    harness.get_text_input("Words").focus();
    harness.run_ok();
    harness.get_text_input("Words").type_text("!");
    harness.run_ok();
    assert!(edits(&harness).is_empty());
    // Leaving the box commits it.
    harness.get_by_label("Read").click();
    harness.run_ok();
    let made = edits(&harness);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].item, "doc/readme");
    assert_eq!(made[0].path, "/body");
    assert_eq!(made[0].value, json!("Words!"));
    // The preview shows the text.
    assert!(harness.query_by_role(Role::MultilineTextInput).is_none());
    assert!(
        harness.query_by_label("Words!").is_some() || harness.query_by_label("Words").is_some()
    );
}

#[test]
fn an_unchanged_document_commits_nothing_and_a_new_version_drops_the_draft() {
    let mut harness = view_harness(TextDoc, editable(doc(json!({"body": "Words"}))), size());
    harness.get_text_input("Words").focus();
    harness.run_ok();
    harness.get_by_label("Read").click();
    harness.run_ok();
    assert!(edits(&harness).is_empty());
    harness.get_by_label("Write").click();
    harness.run_ok();
    harness.get_text_input("Words").focus();
    harness.run_ok();
    harness.get_text_input("Words").type_text("?");
    harness.run_ok();
    let bench = harness.state_mut();
    if let ModelSlice::Item { item } = &mut bench.slice {
        item.version = 2;
        item.fields.insert("body".into(), json!("Changed"));
    }
    harness.run_ok();
    assert!(harness.text_input("Changed").is_some());
}

#[test]
fn a_field_slice_edits_its_item_and_a_plain_value_is_read_only() {
    let slice = ModelSlice::Field {
        item: "doc/x".into(),
        path: "/body".into(),
        value: json!("Field text"),
    };
    let mut harness = view_harness(TextDoc, editable(slice), size());
    harness.get_text_input("Field text").focus();
    harness.run_ok();
    harness.get_text_input("Field text").type_text("!");
    harness.run_ok();
    harness.get_by_label("Read").click();
    harness.run_ok();
    assert_eq!(edits(&harness)[0].item, "doc/x");
    let harness = view_harness(
        TextDoc,
        editable(ModelSlice::Value {
            value: json!("Only"),
        }),
        size(),
    );
    assert!(harness.query_by_label("Write").is_none());
}

#[test]
fn a_refused_policy_makes_a_document_read_only() {
    let mut locked = item("doc", "readme", json!({"body": "Words"}));
    locked.policy = EditPolicy::Locked;
    let harness = view_harness(TextDoc, editable(ModelSlice::Item { item: locked }), size());
    assert!(harness.query_by_label("Write").is_none());
}

#[test]
fn empty_pending_and_wrong_slices_say_so() {
    let harness = view_harness(TextDoc, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = view_harness(
        TextDoc,
        ViewBench::new(ModelSlice::Collection { items: Vec::new() }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.text_doc cannot show a list of items")
            .is_some()
    );
}

#[test]
fn a_shown_document_is_parsed_once_not_every_frame() {
    let ctx = egui::Context::default();
    let first = super::parsed(&ctx, "# Title\n\nbody");
    let again = super::parsed(&ctx, "# Title\n\nbody");
    assert!(std::sync::Arc::ptr_eq(&first, &again));
    let other = super::parsed(&ctx, "# Other");
    assert!(!std::sync::Arc::ptr_eq(&first, &other));
    assert_eq!(first.len(), 2);
}

/// The project file `scripts/hop.gd` read as an item, at the version
/// `sha256`, holding `text`.
fn script(text: &str, sha256: &str) -> ModelSlice {
    let mut file = item("file", "scripts/hop.gd", json!({"text": text}));
    let mut part = panel_spec::slice::SlicePart::made("content", "scripts/hop.gd", "text/plain");
    part.sha256 = Some(sha256.into());
    file.parts.push(part);
    ModelSlice::Item { item: file }
}

fn file_edits(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<FileEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.file_edits.clone())
        .collect()
}

/// Focus the input holding `value`, type `more`, and leave it.
fn type_into(harness: &mut egui_kittest::Harness<'static, ViewBench>, value: &str, more: &str) {
    harness.get_text_input(value).focus();
    harness.run_ok();
    if !more.is_empty() {
        harness.get_text_input(value).type_text(more);
        harness.run_ok();
    }
    harness.get_by_label("Read").click();
    harness.run_ok();
    harness.get_by_label("Write").click();
    harness.run_ok();
}

#[test]
fn a_project_file_saves_its_whole_text_from_the_version_it_started_from_once() {
    let bench = editable(script("extends Node", "v1")).props(json!({"language": "gdscript"}));
    let mut harness = view_harness(TextDoc, bench, size());
    harness.get_text_input("extends Node").focus();
    harness.run_ok();
    harness.get_text_input("extends Node").type_text("\n#");
    harness.run_ok();
    // Typed in twice: the draft still starts from the version it began at.
    type_into(&mut harness, "extends Node\n#", " hop");
    let made = file_edits(&harness);
    assert_eq!(
        made,
        [FileEdit {
            item: "file/scripts/hop.gd".into(),
            text: "extends Node\n# hop".into(),
            base_sha256: "v1".into(),
        }]
    );
    assert!(edits(&harness).is_empty());
    // Leaving it again, unchanged since, saves nothing more.
    type_into(&mut harness, "extends Node\n# hop", "");
    assert_eq!(file_edits(&harness).len(), 1);
    // The save lands: the draft is the file, and the next edit starts
    // from the new version.
    harness.state_mut().slice = script("extends Node\n# hop", "v2");
    harness.run_ok();
    type_into(&mut harness, "extends Node\n# hop", "!");
    assert_eq!(file_edits(&harness)[1].base_sha256, "v2");
}

#[test]
fn a_saved_draft_whose_file_moved_on_disk_gives_way_to_the_file() {
    let mut harness = view_harness(TextDoc, editable(script("one", "v1")), size());
    type_into(&mut harness, "one", " two");
    assert_eq!(file_edits(&harness).len(), 1);
    // Refused as stale: the file is what another program wrote.
    harness.state_mut().slice = script("theirs", "v9");
    harness.run_ok();
    assert!(harness.text_input("theirs").is_some());
    assert!(harness.text_input("one two").is_none());
}

#[test]
fn a_code_file_is_code_without_a_language_and_prose_files_are_markdown() {
    // Live run 7: a script with no `language` read as Markdown, in a
    // proportional font.
    let harness = view_harness(
        TextDoc,
        ViewBench::new(script("# not a heading", "v1")),
        size(),
    );
    assert!(harness.query_by_label("# not a heading").is_some());
    let file = |path: &str| ModelSlice::Item {
        item: item("file", path, json!({"text": "# Title"})),
    };
    let harness = view_harness(TextDoc, ViewBench::new(file("README.md")), size());
    assert!(harness.query_by_label("Title").is_some());
    for (path, code) in [
        ("scripts/player.gd", true),
        ("project.godot", true),
        ("docs/NOTES.TXT", false),
        ("LICENSE", false),
        (".gitignore", false),
    ] {
        assert_eq!(is_code_file(&file(path)), code, "{path}");
    }
    // Only a project file: another item's text, or a value, is prose.
    let other = ModelSlice::Item {
        item: item("doc", "x.gd", json!({"text": "t"})),
    };
    assert!(!is_code_file(&other));
    assert!(!is_code_file(&ModelSlice::Value { value: json!("t") }));
}

/// Where each text was painted, by its first words.
fn painted(harness: &egui_kittest::Harness<'static, ViewBench>, text: &str) -> egui::Rect {
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.text().starts_with(text) => {
                Some(shape.visual_bounding_rect())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("{text} is painted"))
}

/// A cell whose text wraps makes its row as tall as the text: the row
/// starts just under the header and what follows starts under the whole
/// row (live run: the wrapped cell started half way down its row and ran
/// out of it, cut off).
#[test]
fn a_wrapped_table_cell_grows_its_row() {
    let long = "a long cell that wraps over several lines because the column is narrow \
                and the words keep coming until they fill three or four lines at least";
    let text = format!("| a | b | c |\n|---|---|---|\n| {long} | short | x |\n\nAfter the table\n");
    let bench = ViewBench::new(doc(json!({"body": text})));
    let harness = view_harness(TextDoc, bench, size());
    let header = painted(&harness, "b");
    let cell = painted(&harness, "a long cell");
    let short = painted(&harness, "short");
    let after = painted(&harness, "After the table");
    assert!(
        cell.height() > 3.0 * short.height(),
        "the cell wraps: {cell:?} vs {short:?}"
    );
    assert!(
        cell.top() >= header.bottom() && cell.top() - header.bottom() < 16.0,
        "the row starts just under the header: {cell:?} under {header:?}"
    );
    assert!(
        short.top() > cell.top() && short.bottom() < cell.bottom(),
        "a short cell sits within the tall row: {short:?} beside {cell:?}"
    );
    assert!(
        after.top() >= cell.bottom() && after.top() - cell.bottom() < 24.0,
        "what follows starts just below the whole row: {after:?} vs {cell:?}"
    );
}

/// A beat's kind: its screenplay titled, with a hint for whoever fills it.
fn beat_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "script": {"type": "string", "title": "Screenplay", "format": "textarea"}
        },
        "x-pieces": {"script": {"hint": "Write the scene"}}
    })
}

/// A beat holding `script`, editable, its kind known to the host.
fn beat(script: &str) -> ViewBench {
    let slice = ModelSlice::Item {
        item: item("beat", "opening", json!({"script": script})),
    };
    let mut bench = editable(slice).props(json!({"field": "script"}));
    bench.host.schemas.insert("beat".into(), beat_schema());
    bench
}

/// The item the bench shows, now at `version` holding `text` in `field`.
fn bump(
    harness: &mut egui_kittest::Harness<'static, ViewBench>,
    version: u64,
    field: &str,
    text: &str,
) {
    if let ModelSlice::Item { item } = &mut harness.state_mut().slice {
        item.version = version;
        item.fields.insert(field.into(), json!(text));
    }
    harness.run_ok();
}

#[test]
fn an_empty_text_says_what_to_write_and_that_nothing_is_written() {
    // Issue #407: an empty screenplay was a blank panel that changed
    // colour between its tabs.
    let mut harness = view_harness(TextDoc, beat(""), size());
    assert!(harness.query_by_label("Screenplay").is_some());
    assert!(harness.query_by_label("Write the scene").is_some());
    assert!(harness.query_by_label(NOTHING_WRITTEN).is_none());
    harness.get_by_label("Read").click();
    harness.run_ok();
    assert!(harness.query_by_label(NOTHING_WRITTEN).is_some());
    assert!(harness.query_by_label("Write the scene").is_some());
    // The view's own hint wins over the kind's.
    let bench = beat("").props(json!({"field": "script", "hint": "INT. somewhere"}));
    let harness = view_harness(TextDoc, bench, size());
    assert!(harness.query_by_label("INT. somewhere").is_some());
    assert!(harness.query_by_label("Write the scene").is_none());
    // With nothing to say what goes in it, the box still says to write,
    // filling its pane or not.
    for fill in [false, true] {
        let mut bench = editable(doc(json!({"body": ""})));
        bench.fill = fill;
        let mut harness = view_harness(TextDoc, bench, size());
        assert!(harness.query_by_label(WRITE_HERE).is_some(), "{fill}");
        harness.get_by_label("Read").click();
        harness.run_ok();
        assert!(harness.query_by_label(NOTHING_WRITTEN).is_some(), "{fill}");
    }
    // Read-only, blank text is the same empty state, as code too.
    for props in [json!({}), json!({"language": "rust"})] {
        let bench = ViewBench::new(doc(json!({"body": " \n"}))).props(props);
        let harness = view_harness(TextDoc, bench, size());
        assert!(harness.query_by_label(NOTHING_WRITTEN).is_some());
    }
}

#[test]
fn a_text_is_headed_by_its_field_s_name_and_a_file_by_its_path() {
    // The schema's title.
    let harness = view_harness(TextDoc, beat("INT. HALL"), size());
    assert!(harness.query_by_label("Screenplay").is_some());
    // No schema: the field's name in words, read-only too.
    let read_only = ViewBench::new(doc(json!({"rights_notes": "Ours"})));
    let harness = view_harness(TextDoc, read_only, size());
    assert!(harness.query_by_label("Rights notes").is_some());
    // One field: the end of its path.
    let field = ModelSlice::Field {
        item: "doc/x".into(),
        path: "/meta/long_summary".into(),
        value: json!("Field text"),
    };
    let harness = view_harness(TextDoc, ViewBench::new(field), size());
    assert!(harness.query_by_label("Long summary").is_some());
    // A file has its path, not its field; a value has neither.
    let harness = view_harness(TextDoc, editable(script("extends Node", "v1")), size());
    assert!(harness.query_by_label("scripts/hop.gd").is_some());
    assert!(harness.query_by_label("Text").is_none());
    let value = ModelSlice::Value { value: json!("v") };
    let harness = view_harness(TextDoc, ViewBench::new(value), size());
    assert_eq!(harness.query_all_by_role(Role::Label).count(), 1);
}

#[test]
fn the_tab_chosen_survives_a_save_and_a_save_landing_leaves_a_newer_draft() {
    let mut harness = view_harness(TextDoc, editable(doc(json!({"body": "Words"}))), size());
    // Typed and left (so sent to be saved), then typed into again before
    // the save lands.
    type_into(&mut harness, "Words", "!");
    assert_eq!(edits(&harness).len(), 1);
    harness.get_text_input("Words!").focus();
    harness.run_ok();
    harness.get_text_input("Words!").type_text("?");
    harness.run_ok();
    bump(&mut harness, 2, "body", "Words!");
    assert!(harness.text_input("Words!?").is_some());
    // Reading, a save lands: still reading.
    harness.get_by_label("Read").click();
    harness.run_ok();
    bump(&mut harness, 3, "body", "Words!?");
    assert!(harness.query_by_role(Role::MultilineTextInput).is_none());
    assert!(harness.query_by_label("Words!?").is_some());
    // Another field of the item changing is no change to the text.
    bump(&mut harness, 4, "title", "Renamed");
    assert!(harness.query_by_label("Words!?").is_some());
    // Writing again with no draft, what someone else wrote is shown.
    harness.get_by_label("Write").click();
    harness.run_ok();
    bump(&mut harness, 5, "body", "Theirs");
    assert!(harness.text_input("Theirs").is_some());
    // Another item starts with no draft, on the tab that was chosen.
    harness.get_by_label("Read").click();
    harness.run_ok();
    harness.state_mut().slice = ModelSlice::Item {
        item: item("doc", "other", json!({"body": "Other words"})),
    };
    harness.run_ok();
    assert!(harness.query_by_role(Role::MultilineTextInput).is_none());
    assert!(harness.query_by_label("Other words").is_some());
}

#[test]
fn the_field_its_pack_names_is_the_one_shown_and_edited() {
    let mut bench = editable(doc(json!({"body": "Body text", "notes": "Notes text"})))
        .props(json!({"field": "body"}));
    bench.needs.text_field = Some("notes".into());
    let mut harness = view_harness(TextDoc, bench, size());
    assert!(harness.query_by_label("Notes").is_some());
    type_into(&mut harness, "Notes text", "!");
    assert_eq!(edits(&harness)[0].path, "/notes");
}

#[test]
fn plain_text_reads_as_written() {
    let bench =
        ViewBench::new(doc(json!({"body": "# not *a* heading"}))).props(json!({"format": "plain"}));
    let harness = view_harness(TextDoc, bench, size());
    assert!(harness.query_by_label("# not *a* heading").is_some());
    // A language still makes it code.
    let bench = ViewBench::new(doc(json!({"body": "let x;"})))
        .props(json!({"format": "plain", "language": "rust"}));
    assert!(Format::of(&bench.slice, &Props::new(&bench.props)).is_code());
}

#[test]
fn a_screenplay_reads_as_a_script_page_and_is_written_as_plain_text() {
    let text = "int. kitchen - night\n\nMara waits by the sink.\n\nMARA\n(quietly)\nYou're late.\n\nCUT TO:";
    let bench = beat(text).props(json!({"field": "script", "format": "screenplay"}));
    let mut harness = view_harness(TextDoc, bench, size());
    // Written as the text it is.
    assert!(harness.text_input(text).is_some());
    harness.get_by_label("Read").click();
    harness.run_ok();
    let heading = painted(&harness, "INT. KITCHEN - NIGHT");
    let action = painted(&harness, "Mara waits");
    let cue = painted(&harness, "MARA");
    let aside = painted(&harness, "(quietly)");
    let said = painted(&harness, "You're late.");
    let cut = painted(&harness, "CUT TO:");
    assert!(
        (heading.left() - action.left()).abs() < 4.0,
        "flush left: {heading:?} {action:?}"
    );
    assert!(
        action.left() < said.left() && said.left() < aside.left() && aside.left() < cue.left(),
        "set in toward the middle: {said:?} {aside:?} {cue:?}"
    );
    assert!(cut.right() > size().x - 40.0, "against the right: {cut:?}");
    assert!(
        heading.top() < action.top() && cue.top() < aside.top() && aside.top() < said.top(),
        "in order"
    );
    // What is said stays under the name; a new part starts apart.
    assert!(aside.top() - cue.bottom() < action.top() - heading.bottom());
    // Parsed once while it is shown.
    let first = script::parsed(&harness.ctx, text);
    assert!(std::sync::Arc::ptr_eq(
        &first,
        &script::parsed(&harness.ctx, text)
    ));
}

/// The links the last frame asked the platform to open.
fn opened(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<String> {
    harness
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_web_link_opens_in_the_browser_and_any_other_stays_text() {
    let text = "See [the site](https://example.com/a) or [a file](file:///etc/hosts), **now**.";
    let bench = ViewBench::new(doc(json!({"body": text})));
    let mut harness = view_harness(TextDoc, bench, size());
    assert!(harness.query_by_label("See ").is_some());
    assert!(harness.query_by_label(" or a file, now.").is_some());
    harness.get_by_label("the site").click();
    harness.step();
    assert_eq!(opened(&harness), ["https://example.com/a"]);
    assert!(opens("mailto:a@example.com") && opens("http://x"));
    assert!(!opens("javascript:alert(1)") && !opens("notes.md"));
}

/// The family of the run `text` was painted in.
fn family_of<S>(harness: &egui_kittest::Harness<'static, S>, text: &str) -> egui::FontFamily {
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) => shape.galley.job.sections.iter().find_map(|section| {
                let range = section.byte_range.start.0..section.byte_range.end.0;
                (shape.galley.job.text.get(range) == Some(text))
                    .then(|| section.format.font_id.family.clone())
            }),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{text} is painted"))
}

#[test]
fn bold_is_the_host_s_bold_face_where_it_has_one() {
    let bold = egui::FontFamily::Name("bold".into());
    let theme = Theme {
        strong: Some(bold.clone()),
        ..Theme::default()
    };
    let draw = move |ui: &mut Ui, installed: &mut bool| {
        markdown_with(ui, &theme, "Some **heavy** words");
        // The face arrives after the first frame: until then bold is
        // drawn without it, never a panic for a family egui lacks.
        if !*installed {
            let mut fonts = egui::FontDefinitions::default();
            let text = fonts.families[&egui::FontFamily::Proportional].clone();
            fonts
                .families
                .insert(egui::FontFamily::Name("bold".into()), text);
            ui.ctx().set_fonts(fonts);
            *installed = true;
        }
    };
    let mut harness = crate::tests::ui_harness(false, size(), draw);
    harness.run_ok();
    assert_eq!(family_of(&harness, "heavy"), bold);
    assert_eq!(family_of(&harness, "Some "), egui::FontFamily::Proportional);
    // A host with no bold face: brighter only.
    let harness = crate::tests::ui_harness((), size(), |ui, ()| {
        markdown_with(ui, &Theme::default(), "Some **heavy** words");
    });
    assert_eq!(family_of(&harness, "heavy"), egui::FontFamily::Proportional);
}

/// The box a document is written in, when it is where it is written.
fn editor<'a>(
    harness: &'a egui_kittest::Harness<'static, ViewBench>,
) -> Option<egui_kittest::Node<'a>> {
    let found = harness.query_by_role(Role::MultilineTextInput);
    found.or_else(|| harness.query_by_role(Role::TextInput))
}

#[test]
fn a_piece_of_an_items_area_opens_read_with_something_in_it_and_write_when_empty() {
    assert_eq!(open_mode("Words", false), 1);
    assert_eq!(open_mode(" \n", false), 0);
    assert_eq!(open_mode("Words", true), 0);
    assert_eq!(open_mode("", true), 0);
    let piece = |text: &str, more: Value| {
        let mut props = json!({"field": "body", "section": "next"});
        let more = more.as_object().cloned().unwrap_or_default();
        props.as_object_mut().unwrap().extend(more);
        editable(doc(json!({"body": text}))).props(props)
    };
    let other = |id: &str, text: &str| ModelSlice::Item {
        item: item("doc", id, json!({"body": text})),
    };
    let writes = |harness: &egui_kittest::Harness<'static, ViewBench>| editor(harness).is_some();
    // Something written: it is read. The same text in a document a panel
    // places by itself, or as code, opens where it is written.
    let mut harness = view_harness(TextDoc, piece("Words", json!({})), size());
    assert!(!writes(&harness));
    assert!(harness.query_by_label("Words").is_some());
    let alone = editable(doc(json!({"body": "Words"}))).props(json!({"field": "body"}));
    assert!(writes(&view_harness(TextDoc, alone, size())));
    let code = piece("fn main() {}", json!({"language": "rust"}));
    assert!(writes(&view_harness(TextDoc, code, size())));
    // The next item has none: it is written; and back.
    harness.state_mut().slice = other("blank", "");
    harness.run_ok();
    assert!(writes(&harness));
    harness.state_mut().slice = other("full", "More words");
    harness.run_ok();
    assert!(!writes(&harness));

    // Typed into, an empty text stays where it is written once its save
    // lands, and opens read again only for another item.
    let mut harness = view_harness(TextDoc, piece("", json!({})), size());
    editor(&harness).unwrap().focus();
    harness.run_ok();
    editor(&harness).unwrap().type_text("Draft");
    harness.run_ok();
    bump(&mut harness, 2, "body", "Draft");
    assert!(harness.text_input("Draft").is_some());
    harness.state_mut().slice = other("full", "More words");
    harness.run_ok();
    assert!(!writes(&harness));

    // A tab chosen sticks, from one item to the next.
    harness.get_by_label("Write").click();
    harness.run_ok();
    assert!(harness.text_input("More words").is_some());
    harness.state_mut().slice = other("readme", "Words");
    harness.run_ok();
    assert!(harness.text_input("Words").is_some());
    harness.get_by_label("Read").click();
    harness.run_ok();
    harness.state_mut().slice = other("blank", "");
    harness.run_ok();
    assert!(!writes(&harness));
    assert!(harness.query_by_label(NOTHING_WRITTEN).is_some());
}

/// Whether `slice` is a project file of code.
fn is_code_file(slice: &ModelSlice) -> bool {
    code_extension(slice).is_some()
}

/// The color the stretch `text` of the code a harness painted is in, in
/// the text that holds it.
fn code_color(
    harness: &egui_kittest::Harness<'static, ViewBench>,
    text: &str,
) -> Option<egui::Color32> {
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) => {
                let at = shape.galley.job.text.find(text)?;
                let section = shape
                    .galley
                    .job
                    .sections
                    .iter()
                    .find(|section| section.byte_range.contains(&egui::text::ByteIndex(at)))?;
                Some(section.format.color)
            }
            _ => None,
        })
}

#[test]
fn code_is_colored_by_its_language_where_it_is_read_and_where_it_is_written() {
    let theme = Theme::default();
    let code = "// Adds one.\nfn add_one(n: u32) -> u32 { n + 1 }\n";
    // Read: each part in the color of what it is.
    let bench = ViewBench::new(doc(json!({"body": code}))).props(json!({"language": "rust"}));
    let harness = view_harness(TextDoc, bench, size());
    assert_eq!(code_color(&harness, "Adds one"), Some(theme.text_tertiary));
    assert_eq!(code_color(&harness, "fn add_one"), Some(theme.accent));
    assert_eq!(code_color(&harness, "add_one"), Some(theme.pending));
    // Written: the same colors in the box it is typed in, which still
    // commits what is typed.
    let bench = editable(doc(json!({"body": code}))).props(json!({"language": "rust"}));
    let mut harness = view_harness(TextDoc, bench, size());
    assert_eq!(code_color(&harness, "Adds one"), Some(theme.text_tertiary));
    assert_eq!(code_color(&harness, "fn add_one"), Some(theme.accent));
    type_into(&mut harness, code, "// end");
    assert_eq!(edits(&harness)[0].value, json!(format!("{code}// end")));
    // In a pane of its own the box fills it, colored the same.
    let mut bench = editable(doc(json!({"body": code}))).props(json!({"language": "rust"}));
    bench.fill = true;
    let harness = view_harness(TextDoc, bench, size());
    assert_eq!(code_color(&harness, "fn add_one"), Some(theme.accent));

    // No language, and one nothing reads, is plain: one color, never read
    // as prose.
    for language in ["text", "klingon"] {
        let bench = ViewBench::new(doc(json!({"body": "# not a heading\nfn x() {}"})))
            .props(json!({"language": language}));
        let harness = view_harness(TextDoc, bench, size());
        assert_eq!(
            code_color(&harness, "# not"),
            Some(theme.text),
            "{language}"
        );
        assert_eq!(code_color(&harness, "fn x"), Some(theme.text), "{language}");
    }
    // A project file of code is colored by its extension.
    let file = ModelSlice::Item {
        item: item(
            "file",
            "scripts/player.gd",
            json!({"text": "# Moves.\nfunc _ready():\n\tpass\n"}),
        ),
    };
    let harness = view_harness(TextDoc, ViewBench::new(file), size());
    assert_eq!(code_color(&harness, "# Moves."), Some(theme.text_tertiary));
    assert_eq!(code_color(&harness, "func"), Some(theme.accent));
}

/// The text `slice` holds, in the field `props` name.
fn text_of(slice: &ModelSlice, props: &Props<'_>) -> Option<String> {
    source(slice, props.str("field")).map(|source| source.text)
}

#[test]
fn a_mermaid_block_in_a_document_is_drawn_as_its_chart_and_one_that_is_none_stays_code() {
    let node = |harness: &egui_kittest::Harness<'static, ViewBench>, label: &str| {
        harness
            .query_by_role_and_label(egui::Role::Button, label)
            .is_some()
    };
    let text = "Before.\n\n```mermaid\nflowchart TD\nA[Alpha] --> B[Beta]\n```\n\nAfter.";
    let harness = view_harness(TextDoc, ViewBench::new(doc(json!({"body": text}))), size());
    assert!(node(&harness, "Alpha") && node(&harness, "Beta"));
    assert!(harness.query_by_label("Before.").is_some());
    assert!(harness.query_by_label("After.").is_some());
    assert!(harness.query_by_label_contains("flowchart TD").is_none());
    // A block that is no chart is shown as it is written.
    let text = "```mermaid\nnot a chart at all\n```";
    let harness = view_harness(TextDoc, ViewBench::new(doc(json!({"body": text}))), size());
    assert!(harness.query_by_label("not a chart at all").is_some());
    // A tall chart scrolls in its frame: the text after it stays near.
    let chain: String = (0..30)
        .map(|at| format!("N{at}[Step {at}] --> N{}[Step {}]\n", at + 1, at + 1))
        .collect();
    let text = format!("Before.\n\n```mermaid\nflowchart TD\n{chain}```\n\nAfter.");
    let harness = view_harness(
        TextDoc,
        ViewBench::new(doc(json!({"body": text}))),
        egui::vec2(520.0, 1400.0),
    );
    let before = harness.get_by_label("Before.").rect();
    let after = harness.get_by_label("After.").rect();
    assert!(node(&harness, "Step 0"));
    let between = after.top() - before.bottom();
    assert!(between <= FENCE_MOST + 40.0, "{between}");
    assert!(between > FENCE_MOST / 2.0, "{between}");
}

/// Markdown drawn in `theme`, by a view with nothing else of its own.
fn markdown_with(ui: &mut Ui, theme: &Theme, source: &str) {
    let host = crate::tests::FakeHost::default();
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        theme,
        host: &host,
        id: egui::Id::unique("markdown"),
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        linked: None,
        fill: false,
        alone: false,
        screen: None,
        kind: None,
    };
    markdown(ui, &cx, source);
}
