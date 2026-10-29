use chrono::Utc;
use polywright_core::kind::pieces::TILE_SIZE;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::specialist::SPECIALIST_SCHEMA;

use super::*;
use crate::tests::kinds::*;

/// Live run 6's kinds: a tile set whose tiles are 16x16 pixel art, a file
/// each, and a character whose sprite is animated.
pub(crate) fn hop_kinds() -> Vec<KindDef> {
    [
        r#"
id = "tileset"
name = "Tile Set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
many = true
image = { size = "16x16", alpha = true, pixel_art = true }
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
image = { alpha = true, pixel_art = true }
[parts.animation]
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
        created_at: Utc::now(),
    }
}

fn tiles_task(count: Option<u32>) -> DispatchArgs {
    DispatchArgs {
        slot: Some("tiles".to_owned()),
        count,
        ..handing("sprite-artist", &[], Some("tileset/pond-tiles"))
    }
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
    let job = planned(&tiles_task(Some(6)), None).unwrap();
    assert_eq!(job.count, 6);
    assert_eq!(job.rules, "16x16 pixels, pixel art, transparent background");
    assert_eq!(job.pieces[0].path, "art/tiles/pond-tiles-tiles-1.png");
    assert_eq!(job.pieces[5].path, "art/tiles/pond-tiles-tiles-6.png");
    // With no slot named, the one picture part of the kind is filled.
    let mut unnamed = tiles_task(Some(2));
    unnamed.slot = None;
    assert_eq!(planned(&unnamed, None).unwrap().count, 2);
}

#[test]
fn the_set_s_tile_names_name_and_count_its_pieces() {
    let mut set = item("tileset/pond-tiles");
    set.fields.insert(
        TILE_NAMES.to_owned(),
        json!(["grass-top", "dirt", 3, "water"]),
    );
    let job = planned(&tiles_task(None), Some(&set)).unwrap();
    let called: Vec<String> = job.pieces.iter().map(PiecesJob::called).collect();
    assert_eq!(
        called,
        [
            "piece 1 (grass-top)",
            "piece 2 (dirt)",
            "piece 3",
            "piece 4 (water)"
        ]
    );
    let sent = inputs(&job);
    assert_eq!(sent[0].0, PIECES);
    assert!(
        sent[0]
            .1
            .contains("- piece 2 (dirt): save it as .pw-pieces/2.png")
    );
    assert_eq!(
        sent[3],
        (
            "piece_2".to_owned(),
            "piece 2 (dirt) of the 4 in the tiles part: draw it as the task describes it."
                .to_owned()
        )
    );
    // Another item's names are not this set's.
    let other = item("tileset/cave-tiles");
    let job = planned(&tiles_task(None), Some(&other)).unwrap();
    assert_eq!(job.count, 1);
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
    let mut loose = tiles_task(Some(6));
    loose.target = None;
    assert_eq!(planned(&loose, None), None);
    let shot = DispatchArgs {
        slot: Some("frame".to_owned()),
        ..handing("sprite-artist", &[], Some("shot/opening"))
    };
    assert_eq!(planned(&shot, None), None);
    // A slot the kind doesn't have, or one taking no PNG or JPEG.
    let mut wrong = tiles_task(Some(6));
    wrong.slot = Some("icons".to_owned());
    assert_eq!(planned(&wrong, None), None);
    let mut kinds = hop_kinds();
    kinds[0].parts[0].accepts = vec!["image/webp".to_owned()];
    let catalog = KindCatalog::with_project(kinds).0;
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let root = tempfile::tempdir().unwrap();
    let at = (&catalog, Some(&aim), None);
    let webp = prepare(
        (&agent, &agent.graph),
        &tiles_task(Some(6)),
        at,
        root.path(),
    );
    assert_eq!(webp, Ok(None));
    // A design with no picture stage builds no graph, so it has no job.
    let mut design = agent.graph.clone();
    for stage in design["stages"].as_array_mut().unwrap() {
        stage.as_object_mut().unwrap().remove("output_routing");
    }
    let at = (&hop_catalog(), Some(&aim), None);
    let flat = prepare((&agent, &design), &tiles_task(Some(6)), at, root.path());
    assert_eq!(flat, Ok(None));
    // With no slot named, a kind with two picture parts names none.
    let mut kinds = hop_kinds();
    let mut icon = kinds[0].parts[0].clone();
    icon.name = "icon".to_owned();
    kinds[0].parts.push(icon);
    let two = KindCatalog::with_project(kinds).0;
    let mut unnamed = tiles_task(Some(6));
    unnamed.slot = None;
    let mut both = agent.clone();
    both.produces[1].slot = None;
    let at = (&two, Some(&aim), None);
    assert_eq!(
        prepare((&both, &both.graph), &unnamed, at, root.path()),
        Ok(None)
    );
    // A count past the most a task draws is refused.
    let at = (&hop_catalog(), Some(&aim), None);
    let many = prepare(
        (&agent, &agent.graph),
        &tiles_task(Some(99)),
        at,
        root.path(),
    );
    assert!(many.is_err());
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
    let job = prepare(
        (&agent, &agent.graph),
        &tiles_task(Some(2)),
        at,
        root.path(),
    );
    let job = job.unwrap().unwrap();
    assert_eq!(job.pieces[1].path, "tileset/pond-tiles-tiles-2.png");
}

