use super::*;
use crate::kind::KindDef;

fn tiles() -> KindId {
    KindId::new("tileset").unwrap()
}

fn layout() -> Layout {
    Layout::new("art/tiles", "{id}-{slot}.{ext}")
}

fn planning<'a>(layout: &'a Layout, kind: &'a KindId) -> Planning<'a> {
    Planning {
        part: (kind, "tiles"),
        id: "pond",
        layout: (layout, "png"),
        count: None,
        names: &[],
        held: &[],
        missing: false,
    }
}

fn paths(job: &PiecesJob) -> Vec<&str> {
    job.pieces.iter().map(|piece| piece.path.as_str()).collect()
}

#[test]
fn a_count_plans_a_file_a_piece_at_the_layout_s_names() {
    let (layout, kind) = (layout(), tiles());
    let job = PiecesJob::plan(
        Planning {
            count: Some(3),
            ..planning(&layout, &kind)
        },
        &|_| false,
    )
    .unwrap();
    assert_eq!(
        paths(&job),
        [
            "art/tiles/pond-tiles-1.png",
            "art/tiles/pond-tiles-2.png",
            "art/tiles/pond-tiles-3.png"
        ]
    );
    assert_eq!(
        (job.count, job.kind.as_str(), job.slot.as_str()),
        (3, "tileset", "tiles")
    );
    assert_eq!(job.pieces[2].name, None);
    let brief = job.brief();
    assert!(brief.starts_with("Part tiles of a tileset item: 3 separate pictures, one a piece.\n"));
    assert!(
        brief.contains("- piece 2: save it as .pw-pieces/2.png"),
        "{brief}"
    );
    assert!(brief.contains("never a sheet"));
}

#[test]
fn the_names_count_and_name_the_pieces_and_a_remake_keeps_the_files() {
    let (layout, kind) = (layout(), tiles());
    let names = ["grass".to_owned(), " ".to_owned(), "water".to_owned()];
    let named = PiecesJob::plan(
        Planning {
            names: &names,
            ..planning(&layout, &kind)
        },
        &|_| false,
    )
    .unwrap();
    assert_eq!(named.count, 3);
    let called: Vec<String> = named.pieces.iter().map(PiecesJob::called).collect();
    assert_eq!(called, ["piece 1 (grass)", "piece 2", "piece 3 (water)"]);
    // A remake redraws each file the part has, where it is; a file of
    // another format gets a name of its own, never one a file holds.
    let held = [
        "art/tiles/pond-tiles-2.png".to_owned(),
        "art/tiles/old.jpg".to_owned(),
    ];
    let mut job = PiecesJob::plan(
        Planning {
            held: &held,
            ..planning(&layout, &kind)
        },
        &|_| true,
    )
    .unwrap();
    assert_eq!(
        paths(&job),
        ["art/tiles/pond-tiles-2.png", "art/tiles/pond-tiles-1.png"]
    );
    job.rules = "pixel art".to_owned();
    assert!(job.brief().contains("one a piece, each kept as pixel art."));
}

#[test]
fn only_the_missing_pieces_are_drawn_when_asked() {
    let (layout, kind) = (layout(), tiles());
    let held = [
        "art/tiles/pond-tiles.png".to_owned(),
        "art/tiles/pond-tiles-2.png".to_owned(),
    ];
    // The second file is gone from the project, so it is drawn again.
    let there = |path: &str| path == "art/tiles/pond-tiles.png";
    let ask = Planning {
        count: Some(4),
        held: &held,
        missing: true,
        ..planning(&layout, &kind)
    };
    let job = PiecesJob::plan(ask, &there).unwrap();
    let drawn: Vec<u32> = job.pieces.iter().map(|piece| piece.n).collect();
    assert_eq!(drawn, [2, 3, 4]);
    // Its first file has the bare name, from before: its new files keep
    // that scheme, so the set is one set of names.
    assert_eq!(job.piece(3).unwrap().path, "art/tiles/pond-tiles-3.png");
    assert_eq!(job.piece(1), None);
    assert_eq!(job.files[..2], held);
    assert!(job.brief().contains("Draw only these 3 of them"));
    // With every file there, there is nothing to draw.
    let all = Planning {
        count: Some(2),
        ..ask
    };
    let problem = PiecesJob::plan(all, &|_| true).unwrap_err();
    assert!(problem.contains("every one of the 2 pieces"), "{problem}");
}

