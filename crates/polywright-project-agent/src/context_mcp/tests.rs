//! The context MCP server: what a run reads, what it proposes and what is
//! refused at once, and the panels it may write.

use std::path::Path;
use std::time::Duration;

use panel_spec::slice::Region;
use polywright_context::item::{ItemRecord, PartRef};
use polywright_context::kind::KindDef;
use polywright_context::stage::{SliceScope, Staged};
use polywright_context::testing::Seed;
use polywright_context::{Actor, Origin, RunScope};
use serde_json::{Value, json};

use polywright_context::backend::FsItems;
use polywright_core::store::{FsStateStore, StateStore};

use super::look::{
    CHANGED_SINCE, FLAGGED, LOOK_AGAIN, LOOKED_ENOUGH, REPAIR_FIRST, STILL_BLOCKED, UNCHECKED,
};
use super::*;
use crate::look_desk;
use crate::run_docs::panel_hash;

/// The fixture's kinds.
const KINDS: [&str; 3] = [
    r#"
id: character
name: Character
identity: [name]
fields: { type: object, properties: { name: { type: string }, age: { type: integer } } }
parts:
  - { name: sheet, accepts: ["image/*"] }
refs:
  - { name: friends, kind: character, many: true }
"#,
    r#"
id: shot
name: Shot
fields: { type: object, properties: { title: { type: string }, grid: { type: array } } }
parts:
  - { name: frame, accepts: ["image/*"] }
refs:
  - { name: cast, kind: character, many: true }
"#,
    r#"
id: note
name: Note
internal: true
fields: { type: object, properties: { title: { type: string } } }
"#,
];

/// A 2x2 PNG.
pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
    let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([9, 8, 7, 255]));
    let mut bytes = Vec::new();
    picture
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

/// A project on disk: Mira (with a sheet) and the opening shot.
pub(crate) struct Fixture {
    pub(crate) temp: tempfile::TempDir,
    pub(crate) workspace: tempfile::TempDir,
    pub(crate) site: ContextSite,
}

impl Fixture {
    pub(crate) fn root(&self) -> &Path {
        self.temp.path()
    }

    /// The run's desk, written.
    pub(crate) fn desk(&self, edit: impl FnOnce(&mut RunDesk)) -> RunDesk {
        let mut desk = RunDesk {
            run: self.site.run.clone(),
            agent: "artist".to_owned(),
            scope: RunScope {
                create_kinds: ["shot".to_owned(), "note".to_owned()].into(),
                mutate_items: ["shot/opening".to_owned()].into(),
                mutate_kinds: Default::default(),
            },
            fed: [("shot/opening".to_owned(), 1)].into(),
            workspace: Some(self.workspace.path().to_path_buf()),
            ..RunDesk::default()
        };
        edit(&mut desk);
        StagedRun::new(self.root(), &desk.run)
            .write_desk(&desk)
            .unwrap();
        desk
    }

    /// What the run staged.
    pub(crate) fn staged(&self) -> Vec<Staged> {
        StagedRun::new(self.root(), &self.site.run)
            .entries()
            .unwrap()
    }

    /// The tool `name`'s answer to `args`, and whether it is an error.
    pub(crate) fn call(&self, name: &str, args: Value) -> (Value, bool) {
        let answer = call(&self.site, name, &args);
        let text = answer["content"][0]["text"].as_str().unwrap_or_default();
        let value = serde_json::from_str(text).unwrap_or(Value::String(text.to_owned()));
        (value, answer["isError"] == true)
    }

