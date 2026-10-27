//! Tests for [`super`]: each block built, then added to a real panel with
//! the tool, checked as PolyWright checks a panel that lands and used by
//! its smoke test.

use polywright_context::testing::Seed;
use polywright_core::kind::KindDef;
use polywright_core::store::FsStateStore;
use serde_json::json;

use super::*;
use crate::panel_tools::tests::Rig;
use crate::panel_tools::{BLOCK, ITEM_EDITOR};

/// A rig whose project has, besides the item editor's kinds, a track of
/// music with a sound.
fn rig() -> Rig {
    let rig = Rig::new();
    let track: KindDef = toml::from_str(
        "id = \"track\"\nname = \"Track\"\n[[parts]]\nname = \"audio\"\naccepts = [\"audio/wav\"]\n",
    )
    .unwrap();
    FsStateStore::new(&rig.site.project)
        .save_kind(&track)
        .unwrap();
    rig
}

/// What `asked` is with `block`, `id` and its fields from JSON.
fn asked(fields: Value) -> Asked {
    serde_json::from_value(fields).unwrap()
}

/// The kinds of the item editor's tests.
fn kinds() -> KindCatalog {
    crate::panel_item_editor::tests::kinds()
}

/// Whether `rig`'s panel `panel` checks clean and works when used.
fn works(rig: &Rig, panel: &str) {
    let (report, error) = rig.checked(panel, "A panel");
    assert!(!error, "{report}");
}

#[test]
fn every_common_part_is_a_block_that_checks_clean_and_works() {
    let rig = rig();
    let add = |args: Value| rig.ok(BLOCK, args);
    let said = add(
        json!({"panel": "studio", "block": "agent_status", "id": "artist-state", "agent": "artist", "label": "Artist"}),
    );
    assert!(
        said.starts_with("Done: added the agent_status block artist-state."),
        "{said}"
    );
    works(&rig, "studio");
    add(
        json!({"panel": "studio", "block": "command", "id": "build", "log": true,
               "command": {"title": "Build", "argv": ["make"], "category": "build"}}),
    );
    works(&rig, "studio");
    add(
        json!({"panel": "studio", "block": "open", "id": "readme", "label": "Open the README", "path": "README.md"}),
    );
    add(json!({"panel": "studio", "block": "open", "id": "to-cast", "to_panel": "cast"}));
    works(&rig, "studio");
    // Generate new alone, with no item open.
    add(
        json!({"panel": "studio", "block": "generate", "id": "more", "kind": "character", "agent": "artist"}),
    );
    works(&rig, "studio");
    let doc = rig.doc("studio");
    assert!(doc["sinks"].get("more-make-again").is_none(), "{doc}");
    assert_eq!(doc["sinks"]["more-make-new"]["agent"], "artist");
    assert_eq!(doc["commands"]["build-command"]["argv"], json!(["make"]));
    let pipes = doc["pipes"].to_string();
    for pipe in [
        r#"{"from":"artist-state-agent.status","to":"artist-state-badge.value"}"#,
        r#"{"from":"build-command.state","to":"build-button.busy"}"#,
        r#"{"from":"build-command.state","to":"build-state.value"}"#,
        r#"{"from":"build-command.output","to":"build-log.append"}"#,
        r#"{"from":"readme-go.request","to":"readme-sink.open"}"#,
    ] {
        assert!(pipes.contains(pipe), "{pipe} in {pipes}");
    }
}