#[test]
fn an_added_tile_is_seeded_to_take_a_name_of_its_own() {
    // Live run 11's Add tile variant planned a ninth tile with no name, and
    // its plan was told nothing of the eight the set had.
    let root = tempfile::tempdir().unwrap();
    let mut set = item("tileset/pond-tiles");
    set.fields
        .insert(TILE_NAMES.to_owned(), json!(["grass-top", "dirt"]));
    std::fs::create_dir_all(root.path().join("art/tiles")).unwrap();
    for n in 1..=2 {
        let path = format!("art/tiles/pond-tiles-tiles-{n}.png");
        std::fs::write(root.path().join(&path), b"png").unwrap();
        set.parts.push(part("tiles", &path, "image/png", b"png"));
    }
    let mut args = tiles_task(Some(3));
    args.missing = true;
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let at = (&hop_catalog(), Some(&aim), Some(&set));
    let job = prepare((&agent, &agent.graph), &args, at, root.path())
        .unwrap()
        .unwrap();
    let sent = inputs(&job);
    assert!(
        sent[0]
            .1
            .contains("The set has these pieces already: grass-top, dirt.")
    );
    assert_eq!(
        sent[1],
        (
            "piece_3".to_owned(),
            "piece 3 of the 3 in the tiles part, new to the set: begin its words with a name \
             of its own, none of grass-top, dirt, then `fill.` or `subject.`, and draw it as \
             the task describes it."
                .to_owned()
        )
    );
}

