use polywright_core::clock::Timestamp;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::specialist::SPECIALIST_SCHEMA;

use super::*;
use crate::tests::kinds::*;
use serde_json::{Value, json};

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

fn planned_job(args: &DispatchArgs, target: Option<&ItemRecord>) -> Option<PiecesJob> {
    let root = tempfile::tempdir().unwrap();
    let aim = args.target.as_deref().map(key);
    let agent = sprite_artist();
    let at = (&hop_catalog(), aim.as_ref(), target);
    super::planned(&agent, args, at, root.path()).unwrap()
}

#[test]
fn only_a_task_aimed_at_a_part_of_several_still_pictures_has_pieces() {
    // A character's sprite is animated: its frames are another job's.
    let hero = DispatchArgs {
        slot: Some("sprite".to_owned()),
        ..handing("sprite-artist", &[], Some("character/frog-hero"))
    };
    assert_eq!(planned_job(&hero, None), None);
    let mut unnamed = hero.clone();
    unnamed.slot = None;
    assert_eq!(planned_job(&unnamed, None), None);
    // A task aimed at no item, or at a kind the agent doesn't make, has none.
    let mut loose = tiles_task();
    loose.target = None;
    assert_eq!(planned_job(&loose, None), None);
    let shot = DispatchArgs {
        slot: Some("frame".to_owned()),
        ..handing("sprite-artist", &[], Some("shot/opening"))
    };
    assert_eq!(planned_job(&shot, None), None);
    // A slot the kind doesn't have, or one taking no PNG or JPEG.
    let mut wrong = tiles_task();
    wrong.slot = Some("icons".to_owned());
    assert_eq!(planned_job(&wrong, None), None);
    let mut kinds = hop_kinds();
    kinds[0].parts[0].accepts = vec!["image/webp".to_owned()];
    let catalog = KindCatalog::with_project(kinds).0;
    let agent = sprite_artist();
    let aim = key("tileset/pond-tiles");
    let root = tempfile::tempdir().unwrap();
    let at = (&catalog, Some(&aim), None);
    let webp = super::planned(&agent, &tiles_task(), at, root.path());
    assert_eq!(webp, Ok(None));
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
    assert_eq!(super::planned(&both, &unnamed, at, root.path()), Ok(None));
    // More pieces than a task draws are refused by the spec.
    let mut crowded = item("tileset/pond-tiles");
    let names: Vec<Value> = (0..25).map(|n| json!({"name": format!("p{n}")})).collect();
    crowded.fields.insert("pieces".to_owned(), json!(names));
    let at = (&hop_catalog(), Some(&aim), Some(&crowded));
    let many = super::planned(&agent, &tiles_task(), at, root.path());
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
    let job = super::planned(&agent, &tiles_task(), at, root.path());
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
    let job = super::planned(&agent, &tiles_task(), at, root.path());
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
    let job = super::planned(&agent, &args, at, root.path())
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
    let all = super::planned(&agent, &args, at, root.path());
    assert!(
        all.unwrap_err()
            .to_string()
            .contains("every one of the 6 pieces")
    );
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
    super::planned(&agent, &args, (catalog, Some(&aim), Some(set)), root.path())
        .map_err(|unplanned| unplanned.to_string())
}

#[test]
fn a_sheet_s_tiles_are_drawn_a_piece_each_for_packing_into_its_grid() {
    use polywright_core::kind::pieces::PieceShape;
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
    assert_eq!(job.pieces[2].shape, Some(PieceShape::Subject));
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
    let job = super::planned(&agent, &tiles_task(), at, root.path());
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
    let refused = super::planned(&agent, &tiles_task(), at, root.path());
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
    let job = super::planned(&agent, &tiles_task(), at, root.path());
    assert_eq!(job, Ok(None), "{still}");
    let mut kinds = hop_kinds();
    kinds[0].parts[0].contract = None;
    let catalog = KindCatalog::with_project(kinds).0;
    let at = (&catalog, Some(&aim), None);
    let job = super::planned(&agent, &tiles_task(), at, root.path());
    assert_eq!(job, Ok(None));
    // A set of pictures whose item gives a size its schema refuses can't
    // be made.
    let mut odd = item("tileset/pond-tiles");
    odd.fields.insert("width".to_owned(), json!("wide"));
    let at = (&hop_catalog(), Some(&aim), Some(&odd));
    let refused = super::planned(&agent, &tiles_task(), at, root.path());
    assert!(refused.unwrap_err().to_string().contains("/width"));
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
    let job = super::planned(
        &agent,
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
