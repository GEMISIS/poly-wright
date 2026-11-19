//! Choosing the items in focus: mentions, attachments, the panel asked
//! from, links one hop out, kinds named, and the budgets.

use leviath_core::mime::BlobRef;
use polywright_backend::region_text;
use polywright_context::testing::Seed;
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{Answer, Attachment};
use polywright_core::store::StateStore;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{ItemId, MessageId, QuestionId};
use serde_json::json;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

fn rig() -> Rig {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig
}

fn asking(text: &str) -> Asked {
    Asked {
        text: text.to_string(),
        ..Asked::default()
    }
}

/// The keys of the focus region's entries, and the text of each.
fn entries(focus: &Focus) -> Vec<(Option<String>, String)> {
    focus
        .region
        .as_ref()
        .unwrap()
        .content
        .iter()
        .map(|entry| (entry.key.clone(), entry.content.inline_text()))
        .collect()
}

fn keys(focus: &Focus) -> Vec<String> {
    entries(focus)
        .into_iter()
        .filter_map(|(key, _)| key)
        .collect()
}

#[test]
fn mentions_are_at_kind_slash_id_each_once_and_never_inside_a_word() {
    let text = "Look at @shot/opening, then @character/mira. Mail a@shot/x, not @Shot/x \
                or @shot/ or @nothing; again @shot/opening/ (@location/dock)";
    let found: Vec<String> = mentions(text).iter().map(ToString::to_string).collect();
    assert_eq!(found, ["shot/opening", "character/mira", "location/dock"]);
    assert!(mentions("").is_empty());
}

