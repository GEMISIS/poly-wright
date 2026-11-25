//! Tests for what a model is told: each text printed for two sample
//! projects and held to a snapshot, and the cases a sample has none of.
//!
//! A snapshot that differs fails with both texts. When the change is
//! meant, `UPDATE_SNAPSHOTS=1 cargo test -p panel-spec context` rewrites
//! the files under `snapshots/`, and the diff goes to review.

use std::path::Path;

use serde_json::{Value, json};

use super::*;
use crate::arrange::{ArrangeAgent, BUILDER_GROUPS, choices_text, compile, components_text};
use crate::piece::PieceSource;
use crate::yaml::from_yaml;

/// Hold `text` to the snapshot `name`, or write it when asked to.
fn snapshot(name: &str, text: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/arrange/context/snapshots")
        .join(name);
    let text = format!("{text}\n");
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        kept, text,
        "{name} differs: rerun with UPDATE_SNAPSHOTS=1 when the change is meant"
    );
}

/// A field piece holding `data`, described as `about`.
fn field(name: &str, data: DataType, about: &str) -> Piece {
    Piece::new(name, data, PieceSource::Field).described(about)
}

/// One of `values`.
fn choice(name: &str, values: &[&str]) -> Piece {
    let values = values.iter().map(|value| (*value).to_owned()).collect();
    field(name, DataType::Choice { values }, "")
}

/// A link the kind keeps, to `kind`.
fn link(name: &str, kind: Option<&str>, many: bool) -> Piece {
    let data = DataType::Link {
        kind: kind.map(str::to_owned),
        many,
    };
    Piece::new(name, data, PieceSource::Link)
}

/// A file slot taking `accepts`, held to `contract` when it names one.
fn file(name: &str, accepts: &str, contract: Option<&str>, many: bool) -> Piece {
    let data = DataType::File {
        accepts: vec![accepts.to_owned()],
        many,
        contract: contract.map(str::to_owned),
        spec: serde_json::Map::new(),
    };
    Piece::new(name, data, PieceSource::Part)
}

/// `piece` shown by `component` with `options`.
fn shown(mut piece: Piece, component: &str, options: Value) -> Piece {
    piece.shown = Some(Shown {
        component: component.to_owned(),
        options: options.as_object().cloned().unwrap_or_default(),
    });
    piece
}

/// A kind.
fn kind(id: &str, about: &str, items: Option<usize>, pieces: Vec<Piece>) -> ArrangeKind {
    ArrangeKind {
        id: id.to_owned(),
        name: String::new(),
        description: about.to_owned(),
        items,
        pieces,
    }
}

/// An agent that makes `makes` from `reads`.
fn agent(id: &str, makes: &[(&str, &str)], reads: &[(&str, Option<&str>)]) -> ArrangeAgent {
    ArrangeAgent {
        id: id.to_owned(),
        name: String::new(),
        makes: makes
            .iter()
            .map(|(kind, piece)| ((*kind).to_owned(), (*piece).to_owned()))
            .collect(),
        reads: reads
            .iter()
            .map(|(kind, piece)| ((*kind).to_owned(), piece.map(str::to_owned)))
            .collect(),
    }
}

/// A film's project: beats, each boarded by frames, and the agents that
/// write and draw them.
fn movie() -> ArrangeModel {
    let long = |name: &str, about: &str| field(name, DataType::LongText, about);
    let order = || field("order", DataType::Number { whole: true }, "");
    ArrangeModel {
        kinds: vec![
            kind(
                "beat",
                "One story beat of the movie.",
                Some(3),
                vec![
                    field("name", DataType::ShortText, ""),
                    choice("act", &["setup", "confrontation", "resolution"]),
                    choice("status", &["idea", "outlined", "drafted", "final"]),
                    long("summary", "One or two sentences on what happens"),
                    shown(
                        long("screenplay", "The beat's scene in script format."),
                        "text.doc",
                        json!({"format": "screenplay"}),
                    ),
                    order(),
                ],
            ),
            kind(
                "frame",
                "One storyboard frame of a beat",
                Some(12),
                vec![
                    link("beat", Some("beat"), false),
                    long("shot", "Camera and action notes."),
                    file("image", "image/*", None, false).described("The drawn frame."),
                    order(),
                ],
            ),
        ],
        agents: vec![
            agent(
                "frame-artist",
                &[("frame", "image")],
                &[("frame", Some("shot")), ("beat", None)],
            ),
            agent("screenwriter", &[("beat", "screenplay")], &[]),
            agent("continuity", &[], &[("beat", None), ("frame", None)]),
            agent("helper", &[], &[]),
        ],
        commands: vec!["export".to_owned()],
    }
}

