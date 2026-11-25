use polywright_core::clock::Timestamp;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::specialist::SPECIALIST_SCHEMA;

use super::*;
use crate::tests::kinds::*;

/// Live run 6's kinds: a set whose pieces are 16x16 pixel art pictures
/// (`image@1`), a file each, and a character whose sprite is animated.
pub(crate) fn hop_kinds() -> Vec<KindDef> {
    [
        r#"
id = "tileset"
name = "Tile Set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
many = true
contract = "image@1"
spec = { width = 16, height = 16, alpha = true, pixel_art = true, pieces = [
  { name = "grass", look = "short green grass" }, { name = "dirt" }, { name = "stone" },
  { name = "water" }, { name = "leaf" }, { name = "flower" },
] }
[layout]
folder = "art/tiles"
file = "{id}-{slot}.{ext}"
"#,
        r#"
id = "character"
name = "Character"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
alpha = true
pixel_art = true
frame_size = "32x32"
states = [{ name = "idle", frames = 4 }, { name = "hop", frames = 4, loop = false }]
[layout]
folder = "art/characters"
file = "{id}-{slot}.{ext}"
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect()
}

pub(crate) fn hop_catalog() -> KindCatalog {
    KindCatalog::with_project(hop_kinds()).0
}

/// Live run 6's design: brief, then the character sheets, then the tiles,
/// then the check, in one line.
pub(crate) fn sprite_artist_graph() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/sprite_artist_graph.json")).unwrap()
}

/// Live run 6's Sprite Artist: it makes characters' sprites and tile sets'
/// tiles.
pub(crate) fn sprite_artist() -> ProjectSpecialist {
    let made = |kind_id: &str, slot: &str| KindRef {
        kind: kind(kind_id),
        slot: Some(slot.to_owned()),
    };
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "sprite-artist".to_owned(),
        name: "Sprite Artist".to_owned(),
        description: "Makes the frog, beetles and 16x16 tiles".to_owned(),
        read_only: false,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: vec![made("character", "sprite"), made("tileset", "tiles")],
        route: None,
        regions: Vec::new(),
        model_reason: String::new(),
        graph: sprite_artist_graph(),
        stages: serde_json::from_value(serde_json::json!([
            {"name": "brief_and_style", "role": "plan", "purpose": "prose", "outputs": []},
            {"name": "make_character_sheets", "role": "make", "purpose": "sprite",
             "outputs": ["image/*"], "kind": {"kind": "character", "slot": "sprite"}},
            {"name": "make_tiles", "role": "make", "purpose": "sprite",
             "outputs": ["image/*"], "kind": {"kind": "tileset", "slot": "tiles"}},
            {"name": "deliver", "role": "report", "purpose": "prose", "outputs": []}
        ]))
        .unwrap(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
    }
}

fn tiles_task() -> DispatchArgs {
    DispatchArgs {
        slot: Some("tiles".to_owned()),
        ..handing("sprite-artist", &[], Some("tileset/pond-tiles"))
    }
}

/// The pond set naming its first `n` pieces of its own, over the kind's.
fn pond(n: usize) -> ItemRecord {
    let names = ["grass", "dirt", "stone", "water", "leaf", "flower"];
    let pieces: Vec<Value> = names[..n]
        .iter()
        .map(|name| json!({"name": name}))
        .collect();
    let mut set = item("tileset/pond-tiles");
    set.fields.insert("pieces".to_owned(), json!(pieces));
    set
}

/// The job of the pond set drawing its first `n` pieces.
fn planned_n(n: usize) -> PiecesJob {
    planned(&tiles_task(), Some(&pond(n))).unwrap()
}

fn planned(args: &DispatchArgs, target: Option<&ItemRecord>) -> Option<PiecesJob> {
    let root = tempfile::tempdir().unwrap();
    let aim = args.target.as_deref().map(key);
    let agent = sprite_artist();
    let at = (&hop_catalog(), aim.as_ref(), target);
    prepare((&agent, &agent.graph), args, at, root.path()).unwrap()
}