    /// The error code the tool `name` refuses `args` with.
    pub(crate) fn refused(&self, name: &str, args: Value) -> String {
        let (value, error) = self.call(name, args);
        assert!(error, "{value}");
        value["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }
}

pub(crate) fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let items = FsItems::new(temp.path());
    std::fs::create_dir_all(items.dir()).unwrap();
    for text in KINDS {
        let kind: KindDef = panel_spec::yaml::from_yaml(text).unwrap();
        items.save_kind(&kind).unwrap();
    }
    let registry = leviath_core::mime::MimeRegistry::builtin();
    std::fs::create_dir_all(temp.path().join("art")).unwrap();
    std::fs::write(temp.path().join("art/mira.png"), png(2, 2)).unwrap();
    let mut mira = ItemRecord::new(
        polywright_context::kind::KindId::new("character").unwrap(),
        polywright_context::ids::ItemId("mira".to_owned()),
    );
    mira.fields.insert("name".to_owned(), json!("Mira"));
    let path = panel_spec::path::ProjectPath::new("art/mira.png").unwrap();
    mira.parts
        .push(PartRef::detect("sheet", path, png(2, 2), &registry));
    items.save_item(&mira).unwrap();
    let mut opening = ItemRecord::new(
        polywright_context::kind::KindId::new("shot").unwrap(),
        polywright_context::ids::ItemId("opening".to_owned()),
    );
    opening.fields.insert("title".to_owned(), json!("Opening"));
    items.save_item(&opening).unwrap();
    let site = ContextSite {
        project: temp.path().to_path_buf(),
        run: "task_1".to_owned(),
    };
    Fixture {
        temp,
        workspace: tempfile::tempdir().unwrap(),
        site,
    }
}

fn rpc(site: &ContextSite, lines: &str) -> Vec<Value> {
    let mut out = Vec::new();
    serve(site, lines.as_bytes(), &mut out).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn the_servers_tools_never_look_like_leviaths_own_context_tools() {
    // Leviath answers every tool named `context_…` itself, before any server
    // sees it, so a server named like that would have all its calls refused.
    assert!(!format!("{SERVER}__describe_registry").starts_with("context_"));
}

#[test]
fn it_speaks_mcp_and_lists_the_tools_for_the_run() {
    let f = fixture();
    let answers = rpc(
        &f.site,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n\n\
         {\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\
         {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n\
         {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}\n\
         {\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"nope\"}}\n\
         {\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"what\"}\n\
         {\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"tools/call\",\"params\":{\"name\":\"describe_catalog\",\"arguments\":{}}}\n\
         not json\n",
    );
    assert_eq!(answers.len(), 7, "a notification is not answered");
    assert_eq!(answers[5]["result"]["isError"], false);
    assert_eq!(answers[0]["result"]["protocolVersion"], PROTOCOL);
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], SERVER);
    assert_eq!(answers[1]["result"], json!({}));
    let names: Vec<&str> = answers[2]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    // With no desk yet, the reads only.
    assert_eq!(names, tool_names(Access::Read));
    assert_eq!(answers[3]["error"]["code"], -32602);
    assert_eq!(answers[4]["error"]["code"], -32601);
    assert_eq!(answers[6]["error"]["code"], -32700);
    // A slice run is given its reads and its one write.
    f.desk(|desk| {
        desk.slice = Some(SliceScope {
            item: "shot/opening".to_owned(),
            slot: None,
            field: Some("/title".to_owned()),
            region: Region::TextRange { start: 0, end: 1 },
            halo: None,
        });
    });
    let listed = rpc(
        &f.site,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
    );
    assert_eq!(listed[0]["result"]["tools"].as_array().unwrap().len(), 11);
    assert_eq!(tool_names(Access::Read), READ_TOOLS);
    // Its tools are named as a stage lists them.
    assert_eq!(tool_name("read_item"), "items__read_item");
    assert_eq!(
        f.site.args(),
        [
            "context-mcp",
            "--project",
            &f.root().display().to_string(),
            "--run",
            "task_1"
        ]
    );
}

#[test]
fn a_graph_gets_the_server_and_its_tools_on_every_stage_that_calls_tools() {
    let mut graph = json!({
        "stages": [
            {"name": "work", "tools": ["read_file"]},
            {"name": "draw", "tools": []},
            {"name": "out", "mode": "output", "tools": ["submit_output"]}
        ]
    });
    let site = ContextSite {
        project: "/p".into(),
        run: "r".to_owned(),
    };
    with_context_tools(&mut graph, Path::new("/bin/pw"), &site, Access::Read);
    assert_eq!(graph["mcp_servers"][0]["name"], SERVER);
    assert_eq!(graph["stages"][0]["tools"].as_array().unwrap().len(), 10);
    assert_eq!(
        graph["stages"][1]["tools"],
        json!([]),
        "a media stage stays"
    );
    assert_eq!(graph["stages"][2]["tools"], json!(["submit_output"]));
    // Which may go unasked is the launch's to say, never a blanket "allow".
    assert_eq!(graph["tool_permissions"]["items__read_item"], Value::Null);
    // A stage that names the store's tools it uses keeps only those the
    // run was granted, and gets no others.
    let mut planned = json!({
        "stages": [
            {"name": "plan", "tools": ["read_file", "items__find_items", "items__write_panel_spec"]},
            {"name": "write", "tools": ["submit_output"]}
        ]
    });
    with_context_tools(&mut planned, Path::new("/bin/pw"), &site, Access::Read);
    assert_eq!(
        planned["stages"][0]["tools"],
        json!(["read_file", "items__find_items"])
    );
    assert_eq!(planned["stages"][1]["tools"].as_array().unwrap().len(), 10);
    // Attached again, the server takes the place of the one before.
    with_context_tools(&mut graph, Path::new("/bin/pw"), &site, Access::Slice);
    assert_eq!(graph["mcp_servers"].as_array().unwrap().len(), 1);
    assert_eq!(tool_specs(Access::Slice).len(), 11);
}

#[test]
fn a_stage_marked_to_keep_its_own_tools_gets_none_of_the_store_s() {
    // Live run 6: an animation's keep step, given the store's tools beside
    // its two, read the catalog and items for ten turns instead of saving
    // its frame.
    let mut graph = json!({
        "stages": [
            {"name": "plan", "tools": ["read_file"]},
            {"name": "keep", "tools": ["context_list", "context_export"], OWN_TOOLS: true},
            {"name": "out", "mode": "output", "tools": ["submit_output"], OWN_TOOLS: true}
        ]
    });
    let site = ContextSite {
        project: "/p".into(),
        run: "r".to_owned(),
    };
    with_context_tools(&mut graph, Path::new("/bin/pw"), &site, Access::Propose);
    assert!(graph["stages"][0]["tools"].as_array().unwrap().len() > 1);
    assert_eq!(
        graph["stages"][1]["tools"],
        json!(["context_list", "context_export"])
    );
    // The mark is PolyWright's alone: Leviath is never sent it.
    for stage in graph["stages"].as_array().unwrap() {
        assert!(stage.get(OWN_TOOLS).is_none(), "{stage}");
    }
    let mut marked = json!({"stages": [{"name": "a", OWN_TOOLS: true}, "not a stage"]});
    unmark(&mut marked);
    assert_eq!(marked, json!({"stages": [{"name": "a"}, "not a stage"]}));
    let mut none = json!({});
    unmark(&mut none);
    assert_eq!(none, json!({}));
}

#[test]
fn the_panel_designers_planner_only_reads_and_its_writers_write() {
    let catalog = polywright_agents::catalog();
    let designer = catalog.specialist(crate::panels::PANEL_DESIGNER).unwrap();
    let mut graph = designer.graph.clone();
    let site = ContextSite {
        project: "/p".into(),
        run: "r".to_owned(),
    };
    with_context_tools(&mut graph, Path::new("/bin/pw"), &site, Access::Design);
    let tools = |name: &str| -> Vec<String> {
        let stages = graph["stages"].as_array().unwrap();
        let stage = stages.iter().find(|stage| stage["name"] == name).unwrap();
        let tools = stage["tools"].as_array().unwrap().iter();
        tools
            .map(|tool| tool.as_str().unwrap().to_owned())
            .collect()
    };
    let plan = tools("plan");
    assert!(plan.contains(&tool_name("find_items")), "{plan:?}");
    assert!(!plan.contains(&tool_name("write_panel_spec")), "{plan:?}");
    assert!(!plan.contains(&tool_name(LOOK_TOOL)), "{plan:?}");
    let writer = tools("write_panel");
    assert!(
        writer.contains(&tool_name("write_panel_spec")),
        "{writer:?}"
    );
    assert!(writer.contains(&tool_name(LOOK_TOOL)), "{writer:?}");
}

#[test]
fn reads_describe_find_and_pin_what_the_run_saw() {
    let f = fixture();
    f.desk(|_| {});
    let (catalog, _) = f.call("describe_catalog", json!({}));
    assert!(catalog["components"].is_array() || catalog.is_object());
    let (registry, error) = f.call("describe_registry", json!({}));
    assert!(!error);
    assert!(
        registry["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k["id"] == "shot")
    );
    let (found, _) = f.call("find_items", json!({"kind": "character"}));
    assert_eq!(found[0]["key"], "character/mira");
    assert_eq!(
        f.refused("find_items", json!({"limit": "x"})),
        "SchemaViolation"
    );
    let (item, _) = f.call("read_item", json!({"item": "character/mira"}));
    assert_eq!(item["item"]["version"], 1);
    let desk = StagedRun::new(f.root(), "task_1").desk().unwrap().unwrap();
    assert_eq!(desk.fed.get("character/mira"), Some(&1), "pinned");
    assert_eq!(
        f.refused("read_item", json!({"item": "nope"})),
        "SchemaViolation"
    );
    assert_eq!(
        f.refused("read_item", json!({"item": "shot/ghost"})),
        "BindingUnresolvable"
    );
    assert_eq!(f.refused("read_item", json!({})), "SchemaViolation");
    // A picture as the run sees it, or its layers.
    let answer = call(
        &f.site,
        "read_asset",
        &json!({"item": "character/mira", "slot": "sheet"}),
    );
    assert_eq!(answer["content"][1]["type"], "image");
    assert_eq!(answer["content"][1]["mimeType"], "image/png");
    let (layers, _) = f.call(
        "read_asset",
        json!({"item": "character/mira", "slot": "sheet", "layers": true}),
    );
    assert_eq!(layers["layers"], json!([]));
    assert_eq!(
        f.refused(
            "read_asset",
            json!({"item": "shot/opening", "slot": "frame"})
        ),
        "AssetUnavailable"
    );
    assert_eq!(
        f.refused(
            "read_asset",
            json!({"item": "shot/ghost", "slot": "frame", "layers": true})
        ),
        "BindingUnresolvable"
    );
}

#[test]
fn a_run_with_no_desk_or_a_store_that_cant_be_read_is_refused() {
    let f = fixture();
    assert_eq!(
        f.refused("describe_registry", json!({})),
        "MutationNotPermitted"
    );
    let bad = ContextSite {
        run: "../x".to_owned(),
        ..f.site.clone()
    };
    let answer = call(&bad, "find_items", &json!({}));
    assert_eq!(answer["isError"], true);
    // A desk that doesn't parse.
    let staged = StagedRun::new(f.root(), "task_1");
    std::fs::create_dir_all(staged.dir()).unwrap();
    std::fs::write(staged.dir().join("run.json"), "{").unwrap();
    assert_eq!(f.refused("find_items", json!({})), "MutationNotPermitted");
    f.desk(|_| {});
    // Items that can't be read.
    let items = f.root().join(".polywright/items");
    std::fs::remove_dir_all(&items).unwrap();
    std::fs::write(&items, "in the way").unwrap();
    assert_eq!(
        f.refused("describe_registry", json!({})),
        "MutationNotPermitted"
    );
    assert_eq!(f.refused("find_items", json!({})), "MutationNotPermitted");
    assert_eq!(
        f.refused("read_item", json!({"item": "shot/opening"})),
        "MutationNotPermitted"
    );
}

#[test]
fn proposals_are_judged_at_once_and_staged_with_their_base() {
    let f = fixture();
    f.desk(|_| {});
    // A record PolyWright staged is no proposal to judge.
    let fed = Run::open(&f.site).unwrap();
    let opening = fed
        .store
        .backend()
        .load_item(&ItemKey::parse("shot/opening").unwrap())
        .unwrap()
        .unwrap();
    fed.staged
        .stage_record(opening, None, Actor::System, Origin::System)
        .unwrap();
    let (made, error) = f.call(
        "propose_create",
        json!({"kind": "shot", "id": "close-up", "fields": {"title": "Close"}, "note": "a close-up"}),
    );
    assert!(!error, "{made}");
    assert_eq!(made["placement"], "direct");
    // What it made, it may change in the same run.
    let (set, error) = f.call(
        "propose_set_field",
        json!({"item": "shot/close-up", "path": "/title", "value": "Closer", "placement": "review"}),
    );
    assert!(!error, "{set}");
    assert_eq!(set["placement"], "review");
    let (fed, error) = f.call(
        "propose_link",
        json!({"from": "shot/opening", "link": "cast", "to": "character/mira", "placement": "direct"}),
    );
    assert!(!error, "{fed}");
    let staged = f.staged();
    assert_eq!(staged.len(), 4);
    let Staged::Proposal { envelope, note, .. } = &staged[1] else {
        panic!("{staged:?}")
    };
    assert_eq!(note, "a close-up");
    assert_eq!(envelope.base_version, None, "a create has no base");
    assert_eq!(
        envelope.actor,
        Actor::Agent {
            id: "artist".to_owned(),
            run: Some("task_1".to_owned())
        }
    );
    assert_eq!(
        envelope.origin,
        Origin::Run {
            id: "task_1".to_owned()
        }
    );
    let Staged::Proposal { envelope, .. } = &staged[3] else {
        panic!()
    };
    assert_eq!(envelope.base_version, Some(1), "the fed version");
    // Refused at once, with what to do.
    assert_eq!(
        f.refused(
            "propose_create",
            json!({"kind": "character", "fields": {"name": "Ana"}})
        ),
        "OutOfScope"
    );
    assert_eq!(
        f.refused(
            "propose_set_field",
            json!({"item": "character/mira", "path": "/age", "value": 3})
        ),
        "OutOfScope"
    );
    assert_eq!(
        f.refused(
            "propose_set_field",
            json!({"item": "shot/opening", "path": "/title", "value": 5})
        ),
        "SchemaViolation"
    );
    assert_eq!(
        f.refused("propose_set_field", json!({"item": 5})),
        "SchemaViolation"
    );
    assert_eq!(f.refused("propose_create", json!({})), "SchemaViolation");
    assert_eq!(f.staged().len(), 4, "nothing refused is staged");
}

#[test]
fn every_propose_tool_builds_its_mutation() {
    let f = fixture();
    f.desk(|desk| {
        desk.scope.mutate_kinds.insert("note".to_owned());
        desk.placement = Placement::Review;
    });
    std::fs::create_dir_all(f.workspace.path().join("art")).unwrap();
    std::fs::write(f.workspace.path().join("art/opening.png"), png(2, 2)).unwrap();
    let calls = [
        (
            "propose_set_asset",
            json!({"item": "shot/opening", "slot": "frame", "path": "art/opening.png"}),
        ),
        (
            "propose_unlink",
            json!({"from": "shot/opening", "link": "cast", "to": "character/mira"}),
        ),
        (
            "propose_annotate",
            json!({"item": "shot/opening", "note": "too dark"}),
        ),
        (
            "propose_annotate",
            json!({"item": "shot/opening", "note": "here", "region": {"shape": "rect", "x": 0, "y": 0, "w": 1, "h": 1}}),
        ),
        (
            "propose_layer",
            json!({"item": "shot/opening", "slot": "frame", "layer": {"id": "l1", "kind": "strokes", "payload": {"ops": []}}}),
        ),
        (
            "register_type",
            json!({"kind": "note", "definition": {"id": "note", "name": "Note", "internal": true}}),
        ),
        (
            "propose_create",
            json!({"kind": "note", "on_duplicate": "reuse"}),
        ),
        (
            "propose_create",
            json!({"kind": "note", "on_duplicate": "create_anyway"}),
        ),
        (
            "propose_create",
            json!({"kind": "note", "on_duplicate": "variant_of"}),
        ),
    ];
    for (name, args) in calls {
        let (answer, error) = f.call(name, args.clone());
        assert!(!error, "{name} {args}: {answer}");
        assert_eq!(answer["placement"], "review", "the desk's default");
    }
    let staged = f.staged();
    let ops: Vec<String> = staged
        .iter()
        .map(|staged| match staged {
            Staged::Proposal { envelope, .. } => format!("{:?}", envelope.mutation.kind()),
            Staged::Record { .. } => "record".to_owned(),
        })
        .collect();
    assert_eq!(
        ops,
        [
            "SetAsset",
            "RemoveLink",
            "Annotate",
            "Annotate",
            "AddEditLayer",
            "RegisterType",
            "CreateItem",
            "CreateItem",
            "CreateItem"
        ]
    );
    let choices: Vec<OnDuplicate> = staged[6..]
        .iter()
        .map(|staged| match staged {
            Staged::Proposal { envelope, .. } => envelope.on_duplicate,
            Staged::Record { .. } => unreachable!(),
        })
        .collect();
    assert_eq!(
        choices,
        [
            OnDuplicate::Reuse,
            OnDuplicate::CreateAnyway,
            OnDuplicate::Link {
                rel: polywright_context::store::Relation::VariantOf
            }
        ]
    );
    assert_eq!(
        f.refused(
            "propose_annotate",
            json!({"item": "shot/opening", "note": "x", "region": 5})
        ),
        "SchemaViolation"
    );
    assert_eq!(
        f.refused(
            "propose_layer",
            json!({"item": "shot/opening", "slot": "frame", "layer": 5})
        ),
        "SchemaViolation"
    );
}

#[test]
fn a_changed_item_or_a_possible_duplicate_is_staged_with_a_warning() {
    let f = fixture();
    // Fed at a version the item has moved past.
    f.desk(|desk| {
        desk.fed.insert("shot/opening".to_owned(), 0);
        desk.scope.create_kinds.insert("character".to_owned());
    });
    let (held, error) = f.call(
        "propose_set_field",
        json!({"item": "shot/opening", "path": "/title", "value": "Later"}),
    );
    assert!(!error);
    assert!(
        held["warning"]
            .as_str()
            .unwrap()
            .contains("changed since you read it")
    );
    let (dupe, error) = f.call(
        "propose_create",
        json!({"kind": "character", "fields": {"name": "Mira"}}),
    );
    assert!(!error);
    assert!(dupe["warning"].as_str().unwrap().contains("character/mira"));
    assert_eq!(f.staged().len(), 2);
    // A proposal about an item it wasn't fed is guarded by the version now.
    let run = Run::open(&f.site).unwrap();
    assert_eq!(run.base("character/mira"), Some(1));
    assert_eq!(run.base("character/ghost"), None);
    assert_eq!(run.base("not a key"), None);
}

#[test]
fn staging_that_cant_be_written_or_read_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    f.desk(|_| {});
    let dir = StagedRun::new(f.root(), "task_1").dir().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let blocked = f.refused(
        "propose_set_field",
        json!({"item": "shot/opening", "path": "/title", "value": "X"}),
    );
    let pinned = f.refused("read_item", json!({"item": "shot/opening"}));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(blocked, "MutationNotPermitted");
    assert_eq!(pinned, "MutationNotPermitted");
    std::fs::create_dir_all(dir.join("proposals.jsonl")).unwrap();
    assert_eq!(
        f.refused(
            "propose_set_field",
            json!({"item": "shot/opening", "path": "/title", "value": "X"})
        ),
        "MutationNotPermitted"
    );
}

#[test]
fn a_slice_run_replaces_its_selection_and_nothing_else() {
    let f = fixture();
    f.desk(|desk| {
        desk.scope = RunScope {
            mutate_items: ["shot/opening".to_owned()].into(),
            ..RunScope::default()
        };
        desk.slice = Some(SliceScope {
            item: "shot/opening".to_owned(),
            slot: None,
            field: Some("/title".to_owned()),
            region: Region::TextRange { start: 0, end: 4 },
            halo: Some(0.2),
        });
    });
    assert_eq!(
        f.refused(
            "propose_set_field",
            json!({"item": "shot/opening", "path": "/title", "value": "X"})
        ),
        "OutOfScope"
    );
    let (note, error) = f.call(
        "propose_annotate",
        json!({"item": "shot/opening", "note": "ok"}),
    );
    assert!(!error, "{note}");
    let (replaced, error) = f.call(REPLACE_TOOL, json!({"text": "Clos"}));
    assert!(!error, "{replaced}");
    assert_eq!(f.staged().len(), 3, "the note, the field and its mark");
    // A second replacement would splice the same part over the first.
    assert_eq!(
        f.refused(REPLACE_TOOL, json!({"text": "Late"})),
        "OutOfScope"
    );
    assert_eq!(f.staged().len(), 3);
}

#[test]
fn what_polywright_keeps_reads_as_items_of_the_core_kinds_and_stays_read_only() {
    let f = fixture();
    let artist = crate::tests::animation::animator("sprite");
    FsStateStore::new(f.root())
        .save_specialist(&artist)
        .unwrap();
    let agent = format!("agent/{}", artist.id);
    f.desk(|desk| desk.panels = vec!["status".to_owned()]);
    // The registry counts the agent, a search finds it, and it reads whole.
    let (registry, error) = f.call("describe_registry", json!({}));
    assert!(!error, "{registry}");
    let kinds = registry["kinds"].as_array().unwrap();
    let agents = kinds.iter().find(|kind| kind["id"] == "agent").unwrap();
    assert_eq!(agents["count"], 1, "{agents}");
    let (found, _) = f.call("find_items", json!({"kind": "agent"}));
    assert_eq!(found[0]["key"], agent.as_str(), "{found}");
    let (read, error) = f.call("read_item", json!({"item": agent}));
    assert!(!error, "{read}");
    // A spec bound to it checks.
    let status = format!(
        "panel_id: status\ntitle: Status\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.agent_status\n    bind: {{ item: \"{agent}\" }}\n"
    );
    let (checked, error) = f.call("check_panel_spec", json!({"spec": status}));
    assert!(!error);
    assert_eq!(checked["errors"], json!([]), "{checked}");
    // Proposing a change to it is refused.
    f.desk(|desk| desk.scope.mutate_kinds = ["agent".to_owned()].into());
    let (refused, error) = f.call(
        "propose_set_field",
        json!({"item": agent, "path": "/name", "value": "X"}),
    );
    assert!(error, "{refused}");
    assert!(f.staged().is_empty());
}

/// A clean one-component spec of the panel `id`.
pub(crate) fn spec(id: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: Shots\nlayout: main\ncomponents:\n  - slot: main\n    component: view.field_grid\n    bind: {{ item: \"shot/opening\" }}\n    controllers: [ctl.field_edit]\n"
    )
}

#[test]
fn a_panel_showing_a_page_the_project_lacks_is_held_back_until_the_page_is_there() {
    let f = fixture();
    f.desk(|desk| desk.panels = vec!["canvas".to_owned()]);
    let web = |at: &str, entry: &str| {
        let shown = format!("component: view.web\n    props: {{ entry: \"{entry}\" }}\n");
        let table = "component: view.table\n    bind: { items: [shot] }\n";
        let (header, body) = match at {
            "header" => (format!("header:\n  - {shown}"), table.to_owned()),
            _ => (String::new(), shown),
        };
        format!(
            "panel_id: canvas\ntitle: Canvas\nlayout: main\n{header}components:\n  - slot: main\n    {body}"
        )
    };
    let errors = |spec: String| {
        let (checked, _) = f.call("check_panel_spec", json!({"spec": spec}));
        checked["errors"].as_array().cloned().unwrap_or_default()
    };
    // The page is not in the copy: refused, with what to do instead.
    for at in ["layout", "header"] {
        let found = errors(web(at, "web/canvas.html"));
        assert_eq!(found.len(), 1, "{at}: {found:?}");
        let said = found[0]["message"].as_str().unwrap();
        assert!(
            said.starts_with("no page named \"web/canvas.html\" is in the project. A panel writer can write a panel and documents, never a page. Show it with the built-in component that shows this ("),
            "{said}"
        );
        assert!(said.contains("view.diagram"), "{said}");
        assert!(
            said.ends_with("or, leave it out and say in your answer what you left out and why"),
            "{said}"
        );
    }
    let (refused, error) = f.call(
        "write_panel_spec",
        json!({"spec": web("layout", "web/canvas.html")}),
    );
    assert!(error, "{refused}");
    assert!(
        !f.workspace
            .path()
            .join(".polywright/panels/canvas.yaml")
            .exists()
    );
    // A path that cannot name a project file says so, once.
    let found = errors(web("layout", "../canvas.html"));
    assert_eq!(found.len(), 1, "{found:?}");
    // A page the copy has is written; the host opens a name as written, so
    // one with stray spaces is refused with the name quoted as typed.
    std::fs::create_dir_all(f.workspace.path().join("web")).unwrap();
    std::fs::write(f.workspace.path().join("web/canvas.html"), "<html></html>").unwrap();
    let found = errors(web("layout", " web/canvas.html "));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0]["message"]
            .as_str()
            .unwrap()
            .starts_with("no page named \" web/canvas.html \" is in the project."),
        "{found:?}"
    );
    let (written, error) = f.call(
        "write_panel_spec",
        json!({"spec": web("header", "web/canvas.html")}),
    );
    assert!(!error, "{written}");
    // A component with no marked prop is untouched.
    assert!(errors(spec("canvas")).is_empty());
    // A page only the project has (in a folder its ignore files leave out of
    // the copy) is there too, with or without a copy; with neither, it is not.
    std::fs::create_dir_all(f.root().join("dist")).unwrap();
    std::fs::write(f.root().join("dist/index.html"), "<html></html>").unwrap();
    assert!(errors(web("layout", "dist/index.html")).is_empty());
    f.desk(|desk| {
        desk.panels = vec!["canvas".to_owned()];
        desk.workspace = None;
    });
    assert!(errors(web("layout", "dist/index.html")).is_empty());
    assert_eq!(errors(web("layout", "web/none.html")).len(), 1);
}

#[test]
fn panel_specs_are_checked_and_written_only_for_the_runs_panels() {
    let f = fixture();
    f.desk(|desk| desk.panels = vec!["shots".to_owned()]);
    let (checked, error) = f.call("check_panel_spec", json!({"spec": spec("shots")}));
    assert!(!error);
    assert_eq!(checked["errors"], json!([]), "{checked}");
    let (bad, _) = f.call(
        "check_panel_spec",
        json!({"spec": "panel_id: shots\ntitle: S\n"}),
    );
    assert!(!bad["errors"].as_array().unwrap().is_empty());
    // Each answer with problems counts a round of fixes, per panel.
    assert_eq!(bad["rounds_left"], 2, "{bad}");
    assert!(bad["next"].as_str().unwrap().contains("suggested edits"));
    assert!(checked.get("rounds_left").is_none(), "{checked}");
    assert_eq!(
        f.refused("check_panel_spec", json!({"spec": "- not a panel"})),
        "ParseError"
    );
    // A note suggests, and never holds a spec back.
    let unpicked = "panel_id: shots\ntitle: S\nlayout: main\nselections:\n  shot: { kind: shot, default: first }\nheader:\n  - controllers: [{ pack: ctl.create, kind: shot, select: shot }]\ncomponents:\n  - slot: main\n    component: view.field_grid\n    bind: { item: $shot }\n";
    let (noted, error) = f.call("check_panel_spec", json!({"spec": unpicked}));
    assert!(!error);
    assert_eq!(noted["errors"], json!([]), "{noted}");
    assert_eq!(noted["notes"][0]["severity"], "note", "{noted}");
    assert!(noted.get("rounds_left").is_none(), "{noted}");
    let (written, _) = f.call("write_panel_spec", json!({"spec": unpicked}));
    assert_eq!(written["written"], true, "{written}");
    assert_eq!(written["notes"][0]["severity"], "note", "{written}");
    let both = unpicked.replace("view.field_grid", "view.nothing");
    // A write that wrote nothing is an error, so no writer takes it for a
    // panel (live run 17's did).
    let (unwritten, error) = f.call("write_panel_spec", json!({"spec": both}));
    assert!(error, "{unwritten}");
    assert_eq!(unwritten["written"], false, "{unwritten}");
    assert_eq!(unwritten["notes"][0]["severity"], "note", "{unwritten}");
    // Every answer with notes says to apply them: after its own next step,
    // or as the only one. Live run 5's writers were told only "make the
    // suggested edits", and left the notes beside them.
    assert_eq!(noted["next"], APPLY_NOTES, "{noted}");
    assert_eq!(written["next"], APPLY_NOTES, "{written}");
    let next = unwritten["next"].as_str().unwrap();
    assert!(
        next.starts_with("Make exactly the suggested edits"),
        "{next}"
    );
    assert!(next.ends_with(ALSO_NOTES), "{next}");
    assert!(
        checked.get("next").is_none(),
        "no notes, nothing to say: {checked}"
    );
    // A string with `: ` left unquoted is told to quote it.
    let colon = "panel_id: shots\ntitle: S\ndescription: Shots: pick one\nlayout: main\n";
    let (unquoted, error) = f.call("check_panel_spec", json!({"spec": colon}));
    assert!(error);
    let fix = unquoted["error"]["suggestions"][0].as_str().unwrap();
    assert!(fix.contains("double quotes"), "{unquoted}");
    let unparsed = "panel_id: shots\ntitle: S\nlayout: [what\n";
    assert_eq!(
        f.refused("check_panel_spec", json!({"spec": unparsed})),
        "ParseError"
    );
    let odd = "panel_id: shots\ntitle: S\nlayout: 5\ncomponents: nope\n";
    let (odd, _) = f.call("check_panel_spec", json!({"spec": odd}));
    assert_eq!(odd["errors"][0]["code"], "ParseError", "{odd}");
    assert_eq!(
        f.refused("write_panel_spec", json!({"spec": spec("other")})),
        "OutOfScope"
    );
    let (unwritten, _) = f.call(
        "write_panel_spec",
        json!({"spec": "panel_id: shots\ntitle: S\n"}),
    );
    assert_eq!(unwritten["written"], false);
    assert_eq!(unwritten["rounds_left"], 0, "{unwritten}");
    assert!(unwritten["next"].as_str().unwrap().contains("No rounds"));
    let (written, error) = f.call("write_panel_spec", json!({"spec": spec("shots")}));
    assert!(!error, "{written}");
    assert_eq!(written["path"], ".polywright/panels/shots.yaml");
    // The writer's validator passes an answer naming the panel written,
    // and refuses one naming a panel no write went through.
    let answer = |id: &str| json!({"submission": json!({"id": id, "title": "S"}).to_string()});
    let (passed, _) = f.call("check_written", answer("shots"));
    assert_eq!(passed, json!({"ok": true}));
    let (refused, _) = f.call("check_written", answer("never"));
    assert_eq!(refused["ok"], false, "{refused}");
    // The plan's way to plan nothing is noted for PolyWright to read.
    let reason = json!({"missing_kinds": [], "why": "Shots covers it."});
    let (noted, error) = f.call("no_plan", reason);
    assert!(!error && noted["noted"] == true, "{noted}");
    assert!(
        f.workspace
            .path()
            .join(".polywright/panels/shots.yaml")
            .is_file()
    );
    // With nowhere to write it.
    f.desk(|desk| {
        desk.panels = vec!["shots".to_owned()];
        desk.workspace = None;
    });
    assert_eq!(
        f.refused("write_panel_spec", json!({"spec": spec("shots")})),
        "MutationNotPermitted"
    );
    // Or a copy it can't write in.
    let blocked = tempfile::tempdir().unwrap();
    std::fs::write(blocked.path().join(".polywright"), "x").unwrap();
    f.desk(|desk| {
        desk.panels = vec!["shots".to_owned()];
        desk.workspace = Some(blocked.path().to_path_buf());
    });
    assert_eq!(
        f.refused("write_panel_spec", json!({"spec": spec("shots")})),
        "MutationNotPermitted"
    );
}

#[test]
fn a_designer_changing_panels_in_place_may_not_rework_one() {
    let f = fixture();
    // The project keeps `shots`, committed, and `notes`, on this machine.
    let keep = |id: &str, storage: PanelStorage| {
        let file = polywright_core::panel::from_text(&spec(id)).unwrap();
        polywright_core::panel::write_panel(f.root(), storage, &file).unwrap();
    };
    keep("shots", PanelStorage::Committed);
    keep("notes", PanelStorage::Local);
    let table = |id: &str| {
        format!(
            "panel_id: {id}\ntitle: Shots\nlayout: main\ncomponents:\n  - slot: main\n    \
             component: view.table\n    bind: {{ items: [shot] }}\n"
        )
    };
    let panels = || vec!["shots".to_owned(), "notes".to_owned(), "fresh".to_owned()];
    // A run that may rework writes the table.
    f.desk(|desk| desk.panels = panels());
    let (written, error) = f.call("write_panel_spec", json!({"spec": table("shots")}));
    assert!(!error, "{written}");
    // One that changes panels in place is refused it, for either panel,
    // against the panel as the project has it, with why.
    f.desk(|desk| {
        desk.panels = panels();
        desk.panels_in_place = true;
    });
    for id in ["shots", "notes"] {
        let (refused, error) = f.call("write_panel_spec", json!({"spec": table(id)}));
        assert!(error, "{refused}");
        assert_eq!(refused["error"]["code"], "OutOfScope", "{refused}");
        let message = refused["error"]["message"].as_str().unwrap();
        assert_eq!(
            message,
            format!(
                "this run changes the panel {id} in place, and this write reworks it: its main \
                 part shows view.table in place of view.field_grid"
            )
        );
        let expected = refused["error"]["expected"].as_str().unwrap();
        assert!(expected.contains("agreed with the user as a proposal first"));
    }
    // A small change is written.
    let retitled = spec("shots").replace("title: Shots", "title: Every shot");
    let (written, error) = f.call("write_panel_spec", json!({"spec": retitled}));
    assert!(!error, "{written}");
    // A panel the project lacks, or keeps as a file that is no panel, has
    // nothing to rework: the fence and the check speak for those.
    let (fresh, error) = f.call("write_panel_spec", json!({"spec": table("fresh")}));
    assert!(!error, "{fresh}");
    let broken = polywright_core::panel::panel_path(f.root(), PanelStorage::Committed, "shots");
    std::fs::write(broken, "panel_id: [").unwrap();
    let (written, error) = f.call("write_panel_spec", json!({"spec": table("shots")}));
    assert!(!error, "{written}");
}

#[test]
fn a_designer_writes_its_panels_and_as_many_new_ones_as_its_desk_allows() {
    let f = fixture();
    // The project has the panel `locked` already.
    let locked = polywright_core::panel::from_text(&spec("locked")).unwrap();
    polywright_core::panel::write_panel(f.root(), PanelStorage::Committed, &locked).unwrap();
    f.desk(|desk| {
        desk.panels = vec!["shots".to_owned()];
        desk.new_panels = 1;
        desk.local_panels = true;
    });
    // Its tools: the reads, the panel tools and the look; nothing to propose.
    let listed = rpc(
        &f.site,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
    );
    let names: Vec<&str> = listed[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, tool_names(Access::Design));
    assert!(names.contains(&LOOK_TOOL));
    assert!(!names.contains(&"propose_create"));
    // Its own panel, kept on this machine, then one new one, again and
    // again; never a second, nor one the project has.
    let (written, error) = f.call("write_panel_spec", json!({"spec": spec("shots")}));
    assert!(!error, "{written}");
    assert_eq!(written["path"], ".polywright/local/panels/shots.yaml");
    for _ in 0..2 {
        let (fresh, error) = f.call("write_panel_spec", json!({"spec": spec("board")}));
        assert!(!error, "{fresh}");
    }
    let (value, error) = f.call("write_panel_spec", json!({"spec": spec("extra")}));
    assert!(error);
    assert_eq!(value["error"]["code"], "OutOfScope");
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("at most 1 new panels, and has written 1"),
        "{value}"
    );
    let (value, _) = f.call("write_panel_spec", json!({"spec": spec("locked")}));
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("may not change the panel locked"),
        "{value}"
    );
}