#[test]
fn asked_for_what_is_missing_it_draws_only_the_tiles_whose_file_is_gone() {
    let root = tempfile::tempdir().unwrap();
    let mut set = item("tileset/pond-tiles");
    for path in [
        "art/tiles/pond-tiles-tiles.png",
        "art/tiles/pond-tiles-tiles-2.png",
    ] {
        set.parts.push(part("tiles", path, "image/png", b"png"));
    }
    std::fs::create_dir_all(root.path().join("art/tiles")).unwrap();
    std::fs::write(root.path().join("art/tiles/pond-tiles-tiles.png"), b"png").unwrap();
    let mut args = tiles_task(Some(3));
    args.missing = true;
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let at = (&hop_catalog(), Some(&aim), Some(&set));
    let job = prepare((&agent, &agent.graph), &args, at, root.path())
        .unwrap()
        .unwrap();
    let drawn: Vec<u32> = job.pieces.iter().map(|piece| piece.n).collect();
    assert_eq!(drawn, [2, 3]);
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
    let job = planned(&tiles_task(Some(3)), None).unwrap();
    let graph = graph(&sprite_artist_graph(), &job).unwrap();
    let stages = names(&graph, "stages");
    assert_eq!(
        stages,
        [
            "plan", "draw_1", "keep_1", "draw_2", "keep_2", "draw_3", "keep_3", "report"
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
        assert_eq!(models(name), json!([{"model": "muse-spark-1.3"}]), "{name}");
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
    assert_eq!(
        shown(&graph, "draw_2"),
        ["character", "tileset", "brief", "piece_2", "alone_2"]
    );
    let alone = inputs(&job);
    let said = alone.iter().find(|(name, _)| name == "alone_2").unwrap();
    assert_eq!(said.1, job.alone(&job.pieces[1]));
    // The plan keeps the pieces out of the brief, and names each piece
    // first in its own words.
    let plan = stage(&graph, "plan")["system_prompt"].as_str().unwrap();
    for rule in [
        "never name, list or count the pieces",
        "Begin each piece's region with its name, a colon and `fill.` or `subject.`",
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
        ["draw_2"]
    );
    assert_eq!(edge_to(&graph, "keep_1", None), ["draw_2"]);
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
    let job = planned(
        &tiles_task(Some(polywright_core::kind::pieces::MAX_PIECES)),
        None,
    )
    .unwrap();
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
    let job = planned(&tiles_task(Some(2)), None).unwrap();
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

/// Live run 12's tile set: one sheet (`image` the part's picture rules),
/// its tiles cut by the item's tile size.
pub(crate) fn sheet_kind(image: &str) -> KindDef {
    let text = format!(
        "id = \"tileset\"\nname = \"Tile Set\"\n[[parts]]\nname = \"tiles\"\n\
         accepts = [\"image/*\"]\n{image}\n[layout]\nfolder = \"art/tilesets\"\n\
         file = \"{{id}}-{{slot}}.{{ext}}\"\n"
    );
    toml::from_str(&text).unwrap()
}

fn sheet_catalog(image: &str) -> KindCatalog {
    KindCatalog::with_project(vec![sheet_kind(image)]).0
}

/// The rules of live run 12's sheet: 128x128 transparent pixel art.
pub(crate) const SHEET: &str = "image = { size = \"128x128\", alpha = true, pixel_art = true }";

/// The pond set, naming `names` with the tile size `tile`.
pub(crate) fn named_set(names: &[&str], tile: Value) -> ItemRecord {
    let mut set = item("tileset/pond-tiles");
    set.fields.insert(TILE_NAMES.to_owned(), json!(names));
    set.fields.insert(TILE_SIZE.to_owned(), tile);
    set
}

fn sheet_job(catalog: &KindCatalog, set: &ItemRecord) -> Result<Option<PiecesJob>, String> {
    let root = tempfile::tempdir().unwrap();
    let args = tiles_task(None);
    let aim = key("tileset/pond-tiles");
    let agent = sprite_artist();
    prepare(
        (&agent, &agent.graph),
        &args,
        (catalog, Some(&aim), Some(set)),
        root.path(),
    )
}

#[test]
fn a_sheet_s_named_tiles_are_drawn_a_piece_each_for_packing() {
    // Live run 12: one 128x128 sheet, twelve tiles named, and the brief
    // asked the picture model for the whole sheet; the model drew a 4 by 3
    // grid on a 1600 pixel square, which could never be cut in 16s.
    let catalog = sheet_catalog(SHEET);
    let set = named_set(&["grass-top", "dirt", "water"], json!(16));
    let job = sheet_job(&catalog, &set).unwrap().expect("a packed job");
    let sheet = job.sheet.expect("a sheet");
    assert_eq!((sheet.size, sheet.tile), ((128, 128), (16, 16)));
    assert_eq!(job.files, ["art/tilesets/pond-tiles-tiles.png"]);
    assert_eq!(job.count, 3);
    assert_eq!(job.rules, "16x16 pixels, pixel art, transparent background");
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
fn a_sheet_of_no_declared_size_is_still_drawn_a_tile_at_a_time_and_packed() {
    // Live run 14: the tile set kind's part said only alpha and pixel art,
    // its item named eight tiles of 16 pixels, and no job was planned: the
    // model drew one 4752x528 strip, which landed as the sheet.
    let names = [
        "grass-top",
        "dirt",
        "stone",
        "wood-platform",
        "water-top",
        "water",
        "leaf",
        "flower",
    ];
    let free = sheet_catalog("image = { alpha = true, pixel_art = true }");
    let job = sheet_job(&free, &named_set(&names, json!(16)))
        .unwrap()
        .expect("a packed job");
    let sheet = job.sheet.expect("a sheet");
    assert_eq!(
        (sheet.size, sheet.tile, job.count),
        ((128, 16), (16, 16), 8)
    );
    assert_eq!(job.files, ["art/tilesets/pond-tiles-tiles.png"]);
    assert_eq!(job.rules, "16x16 pixels, pixel art, transparent background");
    // A part with no picture rules at all is packed the same way.
    let plain = sheet_catalog("");
    let job = sheet_job(&plain, &named_set(&["a", "b"], json!("16x8")))
        .unwrap()
        .expect("a packed job");
    assert_eq!(job.sheet.map(|sheet| sheet.size), Some((32, 8)));
    assert_eq!(job.rules, "16x8 pixels");
}

#[test]
fn a_sheet_is_packed_only_when_its_item_names_tiles_of_a_size_it_cuts_into() {
    let catalog = sheet_catalog(SHEET);
    let none = |set: &ItemRecord| sheet_job(&catalog, set).unwrap();
    assert_eq!(none(&named_set(&[], json!(16))), None);
    assert_eq!(none(&named_set(&["a"], json!("big"))), None);
    assert_eq!(none(&named_set(&["a"], json!(128))), None);
    let mut no_size = named_set(&["a"], json!(16));
    no_size.fields.remove(TILE_SIZE);
    assert_eq!(none(&no_size), None);
    // Nor does a dispatch aimed at no item's record.
    let root = tempfile::tempdir().unwrap();
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let at = (&catalog, Some(&aim), None);
    let job = prepare((&agent, &agent.graph), &tiles_task(None), at, root.path());
    assert_eq!(job.unwrap(), None);
    // More tiles than the sheet has cells is refused, in words.
    let small = sheet_catalog("image = { size = \"32x16\" }");
    let refused = sheet_job(&small, &named_set(&["a", "b", "c"], json!(16))).unwrap_err();
    assert!(
        refused.contains("holds 2 tiles of 16x16, not the 3"),
        "{refused}"
    );
    // An item whose sheet would be no project file is refused too.
    let outside = polywright_core::ItemId("../../../away".to_owned());
    let mut far = named_set(&["a"], json!(16));
    far.id = outside.clone();
    let aim = ItemKey {
        kind: kind("tileset"),
        id: outside,
    };
    let at = (&catalog, Some(&aim), Some(&far));
    let refused = prepare((&agent, &agent.graph), &tiles_task(None), at, root.path());
    assert!(refused.is_err(), "{refused:?}");
}