#[test]
fn a_tile_set_s_tiles_are_six_pieces_at_the_layout_s_files() {
    let job = planned(&tiles_task(), None).unwrap();
    assert_eq!(job.count, 6);
    assert_eq!(job.rules, "16x16 pixels, pixel art, transparent background");
    assert_eq!(job.pieces[0].path, "art/tiles/pond-tiles-grass.png");
    assert_eq!(job.pieces[5].path, "art/tiles/pond-tiles-flower.png");
    assert_eq!(job.pieces[0].look, "short green grass");
    assert_eq!(job.pieces[1].name.as_deref(), Some("dirt"));
    let sent = inputs(&job);
    assert!(
        sent.iter()
            .any(|(_, text)| text.ends_with("it looks like this: short green grass")),
        "{sent:?}"
    );
    assert!(
        sent.iter()
            .any(|(_, text)| text.ends_with("draw it as the task describes it.")),
        "{sent:?}"
    );
    // With no slot named, the one picture part of the kind is filled, and
    // the item's own pieces are the set.
    let mut unnamed = tiles_task();
    unnamed.slot = None;
    let two = planned(&unnamed, Some(&pond(2))).unwrap();
    assert_eq!(two.count, 2);
    assert_eq!(two.pieces[1].path, "art/tiles/pond-tiles-dirt.png");
}

#[test]
fn only_a_task_aimed_at_a_part_of_several_still_pictures_has_pieces() {
    // A character's sprite is animated: its frames are another job's.
    let hero = DispatchArgs {
        slot: Some("sprite".to_owned()),
        ..handing("sprite-artist", &[], Some("character/frog-hero"))
    };
    assert_eq!(planned(&hero, None), None);
    let mut unnamed = hero.clone();
    unnamed.slot = None;
    assert_eq!(planned(&unnamed, None), None);
    // A task aimed at no item, or at a kind the agent doesn't make, has none.
    let mut loose = tiles_task();
    loose.target = None;
    assert_eq!(planned(&loose, None), None);
    let shot = DispatchArgs {
        slot: Some("frame".to_owned()),
        ..handing("sprite-artist", &[], Some("shot/opening"))
    };
    assert_eq!(planned(&shot, None), None);
    // A slot the kind doesn't have, or one taking no PNG or JPEG.
    let mut wrong = tiles_task();
    wrong.slot = Some("icons".to_owned());
    assert_eq!(planned(&wrong, None), None);
    let mut kinds = hop_kinds();
    kinds[0].parts[0].accepts = vec!["image/webp".to_owned()];
    let catalog = KindCatalog::with_project(kinds).0;
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let root = tempfile::tempdir().unwrap();
    let at = (&catalog, Some(&aim), None);
    let webp = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    assert_eq!(webp, Ok(None));
    // A design with no picture stage builds no graph, so it has no job.
    let mut design = agent.graph.clone();
    for stage in design["stages"].as_array_mut().unwrap() {
        stage.as_object_mut().unwrap().remove("output_routing");
    }
    let at = (&hop_catalog(), Some(&aim), None);
    let flat = prepare((&agent, &design), &tiles_task(), at, root.path());
    assert_eq!(flat, Ok(None));
    // With no slot named, a kind with two picture parts names none.
    let mut kinds = hop_kinds();
    let mut icon = kinds[0].parts[0].clone();
    icon.name = "icon".to_owned();
    kinds[0].parts.push(icon);
    let two = KindCatalog::with_project(kinds).0;
    let mut unnamed = tiles_task();
    unnamed.slot = None;
    let mut both = agent.clone();
    both.produces[1].slot = None;
    let at = (&two, Some(&aim), None);
    assert_eq!(
        prepare((&both, &both.graph), &unnamed, at, root.path()),
        Ok(None)
    );
    // More pieces than a task draws are refused by the spec.
    let mut crowded = item("tileset/pond-tiles");
    let names: Vec<Value> = (0..25).map(|n| json!({"name": format!("p{n}")})).collect();
    crowded.fields.insert("pieces".to_owned(), json!(names));
    let at = (&hop_catalog(), Some(&aim), Some(&crowded));
    let many = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    assert!(many.unwrap_err().to_string().contains("/pieces"));
}

#[test]
fn a_set_of_pictures_whose_spec_names_no_pieces_is_no_kind_to_draw_for() {
    // The design check refuses it, so the catalog holds no such kind and
    // a task has nothing to draw for.
    let mut kinds = hop_kinds();
    kinds[0].parts[0].spec.remove("pieces");
    let (catalog, problems) = KindCatalog::with_project(kinds);
    assert!(problems[0].message.contains("/spec/pieces"), "{problems:?}");
    assert!(catalog.get("tileset").is_none());
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let root = tempfile::tempdir().unwrap();
    let at = (&catalog, Some(&aim), None);
    let job = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    assert_eq!(job, Ok(None));
}