#[test]
fn a_project_kind_is_named_by_id_or_name_singular_or_plural() {
    let (catalog, _) = KindCatalog::with_project(story_kinds());
    let named = |text: &str| -> Vec<String> {
        named_kinds(text, &catalog)
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    assert_eq!(named("Redraw the Shots"), ["shot"]);
    assert_eq!(
        named("which characters, at what location?"),
        ["character", "location"]
    );
    assert!(named("a file, a task and a panel").is_empty(), "core kinds");
    assert!(named("shotgun").is_empty());
}

/// A spec of the panel `board` with `components`, `selections` and
/// `bindings`, as its view holds it.
fn board(components: Value, selections: Value, bindings: Value) -> Value {
    json!({"panel_id": "board", "title": "Board", "layout": "main",
           "components": components, "selections": selections, "bindings": bindings})
}

#[test]
fn a_panel_shows_the_kinds_its_bindings_and_selections_read() {
    let doc = board(
        json!([
            {"slot": "main", "component": "view.table", "bind": {"items": ["shot"]}},
            {"slot": "cast", "component": "view.table", "bind": "cast"},
            {"slot": "one", "component": "view.field_grid", "bind": {"item": "shot/opening"}}
        ]),
        json!({"picked": {"kind": "location"}, "any": {}}),
        json!({"cast": {"items": ["character", {"id": "mira"}]}}),
    );
    let kinds = panel_kinds(&doc);
    assert_eq!(kinds[0], ("shot".to_string(), None));
    // A named binding is read once, with the rest.
    assert!(kinds.contains(&("location".to_string(), None)), "{kinds:?}");
    let cast = kinds.iter().find(|(kind, _)| kind == "character").unwrap();
    assert_eq!(cast.1.as_ref().unwrap()["id"], "mira");
    assert_eq!(kinds.len(), 3, "{kinds:?}");
    assert!(panel_kinds(&json!({})).is_empty());
    // What a list's links must point at follows the pick: it narrows
    // nothing here, and a field's value beside it still does.
    let of_picked = |filter: Value| {
        let list = json!({"slot": "main", "component": "view.table",
                          "bind": {"items": ["shot", filter]}});
        panel_kinds(&board(json!([list]), json!({}), json!({})))
    };
    assert_eq!(
        of_picked(json!({"location": "$picked"})),
        [("shot".to_string(), None)]
    );
    let kinds = of_picked(json!({"location": "$picked", "mood": "tense"}));
    assert_eq!(kinds[0].1, json!({"mood": "tense"}).as_object().cloned());
}

fn record(message: Message) -> TranscriptRecord {
    TranscriptRecord::Message { message }
}

fn user(text: &str, panel: Option<&str>, attachments: Vec<Attachment>) -> Message {
    Message {
        id: MessageId::generate(),
        role: Role::User,
        author: None,
        panel: panel.map(str::to_string),
        attachments,
        file: None,
        at: Timestamp::now(),
        content: MessageContent::Text {
            text: text.to_string(),
        },
    }
}

fn dropped() -> Attachment {
    let blob = part(
        "content",
        ".polywright/local/blobs/dropped",
        "image/webp",
        b"drop",
    )
    .blob;
    Attachment {
        item: ItemId("drop".to_string()),
        name: "dropped.webp".to_string(),
        path: ProjectPath::new(".polywright/local/blobs/dropped").unwrap(),
        blob,
    }
}

#[test]
fn the_latest_message_the_user_wrote_is_what_is_asked() {
    assert_eq!(Asked::latest(&[]), Asked::default());
    let answer = Message {
        content: MessageContent::Answer {
            question: QuestionId("q".to_string()),
            answer: Answer::Option(0),
        },
        ..user("", None, Vec::new())
    };
    let records = [
        record(user("first", None, Vec::new())),
        record(user("this one", Some("board"), vec![dropped()])),
        record(answer),
    ];
    let asked = Asked::latest(&records);
    assert_eq!(asked.text, "this one");
    assert_eq!(asked.panel.as_deref(), Some("board"));
    assert_eq!(asked.attached, vec![key("attachment/drop")]);
    assert_eq!(asked.part_of, None);
}

#[test]
fn the_item_whose_part_a_file_asked_about_is_is_in_focus() {
    use polywright_core::conversation::{FileContext, FilePart};
    let sheet = FilePart {
        item: "character/mira".to_owned(),
        slot: "sheet".to_owned(),
    };
    let about = |part: Option<FilePart>| Message {
        file: Some(Box::new(FileContext::media(
            "art/mira.png",
            "image/png",
            part,
        ))),
        ..user("make her hat red", None, Vec::new())
    };
    let asked = Asked::latest(&[record(about(Some(sheet)))]);
    assert_eq!(asked.part_of, Some(key("character/mira")));
    let loose = Asked::latest(&[record(about(None))]);
    assert_eq!(loose.part_of, None);
    let unit = rig().unit();
    let focus = unit.service.focus(&asked, &BTreeSet::new());
    assert_eq!(keys(&focus)[0], "character/mira");
    let text = entries(&focus);
    assert!(
        text[0]
            .1
            .contains("the file the user asked about is its part")
    );
    assert!(!focus.paths.is_empty(), "its files are sent to be seen");
}

#[test]
fn a_mentioned_item_and_what_it_links_to_are_in_focus_with_their_files() {
    let unit = rig().unit();
    let focus = unit
        .service
        .focus(&asking("Redraw @shot/opening please"), &BTreeSet::new());
    let region = focus.region.as_ref().unwrap();
    assert_eq!(region.name, FOCUS);
    assert_eq!(
        region.volatility,
        leviath_core::region::Volatility::Rewritten
    );
    assert_eq!(
        region.kind,
        leviath_core::region::RegionKind::HashMap {
            max_entries: Some(MAX_ITEMS)
        }
    );
    assert_eq!(region.max_tokens, FOCUS_TOKENS);
    assert_eq!(focus.left_out, None);
    assert_eq!(keys(&focus), ["shot/opening", "character/mira"]);
    let text = entries(&focus);
    assert!(text[0].1.contains("the user mentioned it"), "{}", text[0].1);
    assert!(text[1].1.contains("an item in focus links to it"));
    let sheet = part("sheet", "art/mira.png", "image/png", &png()).blob;
    assert_eq!(
        focus.paths.get(&sheet.sha256).map(ProjectPath::as_str),
        Some("art/mira.png")
    );
    let stored: Vec<&BlobRef> = region.content[1]
        .content
        .stored()
        .filter_map(Part::blob)
        .collect();
    assert_eq!(stored, [&sheet]);
    assert!(region_text(region).contains("art/mira.png"));
}

#[test]
fn nothing_named_brings_nothing_into_focus() {
    let unit = rig().unit();
    let focus = unit.service.focus(&asking("hello"), &BTreeSet::new());
    assert!(focus.region.is_none());
    assert!(focus.paths.is_empty());
    let missing = unit.service.focus(&asking("@prop/gone"), &BTreeSet::new());
    assert!(missing.region.is_none());
}

#[test]
fn an_attached_item_is_in_focus_without_sending_its_file_twice() {
    let unit = rig().unit();
    let asked = Asked {
        attached: vec![key("attachment/drop")],
        ..asking("what is this")
    };
    let sent = BTreeSet::from([dropped().blob.sha256]);
    let focus = unit.service.focus(&asked, &sent);
    assert_eq!(keys(&focus), ["attachment/drop"]);
    assert!(entries(&focus)[0].1.contains("the user attached it"));
    assert!(focus.paths.is_empty());
}

#[test]
fn a_named_kind_brings_its_items() {
    let unit = rig().unit();
    let focus = unit
        .service
        .focus(&asking("how are the shots?"), &BTreeSet::new());
    assert_eq!(keys(&focus), ["shot/opening"]);
    assert!(entries(&focus)[0].1.contains("the user named its kind"));
    unit.rig.store.fail.set("load_kinds");
    let unread = unit
        .service
        .focus(&asking("how are the shots?"), &BTreeSet::new());
    assert!(
        unread.region.is_none(),
        "kinds that can't be read name none"
    );
}

fn with_panel(rig: &Rig, doc: Value) {
    let workspace = WorkspaceManifest {
        views: vec![ViewSpec {
            id: "board".to_string(),
            title: "Board".to_string(),
            description: String::new(),
            doc,
            accepted: true,
            storage: Default::default(),
            error: None,
        }],
    };
    rig.store.inner.save_workspace(&workspace).unwrap();
}

#[test]
fn the_panel_asked_from_brings_the_items_it_shows() {
    let rig = rig();
    with_panel(
        &rig,
        board(
            json!([
                {"slot": "main", "component": "view.table", "bind": {"items": ["shot"]}},
                {"slot": "bad", "component": "view.table", "bind": {"items": ["Not A Kind"]}},
                {"slot": "cast", "component": "view.table",
                 "bind": {"items": ["character", {"id": "nobody"}]}}
            ]),
            json!({"picked": {"kind": "character"}}),
            json!({}),
        ),
    );
    let unit = rig.unit();
    let from = |panel: &str| Asked {
        panel: Some(panel.to_string()),
        ..asking("tidy this")
    };
    let focus = unit.service.focus(&from("board"), &BTreeSet::new());
    assert_eq!(keys(&focus), ["shot/opening", "character/mira"]);
    assert!(
        entries(&focus)[1]
            .1
            .contains("the panel the user asked from shows it")
    );
    let gone = unit.service.focus(&from("gone"), &BTreeSet::new());
    assert!(gone.region.is_none());
}

#[test]
fn a_panel_brings_only_the_kinds_it_shows() {
    let rig = rig();
    let shown =
        json!([{"slot": "main", "component": "view.table", "bind": {"items": ["character"]}}]);
    with_panel(&rig, board(shown, json!({}), json!({})));
    let unit = rig.unit();
    let asked = Asked {
        panel: Some("board".to_string()),
        ..asking("tidy this")
    };
    assert_eq!(
        keys(&unit.service.focus(&asked, &BTreeSet::new())),
        ["character/mira"]
    );
}

#[test]
fn the_budgets_leave_out_items_and_files_and_say_so() {
    let rig = rig();
    let store = &rig.store.inner;
    let root = rig.project.root.clone();
    let mut text = String::new();
    for n in 0..MAX_ITEMS + 2 {
        let id = format!("extra{n:02}");
        let path = format!("art/{id}.png");
        std::fs::write(root.join(&path), id.as_bytes()).unwrap();
        let mut extra = item(&format!("character/{id}"));
        extra
            .parts
            .push(part("sheet", &path, "image/png", id.as_bytes()));
        store.save_item(&extra).unwrap();
        text.push_str(&format!("@character/{id} "));
    }
    let mut ghost = item("location/ghost");
    ghost
        .parts
        .push(part("plate", "art/none.png", "image/png", b"x"));
    store.save_item(&ghost).unwrap();
    text.push_str("@location/ghost");
    let unit = rig.unit();
    let focus = unit.service.focus(&asking(&text), &BTreeSet::new());
    let all = entries(&focus);
    assert_eq!(all.len(), MAX_ITEMS);
    assert_eq!(keys(&focus).len(), MAX_ITEMS);
    assert_eq!(focus.paths.len(), MAX_FILES);
    assert_eq!(
        focus.left_out.as_deref(),
        Some(
            "Left out of focus to keep the context small: character/extra12, \
             character/extra13, location/ghost, character/mira."
        )
    );
}

#[test]
fn an_item_over_the_text_budget_is_cut_and_the_region_stops_at_its_total() {
    let rig = rig();
    let store = &rig.store.inner;
    let mut text = String::new();
    for n in 0..MAX_ITEMS {
        let mut long = item(&format!("location/long{n:02}"));
        long.fields
            .insert("notes".into(), json!("x".repeat(ITEM_BYTES)));
        store.save_item(&long).unwrap();
        text.push_str(&format!("@location/long{n:02} "));
    }
    let unit = rig.unit();
    let focus = unit.service.focus(&asking(&text), &BTreeSet::new());
    let all = entries(&focus);
    assert!(all[0].1.ends_with(crate::context::CUT), "{}", all[0].1);
    let kept = keys(&focus).len();
    let each = (ITEM_BYTES + crate::context::CUT.len()).div_ceil(4);
    assert_eq!(kept, FOCUS_TOKENS / each);
    let region = focus.region.as_ref().unwrap();
    assert!(region.current_tokens <= FOCUS_TOKENS);
    // The strongest stay: the first mentioned, in the order mentioned.
    assert_eq!(keys(&focus)[0], "location/long00");
    assert!(focus.left_out.unwrap().starts_with(LEFT_OUT));
}

#[test]
fn bytes_come_from_the_recorded_file_while_it_holds_them_or_else_the_blob_cache() {
    let rig = rig();
    let unit = rig.unit();
    let picture = png();
    let sheet = part("sheet", "art/mira.png", "image/png", &picture).blob;
    let cached = part("content", "x.png", "image/png", b"cached").blob;
    unit.service
        .store
        .put_blob(&cached.sha256, b"cached")
        .unwrap();
    let paths = BTreeMap::from([
        (
            sheet.sha256.clone(),
            ProjectPath::new("art/mira.png").unwrap(),
        ),
        (
            cached.sha256.clone(),
            ProjectPath::new("art/gone.png").unwrap(),
        ),
    ]);
    let source = unit.service.blob_source(paths);
    assert_eq!(source.fetch(&sheet).as_deref(), Some(&picture[..]));
    assert_eq!(source.fetch(&cached).as_deref(), Some(&b"cached"[..]));
    std::fs::write(unit.rig.project.root.join("art/mira.png"), b"changed").unwrap();
    assert_eq!(source.fetch(&sheet), None, "a changed file is not its part");
    unit.rig.store.fail.set("load_blob");
    assert_eq!(source.fetch(&cached), None);
}

#[test]
fn a_query_keeps_the_items_whose_fields_and_id_it_names() {
    let mut mira = item("character/mira");
    mira.fields.insert("name".to_string(), json!("Mira"));
    let query = |value: Value| value.as_object().cloned();
    let catalog = KindCatalog::default();
    assert!(matches(&mira, None, &catalog));
    assert!(matches(
        &mira,
        query(json!({"id": "mira", "name": "Mira"})).as_ref(),
        &catalog
    ));
    assert!(!matches(
        &mira,
        query(json!({"name": "Ana"})).as_ref(),
        &catalog
    ));
    assert!(!matches(
        &mira,
        query(json!({"id": "ana"})).as_ref(),
        &catalog
    ));
}

#[test]
fn a_query_reads_a_field_the_item_leaves_out_as_its_kinds_default() {
    // As a panel bound to items: [person, {role: author}] lists her, the
    // focus has her too.
    let person: polywright_core::kind::KindDef = serde_json::from_value(json!({
        "id": "person", "name": "Person",
        "fields": {"type": "object", "properties": {
            "role": {"type": "string", "enum": ["author", "lead"], "default": "author"}
        }}
    }))
    .unwrap();
    let (catalog, _) = KindCatalog::with_project(vec![person]);
    let ada = item("person/ada");
    let query = |value: Value| value.as_object().cloned();
    assert!(matches(
        &ada,
        query(json!({"role": "author"})).as_ref(),
        &catalog
    ));
    assert!(matches(
        &ada,
        query(json!({"role": ["lead", "author"]})).as_ref(),
        &catalog
    ));
    assert!(!matches(
        &ada,
        query(json!({"role": "lead"})).as_ref(),
        &catalog
    ));
}