#[test]
fn too_many_pieces_or_none_are_refused_and_one_is_the_least() {
    let (layout, kind) = (layout(), tiles());
    for count in [0, MAX_PIECES + 1] {
        let ask = Planning {
            count: Some(count),
            ..planning(&layout, &kind)
        };
        assert!(PiecesJob::plan(ask, &|_| false).is_err(), "{count}");
    }
    let one = PiecesJob::plan(planning(&layout, &kind), &|_| false).unwrap();
    assert_eq!(one.count, 1);
    // A layout that can't name a file says so.
    let broken = Layout::new("../out", "{id}.{ext}");
    let ask = Planning {
        layout: (&broken, "png"),
        ..planning(&layout, &kind)
    };
    assert!(PiecesJob::plan(ask, &|_| false).is_err());
}

#[test]
fn staged_files_name_their_piece() {
    assert_eq!(PiecesJob::staged(4), ".pw-pieces/4.png");
    assert_eq!(PiecesJob::unstage(".pw-pieces/4.png"), Some(4));
    for other in [
        ".pw-pieces/0.png",
        ".pw-pieces/a.png",
        ".pw-pieces/4.jpg",
        "art/4.png",
        ".pw-pieces4.png",
    ] {
        assert_eq!(PiecesJob::unstage(other), None, "{other}");
    }
}

#[test]
fn each_draw_is_told_to_draw_its_one_piece_alone() {
    let (layout, kind) = (layout(), tiles());
    let names = ["grass".to_owned()];
    let ask = Planning {
        count: Some(2),
        names: &names,
        ..planning(&layout, &kind)
    };
    let job = PiecesJob::plan(ask, &|_| false).unwrap();
    let named = job.alone(&job.pieces[0]);
    assert!(
        named.starts_with("Draw exactly one picture of the grass piece of the tiles part,"),
        "{named}"
    );
    assert!(named.contains("never a sheet, a grid"), "{named}");
    let unnamed = job.alone(&job.pieces[1]);
    assert!(
        unnamed.contains("the one piece of the tiles part described below"),
        "{unnamed}"
    );
}

#[test]
fn a_button_asks_to_remake_draw_what_is_missing_or_add_one() {
    assert_eq!(PiecesAsk::default(), PiecesAsk::Remake);
    for word in PiecesAsk::WORDS {
        let ask = PiecesAsk::parse(word).unwrap();
        assert_eq!(serde_json::to_value(ask).unwrap(), word);
    }
    assert_eq!(PiecesAsk::parse("variant"), None);
    assert_eq!(PiecesAsk::Remake.asked(6), (None, false));
    assert_eq!(PiecesAsk::Missing.asked(6), (None, true));
    assert_eq!(PiecesAsk::Add.asked(6), (Some(7), true));
    // Live run 7's Request variant on its six tiles: one new tile, after
    // them, and none of the six drawn again.
    let (layout, kind) = (layout(), tiles());
    let held: Vec<String> = (1..=6)
        .map(|n| match n {
            1 => "art/tiles/pond-tiles.png".to_owned(),
            n => format!("art/tiles/pond-tiles-{n}.png"),
        })
        .collect();
    let names: Vec<String> = ["grass", "dirt", "stone", "water", "leaf", "fly"]
        .map(str::to_owned)
        .to_vec();
    let (count, missing) = PiecesAsk::Add.asked(held.len());
    let ask = Planning {
        count,
        missing,
        names: &names,
        held: &held,
        ..planning(&layout, &kind)
    };
    let job = PiecesJob::plan(ask, &|path| held.iter().any(|file| file == path)).unwrap();
    assert_eq!(job.count, 7);
    assert_eq!(paths(&job), ["art/tiles/pond-tiles-7.png"]);
    assert_eq!(job.pieces[0].n, 7);
    assert_eq!(job.pieces[0].name, None);
    // Live run 11's Add tile variant planned a ninth tile with no name and
    // no word of the eight the set had: its plan is told them, and that
    // the new one takes a name of its own.
    assert_eq!(job.kept, names);
    let brief = job.brief();
    for phrase in [
        "The set has these pieces already: grass, dirt, stone, water, leaf, fly.",
        "- piece 7, new to the set (give it a name of its own, none of those): save it as \
         .pw-pieces/7.png",
    ] {
        assert!(brief.contains(phrase), "says {phrase:?}: {brief}");
    }
    // A remake draws all six again, in place.
    let (count, missing) = PiecesAsk::Remake.asked(held.len());
    let ask = Planning {
        count,
        missing,
        names: &names,
        held: &held,
        ..planning(&layout, &kind)
    };
    let job = PiecesJob::plan(ask, &|_| true).unwrap();
    assert_eq!(
        paths(&job),
        held.iter().map(String::as_str).collect::<Vec<_>>()
    );
    // Drawing every piece, it keeps none, and says none.
    assert!(job.kept.is_empty());
    assert!(!job.brief().contains("already"));
}

