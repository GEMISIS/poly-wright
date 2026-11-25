use super::*;
use panel_spec::contract::tile_sheet::TileSpec;

fn tiles() -> KindId {
    KindId::new("tileset").unwrap()
}

fn layout() -> Layout {
    Layout::new("art/tiles", "{id}-{slot}.{ext}")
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

/// A sheet's spec of 16 pixel tiles named `names`, `columns` to a row.
fn sheet_of(names: &[&str], columns: u32) -> SheetSpec {
    SheetSpec {
        tile_size: 16,
        columns,
        tiles: tiles_named(names),
        alpha: true,
        pixel_art: false,
    }
}

fn paths(job: &PiecesJob) -> Vec<&str> {
    job.pieces.iter().map(|piece| piece.path.as_str()).collect()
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
    let spec = sheet_of(&["grass-top", "dirt", "leaf"], 1);
    let job = PiecesJob::packed((&kind, "tiles"), "art/pond-tiles.png", &spec);
    let sheet = Sheet::new((16, 48), (16, 16)).unwrap();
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
            "PolyWright packs them into the part's one 16x48 sheet, in this order, left to \
             right and top to bottom, one 16x16 cell a piece."
        ),
        "{brief}"
    );
    assert!(brief.contains("save it as .pw-pieces/2.png"), "{brief}");
    // It round-trips; a job from before has no sheet.
    let text = serde_json::to_string(&job).unwrap();
    assert_eq!(serde_json::from_str::<PiecesJob>(&text).unwrap(), job);
    let layout = layout();
    let part = (&kind, "tiles");
    let plain = PiecesJob::named(part, ("pond", &layout, "png"), &deck_pieces(), None).unwrap();
    assert_eq!(plain.sheet, None);
    assert!(!plain.brief().contains("packs them"));
}

#[test]
fn a_sheet_job_has_a_piece_for_every_tile_of_its_spec_in_its_grid() {
    let spec = sheet_of(&["a", "b", "c"], 2);
    let job = PiecesJob::packed((&tiles(), "tiles"), "t.png", &spec);
    assert_eq!(job.sheet.unwrap().size, (32, 32));
    assert_eq!(job.sheet.unwrap().cell(3), (0, 16));
    assert_eq!(job.count, 3);
}

fn deck_pieces() -> Vec<PieceSpec> {
    ["cover", "back", "spine"]
        .iter()
        .map(|name| PieceSpec {
            name: (*name).to_owned(),
            look: match *name {
                "back" => String::new(),
                _ => format!("the {name} of the deck"),
            },
        })
        .collect()
}

#[test]
fn a_set_of_named_pictures_is_drawn_a_piece_each_at_its_own_file() {
    let (layout, kind) = (layout(), tiles());
    let part = (&kind, "cards");
    let job = PiecesJob::named(part, ("spring", &layout, "png"), &deck_pieces(), None).unwrap();
    assert_eq!(
        paths(&job),
        [
            "art/tiles/spring-cover.png",
            "art/tiles/spring-back.png",
            "art/tiles/spring-spine.png"
        ]
    );
    assert_eq!((job.count, job.sheet), (3, None));
    assert_eq!(job.files.len(), 3);
    let named: Vec<Option<&str>> = job.pieces.iter().map(|p| p.name.as_deref()).collect();
    assert_eq!(named, [Some("cover"), Some("back"), Some("spine")]);
    assert_eq!(job.pieces[2].n, 3);
    assert_eq!(job.piece(2), Some(&job.pieces[1]));
    assert_eq!(job.piece(4), None);
    assert_eq!(PiecesJob::called(&job.pieces[1]), "piece 2 (back)");
    let mut unnamed = job.pieces[1].clone();
    unnamed.name = None;
    assert_eq!(PiecesJob::called(&unnamed), "piece 2");
    // The brief names every piece with its look, each saved alone.
    let mut job = job;
    job.rules = "pixel art".to_owned();
    let brief = job.brief();
    assert!(
        brief.contains("one a piece, each kept as pixel art."),
        "{brief}"
    );
    assert!(brief.contains("3 separate pictures"), "{brief}");
    assert!(
        brief.contains("- piece 1 (cover): the cover of the deck: save it as .pw-pieces/1.png"),
        "{brief}"
    );
    assert!(
        brief.contains("- piece 2 (back): save it as .pw-pieces/2.png"),
        "{brief}"
    );
    assert!(
        brief.contains("- piece 3 (spine): the spine of the deck: save it"),
        "{brief}"
    );
}

#[test]
fn only_the_pieces_whose_file_is_gone_are_drawn_again_when_asked() {
    let (layout, kind) = (layout(), tiles());
    let part = (&kind, "cards");
    let there = |path: &str| path == "art/tiles/spring-back.png";
    let specs = deck_pieces();
    let job = PiecesJob::named(part, ("spring", &layout, "png"), &specs, Some(&there)).unwrap();
    let drawn: Vec<u32> = job.pieces.iter().map(|piece| piece.n).collect();
    assert_eq!(drawn, [1, 3]);
    assert_eq!((job.count, job.files.len()), (3, 3));
    assert!(job.brief().contains("Draw only these 2 of them"));
    let all = PiecesJob::named(part, ("spring", &layout, "png"), &specs, Some(&|_| true));
    assert!(all.unwrap_err().contains("every one of the 3 pieces"));
    let broken = Layout::new("../out", "{id}.{ext}");
    assert!(PiecesJob::named(part, ("spring", &broken, "png"), &specs, None).is_err());
}