/// The panels the film keeps.
const MOVIE_PANELS: [&str; 3] = [
    "
id: storyboard
title: Storyboard
description: Pick a beat, write it, board its shots
layout: columns
areas:
  - list: beat
    as: table
    show: [name, act, status]
  - item: beat
    show: [summary, screenplay]
  - layout: rows
    areas:
      - list: frame
        of: beat
        as: gallery
      - item: frame
        show: [image, shot]
      - history
",
    "
id: preview
title: Preview
layout: tabs
areas:
  - live
  - web: web/cut.html
  - live
",
    "
id: tools
title: Tools
areas:
  - action: export
",
];

/// A research project: sources that cite each other, findings, datasets,
/// and a kind nothing is known of. Nobody counted its items, and it has
/// no agents, commands or panels.
fn research() -> ArrangeModel {
    let tags = DataType::Tags {
        values: vec!["method".to_owned(), "result".to_owned()],
    };
    ArrangeModel {
        kinds: vec![
            kind(
                "source",
                "Something read: a paper, a page, a book.",
                Some(1),
                vec![
                    field("title", DataType::ShortText, ""),
                    field("address", DataType::ShortText, "Where it is found"),
                    file("paper", "application/pdf", None, false),
                    field("tags", tags, ""),
                    link("cites", Some("source"), true),
                    link("about", None, false),
                    field("read", DataType::Toggle, ""),
                    field("quotes", DataType::TextList, ""),
                ],
            ),
            kind(
                "finding",
                "",
                None,
                vec![
                    field("claim", DataType::ShortText, "What was found, in a line."),
                    shown(
                        field("argument", DataType::LongText, "Why it holds"),
                        "text.doc",
                        json!({}),
                    ),
                    shown(
                        field("flow", DataType::LongText, ""),
                        "text.diagram",
                        json!({}),
                    ),
                    field("weight", DataType::Number { whole: false }, ""),
                    field("evidence", DataType::Rows, ""),
                    field("extra", DataType::Data, ""),
                ],
            ),
            kind(
                "dataset",
                "Numbers a finding rests on.",
                Some(0),
                vec![
                    file("tables", "text/csv", Some("values@1"), true),
                    file("plot", "image/png", Some("sprite_animation@1"), false),
                ],
            ),
            kind("topic", "", None, Vec::new()),
        ],
        agents: Vec::new(),
        commands: Vec::new(),
    }
}

/// The arrangement `source` reads as.
fn arrangement(source: &str) -> Arrangement {
    from_yaml(source).unwrap()
}

#[test]
fn the_texts_every_project_shares_are_as_their_snapshots_say() {
    snapshot("format.txt", &format_text());
    snapshot("components.txt", &components_text(&BUILDER_GROUPS));
    // What the Project Agent is told of a piece's components, in its
    // `set_kind` tool.
    snapshot("choices.txt", &choices_text());
}

#[test]
fn the_examples_of_the_format_compile() {
    let model = ArrangeModel {
        kinds: vec![
            kind(
                "note",
                "",
                None,
                vec![
                    field("title", DataType::ShortText, ""),
                    choice("status", &["open", "done"]),
                    field("body", DataType::LongText, ""),
                    link("folder", Some("folder"), false),
                ],
            ),
            kind(
                "folder",
                "",
                None,
                vec![field("name", DataType::ShortText, "")],
            ),
        ],
        ..ArrangeModel::default()
    };
    let text = format_text();
    for example in [EXAMPLE_BESIDE, EXAMPLE_OF] {
        assert!(text.contains(example.trim_end()), "{example}");
        assert_eq!(compile(&arrangement(example), &model).err(), None);
    }
    // Its words are the ones compiling takes.
    assert!(text.contains("layout: columns | rows | tabs."));
    assert!(text.contains("as: table | gallery | tree | timeline | graph | board | chart."));
    assert!(text.contains("kind: line | bar | scatter."));
    assert!(text.contains("as: form | card. Left out: form."));
    assert!(text.contains("\n  live | web | history\n"));
    assert!(text.contains("at most 2 levels down"));
    assert!(!text.ends_with('\n'));
}