#[test]
fn a_piece_s_name_is_what_its_words_begin_with() {
    // Live run 7's plan wrote each piece's region this way.
    for (text, name) in [
        ("piece 1 grass-top: full 16x16 ground tile", "grass-top"),
        ("piece 6 fly marker: a tiny black fly", "fly-marker"),
        ("Piece 3 (Wooden Platform): planks", "wooden-platform"),
        ("\n  leaf_decor : a lily pad", "leaf-decor"),
    ] {
        assert_eq!(name_in(text).as_deref(), Some(name), "{text}");
    }
    for text in [
        "a full ground tile with no name",
        "piece 2: dirt",
        "one two three four five: too long",
        "grass, top: not a name",
        "12: digits only",
        "",
    ] {
        assert_eq!(name_in(text), None, "{text}");
    }
    assert_eq!(unnamed("tiles", 7), "tiles-7");
}

#[test]
fn a_piece_s_words_say_whether_it_is_a_fill_or_a_subject() {
    // Live run 9's eight tiles were each drawn as a block or a subject on
    // a margin; the plan now says which each is, after its name.
    for (text, shape) in [
        ("dirt: fill. Packed brown earth", Some(PieceShape::Fill)),
        (
            "exit-sign: Subject - a wooden post",
            Some(PieceShape::Subject),
        ),
        ("\n piece 2 (sky):  FILL, blue", Some(PieceShape::Fill)),
        ("leaf-decor: a sprig of leaves", None),
        ("no colon fill", None),
        ("dirt:", None),
        ("", None),
    ] {
        assert_eq!(shape_in(text), shape, "{text}");
    }
    assert_eq!(PieceShape::Fill.word(), "fill");
    assert_eq!(PieceShape::Subject.word(), "subject");
    // The picture model is told how each is drawn; the brief too.
    let (layout, kind) = (layout(), tiles());
    let job = PiecesJob::plan(planning(&layout, &kind), &|_| false).unwrap();
    let alone = job.alone(&job.pieces[0]);
    for rule in [
        "covers the whole picture edge to edge and tiles seamlessly, with no frame",
        "drawn alone on a plain flat background of one colour it doesn't use",
    ] {
        assert!(alone.contains(rule), "{rule}: {alone}");
    }
    assert!(
        job.brief()
            .contains("Neither has a frame or border drawn around it")
    );
}

#[test]
fn names_fit_a_kind_unless_it_takes_no_field_it_does_not_list() {
    let open = KindDef {
        fields: Some(serde_json::json!({
            "type": "object",
            "properties": {"title": {"type": "string"}}
        })),
        ..KindDef::new(tiles(), "Tileset")
    };
    let closed = KindDef {
        fields: Some(serde_json::json!({
            "type": "object",
            "properties": {"title": {"type": "string"}},
            "additionalProperties": false
        })),
        ..KindDef::new(KindId::new("closed").unwrap(), "Closed")
    };
    let (catalog, problems) = crate::kind::KindCatalog::with_project(vec![open, closed]);
    assert!(problems.is_empty(), "{problems:?}");
    let fields = serde_json::Map::new();
    let names = ["grass".to_owned()];
    assert!(names_fit(&catalog, "tileset", &fields, &names));
    assert!(!names_fit(&catalog, "closed", &fields, &names));
}

#[test]
fn a_sheet_is_cut_into_cells_left_to_right_and_top_to_bottom() {
    let sheet = Sheet::new((128, 128), (16, 16)).unwrap();
    assert_eq!((sheet.columns(), sheet.cells()), (8, 64));
    assert_eq!(sheet.cell(1), (0, 0));
    assert_eq!(sheet.cell(8), (112, 0));
    assert_eq!(sheet.cell(9), (0, 16));
    assert_eq!(sheet.cell(12), (48, 16));
    // A picture of one cell, or with empty cells, is no sheet.
    assert_eq!(Sheet::new((16, 16), (16, 16)), None);
    assert_eq!(Sheet::new((128, 128), (0, 16)), None);
    assert_eq!(Sheet::new((128, 128), (16, 0)), None);
}