#[test]
fn each_draw_is_told_to_draw_its_one_piece_alone() {
    let (layout, kind) = (layout(), tiles());
    let part = (&kind, "tiles");
    let job = PiecesJob::named(part, ("pond", &layout, "png"), &deck_pieces(), None).unwrap();
    let named = job.alone(&job.pieces[0]);
    assert!(
        named.starts_with("Draw exactly one picture of the cover piece of the tiles part,"),
        "{named}"
    );
    assert!(named.contains("never a sheet, a grid"), "{named}");
    // A piece nothing names is the one the words below describe.
    let mut unnamed = job.pieces[1].clone();
    unnamed.name = None;
    let said = job.alone(&unnamed);
    assert!(
        said.contains("the one piece of the tiles part described below"),
        "{said}"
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
}

#[test]
fn a_piece_is_told_how_a_fill_and_a_subject_are_drawn() {
    assert_eq!(PieceShape::Fill.word(), "fill");
    assert_eq!(PieceShape::Subject.word(), "subject");
    // The picture model is told how each is drawn; the brief too.
    let (layout, kind) = (layout(), tiles());
    let part = (&kind, "tiles");
    let job = PiecesJob::named(part, ("pond", &layout, "png"), &deck_pieces(), None).unwrap();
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
fn a_piece_its_spec_gives_a_look_is_described_and_a_blank_look_is_none() {
    // The live run of 2026-11-10: a draw's plan wrote again the 24 tiles
    // a spec-first plan had just described.
    let (layout, kind) = (layout(), tiles());
    let part = (&kind, "tiles");
    let job = PiecesJob::named(part, ("pond", &layout, "png"), &deck_pieces(), None).unwrap();
    let mut piece = job.pieces[0].clone();
    piece.look = "  a red cover  ".to_owned();
    assert_eq!(piece.given_look(), Some("a red cover"));
    assert!(piece.described());
    // A look of spaces is no look, in the brief too.
    piece.look = "   ".to_owned();
    assert_eq!(piece.given_look(), None);
    assert!(!piece.described());
    let mut blank = job.clone();
    blank.pieces = vec![piece.clone()];
    let brief = blank.brief();
    assert!(brief.contains("- piece 1 (cover): save it as"), "{brief}");
    // A piece with no shape is told to draw what its words describe.
    let alone = job.alone(&piece);
    assert!(
        alone.contains("Draw it as a fill or a subject, whichever its words below describe."),
        "{alone}"
    );
}

#[test]
fn a_subject_s_background_is_the_color_chosen_for_the_set() {
    let (layout, kind) = (layout(), tiles());
    let part = (&kind, "tiles");
    let mut job = PiecesJob::named(part, ("pond", &layout, "png"), &deck_pieces(), None).unwrap();
    job.backdrop = "green (#00FF00)".to_owned();
    let alone = job.alone(&job.pieces[0]);
    assert!(
        alone.contains(
            "drawn alone on a plain flat green (#00FF00) background, a colour no part of it uses"
        ),
        "{alone}"
    );
}

#[test]
fn a_sheet_job_draws_only_the_tiles_it_is_narrowed_to() {
    let kind = tiles();
    let spec = sheet_of(&["grass", "dirt", "water"], 2);
    let mut job = PiecesJob::packed((&kind, "tiles"), "art/pond.png", &spec);
    // Tiles the set doesn't have narrow nothing.
    job.only(&[7]);
    assert_eq!(job.pieces.len(), 3);
    job.only(&[3, 1, 9]);
    let drawn: Vec<u32> = job.pieces.iter().map(|piece| piece.n).collect();
    assert_eq!(drawn, [1, 3]);
    assert_eq!(job.count, 3);
    assert!(job.brief().contains("Draw only these 2 of them"));
}

#[test]
fn a_small_cell_is_drawn_as_pixel_art_and_a_later_piece_is_shown_the_earlier_ones() {
    let kind = tiles();
    let spec = sheet_of(&["grass", "dirt"], 2);
    let job = PiecesJob::packed((&kind, "tiles"), "art/pond.png", &spec);
    assert_eq!(job.small_cell(), Some((16, 16)));
    let first = job.alone(&job.pieces[0]);
    assert!(
        first.contains(
            "It is kept at 16x16 pixels: draw it as pixel art on a grid that coarse, each pixel \
             a clear square block of one colour, with hard edges and no gradients, soft shading \
             or fine texture."
        ),
        "{first}"
    );
    assert!(!first.contains("pieces already drawn"), "{first}");
    let second = job.alone(&job.pieces[1]);
    assert!(
        second.contains(
            "Any pictures you are shown of pieces already drawn are there for the set's look \
             alone"
        ),
        "{second}"
    );
    // A large cell is drawn as its spec says, and a set of files has none.
    let mut large = spec.clone();
    large.tile_size = 128;
    let job = PiecesJob::packed((&kind, "tiles"), "art/pond.png", &large);
    assert_eq!(job.small_cell(), None);
    assert!(!job.alone(&job.pieces[0]).contains("pixel art on a grid"));
    let layout = layout();
    let named = PiecesJob::named(
        (&kind, "tiles"),
        ("pond", &layout, "png"),
        &deck_pieces(),
        None,
    );
    assert_eq!(named.unwrap().small_cell(), None);
}