#[test]
fn a_look_at_a_written_panel_waits_for_its_verdict_once() {
    let f = fixture();
    f.desk(|desk| desk.panels = vec!["shots".to_owned()]);
    let run = Run::open(&f.site).unwrap();
    // Nothing written yet: nothing to look at.
    let args = json!({"panel": "shots", "brief": "The shots."});
    let error = look_panel(&run, &args, Duration::ZERO).unwrap_err();
    assert_eq!(error.code, ErrorCode::BindingUnresolvable);
    f.call("write_panel_spec", json!({"spec": spec("shots")}));
    let work = f.workspace.path();
    // Asked with no time to wait: not looked at.
    let looked = look_panel(&run, &args, Duration::ZERO).unwrap();
    let said = looked["content"][0]["text"].as_str().unwrap();
    assert!(said.contains("\"looked\":false"), "{said}");
    // Its verdict, left by PolyWright for the file as written, is answered.
    let text = std::fs::read_to_string(work.join(".polywright/panels/shots.yaml")).unwrap();
    let verdict = look_desk::LookVerdict::unjudged(&panel_hash(&text), "no camera");
    look_desk::write_verdict(work, "shots", &verdict);
    let answered = look_panel(&run, &args, Duration::from_secs(5)).unwrap();
    let said = answered["content"][0]["text"].as_str().unwrap();
    assert!(said.contains("no camera"), "{said}");
    // A verdict with problems makes them the writer's next step: a write
    // of the same file says they are still required, and one that changed
    // it says to check each was fixed.
    let mut repair = look_desk::LookVerdict::unjudged(&panel_hash(&text), "x");
    repair.judged = look_desk::Judged::Repair;
    repair.problems = vec![crate::look_desk::tests::found("Show the shots.")];
    let shown = json!([crate::look_desk::tests::found("Show the shots.")]);
    look_desk::write_verdict(work, "shots", &repair);
    let answered = look_panel(&run, &args, Duration::from_secs(5)).unwrap();
    let said: Value =
        serde_json::from_str(answered["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(said["required"], shown, "{said}");
    assert_eq!(said["next"], REPAIR_FIRST);
    let (again, _) = f.call("write_panel_spec", json!({"spec": spec("shots")}));
    assert_eq!(again["required"], shown, "{again}");
    assert_eq!(again["next"], STILL_BLOCKED);
    let fixed = spec("shots").replace("title: Shots", "title: All shots");
    let (fixed, _) = f.call("write_panel_spec", json!({"spec": fixed}));
    assert_eq!(fixed["repaired"], shown, "{fixed}");
    assert_eq!(fixed["next"], LOOK_AGAIN);
    // Looked at once more and still blocked: what is left stays flagged.
    let fixed_text = std::fs::read_to_string(work.join(".polywright/panels/shots.yaml")).unwrap();
    let mut second = repair.clone();
    second.hash = panel_hash(&fixed_text);
    second.round = look_desk::MOST_LOOKS;
    look_desk::write_verdict(work, "shots", &second);
    let third = spec("shots").replace("title: Shots", "title: Every shot");
    let (third, _) = f.call("write_panel_spec", json!({"spec": third}));
    assert_eq!(third["flagged"], shown, "{third}");
    assert_eq!(third["next"], FLAGGED);
    let (spent, _) = f.call(LOOK_TOOL, args.clone());
    assert_eq!(spent["looked"], false, "{spent}");
    assert_eq!(spent["why"], LOOKED_ENOUGH);
    assert_eq!(spent["flagged"], shown);
    // A second look that found nothing: repaired, nothing more said.
    second.judged = look_desk::Judged::Good;
    second.problems.clear();
    look_desk::write_verdict(work, "shots", &second);
    let (good, _) = f.call("write_panel_spec", json!({"spec": spec("shots")}));
    assert!(
        good.get("flagged").is_none() && good.get("next").is_none(),
        "{good}"
    );
    let (spent, _) = f.call(LOOK_TOOL, args.clone());
    assert!(spent.get("flagged").is_none(), "{spent}");
    // A first look that passed it, and the panel written again since: it
    // is not known to be the panel that passed, so it is looked at again;
    // written as the look saw it, nothing more is said.
    let seen = std::fs::read_to_string(work.join(".polywright/panels/shots.yaml")).unwrap();
    second.hash = look_desk::LookRequest::for_file(work, &seen, String::new())
        .unwrap()
        .hash;
    second.round = 1;
    look_desk::write_verdict(work, "shots", &second);
    let (same, _) = f.call("write_panel_spec", json!({"spec": spec("shots")}));
    assert!(same.get("next").is_none(), "{same}");
    let changed = spec("shots").replace("title: Shots", "title: The shots");
    let (changed, _) = f.call("write_panel_spec", json!({"spec": changed}));
    assert_eq!(changed["next"], CHANGED_SINCE, "{changed}");
    f.call("write_panel_spec", json!({"spec": spec("shots")}));
    // A file that isn't a panel says so.
    std::fs::write(work.join(".polywright/panels/shots.yaml"), "- no").unwrap();
    let error = look_panel(&run, &args, Duration::ZERO).unwrap_err();
    assert_eq!(error.code, ErrorCode::ParseError);
    // With nowhere to look, it is refused.
    f.desk(|desk| {
        desk.panels = vec!["shots".to_owned()];
        desk.workspace = None;
    });
    assert_eq!(f.refused(LOOK_TOOL, args), "MutationNotPermitted");
    assert!(own_program().is_absolute() || own_program() == Path::new(PROGRAM));
}

#[test]
fn a_write_after_a_look_that_could_not_judge_it_says_its_problems_were_not_checked_again() {
    let f = fixture();
    f.desk(|desk| desk.panels = vec!["shots".to_owned()]);
    let work = f.workspace.path();
    let problem = crate::look_desk::tests::found("Show the shots.");
    let shown = json!([problem.clone()]);
    let path = work.join(".polywright/panels/shots.yaml");
    // Each way the look after a repair can fail to judge the panel: no
    // camera, a spec that can't be read, a bug, no verdict in time.
    for why in [
        crate::panel_look::NO_CAMERA,
        crate::panel_look::UNREADABLE,
        "PolyWright hit a bug looking at it: a bug",
        look_desk::LATE,
    ] {
        f.call("write_panel_spec", json!({"spec": spec("shots")}));
        let text = std::fs::read_to_string(&path).unwrap();
        let first = look_desk::LookRequest::for_file(work, &text, String::new()).unwrap();
        let asked = look_desk::LookRequest {
            round: 2,
            repairing: vec![problem.clone()],
            ..first
        };
        let verdict = look_desk::LookVerdict::unjudged(&asked.hash, why).answering(&asked);
        look_desk::write_verdict(work, "shots", &verdict);
        let next = format!("{UNCHECKED} {why}.");
        let said = |answer: &Value| {
            assert_eq!(answer["unchecked"], shown, "{answer}");
            assert_eq!(answer["next"], next.as_str(), "{answer}");
            for wrong in ["required", "flagged", "repaired"] {
                assert!(answer.get(wrong).is_none(), "{answer}");
            }
        };
        // Written as it was judged, or changed: the same, true words.
        let (same, _) = f.call("write_panel_spec", json!({"spec": spec("shots")}));
        said(&same);
        let changed = spec("shots").replace("title: Shots", "title: All shots");
        let (changed, _) = f.call("write_panel_spec", json!({"spec": changed}));
        said(&changed);
        // And a look asked for once more.
        let (looked, _) = f.call(LOOK_TOOL, json!({"panel": "shots", "brief": "The shots."}));
        assert_eq!(looked["looked"], false, "{looked}");
        said(&looked);
    }
}

#[test]
fn every_tool_names_the_argument_it_is_missing() {
    let f = fixture();
    f.desk(|_| {});
    let tools: [(&str, &[&str]); 12] = [
        ("propose_create", &["kind"]),
        ("propose_set_field", &["item", "path"]),
        ("propose_set_asset", &["item", "slot", "path"]),
        ("propose_link", &["from", "link", "to"]),
        ("propose_unlink", &["from", "link", "to"]),
        ("propose_annotate", &["item", "note"]),
        ("propose_layer", &["item", "slot"]),
        ("register_type", &["kind"]),
        ("read_asset", &["item", "slot"]),
        ("check_panel_spec", &["spec"]),
        ("write_panel_spec", &["spec"]),
        (LOOK_TOOL, &["panel"]),
    ];
    for (tool, fields) in tools {
        // The look is a designer's.
        f.desk(|desk| {
            if tool == LOOK_TOOL {
                desk.panels = vec!["shots".to_owned()];
            }
        });
        for missing in fields {
            let args: serde_json::Map<String, Value> = fields
                .iter()
                .filter(|field| *field != missing)
                .map(|field| ((*field).to_owned(), json!("x")))
                .collect();
            let code = f.refused(tool, Value::Object(args));
            assert_eq!(code, "SchemaViolation", "{tool} without {missing}");
        }
    }
}

/// A writer that fails: on every write, or only when flushed.
pub(crate) struct Breaks {
    pub(crate) flush_only: bool,
}

impl io::Write for Breaks {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self.flush_only {
            true => Ok(bytes.len()),
            false => Err(io::Error::other("the pipe is closed")),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::other("the pipe is closed"))
    }
}

#[test]
fn a_connection_that_breaks_ends_the_server_with_the_error() {
    let f = fixture();
    let hello = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n";
    for flush_only in [false, true] {
        let mut out = Breaks { flush_only };
        assert!(serve(&f.site, hello.as_bytes(), &mut out).is_err());
    }
    let mut out = Vec::new();
    assert!(serve(&f.site, &[0xff, b'\n'][..], &mut out).is_err());
}

#[test]
fn only_a_run_with_panels_to_write_is_a_designer() {
    assert!(!designs(&RunDesk::default()));
    let new = RunDesk {
        new_panels: 1,
        ..RunDesk::default()
    };
    assert!(designs(&new));
}

#[test]
fn items_and_kinds_that_cannot_be_read_are_reported_not_guessed() {
    let f = fixture();
    f.desk(|_| {});
    let dir = f.root().join(".polywright");
    std::fs::create_dir_all(dir.join("items/shot")).unwrap();
    std::fs::create_dir_all(dir.join("items/shot/broken.yaml")).unwrap();
    let run = Run::open(&f.site).unwrap();
    assert_eq!(run.base("shot/broken"), None);
    std::fs::create_dir_all(dir.join("kinds/bad.yaml")).unwrap();
    assert_eq!(
        f.refused("read_item", json!({"item": "shot/opening"})),
        "MutationNotPermitted"
    );
}

#[test]
fn a_replacement_that_cannot_be_judged_or_staged_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    f.desk(|desk| {
        desk.scope = RunScope {
            mutate_items: ["shot/opening".to_owned()].into(),
            ..RunScope::default()
        };
        desk.slice = Some(SliceScope {
            item: "shot/opening".to_owned(),
            slot: None,
            field: Some("/title".to_owned()),
            region: Region::TextRange { start: 0, end: 4 },
            halo: Some(0.2),
        });
    });
    // Blocked: nowhere to write what it stages.
    let dir = StagedRun::new(f.root(), "task_1").dir().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let blocked = f.refused(REPLACE_TOOL, json!({"text": "Clos"}));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(blocked, "MutationNotPermitted");
    // A run that may not change the item has its replacement refused
    // when it is judged, and nothing is staged.
    f.desk(|desk| {
        desk.slice = Some(SliceScope {
            item: "shot/opening".to_owned(),
            slot: None,
            field: Some("/title".to_owned()),
            region: Region::TextRange { start: 0, end: 4 },
            halo: Some(0.2),
        });
        desk.scope = RunScope::default();
    });
    assert_eq!(
        f.refused(REPLACE_TOOL, json!({"text": "Clos"})),
        "OutOfScope"
    );
    assert!(f.staged().is_empty());
}