#[test]
fn a_tile_size_is_a_number_or_width_by_height() {
    use serde_json::json;
    assert_eq!(tile_of(&json!(16)), Some((16, 16)));
    assert_eq!(tile_of(&json!("16x24")), Some((16, 24)));
    assert_eq!(tile_of(&json!(" 8 X 8 ")), Some((8, 8)));
    for none in [
        json!(0),
        json!(-4),
        json!(1.5),
        json!("16"),
        json!("0x8"),
        json!("ax8"),
        json!("8xa"),
        json!(true),
    ] {
        assert_eq!(tile_of(&none), None, "{none}");
    }
}

#[test]
fn a_sheet_s_named_tiles_are_drawn_a_piece_each_and_packed_in_order() {
    // Live run 12's tile set kept one 128x128 sheet and named twelve tiles;
    // its brief asked a picture model for the sheet itself.
    let kind = tiles();
    let names: Vec<String> = ["grass-top", " dirt ", ""].map(str::to_owned).to_vec();
    let sheet = Sheet::new((128, 128), (16, 16)).unwrap();
    let job = PiecesJob::packed((&kind, "tiles"), "art/pond-tiles.png", &names, sheet).unwrap();
    assert_eq!((job.count, job.sheet), (3, Some(sheet)));
    assert_eq!(job.files, ["art/pond-tiles.png"]);
    assert_eq!(paths(&job), ["art/pond-tiles.png"; 3]);
    let named: Vec<Option<&str>> = job.pieces.iter().map(|p| p.name.as_deref()).collect();
    assert_eq!(named, [Some("grass-top"), Some("dirt"), None]);
    let brief = job.brief();
    assert!(
        brief.contains(
            "PolyWright packs them into the part's one 128x128 sheet, in this order, left to \
             right and top to bottom, one 16x16 cell a piece."
        ),
        "{brief}"
    );
    assert!(brief.contains("save it as .pw-pieces/2.png"), "{brief}");
    // It round-trips; a job from before has no sheet.
    let text = serde_json::to_string(&job).unwrap();
    assert_eq!(serde_json::from_str::<PiecesJob>(&text).unwrap(), job);
    let plain = PiecesJob::plan(planning(&layout(), &kind), &|_| false).unwrap();
    assert_eq!(plain.sheet, None);
    assert!(!plain.brief().contains("packs them"));
}

#[test]
fn a_sheet_takes_no_more_tiles_than_it_has_cells_and_at_least_one() {
    let kind = tiles();
    let small = Sheet::new((32, 16), (16, 16)).unwrap();
    let three: Vec<String> = ["a", "b", "c"].map(str::to_owned).to_vec();
    let refused = PiecesJob::packed((&kind, "tiles"), "t.png", &three, small).unwrap_err();
    assert_eq!(
        refused,
        "the tiles sheet of 32x16 pixels holds 2 tiles of 16x16, not the 3 its item names"
    );
    let none = PiecesJob::packed((&kind, "tiles"), "t.png", &[], small).unwrap_err();
    assert!(none.contains("1 to 24 of a sheet's tiles"), "{none}");
    let big = Sheet::new((1024, 1024), (16, 16)).unwrap();
    let many: Vec<String> = (0..=MAX_PIECES).map(|n| format!("t{n}")).collect();
    assert!(PiecesJob::packed((&kind, "tiles"), "t.png", &many, big).is_err());
}

#[test]
fn a_sheet_of_no_declared_size_is_laid_out_as_one_row_of_its_tiles() {
    // Live run 14: the tile set kind declared no sheet size, eight tiles
    // were named at 16 pixels, and the sheet landed as the model drew it.
    let sheet = Sheet::laid_out((16, 16), 8).unwrap();
    assert_eq!((sheet.size, sheet.tile), ((128, 16), (16, 16)));
    assert_eq!((sheet.columns(), sheet.cells()), (8, 8));
    assert_eq!(sheet.cell(8), (112, 0));
    // One tile is a sheet of one cell; a row too wide goes on below.
    assert_eq!(Sheet::laid_out((16, 24), 1).unwrap().size, (16, 24));
    let wide = Sheet::laid_out((1024, 16), 5).unwrap();
    assert_eq!((wide.size, wide.cell(5)), ((4096, 32), (0, 16)));
    for none in [
        Sheet::laid_out((16, 16), 0),
        Sheet::laid_out((0, 16), 3),
        Sheet::laid_out((16, 0), 3),
        Sheet::laid_out((4097, 16), 1),
        Sheet::laid_out((4096, 4096), 2),
        Sheet::laid_out((1, u32::MAX), 2),
        Sheet::laid_out((4096, u32::MAX), 2),
    ] {
        assert_eq!(none, None);
    }
}

