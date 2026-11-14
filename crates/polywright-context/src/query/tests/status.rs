//! A part's status holds its file to what the item asks of it now: a file
//! made against other values reads out of date (issue #338).

use leviath_core::mime::MimeRegistry;
use panel_spec::binding::{Binding, ItemRef, Source};
use panel_spec::path::ProjectPath;
use panel_spec::slice::{ModelSlice, Mutation, PartStatus, SliceItem, ViewState};
use serde_json::{Value, json};

use crate::fixture_tests::{Project, create, env, project};
use crate::ids::ItemId;
use crate::item::{ItemKey, ItemRecord, PartRef};
use crate::join::wav;
use crate::kind::contracts::files::unlinked;
use crate::kind::{KindDef, KindId};
use crate::measure::kept::Kept;
use crate::query::slice_item;
use crate::testing::Seed;

/// A tune keeps one sound, as long as its `seconds` asks; a board keeps a
/// file held to no contract and a tile sheet whose spec is never complete
/// (it names no tiles); a stage keeps a 3x2 map drawn from the tile set
/// it links. A deck keeps three 8x8 cards.
const KINDS: [&str; 5] = [
    r#"
id: deck
name: Deck
parts:
  - name: cards
    accepts: ["image/*"]
    many: true
    contract: "image@1"
    spec: { width: 8, height: 8, pieces: [{ name: cover }, { name: back }, { name: spine }] }
"#,
    r#"
id: tileset
name: Tile set
parts:
  - { name: tiles, accepts: ["image/*"], contract: "tile_sheet@1", spec: { tile_size: 16 } }
"#,
    r#"
id: stage
name: Stage
parts:
  - name: map
    accepts: ["application/json"]
    contract: "tile_map@1"
    spec: { width: 3, height: 2, tileset: tileset }
refs:
  - { name: tileset, kind: tileset }
"#,
    r#"
id: tune
name: Tune
fields:
  type: object
  properties:
    title: { type: string }
    seconds: { type: number }
parts:
  - { name: sound, accepts: ["audio/*"], contract: "audio@1", spec: { seconds: 2 } }
"#,
    r#"
id: board
name: Board
parts:
  - { name: art, accepts: ["*/*"] }
  - { name: sheet, accepts: ["image/*"], contract: "tile_sheet@1", spec: { tile_size: 16 } }
"#,
];

