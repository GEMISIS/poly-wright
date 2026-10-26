//! Tests for [`super`]: a skeleton names each section's parts, code builds
//! them as the sections are declared, each section's brief lists them, and
//! the panel they make checks clean and works.

use serde_json::{Value, json};

use crate::panel_sections;
use crate::panel_tools::tests::Rig;
use crate::panel_tools::{ASSEMBLE, SECTIONS, VALIDATE_SECTION};

/// The brief of the section `section` of `panel` in `rig`'s workspace.
fn brief(rig: &Rig, panel: &str, section: &str) -> String {
    let path = rig
        .site
        .work
        .join(panel_sections::brief_file(panel, section));
    std::fs::read_to_string(path).unwrap()
}

/// The sections of a studio: a character editor with its sprite shown,
/// and a toolbar of a build and a way to another panel.
fn studio() -> Value {
    json!([
        {"id": "cast", "purpose": "Pick a character, edit it and see its sprite.",
         "exports": ["cast-open.item"],
         "parts": [
            {"block": "item_editor", "kind": "character", "editors": ["form"], "agent": "artist"},
            {"block": "media_preview", "kind": "character", "slot": "sprite"}
         ]},
        {"id": "tools", "purpose": "Build the game, and go to the cast.",
         "parts": [
            {"block": "command", "id": "build", "log": true,
             "command": {"title": "Build", "argv": ["make"], "category": "build"}},
            {"block": "open", "id": "tools-to-cast", "to_panel": "cast"}
         ]}
    ])
}

/// The section builders of the last live run wired by hand what their
/// skeleton described in words, and were refused for it. A skeleton names
/// each section's parts as their tools take them; they are built as the
/// sections are declared, each section's brief lists them for its builder
/// to keep, and the panel they make checks clean and works.
#[test]
fn a_section_s_parts_are_built_as_it_is_declared_and_its_brief_lists_them() {
    let rig = Rig::new();
    let text = rig.ok(SECTIONS, json!({"panel": "studio", "sections": studio()}));
    assert!(
        text.contains("and built their parts (2 in cast, 2 in tools)"),
        "{text}"
    );
    let doc = rig.doc("studio");
    assert_eq!(doc["sinks"]["cast-make-again"]["agent"], "artist");
    assert_eq!(
        doc["commands"]["tools-build-command"]["argv"],
        json!(["make"])
    );
    let pipes = doc["pipes"].to_string();
    for pipe in [
        // The preview follows the item editor's selection, unnamed.
        r#"{"from":"cast-open.key","to":"cast-media-preview-open.key"}"#,
        r#"{"from":"tools-build-command.state","to":"tools-build-state.value"}"#,
        r#"{"from":"tools-to-cast-go.request","to":"tools-to-cast-sink.open"}"#,
    ] {
        assert!(pipes.contains(pipe), "{pipe} in {pipes}");
    }
    let plan = panel_sections::load(&rig.site.work, "studio").unwrap();
    assert_eq!(plan.sections[0].parts.len(), 2);
    let cast = brief(&rig, "studio", "cast");
    for said in [
        "PolyWright built these in it already, wired so they pass the check: keep them",
        "- the character editor: the list cast-list picks the open character, kept by the \
         selection cast-open",
        "the form cast-form of its fields, saved through cast-update",
        "Generate new cast-generate and Regenerate cast-regenerate start artist",
        "- the open character's sprite in cast-media-preview-view, following cast-open",
    ] {
        assert!(cast.contains(said), "{said:?} in {cast}");
    }
    // A section that is built already is offered no item editor.
    assert!(!cast.contains("polywright__panel_item_editor"), "{cast}");
    let tools = brief(&rig, "studio", "tools");
    for said in [
        "the button tools-build-button runs Build (the command tools-build-command), busy while \
         it runs, its state on tools-build-state, its output in tools-build-log",
        "the button tools-to-cast-button opens the panel cast",
        "\"block\": \"agent_status\", \"id\": \"tools-agent\"",
    ] {
        assert!(tools.contains(said), "{said:?} in {tools}");
    }
    // Their builders have nothing left to wire: each section is accepted
    // as it is, and the panel checks clean.
    for section in ["cast", "tools"] {
        let submission = json!({"panel": "studio", "section": section, "notes": ""}).to_string();
        let verdict = rig.ok(VALIDATE_SECTION, json!({"submission": submission}));
        assert_eq!(verdict, json!({"ok": true}).to_string(), "{section}");
    }
    rig.ok(ASSEMBLE, json!({"panel": "studio"}));
    let (report, error) = rig.checked("studio", "Studio");
    assert!(!error, "{report}");
}