#[test]
fn a_picture_fits_a_sheet_only_at_its_size_or_a_whole_multiple() {
    let sheet = Sheet::laid_out((16, 16), 8).unwrap();
    assert_eq!(sheet.fit((128, 16)), Ok(1));
    assert_eq!(sheet.fit((1024, 128)), Ok(8));
    // Live run 14's strip, as drawn and as trimmed.
    for size in [(4752, 528), (4646, 468), (128, 32), (0, 0), (64, 8)] {
        let refused = sheet.fit(size).unwrap_err();
        assert!(refused.contains(&format!("it is {}x{} pixels", size.0, size.1)));
        assert!(
            refused.ends_with("a sheet of 8 tiles of 16x16 is 128x16"),
            "{refused}"
        );
    }
    let empty = Sheet {
        size: (0, 16),
        tile: (16, 16),
    };
    assert!(empty.fit((0, 16)).is_err());
}

#[test]
fn a_sheet_s_index_places_each_named_tile_in_its_cell() {
    let names: Vec<String> = ["grass-top", "dirt", ""].map(str::to_owned).to_vec();
    let sheet = Sheet::new((32, 32), (16, 16)).unwrap();
    assert_eq!(
        sheet.index(&names),
        serde_json::json!({
            "tile_size": "16x16", "columns": 2, "rows": 2,
            "tiles": [{"name": "grass-top", "x": 0, "y": 0}, {"name": "dirt", "x": 16, "y": 0},
                      {"name": "", "x": 0, "y": 16}],
        })
    );
    // More names than cells places only the cells it has.
    let one = Sheet::laid_out((16, 16), 1).unwrap();
    assert_eq!(one.index(&names)["tiles"].as_array().unwrap().len(), 1);
}

#[test]
fn an_item_s_sheet_comes_from_its_tile_size_and_names_never_its_kind_alone() {
    use serde_json::json;
    let fields = |value: serde_json::Value| value.as_object().unwrap().clone();
    let named = fields(json!({"tile_size": 16, "tile_names": [" grass ", 3, "dirt"]}));
    assert_eq!(names_of(&named), ["grass", "", "dirt"]);
    assert_eq!(names_of(&fields(json!({}))), Vec::<String>::new());
    let laid = sheet_of(&named, None).unwrap();
    assert_eq!(laid.size, (48, 16));
    // A declared size is kept, whatever it holds.
    assert_eq!(sheet_of(&named, Some((64, 64))).unwrap().size, (64, 64));
    let unnamed = fields(json!({"tile_size": "16x8"}));
    assert_eq!(sheet_of(&unnamed, None), None);
    assert_eq!(sheet_of(&unnamed, Some((32, 8))).unwrap().tile, (16, 8));
    assert_eq!(sheet_of(&fields(json!({"tile_names": ["a"]})), None), None);
    // Landing holds a picture to it.
    assert_eq!(sheet_fit(&named, None, (96, 32)), Some(Ok(2)));
    let refused = sheet_fit(&named, None, (4646, 468)).unwrap().unwrap_err();
    assert!(
        refused.contains("a sheet of 3 tiles of 16x16 is 48x16"),
        "{refused}"
    );
    // A set that names no tiles takes any whole number of them.
    assert_eq!(sheet_fit(&unnamed, None, (64, 16)), Some(Ok(1)));
    for size in [(4646, 468), (0, 8), (16, 0)] {
        let refused = sheet_fit(&unnamed, None, size).unwrap().unwrap_err();
        assert!(
            refused.contains("no whole number of tiles of 16x8"),
            "{refused}"
        );
    }
    // An item with no tile size keeps no sheet, nor does a part declared
    // one tile's size: its picture is cut to fit as any is.
    assert_eq!(sheet_fit(&fields(json!({})), None, (5, 5)), None);
    assert_eq!(sheet_of(&named, Some((16, 16))), None);
    assert_eq!(sheet_fit(&named, Some((16, 16)), (1600, 1600)), None);
    // A declared sheet holds a model's picture to its size.
    let declared = sheet_fit(&named, Some((128, 128)), (1600, 1600)).unwrap();
    assert!(declared.unwrap_err().contains("is 128x128"));
}