/// A `side` pixel square PNG.
fn png(side: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::new(side, side)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// `seconds` of silence, as a mono WAV file at 8 kHz.
fn silence(seconds: u32) -> Vec<u8> {
    wav(&vec![0.0; 8_000 * seconds as usize], 1, 8_000)
}

/// A tenth of a second at the level `level`, as a mono WAV file at 8 kHz:
/// each level its own content.
fn blip(level: f32) -> Vec<u8> {
    wav(&[level; 800], 1, 8_000)
}

/// A project with the tune and board kinds.
fn rig() -> Project {
    let p = project();
    for text in KINDS {
        let kind: KindDef = panel_spec::yaml::from_yaml(text).unwrap();
        p.store.backend().save_kind(&kind).unwrap();
    }
    p
}

/// Record `key` with `fields` and its `slot` filled by `bytes` at `path`
/// straight into the store, as a part made before it was held to anything
/// reads: nothing checked it as it landed, and nothing is kept of it.
fn recorded(p: &Project, key: &str, fields: Value, (slot, path, bytes): (&str, &str, &[u8])) {
    p.file(path, bytes);
    let key = ItemKey::parse(key).unwrap();
    let mut record = ItemRecord::new(key.kind, key.id);
    record.fields = fields.as_object().cloned().unwrap();
    let path = ProjectPath::new(path).unwrap();
    let registry = MimeRegistry::builtin();
    record
        .parts
        .push(PartRef::detect(slot, path, bytes.to_vec(), &registry));
    p.store.backend().save_item(&record).unwrap();
}

/// A project whose `tune/theme`, its sound a 2 s file landed while the
/// theme asked 2 s, now asks `seconds`.
fn tuned(seconds: Value) -> Project {
    let p = rig();
    create(
        &p.store,
        "tune",
        "theme",
        json!({"title": "Theme", "seconds": 2}),
    )
    .unwrap();
    p.file("music/theme.wav", &silence(2));
    p.store
        .apply(env(Mutation::SetAsset {
            item: "tune/theme".into(),
            slot: "sound".into(),
            path: "music/theme.wav".into(),
        }))
        .unwrap();
    ask(&p, seconds);
    p
}

/// Set the theme's `seconds` to `value`.
fn ask(p: &Project, value: Value) {
    p.store
        .apply(env(Mutation::SetField {
            item: "tune/theme".into(),
            path: "/seconds".into(),
            value,
        }))
        .unwrap();
}

/// The item `key` as a panel's binding of it resolves.
fn shown(p: &Project, key: &str) -> SliceItem {
    let binding = Binding::new(Source::Item(ItemRef::Key(key.to_owned())));
    let slice = p
        .store
        .resolve(&binding, &ViewState::default(), &Default::default())
        .unwrap();
    let ModelSlice::Item { item } = slice else {
        panic!("{slice:?}")
    };
    item
}

/// The theme as a panel's binding of it resolves.
fn theme(p: &Project) -> SliceItem {
    shown(p, "tune/theme")
}

#[test]
fn a_part_made_at_one_value_reads_out_of_date_once_the_item_asks_another() {
    let p = tuned(json!(2));
    assert_eq!(theme(&p).parts[0].status, PartStatus::Made);
    ask(&p, json!(4));
    // The same file, untouched: it no longer meets what the item asks.
    let shown = theme(&p);
    assert_eq!(shown.parts[0].status, PartStatus::Stale);
    // Why, in the contract's own words, beside the spec it no longer meets.
    let unmet = &shown.specs["sound"].unmet;
    assert_eq!(unmet.len(), 1, "{unmet:?}");
    assert!(unmet[0].expected.contains("about 4 s"), "{unmet:?}");
    assert!(unmet[0].actual.contains("2.0 s"), "{unmet:?}");
    // Nothing changed under it: a view saves over it as over any file.
    assert!(!shown.changed_outside(&shown.parts[0]));
    // Changed back, it is made again.
    ask(&p, json!(2));
    let shown = theme(&p);
    assert_eq!(shown.parts[0].status, PartStatus::Made);
    assert!(shown.specs["sound"].unmet.is_empty());
}

#[test]
fn a_part_that_meets_the_new_value_within_its_tolerance_stays_made() {
    let p = tuned(json!(2.1));
    assert_eq!(theme(&p).parts[0].status, PartStatus::Made);
}

#[test]
fn a_part_recorded_before_anything_was_kept_is_answered_by_checking_it() {
    let p = rig();
    let sound = ("sound", "music/old.wav", &silence(2)[..]);
    recorded(&p, "tune/old", json!({"seconds": 4}), sound);
    let kept = Kept::for_root(Some(p.root()));
    assert_eq!(kept.measures(), 0);
    let old = shown(&p, "tune/old");
    assert_eq!(old.parts[0].status, PartStatus::Stale);
    assert_eq!(kept.measures(), 1);
}

#[test]
fn a_part_with_no_contract_an_incomplete_spec_or_no_file_reads_as_before() {
    let p = rig();
    // A file held to no contract, and a sheet whose spec isn't complete: it
    // can't be held to it, so it reads as it did.
    recorded(
        &p,
        "board/one",
        json!({}),
        ("art", "art/one.wav", &silence(1)),
    );
    recorded(
        &p,
        "board/two",
        json!({}),
        ("sheet", "art/two.png", &png(8)),
    );
    let one = shown(&p, "board/one");
    assert_eq!(one.parts[0].status, PartStatus::Made);
    let two = shown(&p, "board/two");
    assert_eq!(two.parts[0].status, PartStatus::Made);
    assert!(!two.specs["sheet"].problems.is_empty());
    assert!(two.specs["sheet"].unmet.is_empty());
    // A part whose file is gone is missing, not out of date.
    let p = tuned(json!(4));
    std::fs::remove_file(p.root().join("music/theme.wav")).unwrap();
    assert_eq!(theme(&p).parts[0].status, PartStatus::Missing);
    // One changed outside is out of date for that alone: it isn't held
    // to the spec, so nothing is said of what it meets.
    p.file("music/theme.wav", &silence(1));
    let shown = theme(&p);
    assert_eq!(shown.parts[0].status, PartStatus::Stale);
    assert!(shown.specs["sound"].unmet.is_empty());
    assert!(shown.changed_outside(&shown.parts[0]));
}

#[test]
fn a_project_file_read_as_an_item_is_not_held_to_a_spec() {
    let p = rig();
    let catalog = p.store.catalog().unwrap();
    let bytes = silence(1);
    p.file("music/loose.wav", &bytes);
    let path = ProjectPath::new("music/loose.wav").unwrap();
    let file = KindId::new(crate::kind::FILE).unwrap();
    let mut record = ItemRecord::new(file, ItemId("music/loose.wav".into()));
    let registry = MimeRegistry::builtin();
    record
        .parts
        .push(PartRef::detect("content", path, bytes, &registry));
    let shown = p.store.slice_item(&record, &catalog);
    assert_eq!(shown.parts[0].status, PartStatus::Made);
    assert_eq!(Kept::for_root(Some(p.root())).measures(), 0);
}

#[test]
fn a_store_not_on_disk_holds_no_file_to_its_spec() {
    let p = tuned(json!(4));
    let key = ItemKey::parse("tune/theme").unwrap();
    let record = p.store.backend().load_item(&key).unwrap().unwrap();
    let catalog = p.store.catalog().unwrap();
    let shown = slice_item(&record, &catalog, None, &unlinked);
    assert_eq!(shown.parts[0].status, PartStatus::Made);
}

#[test]
fn reading_a_collection_again_measures_nothing_until_a_file_changes() {
    const TUNES: usize = 200;
    let p = tuned(json!(2));
    for n in 0..TUNES {
        let path = format!("music/t{n}.wav");
        let sound = ("sound", path.as_str(), &blip(n as f32 / 1000.0)[..]);
        recorded(&p, &format!("tune/t{n}"), json!({"seconds": 2}), sound);
    }
    let binding = Binding::new(Source::Items {
        kind: "tune".to_owned(),
        filter: Default::default(),
    });
    let read = || {
        let slice = p
            .store
            .resolve(&binding, &ViewState::default(), &Default::default())
            .unwrap();
        let ModelSlice::Collection { items } = slice else {
            panic!("{slice:?}")
        };
        items
    };
    let kept = Kept::for_root(Some(p.root()));
    let before = kept.measures();
    let items = read();
    assert_eq!(items.len(), TUNES + 1);
    // Each file is measured once: the theme and the 200 tunes.
    let once = TUNES + 1;
    assert_eq!(kept.measures() - before, once);
    let stale = items
        .iter()
        .filter(|item| item.parts[0].status == PartStatus::Stale)
        .count();
    assert_eq!(stale, TUNES, "each tenth of a second is short of its 2 s");
    // Read again, and again: nothing is measured.
    read();
    read();
    assert_eq!(kept.measures() - before, once);
    // A field changed is held to the facts kept: nothing is measured.
    ask(&p, json!(4));
    assert_eq!(theme(&p).parts[0].status, PartStatus::Stale);
    assert_eq!(kept.measures() - before, once);
    // A file changed is measured anew, once.
    let sound = ("sound", "music/t0.wav", &silence(3)[..]);
    recorded(&p, "tune/t0", json!({"seconds": 2}), sound);
    read();
    read();
    assert_eq!(kept.measures() - before, once + 1);
}

#[test]
fn a_map_is_held_to_the_tiles_of_the_set_it_links_as_the_set_is_now() {
    let p = rig();
    create(&p.store, "tileset", "meadow", json!({})).unwrap();
    let tiles = |names: Value| {
        p.store
            .apply(env(Mutation::SetField {
                item: "tileset/meadow".into(),
                path: "/tiles".into(),
                value: names,
            }))
            .unwrap();
    };
    tiles(json!([{"name": "grass", "shape": "fill"}]));
    let map = json!({"width": 3, "height": 2, "tileset": "meadow", "entities": [],
                     "grid": [[null, null, "grass"], ["grass", "grass", "grass"]]});
    let bytes = map.to_string().into_bytes();
    recorded(&p, "stage/one", json!({}), ("map", "maps/one.json", &bytes));
    let mut record = p
        .store
        .backend()
        .load_item(&ItemKey::parse("stage/one").unwrap())
        .unwrap()
        .unwrap();
    record.refs.push(crate::item::ItemRef {
        name: "tileset".to_owned(),
        kind: KindId::new("tileset").unwrap(),
        id: ItemId("meadow".to_owned()),
    });
    p.store.backend().save_item(&record).unwrap();
    assert_eq!(shown(&p, "stage/one").parts[0].status, PartStatus::Made);
    // The set it draws from no longer has its grass: the map, untouched,
    // is out of date.
    tiles(json!([{"name": "sand", "shape": "fill"}]));
    let one = shown(&p, "stage/one");
    assert_eq!(one.parts[0].status, PartStatus::Stale);
    assert!(
        one.specs["map"].unmet[0].actual.contains("grass"),
        "{one:?}"
    );
}

#[test]
fn out_of_date_is_said_of_a_file_for_what_that_file_is() {
    let p = rig();
    let registry = MimeRegistry::builtin();
    let mut spring = ItemRecord::new(KindId::new("deck").unwrap(), ItemId("spring".to_owned()));
    // The cover is as asked, the back too small, and the spine not drawn.
    for (piece, side) in [("cover", 8), ("back", 4)] {
        let path = format!("art/spring-{piece}.png");
        let bytes = png(side);
        p.file(&path, &bytes);
        let path = ProjectPath::new(&path).unwrap();
        let part = PartRef::detect("cards", path, bytes, &registry);
        spring.parts.push(part);
    }
    p.store.backend().save_item(&spring).unwrap();
    let shown = shown(&p, "deck/spring");
    let status: Vec<PartStatus> = shown.parts.iter().map(|part| part.status).collect();
    assert_eq!(status, [PartStatus::Made, PartStatus::Stale]);
    // Why: the back's size alone; the missing spine is the gap review's.
    let unmet = &shown.specs["cards"].unmet;
    assert_eq!(unmet.len(), 1, "{unmet:?}");
    assert!(unmet[0].actual.contains("4x4"), "{unmet:?}");
}