/// A block's id is named in its section, its block's name when left out;
/// one may sit inside another element of its section; and an open file
/// says its path.
#[test]
fn a_part_is_named_in_its_section_and_goes_where_it_is_asked() {
    let rig = Rig::new();
    let sections = json!([
        {"id": "bar", "purpose": "The agent and the README.", "container": "row", "parts": [
            {"block": "agent_status", "agent": "artist", "label": "Artist"},
            {"block": "open", "path": "README.md", "parent": "bar-agent-status"}
        ]},
        {"id": "rest", "purpose": "The rest.", "parts": []}
    ]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": sections}));
    let doc = rig.doc("p");
    let bar = doc["ui"]["children"][0].to_string();
    assert!(bar.contains(r#""id":"bar-agent-status-badge""#), "{bar}");
    assert!(bar.contains(r#""id":"bar-open-button""#), "{bar}");
    let said = brief(&rig, "p", "bar");
    assert!(
        said.contains(
            "- artist's live status on bar-agent-status-badge (its source bar-agent-status-agent"
        ),
        "{said}"
    );
    assert!(
        said.contains("- the button bar-open-button opens README.md"),
        "{said}"
    );
    // A section with no parts says so, and is offered the item editor.
    let rest = brief(&rig, "p", "rest");
    assert!(rest.contains("Nothing is built in it yet."), "{rest}");
    assert!(
        rest.contains("polywright__panel_item_editor {\"panel\": \"p\", \"section\": \"rest\""),
        "{rest}"
    );
}

/// What can't be built, or would repeat what the section's item editor
/// shows, refuses the whole declaration with every reason, and nothing
/// changes.
#[test]
fn a_part_that_can_t_be_built_refuses_the_declaration_and_changes_nothing() {
    let rig = Rig::new();
    let editor = json!({"block": "item_editor", "kind": "character", "editors": ["form"], "agent": "artist"});
    let with = |parts: Value| {
        json!({"panel": "p", "sections": [
            {"id": "cast", "purpose": "The cast.", "parts": parts},
            {"id": "rest", "purpose": "The rest.", "parts": [{"block": "chart"}]}
        ]})
    };
    let cases = [
        (
            json!([{"block": "agent_status", "agent": "artist"}, editor.clone()]),
            "section cast, part 2 (item_editor): an item_editor fills its section: it is the first part",
        ),
        (
            json!([editor.clone(), {"block": "agent_status", "agent": "artist"}]),
            "section cast, part 2 (agent_status): the item editor shows artist's live status already, on cast-agent-state",
        ),
        (
            json!([editor.clone(), {"block": "generate", "kind": "character", "agent": "artist"}]),
            "the item editor has Generate new and Regenerate for artist already",
        ),
        (
            json!([{"block": "open", "to_panel": "x", "parent": "rest"}]),
            "its parent rest is outside the section: name cast or an element of it",
        ),
        (
            json!([{"block": "item_editor", "kind": "dragon", "editors": ["form"]}]),
            "the project has no kind \"dragon\"",
        ),
        (
            json!([{"block": "item_editor", "kind": "character"}]),
            "section cast, part 1 (item_editor): missing field `editors`",
        ),
        (
            json!([{"block": "agent_status", "agent": 3}]),
            "section cast, part 1 (agent_status): invalid type",
        ),
        (
            json!([{"block": "media_preview", "kind": "character"}]),
            "a media_preview block needs its open",
        ),
    ];
    for (parts, why) in cases {
        let text = rig.refused(SECTIONS, with(parts));
        assert!(text.contains(why), "{why:?} in {text}");
        assert!(
            text.contains("section rest, part 1 (chart): there is no part \"chart\""),
            "{text}"
        );
        assert!(text.contains("no section is declared"), "{text}");
        assert!(panel_sections::load(&rig.site.work, "p").is_none());
    }
}

/// Two sections' parts that bring the same file bring it once.
#[test]
fn the_same_asset_two_sections_bring_is_written_once() {
    let rig = Rig::new();
    let editor = |kind: &str| json!({"block": "item_editor", "kind": kind, "editors": ["form"], "agent": "artist"});
    let sections = json!([
        {"id": "cast", "purpose": "The cast.", "parts": [editor("character")]},
        {"id": "maps", "purpose": "The levels.", "parts": [editor("level")]}
    ]);
    rig.ok(SECTIONS, json!({"panel": "two", "sections": sections}));
    let doc = rig.doc("two");
    assert_eq!(doc["edits"], json!(["character", "level"]));
    let fresh = rig
        .site
        .work
        .join(".polywright/panels/two/transforms/fresh.js");
    assert!(fresh.exists(), "{}", fresh.display());
}