#[test]
fn a_run_is_answered_only_the_tools_its_access_gives() {
    let f = fixture();
    // A read-only specialist's desk changes nothing: it is listed and
    // answered the reads only.
    f.desk(|desk| desk.scope = RunScope::default());
    let listed = rpc(
        &f.site,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
    );
    let names: Vec<&str> = listed[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, READ_TOOLS);
    let create = json!({"kind": "shot", "id": "two"});
    assert_eq!(f.refused("propose_create", create), "OutOfScope");
    assert!(f.staged().is_empty());
    assert!(!f.call("find_items", json!({})).1);
    // A run proposing may not look at panels; a designer may not propose.
    f.desk(|_| {});
    let look = json!({"panel": "shots"});
    assert_eq!(f.refused(LOOK_TOOL, look), "OutOfScope");
    f.desk(|desk| desk.panels = vec!["shots".to_owned()]);
    let create = json!({"kind": "shot", "id": "two"});
    assert_eq!(f.refused("propose_create", create), "OutOfScope");
    assert!(f.staged().is_empty());
    // With no desk at all, only the reads are listed.
    let desk = StagedRun::new(f.root(), &f.site.run).dir().join("run.json");
    std::fs::remove_file(desk).unwrap();
    let listed = rpc(
        &f.site,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
    );
    assert_eq!(listed[0]["result"]["tools"].as_array().unwrap().len(), 9);
}