#[test]
fn a_kind_with_no_layout_keeps_its_pieces_in_a_folder_named_after_it() {
    let mut kinds = hop_kinds();
    kinds[0].layout = None;
    let catalog = KindCatalog::with_project(kinds).0;
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let root = tempfile::tempdir().unwrap();
    let at = (&catalog, Some(&aim), None);
    let job = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    let job = job.unwrap().unwrap();
    assert_eq!(job.pieces[1].path, "tileset/pond-tiles-dirt.png");
}

#[test]
fn asked_for_what_is_missing_it_draws_only_the_tiles_whose_file_is_gone() {
    let root = tempfile::tempdir().unwrap();
    let mut set = item("tileset/pond-tiles");
    for path in [
        "art/tiles/pond-tiles-grass.png",
        "art/tiles/pond-tiles-dirt.png",
    ] {
        set.parts.push(part("tiles", path, "image/png", b"png"));
    }
    std::fs::create_dir_all(root.path().join("art/tiles")).unwrap();
    std::fs::write(root.path().join("art/tiles/pond-tiles-grass.png"), b"png").unwrap();
    let mut args = tiles_task();
    args.missing = true;
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let at = (&hop_catalog(), Some(&aim), Some(&set));
    let job = prepare((&agent, &agent.graph), &args, at, root.path())
        .unwrap()
        .unwrap();
    let drawn: Vec<u32> = job.pieces.iter().map(|piece| piece.n).collect();
    assert_eq!(drawn, [2, 3, 4, 5, 6]);
    // With every file there, there is nothing to draw, and it is said.
    let names = ["grass", "dirt", "stone", "water", "leaf", "flower"];
    for name in names {
        let path = format!("art/tiles/pond-tiles-{name}.png");
        std::fs::write(root.path().join(&path), b"png").unwrap();
        if !set.parts.iter().any(|held| held.path.as_str() == path) {
            set.parts.push(part("tiles", &path, "image/png", b"png"));
        }
    }
    let at = (&hop_catalog(), Some(&aim), Some(&set));
    let all = prepare((&agent, &agent.graph), &args, at, root.path());
    assert!(
        all.unwrap_err()
            .to_string()
            .contains("every one of the 6 pieces")
    );
}

fn stage<'a>(graph: &'a Value, name: &str) -> &'a Value {
    graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["name"] == name)
        .unwrap()
}

