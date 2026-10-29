use super::*;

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

/// Tiles of a sheet's spec, each a fill but a `leaf`, which looks like
/// one.
fn tiles_named(names: &[&str]) -> Vec<TileSpec> {
    names
        .iter()
        .map(|name| TileSpec {
            name: (*name).to_owned(),
            shape: match *name {
                "leaf" => PieceShape::Subject,
                _ => PieceShape::Fill,
            },
            look: match *name {
                "leaf" => "a small leaf".to_owned(),
                _ => String::new(),
            },
        })
        .collect()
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
fn a_piece_is_told_how_a_fill_and_a_subject_are_drawn() {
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
fn a_sheet_is_cut_into_cells_left_to_right_and_top_to_bottom() {
    let sheet = Sheet::new((128, 128), (16, 16)).unwrap();
    assert_eq!((sheet.columns(), sheet.cells()), (8, 64));
    assert_eq!(sheet.cell(1), (0, 0));
    assert_eq!(sheet.cell(8), (112, 0));
    assert_eq!(sheet.cell(9), (0, 16));
    assert_eq!(sheet.cell(12), (48, 16));
    // A sheet of one tile is a sheet; one with empty cells is none.
    assert_eq!(Sheet::new((16, 16), (16, 16)).map(|s| s.cells()), Some(1));
    assert_eq!(Sheet::new((8, 8), (16, 16)), None);
    assert_eq!(Sheet::new((128, 128), (0, 16)), None);
    assert_eq!(Sheet::new((128, 128), (16, 0)), None);
}

#[test]
fn a_sheet_s_named_tiles_are_drawn_a_piece_each_and_packed_in_order() {
    // Live run 12's tile set kept one 128x128 sheet and named twelve tiles;
    // its brief asked a picture model for the sheet itself.
    let kind = tiles();
    let names = tiles_named(&["grass-top", "dirt", "leaf"]);
    let sheet = Sheet::new((128, 128), (16, 16)).unwrap();
    let job = PiecesJob::packed((&kind, "tiles"), "art/pond-tiles.png", &names, sheet).unwrap();
    assert_eq!((job.count, job.sheet), (3, Some(sheet)));
    assert_eq!(job.files, ["art/pond-tiles.png"]);
    assert_eq!(paths(&job), ["art/pond-tiles.png"; 3]);
    let named: Vec<Option<&str>> = job.pieces.iter().map(|p| p.name.as_deref()).collect();
    assert_eq!(named, [Some("grass-top"), Some("dirt"), Some("leaf")]);
    assert_eq!(job.pieces[2].shape, Some(PieceShape::Subject));
    let alone = job.alone(&job.pieces[2]);
    assert!(alone.contains("It is a subject."), "{alone}");
    let brief = job.brief();
    assert!(
        brief.contains("piece 3 (leaf), a subject: a small leaf"),
        "{brief}"
    );
    assert!(
        brief.contains("piece 1 (grass-top), a fill: save it"),
        "{brief}"
    );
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
    let three = tiles_named(&["a", "b", "c"]);
    let refused = PiecesJob::packed((&kind, "tiles"), "t.png", &three, small).unwrap_err();
    assert_eq!(
        refused,
        "the tiles sheet of 32x16 pixels holds 2 tiles of 16x16, not the 3 its spec names"
    );
    let none = PiecesJob::packed((&kind, "tiles"), "t.png", &[], small).unwrap_err();
    assert!(none.contains("1 to 24 of a sheet's tiles"), "{none}");
    let big = Sheet::new((1024, 1024), (16, 16)).unwrap();
    let names: Vec<String> = (0..=MAX_PIECES).map(|n| format!("t{n}")).collect();
    let many = tiles_named(&names.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(PiecesJob::packed((&kind, "tiles"), "t.png", &many, big).is_err());
}