#[test]
fn a_slot_is_pointed_only_at_a_file_the_run_wrote() {
    let f = fixture();
    f.desk(|_| {});
    let set = |path: &str| json!({"item": "shot/opening", "slot": "frame", "path": path});
    // The project's own file, which the run's copy holds unchanged.
    std::fs::create_dir_all(f.workspace.path().join("art")).unwrap();
    std::fs::write(f.workspace.path().join("art/mira.png"), png(2, 2)).unwrap();
    assert_eq!(
        f.refused("propose_set_asset", set("art/mira.png")),
        "OutOfScope"
    );
    // One the project has and the copy doesn't, or a path out of it.
    std::fs::write(f.root().join(".env"), "SECRET=1").unwrap();
    assert_eq!(f.refused("propose_set_asset", set(".env")), "OutOfScope");
    assert_eq!(
        f.refused("propose_set_asset", set("../outside.png")),
        "SchemaViolation"
    );
    // A link in the copy is not a file it wrote.
    #[cfg(unix)]
    {
        let link = f.workspace.path().join("art/link.png");
        std::os::unix::fs::symlink(f.root().join("art/mira.png"), link).unwrap();
        assert_eq!(
            f.refused("propose_set_asset", set("art/link.png")),
            "OutOfScope"
        );
    }
    // The same file changed by the run is its own.
    std::fs::write(f.workspace.path().join("art/mira.png"), png(3, 3)).unwrap();
    let (answer, error) = f.call("propose_set_asset", set("art/mira.png"));
    assert!(!error, "{answer}");
    // With no copy, nothing was written.
    f.desk(|desk| desk.workspace = None);
    assert_eq!(
        f.refused("propose_set_asset", set("art/mira.png")),
        "OutOfScope"
    );
    assert!(f.staged().len() == 1);
}