fn names(graph: &Value, at: &str) -> Vec<String> {
    graph[at]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| each["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The regions stage `name` of `graph` shows its model.
fn shown(graph: &Value, name: &str) -> Vec<String> {
    let hidden = stage(graph, name)["hide"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let regions = graph["layout"]["regions"].as_array().unwrap().iter();
    regions
        .filter_map(|region| region["name"].as_str())
        .filter(|name| !hidden.contains(&json!(name)))
        .map(str::to_owned)
        .collect()
}

fn edge_to(graph: &Value, from: &str, when: Option<&str>) -> Vec<String> {
    let edges = graph["edges"].as_array().unwrap().iter();
    edges
        .filter(|edge| edge["from"] == from && edge["when"].as_str() == when)
        .map(|edge| edge["to"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn live_run_6_s_tile_task_draws_each_tile_and_no_character_sheet() {
    // Live run 6: a tile set's task ran the design's character sheet stage
    // ($0.01 and a wrong picture in `made`), then its tile stage once, which
    // drew one picture of all six tiles; the task failed its own check.
    let job = planned_n(3);
    let graph = graph(&sprite_artist_graph(), &job).unwrap();
    let stages = names(&graph, "stages");
    assert_eq!(
        stages,
        [
            "plan", "draw_1", "keep_1", "load_2", "draw_2", "keep_2", "load_3", "draw_3", "keep_3",
            "report"
        ]
    );
    // Pictures on the design's picture models, the plan on its text model,
    // every defined step on Spark.
    let models = |name: &str| stage(&graph, name)["model"]["models"].clone();
    assert_eq!(
        models("draw_2"),
        json!([{"model": "muse-image-1.0"}, {"model": "gpt-image-1-mini"}])
    );
    assert_eq!(models("plan")[0]["model"], "muse-spark-1.3");
    for name in ["keep_1", "report"] {
        assert_eq!(
            models(name),
            json!(
                polywright_core::capability::roles::table()
                    .entries(polywright_core::capability::roles::Role::Defined)
            ),
            "{name}"
        );
        assert_eq!(stage(&graph, name)[crate::context_mcp::OWN_TOOLS], true);
    }
    // A piece is prompted with PolyWright's word that it draws that one
    // piece alone, the brief and its own region, and nothing else (live
    // run 7: a brief naming every tile drew two tiles as sheets of six);
    // it sees the design's references; its keep step sees nothing but its
    // turn, and saves the piece as its staging file.
    let draw = stage(&graph, "draw_2");
    assert_eq!(
        draw["prompt_regions"],
        json!(["alone_2", "brief", "piece_2"])
    );
    assert_eq!(draw["reset"], json!(["conversation", "drawn"]));
    assert_eq!(draw["output_routing"], json!({"image/*": "drawn"}));
    // A piece after the first is shown the pieces drawn before it, for
    // the set's look; the first has none to be shown.
    assert_eq!(
        shown(&graph, "draw_2"),
        [
            "character",
            "tileset",
            "brief",
            "piece_2",
            "alone_2",
            "look"
        ]
    );
    assert!(!shown(&graph, "draw_1").contains(&"look".to_owned()));
    let load = stage(&graph, "load_3");
    assert_eq!(load["tools"], json!(["list_dir", "context_attach"]));
    assert_eq!(load["reset"], json!(["conversation", "look"]));
    assert_eq!(shown(&graph, "load_3"), ["conversation"]);
    let loads = load["system_prompt"].as_str().unwrap();
    assert!(
        loads.contains(
            "put in the `look` region, of the files in .pw-pieces (list_dir .pw-pieces): under \
             the key \"surface\", the first of .pw-pieces/1.png, .pw-pieces/2.png that is there. \
             Attach none that isn't there"
        ),
        "{loads}"
    );
    let alone = inputs(&job);
    let said = alone.iter().find(|(name, _)| name == "alone_2").unwrap();
    assert_eq!(said.1, job.alone(&job.pieces[1]));
    // The plan keeps the pieces out of the brief, and names each piece
    // first in its own words.
    let plan = stage(&graph, "plan")["system_prompt"].as_str().unwrap();
    for rule in [
        "never name, list or count the pieces",
        "beginning it as given here: piece_1: `grass`, a colon and `fill.` or `subject.`;",
        "Never put a frame, border, margin or outline around a whole picture",
        "Never write to the alone_ regions",
    ] {
        assert!(plan.contains(rule), "{rule}: {plan}");
    }
    assert_eq!(shown(&graph, "keep_2"), ["conversation"]);
    let saves = stage(&graph, "keep_2")["system_prompt"].as_str().unwrap();
    assert!(saves.contains("save it with context_export as .pw-pieces/2.png"));
    // What the design's media stages made has no region here, and each
    // piece's region is fed as an input.
    let regions = names(&graph["layout"], "regions");
    assert!(!regions.contains(&"made".to_owned()) && regions.contains(&"piece_3".to_owned()));
    let inputs = names(&graph, "inputs");
    assert!(inputs.contains(&"pieces".to_owned()) && inputs.contains(&"piece_1".to_owned()));
    assert!(inputs.contains(&"task".to_owned()));
    // Each piece in turn, with one way on that no model picks; one not
    // drawn is skipped, never saved from an earlier picture.
    assert_eq!(edge_to(&graph, "plan", None), ["draw_1"]);
    assert_eq!(edge_to(&graph, "plan", Some("max_iterations")), ["draw_1"]);
    assert_eq!(edge_to(&graph, "draw_1", None), ["keep_1"]);
    assert_eq!(
        edge_to(&graph, "draw_1", Some("max_iterations")),
        ["load_2"]
    );
    assert_eq!(edge_to(&graph, "keep_1", None), ["load_2"]);
    // A load that attaches nothing, or is cut off, still draws its piece.
    assert_eq!(edge_to(&graph, "load_2", None), ["draw_2"]);
    for when in ["max_iterations", "error", "dead_end"] {
        assert_eq!(edge_to(&graph, "load_2", Some(when)), ["draw_2"]);
    }
    assert_eq!(edge_to(&graph, "keep_3", None), ["report"]);
    assert_eq!(edge_to(&graph, "draw_3", Some("error")), ["report"]);
    // And Leviath takes the graph as it is sent.
    let mut sent = graph.clone();
    sent["layout"]["total_budget_tokens"] = json!(100_000);
    crate::context_mcp::unmark(&mut sent);
    let parsed: leviath_runtime::spec::graph::RunGraph =
        serde_json::from_value(sent).expect("Leviath reads the graph");
    let root = leviath_runtime::spec::issues::SpecPath::root();
    let checked = parsed.validate(&root.field("graph"));
    assert!(checked.is_ok(), "{checked:?}");
}

#[test]
fn the_most_pieces_a_task_draws_still_make_a_graph_leviath_takes() {
    let mut set = item("tileset/pond-tiles");
    let most = polywright_core::kind::pieces::MAX_PIECES;
    let names: Vec<Value> = (0..most)
        .map(|n| json!({"name": format!("p{n}")}))
        .collect();
    set.fields.insert("pieces".to_owned(), json!(names));
    let job = planned(&tiles_task(), Some(&set)).unwrap();
    assert_eq!(job.count, most);
    let mut sent = graph(&sprite_artist_graph(), &job).unwrap();
    sent["layout"]["total_budget_tokens"] = json!(100_000);
    crate::context_mcp::unmark(&mut sent);
    let parsed: leviath_runtime::spec::graph::RunGraph =
        serde_json::from_value(sent).expect("Leviath reads the graph");
    let root = leviath_runtime::spec::issues::SpecPath::root();
    let checked = parsed.validate(&root.field("graph"));
    assert!(checked.is_ok(), "{checked:?}");
}

#[test]
fn a_design_without_a_text_or_picture_stage_builds_no_pieces_graph() {
    let job = planned_n(2);
    assert_eq!(graph(&json!({}), &job), None);
    let mut design = sprite_artist_graph();
    for stage in design["stages"].as_array_mut().unwrap() {
        stage.as_object_mut().unwrap().remove("output_routing");
    }
    assert_eq!(graph(&design, &job), None);
    // Nor one with a picture stage and no stage to plan on.
    let mut drawing = sprite_artist_graph();
    let stages = drawing["stages"].as_array_mut().unwrap();
    stages.retain(|stage| stage.get("output_routing").is_some());
    assert_eq!(graph(&drawing, &job), None);
    let mut empty = job.clone();
    empty.pieces.clear();
    assert_eq!(graph(&sprite_artist_graph(), &empty), None);
}

/// Live run 14's tile set: one `tile_sheet@1` sheet, `spec` the kind's
/// values of it.
pub(crate) fn sheet_kind(spec: &str) -> KindDef {
    let text = format!(
        "id = \"tileset\"\nname = \"Tile Set\"\n[[parts]]\nname = \"tiles\"\n\
         accepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\nspec = {{ {spec} }}\n\
         [layout]\nfolder = \"art/tilesets\"\nfile = \"{{id}}-{{slot}}.{{ext}}\"\n"
    );
    toml::from_str(&text).unwrap()
}

fn sheet_catalog(spec: &str) -> KindCatalog {
    KindCatalog::with_project(vec![sheet_kind(spec)]).0
}

/// The kind's values of live run 14's sheet: 16 pixel transparent pixel
/// art tiles.
pub(crate) const SHEET: &str = "tile_size = 16, alpha = true, pixel_art = true";

/// The pond set, its spec naming the tiles `names` (each a fill, but a
/// `leaf`), with the item's own tile size `tile` when it gives one.
pub(crate) fn named_set(names: &[&str], tile: Option<Value>) -> ItemRecord {
    let mut set = item("tileset/pond-tiles");
    let tiles: Vec<Value> = names
        .iter()
        .map(|name| match *name {
            "leaf" => json!({"name": name, "shape": "subject", "look": "a small green leaf"}),
            _ => json!({"name": name, "shape": "fill"}),
        })
        .collect();
    set.fields.insert("tiles".to_owned(), json!(tiles));
    if let Some(tile) = tile {
        set.fields.insert("tile_size".to_owned(), tile);
    }
    set
}

fn sheet_job(catalog: &KindCatalog, set: &ItemRecord) -> Result<Option<PiecesJob>, String> {
    let root = tempfile::tempdir().unwrap();
    let args = tiles_task();
    let aim = key("tileset/pond-tiles");
    let agent = sprite_artist();
    prepare(
        (&agent, &agent.graph),
        &args,
        (catalog, Some(&aim), Some(set)),
        root.path(),
    )
    .map_err(|unplanned| unplanned.to_string())
}

#[test]
fn a_sheet_s_tiles_are_drawn_a_piece_each_for_packing_into_its_grid() {
    // Live run 14: the kind gave the tile size and no sheet size, so the
    // model was asked for a whole sheet and drew a 4646x468 strip. A
    // tile sheet is always drawn a tile at a time, its grid the spec's.
    let catalog = sheet_catalog(SHEET);
    let set = named_set(&["grass-top", "dirt", "leaf"], None);
    let job = sheet_job(&catalog, &set).unwrap().expect("a packed job");
    let sheet = job.sheet.expect("a sheet");
    assert_eq!((sheet.size, sheet.tile), ((48, 16), (16, 16)));
    assert_eq!(job.files, ["art/tilesets/pond-tiles-tiles.png"]);
    assert_eq!(job.count, 3);
    assert_eq!(job.rules, "16x16 pixels, pixel art, transparent background");
    assert_eq!(job.pieces[2].shape, Some(PieceShape::Subject));
    assert_eq!(job.pieces[2].look, "a small green leaf");
    // The item's own tile size is its spec's.
    let big = named_set(&["grass-top", "dirt"], Some(json!(32)));
    let job = sheet_job(&catalog, &big).unwrap().unwrap();
    assert_eq!(job.sheet.unwrap().size, (64, 32));
    // The item's own picture is the sheet it packs into, when it is a PNG.
    let mut held = set.clone();
    held.parts
        .push(part("tiles", "art/tilesets/old.jpg", "image/jpeg", b"jpg"));
    held.parts
        .push(part("tiles", "art/tilesets/pond.png", "image/png", b"png"));
    let job = sheet_job(&catalog, &held).unwrap().unwrap();
    assert_eq!(job.files, ["art/tilesets/pond.png"]);
}

#[test]
fn a_sheet_whose_spec_is_not_complete_is_refused_with_what_it_lacks() {
    let catalog = sheet_catalog(SHEET);
    let refused = sheet_job(&catalog, &named_set(&[], None)).unwrap_err();
    assert!(refused.contains("/tiles"), "{refused}");
    let refused = sheet_job(&catalog, &named_set(&["a"], Some(json!("big")))).unwrap_err();
    assert!(refused.contains("/tile_size"), "{refused}");
    // A dispatch aimed at no item's record has no tiles to draw.
    let root = tempfile::tempdir().unwrap();
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let at = (&catalog, Some(&aim), None);
    let job = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    assert!(
        job.unwrap_err()
            .to_string()
            .contains("fill the item's spec")
    );
    // An item whose sheet would be no project file is refused too.
    let outside = polywright_core::ItemId("../../../away".to_owned());
    let mut far = named_set(&["a"], None);
    far.id = outside.clone();
    let aim = ItemKey {
        kind: kind("tileset"),
        id: outside,
    };
    let at = (&catalog, Some(&aim), Some(&far));
    let refused = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    assert!(refused.is_err(), "{refused:?}");
}

#[test]
fn a_still_picture_part_has_no_pieces_and_a_part_with_no_contract_none_either() {
    let still = "contract = \"image@1\"\nspec = { width = 8, height = 8 }";
    let mut kinds = hop_kinds();
    kinds[0].parts[0].many = false;
    kinds[0].parts[0].spec.remove("pieces");
    let catalog = KindCatalog::with_project(kinds).0;
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let root = tempfile::tempdir().unwrap();
    let at = (&catalog, Some(&aim), None);
    let job = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    assert_eq!(job, Ok(None), "{still}");
    let mut kinds = hop_kinds();
    kinds[0].parts[0].contract = None;
    let catalog = KindCatalog::with_project(kinds).0;
    let at = (&catalog, Some(&aim), None);
    let job = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    assert_eq!(job, Ok(None));
    // A set of pictures whose item gives a size its schema refuses can't
    // be made.
    let mut odd = item("tileset/pond-tiles");
    odd.fields.insert("width".to_owned(), json!("wide"));
    let at = (&hop_catalog(), Some(&aim), Some(&odd));
    let refused = prepare((&agent, &agent.graph), &tiles_task(), at, root.path());
    assert!(refused.unwrap_err().to_string().contains("/width"));
}

/// The pond set's sheet of `tiles`, each a name, a shape and a look.
fn described_set(tiles: &[(&str, &str, &str)]) -> PiecesJob {
    let mut set = item("tileset/pond-tiles");
    let tiles: Vec<Value> = tiles
        .iter()
        .map(|(name, shape, look)| json!({"name": name, "shape": shape, "look": look}))
        .collect();
    set.fields.insert("tiles".to_owned(), json!(tiles));
    sheet_job(&sheet_catalog(SHEET), &set).unwrap().unwrap()
}

/// The `draw` edge out of the plan.
fn draw_edge(graph: &Value) -> &Value {
    let mut edges = graph["edges"].as_array().unwrap().iter();
    edges.find(|edge| edge["name"] == "draw").unwrap()
}

/// The plan stage of `job`'s graph, and its prompt.
fn plan_of(job: &PiecesJob) -> (Value, String) {
    let graph = graph(&sprite_artist_graph(), job).unwrap();
    let plan = stage(&graph, "plan").clone();
    let prompt = plan["system_prompt"].as_str().unwrap().to_owned();
    (plan, prompt)
}

#[test]
fn a_plan_whose_pieces_the_spec_describes_writes_the_brief_alone() {
    // The live run of 2026-11-10: a spec-first plan named, shaped and
    // described the set's 24 tiles for $0.02, then the draw's plan wrote
    // all 24 regions again for 321 s and $0.58.
    let job = described_set(&[
        ("grass-top", "fill", "bright green grass"),
        ("dirt", "fill", "packed brown earth"),
        ("leaf", "subject", "a small green leaf"),
    ]);
    let graph = graph(&sprite_artist_graph(), &job).unwrap();
    let plan = stage(&graph, "plan");
    let prompt = plan["system_prompt"].as_str().unwrap();
    for said in [
        "Write to `brief` with context_write the look every piece shares",
        "The item's spec already describes every piece (piece_1, piece_2, piece_3), each \
         in its own region: never write to or rewrite those regions.",
        "You are done when `brief` is written.",
    ] {
        assert!(prompt.contains(said), "{said}: {prompt}");
    }
    assert!(!prompt.contains("Then write to"), "{prompt}");
    // It still reads the project for its style, with turns for a couple
    // of reads, the write and the gate's retries.
    assert_eq!(plan["max_iterations"], BRIEF_ONLY_TURNS);
    assert_eq!(BRIEF_ONLY_TURNS, 6);
    assert_eq!(
        plan["tools"],
        json!(["read_file", "read_files", "list_dir", "context_write"])
    );
    let draw = draw_edge(&graph);
    assert_eq!(draw["hint"], "The brief is written");
    assert_eq!(
        draw["gate"],
        json!({"require_region_updated": "brief",
               "message": "Write the brief (context_write to brief) first.",
               "max_attempts": 2})
    );
    // The seeded regions carry each piece's look for its picture model.
    let sent = inputs(&job);
    let dirt = sent.iter().find(|(name, _)| name == "piece_2").unwrap();
    assert!(dirt.1.ends_with("it looks like this: packed brown earth"));
    // And Leviath takes the plan as it is sent.
    let mut sent = graph.clone();
    sent["layout"]["total_budget_tokens"] = json!(100_000);
    crate::context_mcp::unmark(&mut sent);
    let parsed: leviath_runtime::spec::graph::RunGraph =
        serde_json::from_value(sent).expect("Leviath reads the graph");
    let root = leviath_runtime::spec::issues::SpecPath::root();
    assert!(parsed.validate(&root.field("graph")).is_ok());
}

#[test]
fn a_plan_writes_only_the_undescribed_pieces_and_keeps_their_spec_shapes() {
    // A look of spaces is no look; a shape the spec gives is stated, so
    // the region never contradicts `alone_n`'s "It is a fill".
    let job = described_set(&[
        ("grass-top", "fill", "bright green grass"),
        ("dirt", "fill", "   "),
        ("leaf", "subject", ""),
    ]);
    let graph = graph(&sprite_artist_graph(), &job).unwrap();
    let plan = stage(&graph, "plan");
    let prompt = plan["system_prompt"].as_str().unwrap();
    let open = "Then write to the region of each piece the item's spec leaves undescribed \
                what that piece alone shows, in a sentence or two, beginning it as given \
                here: piece_2: `dirt`, a colon and `fill.`; piece_3: `leaf`, a colon and \
                `subject.`.";
    let kept = "The item's spec already describes the other pieces (piece_1), each in its \
                own region: never write to or rewrite those regions.";
    for said in [
        open,
        kept,
        "A shape given here is the spec's: keep it.",
        "You are done when `brief` and each undescribed piece's region are written.",
    ] {
        assert!(prompt.contains(said), "{said}: {prompt}");
    }
    // The open pieces come first, so "the other pieces" reads.
    assert!(prompt.find(open) < prompt.find(kept));
    assert_eq!(plan["max_iterations"], 10);
    let draw = draw_edge(&graph);
    assert_eq!(
        draw["hint"],
        "The brief and the open pieces' regions are written"
    );
    assert_eq!(draw["gate"]["require_region_updated"], "brief");
    let sent = inputs(&job);
    let dirt = sent.iter().find(|(name, _)| name == "piece_2").unwrap();
    assert!(
        dirt.1.ends_with("draw it as the task describes it."),
        "{}",
        dirt.1
    );
}

#[test]
fn a_set_of_named_pictures_its_spec_describes_writes_the_brief_alone_too() {
    // An `image@1` piece has no shape in its contract: a look is all a
    // spec can give it, and is enough.
    let mut job = planned_n(2);
    for piece in &mut job.pieces {
        piece.look = format!("a {} card", piece.name.as_deref().unwrap());
    }
    let (plan, prompt) = plan_of(&job);
    assert_eq!(plan["max_iterations"], BRIEF_ONLY_TURNS);
    assert!(!prompt.contains("Then write to"), "{prompt}");
    // Without looks, each is the plan's to describe and to shape, and a
    // piece the item doesn't name is begun with the name the plan gives.
    let mut bare = planned_n(2);
    bare.pieces[1].name = None;
    let (plan, prompt) = plan_of(&bare);
    assert!(!prompt.contains("already describes"), "{prompt}");
    assert!(
        prompt.contains(
            "piece_1: `grass`, a colon and `fill.` or `subject.`; piece_2: its name, a colon \
             and `fill.` or `subject.`."
        ),
        "{prompt}"
    );
    assert_eq!(plan["max_iterations"], 10);
}

#[test]
fn a_piece_drawn_after_others_is_shown_a_surface_and_a_subject_of_them() {
    let set = named_set(&["grass", "leaf", "dirt", "sign"], None);
    let job = sheet_job(&sheet_catalog(SHEET), &set).unwrap().unwrap();
    let graph = graph(&sprite_artist_graph(), &job).unwrap();
    // The second has only a surface before it; the fourth has both.
    let second = stage(&graph, "load_2")["system_prompt"].as_str().unwrap();
    assert!(
        second.contains("under the key \"surface\", the first of .pw-pieces/1.png that is there."),
        "{second}"
    );
    assert!(!second.contains("\"subject\""), "{second}");
    let fourth = stage(&graph, "load_4")["system_prompt"].as_str().unwrap();
    assert!(
        fourth.contains(
            "under the key \"surface\", the first of .pw-pieces/1.png, .pw-pieces/3.png that is \
             there; and under the key \"subject\", the first of .pw-pieces/2.png that is there."
        ),
        "{fourth}"
    );
    // The region they are shown in takes pictures.
    let look = graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|region| region["name"] == "look")
        .unwrap();
    assert_eq!(look["accepts"], json!(["image/*"]));
}

#[test]
fn a_repair_of_tiles_found_wrong_draws_those_tiles_alone() {
    let set = named_set(&["grass", "leaf", "dirt"], None);
    let root = tempfile::tempdir().unwrap();
    let mut args = tiles_task();
    args.animation = Some(polywright_core::kind::animation::job::AnimationAsk {
        redo: vec![(String::new(), 3), (String::new(), 2)],
        ..Default::default()
    });
    let aim = key("tileset/pond-tiles");
    let agent = sprite_artist();
    let catalog = sheet_catalog(SHEET);
    let job = prepare(
        (&agent, &agent.graph),
        &args,
        (&catalog, Some(&aim), Some(&set)),
        root.path(),
    );
    let job = job.ok().flatten().unwrap();
    let drawn: Vec<u32> = job.pieces.iter().map(|piece| piece.n).collect();
    assert_eq!(drawn, [2, 3]);
    // And the key its subjects are drawn on was chosen for it: a leaf is
    // not drawn on green.
    assert_eq!(job.backdrop, "magenta (#FF00FF)");
}
