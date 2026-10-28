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
            "art/tiles/pond-tiles.png",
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
        ["art/tiles/pond-tiles-2.png", "art/tiles/pond-tiles.png"]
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