#[test]
fn a_look_at_a_panel_id_that_escapes_its_folder_is_refused() {
    let f = fixture();
    f.desk(|desk| desk.panels = vec!["shots".to_owned()]);
    let outside = f.workspace.path().join("x.yaml");
    std::fs::write(&outside, spec("x")).unwrap();
    let args = json!({"panel": "../../x", "brief": "b"});
    assert_eq!(f.refused(LOOK_TOOL, args), "SchemaViolation");
    assert!(!f.workspace.path().join("x.request.json").exists());
}

#[test]
fn a_writer_s_kind_or_item_in_any_of_its_forms_finds_it_and_a_malformed_one_is_refused() {
    // Live run 5's writers sent the kind as an object written as a string,
    // `{"kind": "{\"id\": \"agent\"}"}`, and got `[]` back, silently.
    let f = fixture();
    f.desk(|_| {});
    let keys = |found: &Value| -> Vec<String> {
        found
            .as_array()
            .unwrap()
            .iter()
            .map(|found| found["key"].as_str().unwrap().to_owned())
            .collect()
    };
    for kind in [
        json!("{\"id\": \"character\"}"),
        json!({"id": "character"}),
        json!({"kind": "character"}),
        json!("character"),
    ] {
        let (found, error) = f.call("find_items", json!({"kind": kind, "limit": 10}));
        assert!(!error, "{found}");
        assert_eq!(keys(&found), ["character/mira"], "{kind}");
    }
    // One item, named any way a writer names it.
    for args in [
        json!({"kind": "character", "id": "mira"}),
        json!({"kind": "character/mira"}),
        json!({"item": "character/mira"}),
        json!({"item": {"kind": "character", "id": "mira"}}),
        json!({"kind": "{\"kind\": \"character\", \"id\": \"mira\"}"}),
        json!({"id": "character/mira"}),
    ] {
        let (found, error) = f.call("find_items", args.clone());
        assert!(!error, "{args}: {found}");
        assert_eq!(keys(&found), ["character/mira"], "{args}");
    }
    // Never an empty list for what can't be found or read.
    let refused = |args: Value| {
        let (value, error) = f.call("find_items", args.clone());
        assert!(error, "{args}: {value}");
        value["error"].clone()
    };
    assert_eq!(
        refused(json!({"item": "Bad Kind/x"}))["code"],
        "BindingUnresolvable"
    );
    assert_eq!(
        refused(json!({"item": "ghost/x"}))["message"],
        "there is no kind \"ghost\": describe_registry lists the kinds"
    );
    for bad in [json!({"kind": "a/b", "id": "c"}), json!({"id": 3})] {
        assert_eq!(refused(bad.clone())["code"], "SchemaViolation", "{bad}");
    }
    let (typed, error) = f.call("read_item", json!({"item": 3}));
    assert!(error, "{typed}");
    assert_eq!(typed["error"]["code"], "SchemaViolation");
    let (unparsed, error) = f.call("read_item", json!({"item": "Bad Kind/x"}));
    assert!(error, "{unparsed}");
    assert_eq!(unparsed["error"]["code"], "BindingUnresolvable");
    let missing = refused(json!({"kind": "character", "id": "ghost"}));
    assert_eq!(missing["code"], "BindingUnresolvable");
    assert_eq!(missing["message"], "there is no item character/ghost");
    let unknown = refused(json!({"kind": "{\"id\": \"file-ish\"}"}));
    assert_eq!(
        unknown["message"],
        "there is no kind \"file-ish\": describe_registry lists the kinds"
    );
    let stray = refused(json!({"kind": "character", "ids": ["mira"]}));
    assert_eq!(stray["code"], "SchemaViolation");
    assert_eq!(stray["actual"], "ids", "{stray}");
    assert_eq!(stray["suggestions"], json!(["id"]), "{stray}");
    for bad in [
        json!({"kind": 3}),
        json!({"kind": ""}),
        json!({"kind": "character/"}),
        json!({"kind": "{not json"}),
        json!({"kind": {"name": "x"}}),
        json!({"item": {"kind": "a/b", "id": "c"}}),
    ] {
        let error = refused(bad.clone());
        assert_eq!(error["code"], "SchemaViolation", "{bad}");
        assert!(
            error["message"].as_str().unwrap().contains("\"kind/id\""),
            "{bad}: {error}"
        );
    }
    let typed = refused(json!({"limit": "x"}));
    assert!(
        typed["message"]
            .as_str()
            .unwrap()
            .starts_with("find_items: /limit: "),
        "{typed}"
    );
    // A whole number past what a count holds passes the schema, not the
    // reading.
    let huge = refused(json!({"limit": 1e30}));
    assert_eq!(huge["code"], "SchemaViolation", "{huge}");
    assert_eq!(refused(json!([1]))["code"], "SchemaViolation");
    // read_item takes the same forms.
    for args in [
        json!({"item": {"kind": "character", "id": "mira"}}),
        json!({"kind": "character", "id": "mira"}),
        json!({"item": "{\"kind\": \"character\", \"id\": \"mira\"}"}),
    ] {
        let (read, error) = f.call("read_item", args.clone());
        assert!(!error, "{args}: {read}");
        assert_eq!(read["item"]["key"], "character/mira", "{args}");
    }
    let (kind_only, error) = f.call("read_item", json!({"item": {"id": "character"}}));
    assert!(error);
    assert!(
        kind_only["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("item names the kind character, not one item"),
        "{kind_only}"
    );
    // Without the project's kinds, a search fails rather than finds nothing.
    std::fs::remove_dir_all(f.root().join(".polywright/kinds")).unwrap();
    std::fs::write(f.root().join(".polywright/kinds"), "not a folder").unwrap();
    let (broken, error) = f.call("find_items", json!({"kind": "character"}));
    assert!(error, "{broken}");
}

#[test]
fn the_shipped_panel_designer_s_workers_write_panels_unasked_and_its_look_still_asks() {
    let catalog = polywright_agents::catalog();
    let designer = catalog
        .specialists
        .into_iter()
        .find(|specialist| specialist.id == crate::panels::PANEL_DESIGNER)
        .expect("the panel designer ships");
    let mut graph = designer.graph;
    let site = ContextSite {
        project: "/p".into(),
        run: "r".to_owned(),
    };
    with_context_tools(&mut graph, Path::new("/bin/pw"), &site, Access::Design);
    let allow = crate::launch_allow::launch_allows(&graph, Vec::new(), Path::new("/bin/pw"));
    let allows = |tool: &str| allow.iter().any(|allowed| allowed == tool);
    // The fan-out worker's write, and the plan's way to plan nothing, which
    // the graph allows; the reads, the validator among them.
    for tool in [
        "items__write_panel_spec",
        "items__no_plan",
        "items__plan_main",
        "items__write_doc",
        "items__read_panel_spec",
        "items__check_written",
        "items__find_items",
    ] {
        assert!(allows(tool), "{tool} in {allow:?}");
    }
    // The look, which only draws and judges a preview, as the graph
    // allows it; never a write the graph does not allow.
    assert!(allows("items__look_panel"), "{allow:?}");
    assert!(!allows("items__propose_create"), "{allow:?}");
}

#[test]
fn a_copy_is_proposed_into_a_new_item_and_onto_the_run_s_own_and_says_what_went() {
    let f = fixture();
    f.desk(|_| {});
    // Mira is outside the run's scope: copied, she is only read. A shot
    // calls her name its title and keeps her sheet as its frame.
    let (made, error) = f.call(
        "propose_copy",
        json!({
            "from": "character/mira", "kind": "shot", "id": "mira-shot",
            "map": {"fields": {"name": "title"}, "parts": {"sheet": "frame"}},
            "set": {"grid": []}, "note": "a shot of Mira"
        }),
    );
    assert!(!error, "{made}");
    assert_eq!(made["staged"], true);
    assert_eq!(
        made["copied"],
        "Copied character/mira to shot/mira-shot: its fields title, grid; its parts frame."
    );
    // Onto the item it may change, what the shot does not take is named.
    let (onto, error) = f.call(
        "propose_copy",
        json!({"from": "character/mira", "onto": "shot/opening", "fields": ["age", "name"],
               "parts": ["sheet"], "map": {"parts": {"sheet": "frame"}}}),
    );
    assert!(!error, "{onto}");
    let said = onto["copied"].as_str().unwrap();
    assert!(
        said.starts_with("Copied character/mira to shot/opening: its parts frame."),
        "{said}"
    );
    assert!(
        said.contains("Left out its field name: a shot has no field"),
        "{said}"
    );
    assert!(
        said.contains("Left out its field age: character/mira has no field"),
        "{said}"
    );
    let staged = f.staged();
    assert_eq!(staged.len(), 2);
    let Staged::Proposal { envelope, note, .. } = &staged[0] else {
        panic!("{staged:?}")
    };
    assert_eq!(note, "a shot of Mira");
    assert_eq!(
        envelope.base_version, None,
        "a copy into a new item has no base"
    );
    let Staged::Proposal { envelope, .. } = &staged[1] else {
        panic!("{staged:?}")
    };
    assert_eq!(
        envelope.base_version,
        Some(1),
        "the fed version of what it changes"
    );
    // Any other proposal says nothing of a copy.
    let (set, _) = f.call(
        "propose_set_field",
        json!({"item": "shot/opening", "path": "/title", "value": "Dawn"}),
    );
    assert_eq!(set.get("copied"), None, "{set}");
    // A copy the run's scope does not reach is refused at once: a kind it
    // may not create, an item it may not change.
    assert_eq!(
        f.refused(
            "propose_copy",
            json!({"from": "shot/opening", "kind": "character"})
        ),
        "OutOfScope"
    );
    assert_eq!(
        f.refused(
            "propose_copy",
            json!({"from": "shot/opening", "onto": "character/mira"})
        ),
        "OutOfScope"
    );
    assert_eq!(f.refused("propose_copy", json!({})), "SchemaViolation");
    assert_eq!(
        f.refused(
            "propose_copy",
            json!({"from": "shot/opening", "fields": "all"})
        ),
        "SchemaViolation"
    );
    assert_eq!(f.staged().len(), 3, "nothing refused is staged");
    // Nothing is in the project until the run's proposals are placed.
    assert!(!f.root().join("shot/mira-shot-frame.png").exists());
}

#[test]
fn a_pick_nothing_shows_holds_a_panel_back_while_it_is_written_and_not_in_place() {
    let f = fixture();
    // A list of shots picks into a selection no part shows.
    let unshown = "panel_id: shots\ntitle: Shots\nlayout: { split: { direction: horizontal, a: \
        list, b: main } }\nselections:\n  shot: { kind: shot, default: first }\ncomponents:\n  \
        - slot: list\n    component: view.table\n    bind: { items: [shot] }\n    controllers: \
        [{ pack: ctl.select, into: shot }]\n  - slot: main\n    component: view.field_grid\n    \
        bind: { item: \"shot/opening\" }\n    controllers: [ctl.field_edit]\n";
    let said = "nothing on this panel shows or works on what they picked";
    // A writer making the panel is refused it, in the check and the write.
    f.desk(|desk| desk.panels = vec!["shots".to_owned()]);
    let (checked, _) = f.call("check_panel_spec", json!({"spec": unshown}));
    let errors = checked["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{checked}");
    assert!(
        errors[0]["message"].as_str().unwrap().contains(said),
        "{checked}"
    );
    let (written, error) = f.call("write_panel_spec", json!({"spec": unshown}));
    assert!(error, "{written}");
    assert_eq!(written["written"], false, "{written}");
    // Bound to the pick, it is written.
    let shown = unshown.replace("{ item: \"shot/opening\" }", "{ item: $shot }");
    let (written, error) = f.call("write_panel_spec", json!({"spec": shown}));
    assert!(!error, "{written}");
    // A run changing the panel in place may not take the list out, so it
    // is told and not held back.
    let file = polywright_core::panel::from_text(unshown).unwrap();
    polywright_core::panel::write_panel(f.root(), PanelStorage::Committed, &file).unwrap();
    f.desk(|desk| {
        desk.panels = vec!["shots".to_owned()];
        desk.panels_in_place = true;
    });
    let retitled = unshown.replace("title: Shots", "title: Every shot");
    let (checked, error) = f.call("check_panel_spec", json!({"spec": retitled}));
    assert!(!error);
    assert_eq!(checked["errors"], json!([]), "{checked}");
    let noted = checked["notes"].as_array().unwrap();
    assert!(
        noted
            .iter()
            .any(|note| note["message"].as_str().unwrap().contains(said)),
        "{checked}"
    );
}