#[test]
fn the_blocks_on_the_open_item_follow_an_item_editor_s_selection() {
    let rig = rig();
    rig.ok(
        ITEM_EDITOR,
        json!({"panel": "cast", "kind": "character", "section": "roster", "editors": ["form"]}),
    );
    rig.ok(
        BLOCK,
        json!({"panel": "cast", "block": "media_preview", "id": "sprite", "kind": "character", "open": "roster-open"}),
    );
    rig.ok(
        BLOCK,
        json!({"panel": "cast", "block": "generate", "id": "art", "kind": "character", "agent": "artist", "open": "roster-open"}),
    );
    works(&rig, "cast");
    let doc = rig.doc("cast");
    assert_eq!(doc["sprite"], Value::Null);
    assert_eq!(doc["transforms"]["sprite-open"]["config"]["slot"], "sprite");
    let pipes = doc["pipes"].to_string();
    for pipe in [
        r#"{"from":"roster-open.key","to":"sprite-open.key"}"#,
        r#"{"from":"sprite-open.part","to":"sprite-view.src"}"#,
        r#"{"from":"roster-open.item","to":"art-again.item"}"#,
    ] {
        assert!(pipes.contains(pipe), "{pipe} in {pipes}");
    }
    // A sound plays in an audio player.
    rig.ok(
        ITEM_EDITOR,
        json!({"panel": "music", "kind": "track", "section": "tracks", "editors": ["form"]}),
    );
    rig.ok(
        BLOCK,
        json!({"panel": "music", "block": "media_preview", "id": "listen", "kind": "track", "open": "tracks-open"}),
    );
    works(&rig, "music");
    assert!(
        rig.doc("music").to_string().contains(r#""kind":"audio""#),
        "{}",
        rig.doc("music")
    );
    // A selection the panel doesn't have is refused, saying what open is.
    let refused = rig.refused(
        BLOCK,
        json!({"panel": "music", "block": "media_preview", "id": "other", "kind": "track", "open": "nowhere"}),
    );
    assert!(
        refused.contains("the panel has no selection nowhere"),
        "{refused}"
    );
}

#[test]
fn a_block_missing_what_it_needs_says_what() {
    let kinds = kinds();
    let refused = |fields: Value| build(&kinds, &asked(fields)).unwrap_err();
    for (fields, says) in [
        (
            json!({"block": "dial", "id": "x"}),
            "there is no block \"dial\"",
        ),
        (json!({"block": "open", "id": "No Id"}), "isn't an id"),
        (
            json!({"block": "agent_status", "id": "a"}),
            "needs its agent",
        ),
        (json!({"block": "command", "id": "c"}), "needs its command"),
        (
            json!({"block": "generate", "id": "g", "agent": "artist"}),
            "needs its kind",
        ),
        (
            json!({"block": "generate", "id": "g", "kind": "monster", "agent": "artist"}),
            "no kind \"monster\"",
        ),
        (
            json!({"block": "generate", "id": "g", "kind": "note"}),
            "needs its agent",
        ),
        (
            json!({"block": "media_preview", "id": "m", "kind": "note", "open": "o"}),
            "no picture, sound or clip part",
        ),
        (
            json!({"block": "media_preview", "id": "m", "kind": "character", "open": "o", "slot": "map"}),
            "part called map",
        ),
        (
            json!({"block": "media_preview", "id": "m", "kind": "character"}),
            "needs its open",
        ),
        (
            json!({"block": "open", "id": "o"}),
            "give its path or its to_panel",
        ),
        (
            json!({"block": "open", "id": "o", "path": "../out.md"}),
            "is not a project path",
        ),
        (
            json!({"block": "open", "id": "o", "to_panel": "Not A Panel"}),
            "isn't a panel's id",
        ),
    ] {
        let why = refused(fields.clone());
        assert!(why.contains(says), "{fields}: {why}");
    }
    // A command with no title or label is run by a Run button.
    let made = build(
        &kinds,
        &asked(
            json!({"block": "command", "id": "c", "command": {"argv": ["x"], "category": "build"}}),
        ),
    )
    .unwrap();
    assert!(made.part["ui"].to_string().contains(r#""label":"Run""#));
    assert!(opened_by(&json!({}), None).is_ok());
}

#[test]
fn a_whole_panel_with_nothing_else_left_is_used_in_every_answer() {
    let rig = rig();
    // A New button piped straight to the sink sends its click, which the
    // sink can't take: only using it shows that, and the answer says so.
    rig.using(
        crate::panel_tools::ADD,
        json!({"panel": "p", "role": "sink", "id": "make", "node": {"kind": "item_create", "of": "character"}}),
    );
    rig.using(
        crate::panel_tools::ADD,
        json!({"panel": "p", "role": "element", "id": "new", "node": {"kind": "button", "label": "New"}}),
    );
    let wired = rig.using(
        crate::panel_tools::CONNECT,
        json!({"panel": "p", "from": "new.click", "to": "make.create"}),
    );
    assert!(
        wired.contains("Left before you submit") && wired.contains("wrong value"),
        "{wired}"
    );
    // A panel of blocks is ready to submit as it is.
    let ready = rig.using(
        BLOCK,
        json!({"panel": "fine", "block": "agent_status", "id": "artist-state", "agent": "artist"}),
    );
    assert!(ready.ends_with(crate::panel_edit::READY_USED), "{ready}");
}

/// The status names its agent ("artist: ready"): a live run's look review
/// called the agent_status block's default label of the agent's name a
/// duplicate, and its builder dropped the block for a static badge. The
/// block is its badge alone, after a label only when one is asked for.
#[test]
fn an_agent_status_block_names_its_agent_once() {
    let kinds = kinds();
    let root = |fields: Value| build(&kinds, &asked(fields)).unwrap().part["ui"].clone();
    let bare = root(json!({"block": "agent_status", "id": "a", "agent": "artist"}));
    assert_eq!(
        bare["children"],
        json!([{"kind": "badge", "id": "a-badge", "text": "Checking the agent", "level": "unknown"}])
    );
    let labelled =
        root(json!({"block": "agent_status", "id": "a", "agent": "artist", "label": "Art"}));
    assert_eq!(
        labelled["children"][0],
        json!({"kind": "text", "text": "Art"})
    );
    assert_eq!(labelled["children"][1]["id"], "a-badge");
}