#[test]
fn a_film_s_project_reads_as_its_snapshots_say() {
    let model = movie();
    snapshot("movie_kinds.txt", &kinds_text(&model));
    snapshot("movie_agents.txt", &agents_text(&model));
    let kept: Vec<Arrangement> = MOVIE_PANELS.iter().map(|yaml| arrangement(yaml)).collect();
    snapshot("movie_panels.txt", &panels_text(&kept));
    snapshot("movie_current.txt", &current_text(&kept[0]));
    // A try that named what the project lacks, as it is sent back.
    let wrong = arrangement(
        "{id: Story Board, title: Board, layout: grid, areas: [{list: beat, as: wall}, \
         {item: frame, show: [picture]}, {action: painter}]}",
    );
    let problems = compile(&wrong, &model).unwrap_err();
    assert_eq!(problems.len(), 5);
    snapshot("movie_problems.txt", &problems_text(&problems));
    assert_eq!(problems_text(&[]), "");
}

#[test]
fn a_research_project_reads_as_its_snapshots_say() {
    let model = research();
    snapshot("research_kinds.txt", &kinds_text(&model));
    assert_eq!(agents_text(&model), "(no agents or commands)");
    assert_eq!(panels_text(&[]), "(no panels yet)");
    assert_eq!(kinds_text(&ArrangeModel::default()), "(no kinds yet)");
}

#[test]
fn the_questions_a_decision_model_is_asked_are_as_their_snapshots_say() {
    let movie = movie();
    let beat = movie.kind("beat").unwrap();
    let question = Question {
        project: "movie-demo",
        about: "A little sci-fi movie about AI.",
        kind: beat,
        piece: beat.piece("screenplay").unwrap(),
        samples: &[],
    };
    snapshot("decision_beat_screenplay.txt", &decision_text(&question));
    let frame = movie.kind("frame").unwrap();
    let question = Question {
        kind: frame,
        piece: frame.piece("image").unwrap(),
        ..question
    };
    snapshot("decision_frame_image.txt", &decision_text(&question));
    // A project nobody described, a kind nobody described, and values to
    // go by, one of them of several lines.
    let research = research();
    let finding = research.kind("finding").unwrap();
    let samples = [
        "The effect holds in both cohorts.\nIt is weaker in the second.\n".to_owned(),
        "No difference was found".to_owned(),
    ];
    let question = Question {
        project: "reading-notes",
        about: " ",
        kind: finding,
        piece: finding.piece("argument").unwrap(),
        samples: &samples,
    };
    snapshot("decision_finding_argument.txt", &decision_text(&question));
    // A kind with one piece has no siblings to name.
    let lone = kind(
        "memo",
        "",
        None,
        vec![field("text", DataType::LongText, "")],
    );
    let question = Question {
        kind: &lone,
        piece: &lone.pieces[0],
        ..question
    };
    assert!(decision_text(&question).contains("\nsibling pieces: (none)\n"));
}

#[test]
fn a_piece_is_shown_by_what_it_chose_when_that_can_show_it() {
    let long = || field("body", DataType::LongText, "");
    let by = |piece: &Piece| {
        let shown = shown_by(piece);
        (shown.component, Value::Object(shown.options))
    };
    // None chosen: what its data gets.
    assert_eq!(by(&long()), ("text.area".to_owned(), json!({})));
    let picture = file("cover", "image/png", None, false);
    assert_eq!(by(&picture), ("image".to_owned(), json!({})));
    // One that shows it, kept with its options.
    let code = shown(long(), "text.code", json!({"language": "rust"}));
    assert_eq!(
        by(&code),
        ("text.code".to_owned(), json!({"language": "rust"}))
    );
    // One that can't show it, or an option it doesn't take: the default.
    let wrong = shown(long(), "image", json!({}));
    assert_eq!(by(&wrong), ("text.area".to_owned(), json!({})));
    let wrong = shown(long(), "text.doc", json!({"format": "opera"}));
    assert_eq!(by(&wrong), ("text.area".to_owned(), json!({})));

    // Its line says its options, whatever their values are.
    let model = ArrangeModel {
        kinds: vec![kind(
            "script",
            "",
            Some(1),
            vec![shown(long(), "text.area", json!({"rows": {"min": 3}}))],
        )],
        ..ArrangeModel::default()
    };
    assert_eq!(
        kinds_text(&model),
        "script (1 item)\n  body: long text -> text.area (rows: {\"min\":3})"
    );
}
