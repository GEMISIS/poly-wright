//! Tests for arrangements: the format, what each area compiles to, every
//! problem, and the automatic arrangement.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::shown::{self, Draw};
use super::*;
use crate::catalog::Catalog;
use crate::model::{AgentKinds, KindInfo, MemoryModel};
use crate::piece::{DataType, PieceSource, Shown};
use crate::shape::Shape;
use crate::spec::{ComponentInstance, Direction, Layout, PanelSpec};
use crate::validate::{ValidateOptions, validate, validate_with};
use crate::yaml::{from_yaml, parse_panel, to_canonical_yaml, to_yaml};

/// A field piece holding `data`.
fn field(name: &str, data: DataType) -> Piece {
    Piece::new(name, data, PieceSource::Field)
}

/// A line of text.
fn text(name: &str) -> Piece {
    field(name, DataType::ShortText)
}

/// One of `values`.
fn choice(name: &str, values: &[&str]) -> Piece {
    let values = values.iter().map(|value| (*value).to_owned()).collect();
    field(name, DataType::Choice { values })
}

/// A link the kind keeps, to `kind`.
fn link(name: &str, kind: &str, many: bool) -> Piece {
    let data = DataType::Link {
        kind: Some(kind.to_owned()),
        many,
    };
    Piece::new(name, data, PieceSource::Link)
}

/// A file slot taking `accepts`, held to `contract` when it names one.
fn file(name: &str, accepts: &[&str], contract: &str) -> Piece {
    let data = DataType::File {
        accepts: accepts.iter().map(|mime| (*mime).to_owned()).collect(),
        many: false,
        contract: (!contract.is_empty()).then(|| contract.to_owned()),
        spec: serde_json::Map::new(),
    };
    Piece::new(name, data, PieceSource::Part)
}

/// `piece` shown by `component` with `options`.
fn shown_by(mut piece: Piece, component: &str, options: Value) -> Piece {
    piece.shown = Some(Shown {
        component: component.to_owned(),
        options: options.as_object().cloned().unwrap_or_default(),
    });
    piece
}

/// A kind.
fn kind(id: &str, name: &str, pieces: Vec<Piece>) -> ArrangeKind {
    ArrangeKind {
        id: id.to_owned(),
        name: name.to_owned(),
        pieces,
        ..ArrangeKind::default()
    }
}

/// An agent that makes `makes`, each a kind and a piece.
fn agent(id: &str, name: &str, makes: &[(&str, &str)]) -> ArrangeAgent {
    ArrangeAgent {
        id: id.to_owned(),
        name: name.to_owned(),
        makes: makes
            .iter()
            .map(|(kind, piece)| ((*kind).to_owned(), (*piece).to_owned()))
            .collect(),
        ..ArrangeAgent::default()
    }
}

/// The shape a store gives a field holding `data`.
fn shape(data: &DataType) -> Shape {
    match data {
        DataType::ShortText => Shape::Text,
        DataType::LongText => Shape::Document,
        DataType::Number { .. } => Shape::Number,
        DataType::Toggle => Shape::Bool,
        DataType::Choice { values } => Shape::Enum(values.clone()),
        DataType::Tags { values } => Shape::collection(Shape::Enum(values.clone())),
        DataType::TextList => Shape::collection(Shape::Text),
        DataType::Link { kind, many: false } => Shape::ItemRef(kind.clone()),
        DataType::Link { kind, many: true } => Shape::collection(Shape::ItemRef(kind.clone())),
        DataType::Rows => Shape::collection(Shape::any_record()),
        _ => Shape::Any,
    }
}

/// What a store would tell validation of `model`: each kind's fields as a
/// record, its file slots by the first type each takes, its links, the
/// agents and the commands' items.
fn info(model: &ArrangeModel) -> MemoryModel {
    let mut info = MemoryModel::new().with_kind("command", KindInfo::new(Shape::any_record()));
    info.agents = Some(Vec::new());
    for kind in &model.kinds {
        let mut fields = BTreeMap::new();
        let mut known = KindInfo::new(Shape::any_record());
        for piece in &kind.pieces {
            match (&piece.data, piece.source) {
                (DataType::File { accepts, .. }, _) => {
                    known = known.part(&piece.name, shown::first_type(accepts));
                }
                (DataType::Link { kind, .. }, PieceSource::Link) => {
                    known = known.link(&piece.name, kind.as_deref());
                }
                (data, _) => {
                    fields.insert(piece.name.clone(), shape(data));
                }
            }
        }
        known.record = Shape::Record(fields);
        info = info.with_kind(&kind.id, known);
    }
    for agent in &model.agents {
        let produces = agent.makes.iter().map(|(kind, _)| kind.clone()).collect();
        let kinds = AgentKinds {
            consumes: Vec::new(),
            produces,
        };
        info = info.with_agent_kinds(&agent.id, kinds);
    }
    for command in &model.commands {
        info = info.with_item(&format!("command/{command}"));
    }
    info
}

/// `arrangement` compiled over `model`: a spec that validates with no
/// error, also as a panel being written, and that round-trips as YAML.
fn compiled(arrangement: &Arrangement, model: &ArrangeModel) -> PanelSpec {
    let spec = compile(arrangement, model).unwrap();
    let (catalog, info) = (Catalog::builtin(), info(model));
    let yaml = to_canonical_yaml(&spec);
    let errors = validate(&spec, &catalog, &info);
    assert!(errors.is_empty(), "{errors:?}\n{yaml}");
    let strict = ValidateOptions {
        writing: true,
        ..ValidateOptions::default()
    };
    let errors = validate_with(&spec, &catalog, &info, &strict);
    assert!(errors.is_empty(), "{errors:?}\n{yaml}");
    assert_eq!(parse_panel(&yaml).unwrap(), spec);
    spec
}

/// What is wrong with `arrangement` over `model`, each problem as it is
/// told.
fn problems(arrangement: &Arrangement, model: &ArrangeModel) -> Vec<String> {
    let problems = compile(arrangement, model).unwrap_err();
    problems.iter().map(ToString::to_string).collect()
}

/// An arrangement from its YAML.
fn arrangement(yaml: &str) -> Arrangement {
    from_yaml(yaml).unwrap()
}

/// The ids of the packs `component` carries.
fn packs(component: &ComponentInstance) -> Vec<&str> {
    component
        .controllers
        .iter()
        .map(|pack| pack.id.as_str())
        .collect()
}

/// The component in `slot` of `spec`.
fn part<'a>(spec: &'a PanelSpec, slot: &str) -> &'a ComponentInstance {
    spec.component_in(slot).unwrap()
}

/// The titles of the tabs `spec` is laid out in.
fn tab_titles(spec: &PanelSpec) -> Vec<String> {
    let layout = spec.layout.to_value();
    let tabs = layout["tabs"].as_array().unwrap();
    tabs.iter()
        .map(|tab| tab["title"].as_str().unwrap().to_owned())
        .collect()
}

/// A storyboard's kinds: beats, each with the frames that board it.
fn storyboard() -> ArrangeModel {
    let screenplay = shown_by(
        field("screenplay", DataType::LongText),
        "text.doc",
        json!({"format": "screenplay", "language": "fountain"}),
    );
    ArrangeModel {
        kinds: vec![
            kind(
                "beat",
                "Beat",
                vec![
                    text("name"),
                    choice("act", &["one", "two", "three"]),
                    choice("status", &["draft", "final"]),
                    field("summary", DataType::LongText),
                    screenplay,
                    link("frames", "frame", true),
                ],
            ),
            kind(
                "frame",
                "Frame",
                vec![
                    link("beat", "beat", false),
                    text("shot"),
                    file("image", &["image/*"], ""),
                    field("order", DataType::Number { whole: true }),
                ],
            ),
        ],
        agents: vec![
            agent("frame-artist", "", &[("frame", "image")]),
            agent("screenwriter", "Screenwriter", &[("beat", "screenplay")]),
        ],
        commands: vec!["export".to_owned()],
    }
}

/// The storyboard example.
const STORYBOARD: &str = "
id: storyboard
title: Storyboard
description: Pick a beat, write it, board its shots.
layout: columns
areas:
  - list: beat
    as: table
    show: [name, act, status]
  - item: beat
    show: [summary, screenplay]
    as: form
  - list: frame
    of: beat
    as: gallery
  - item: frame
    show: [image, shot]
  - action: frame-artist
  - layout: rows
    title: Notes
    areas: [history, live]
";

/// What the storyboard example compiles to.
const STORYBOARD_SPEC: &str = r#"panel_id: storyboard
title: Storyboard
description: Pick a beat, write it, board its shots.
arranged: 4
layout:
  split:
    a:
      split:
        a:
          split:
            a:
              split:
                a: beat_list
                b:
                  split:
                    a: beat_form
                    b: beat_screenplay
                    direction: vertical
                    ratio: 0.33
                direction: horizontal
                ratio: 0.28
            b: frame_list
            direction: horizontal
            ratio: 0.78
        b:
          split:
            a: frame_image
            b: frame_form
            direction: vertical
            ratio: 0.67
        direction: horizontal
        ratio: 0.64
    b:
      split:
        a: history
        b: live
        direction: vertical
        ratio: 0.5
    direction: horizontal
    ratio: 0.74
selections:
  beat:
    kind: beat
    default: first
  frame:
    kind: frame
    default: first
header:
  - controllers:
      - pack: ctl.invoke
        agent: frame-artist
        item: $frame
        label: Generate picture
        prompt: "Work on {{item.id}}."
        status: true
        tip: Frame artist
components:
  - slot: beat_list
    component: view.table
    bind:
      items:
        - beat
    props:
      columns:
        - name
        - act
        - status
    controllers:
      - pack: ctl.select
        into: beat
      - pack: ctl.create
        kind: beat
        select: beat
      - pack: ctl.copy
        rows: true
        select: beat
  - slot: beat_form
    component: view.field_grid
    bind:
      item: $beat
    props:
      fields:
        - summary
      section: headed
      section_title: name
      shown:
        summary:
          component: text.area
    controllers:
      - pack: ctl.field_edit
        fields:
          - summary
  - slot: beat_screenplay
    component: view.text_doc
    bind:
      item: $beat
    props:
      field: screenplay
      format: screenplay
      language: fountain
      section: next
    controllers:
      - pack: ctl.text_edit
        field: screenplay
      - pack: ctl.invoke
        agent: screenwriter
        item: $beat
        label: Write screenplay
        prompt: "Make {{item.name}}'s screenplay."
        tip: Screenwriter
  - slot: frame_list
    component: view.gallery
    bind:
      items:
        - frame
        - beat: $beat
    props:
      asset: image
      caption: shot
      cards: items
    controllers:
      - pack: ctl.select
        into: frame
      - pack: ctl.create
        kind: frame
        links:
          beat: $beat
        select: frame
      - pack: ctl.arrange
        field: order
      - pack: ctl.copy
        rows: true
        select: frame
  - slot: frame_image
    component: view.image_canvas
    bind:
      item: $frame
      asset: image
    props:
      section: headed
      section_label: Image
      section_title: shot
    controllers:
      - ctl.navigate
      - pack: ctl.invoke
        agent: frame-artist
        item: $frame
        label: Generate picture
        prompt: "Make {{item.id}}'s image."
        slot: image
  - slot: frame_form
    component: view.field_grid
    bind:
      item: $frame
    props:
      fields:
        - shot
      section: next
      shown:
        shot:
          component: text.line
    controllers:
      - pack: ctl.field_edit
        fields:
          - shot
  - slot: history
    component: view.log
    bind:
      log:
        limit: 50
  - slot: live
    component: view.preview_frame
"#;

/// A game's kinds: an animated sprite, a level with a tile map, and the
/// tile set it is drawn from.
fn game() -> ArrangeModel {
    ArrangeModel {
        kinds: vec![
            kind(
                "sprite",
                "Sprite",
                vec![
                    text("name"),
                    file(
                        "sheet",
                        &["image/*", "application/json"],
                        "sprite_animation@1",
                    ),
                    field("speed", DataType::Number { whole: false }),
                ],
            ),
            kind(
                "level",
                "Level",
                vec![
                    text("title"),
                    file("map", &["application/json"], "tile_map@1"),
                    link("tileset", "tileset", false),
                    field("hard", DataType::Toggle),
                ],
            ),
            kind(
                "tileset",
                "Tile set",
                vec![text("title"), file("sheet", &["image/png"], "tile_sheet@1")],
            ),
        ],
        agents: vec![
            agent("sprite-artist", "Sprite Artist", &[("sprite", "sheet")]),
            agent("level-designer", "", &[("level", "map")]),
        ],
        commands: vec!["play".to_owned()],
    }
}

/// The game, a tab for each kind.
const GAME: &str = "
id: game
title: Game
layout: tabs
areas:
  - layout: columns
    title: Sprites
    areas:
      - list: sprite
      - item: sprite
  - layout: columns
    areas:
      - list: level
      - item: level
  - list: tileset
  - item: tileset
    title: Sheet
  - action: play
  - action: command/play
  - action: level-designer
";

/// A music project's kind: a song with its sound, its words and what
/// plays with it.
fn music() -> ArrangeModel {
    ArrangeModel {
        kinds: vec![kind(
            "song",
            "Song",
            vec![
                text("title"),
                field("lyrics", DataType::LongText),
                file("audio", &["audio/*"], ""),
                file("clip", &["video/mp4"], ""),
                file("stage", &["model/gltf-binary"], ""),
                field(
                    "mood",
                    DataType::Tags {
                        values: vec!["bright".to_owned(), "dark".to_owned()],
                    },
                ),
            ],
        )],
        agents: vec![
            agent("composer", "", &[("song", "audio")]),
            agent("lyricist", "", &[("song", "lyrics")]),
        ],
        commands: Vec::new(),
    }
}

/// The songs over the picked one.
const MUSIC: &str = "
id: songs
title: Songs
layout: rows
areas:
  - list: song
    as: timeline
  - item: song
    as: card
";

/// A research project's kinds: a note holding every sort of value, and a
/// person nothing is known of.
fn research() -> ArrangeModel {
    let reference = |many| DataType::Link {
        kind: Some("person".to_owned()),
        many,
    };
    ArrangeModel {
        kinds: vec![
            kind(
                "note",
                "Note",
                vec![
                    text("title"),
                    text("source"),
                    field(
                        "tags",
                        DataType::Tags {
                            values: vec!["todo".to_owned()],
                        },
                    ),
                    link("related", "note", true),
                    field("topics", DataType::TextList),
                    file("attachment", &["*/*"], ""),
                    field("lead", reference(false)),
                    field("cast", reference(true)),
                    field("table", DataType::Rows),
                    field("extra", DataType::Data),
                    field("done", DataType::Toggle),
                    field("weight", DataType::Number { whole: false }),
                    shown_by(field("flow", DataType::LongText), "text.diagram", json!({})),
                    shown_by(
                        field("body", DataType::LongText),
                        "text.code",
                        json!({"language": "md", "wrap": true}),
                    ),
                ],
            ),
            kind("person", "", Vec::new()),
        ],
        agents: vec![
            agent("archivist", "", &[("note", "attachment")]),
            agent("summarizer", "Summarize", &[("note", "body")]),
        ],
        commands: Vec::new(),
    }
}

/// The notes as a tree and a graph, the picked one between them.
const RESEARCH: &str = "
id: research
title: Research
areas:
  - list: note
    as: tree
    show: [tags, title]
  - item: note
  - list: note
    as: graph
  - web: web/index.html
";

/// Kinds a panel has little to show of: one with no pieces, one whose
/// files no view of their type takes, and two whose ids make the same
/// name.
fn odd() -> ArrangeModel {
    ArrangeModel {
        kinds: vec![
            kind("empty", "", Vec::new()),
            kind(
                "sound_effect",
                "Sound effect",
                vec![
                    file("pack", &["application/zip"], ""),
                    file("notes", &["text/plain"], ""),
                    file("loose", &[], ""),
                ],
            ),
            kind("game.sprite", "Sprite", vec![text("title")]),
            kind("game_sprite", "Sprite", vec![text("title")]),
        ],
        agents: Vec::new(),
        commands: Vec::new(),
    }
}

/// Every example: its arrangement and the model it is for.
fn examples() -> Vec<(Arrangement, ArrangeModel)> {
    vec![
        (arrangement(STORYBOARD), storyboard()),
        (arrangement(GAME), game()),
        (arrangement(MUSIC), music()),
        (arrangement(RESEARCH), research()),
    ]
}

#[test]
fn the_storyboard_compiles_to_its_spec() {
    let spec = compiled(&arrangement(STORYBOARD), &storyboard());
    assert_eq!(to_canonical_yaml(&spec), STORYBOARD_SPEC);
}

#[test]
fn a_compiled_panel_says_which_compiler_made_it() {
    // Every panel this compiler makes carries its revision, and is no
    // older than itself.
    let spec = compiled(&arrangement(STORYBOARD), &storyboard());
    assert_eq!(spec.arranged, Some(REVISION));
    assert!(!outdated(&spec));
    // One an earlier compiler made can be compiled again: one that says
    // an older revision, and one from before revisions were kept, which
    // says none.
    let mut older = spec.clone();
    older.arranged = Some(REVISION - 1);
    assert!(outdated(&older));
    older.arranged = None;
    assert!(outdated(&older));
    // A newer build's panel is not this one's to update.
    older.arranged = Some(REVISION + 1);
    assert!(!outdated(&older));
    // The revision is kept with the panel and read back, and a panel
    // written by hand, which says none, reads as it always did.
    let yaml = to_canonical_yaml(&spec);
    assert!(
        yaml.contains(&format!("\narranged: {REVISION}\n")),
        "{yaml}"
    );
    assert_eq!(parse_panel(&yaml).unwrap().arranged, Some(REVISION));
    let by_hand = parse_panel("panel_id: p\ntitle: P\nlayout: a\n").unwrap();
    assert_eq!(by_hand.arranged, None);
    assert!(!to_canonical_yaml(&by_hand).contains("arranged"));
}

#[test]
fn every_example_compiles_and_validates() {
    for (arrangement, model) in examples() {
        compiled(&arrangement, &model);
    }
}

#[test]
fn a_game_shows_its_animation_its_map_and_its_tiles() {
    let spec = compiled(&arrangement(GAME), &game());
    assert_eq!(
        tab_titles(&spec),
        ["Sprites", "Levels", "Tile sets", "Sheet"]
    );

    // A kind with a picture is a gallery of it.
    let sprites = part(&spec, "sprite_list");
    assert_eq!(sprites.component.as_deref(), Some("view.gallery"));
    assert_eq!(
        sprites.props,
        *json!({"asset": "sheet", "cards": "items"})
            .as_object()
            .unwrap()
    );

    // The pieces in order: a form, the animation, the rest in a form.
    assert_eq!(part(&spec, "sprite_form").props["fields"], json!(["name"]));
    let sheet = part(&spec, "sprite_sheet");
    assert_eq!(sheet.component.as_deref(), Some("view.animation"));
    assert_eq!(
        serde_json::to_value(&sheet.bind).unwrap(),
        json!({"item": "$sprite", "asset": "sheet"})
    );
    // An animated picture is two things to look at, in one component:
    // the sheet as it is over its frames played, under what the piece is
    // called, zoomed and played by the one part. The button that makes it
    // is under both.
    assert_eq!(
        packs(sheet),
        ["ctl.transport", "ctl.navigate", "ctl.invoke"]
    );
    assert_eq!(
        sheet.props,
        *json!({"show": "both", "section": "next", "section_label": "Sheet"})
            .as_object()
            .unwrap()
    );
    assert!(!spec.layout.slots().contains(&"sprite_sheet_sheet"));
    assert_eq!(
        sheet.controllers[2].params,
        *json!({
            "agent": "sprite-artist",
            "item": "$sprite",
            "slot": "sheet",
            "prompt": "Make {{item.name}}'s sheet.",
            "label": "Generate sprite sheet",
            "tip": "Sprite Artist",
        })
        .as_object()
        .unwrap()
    );
    assert_eq!(
        part(&spec, "sprite_form_2").props["fields"],
        json!(["speed"])
    );

    // A kind with no picture is a table of its first short pieces.
    let levels = part(&spec, "level_list");
    assert_eq!(levels.component.as_deref(), Some("view.table"));
    assert_eq!(levels.props["columns"], json!(["title", "tileset", "hard"]));
    let map = part(&spec, "level_map");
    assert_eq!(map.component.as_deref(), Some("view.tile_grid"));
    assert_eq!(
        serde_json::to_value(&map.bind).unwrap(),
        json!({"item": "$level"})
    );
    assert_eq!(
        map.props,
        *json!({"part": "map", "section": "next", "section_label": "Map"})
            .as_object()
            .unwrap()
    );
    // It is painted where it is shown, pans and zooms, and its agent's
    // button comes last.
    assert_eq!(packs(map), ["ctl.tile_paint", "ctl.navigate", "ctl.invoke"]);
    assert_eq!(map.controllers[2].param_str("label"), Some("Generate map"));
    assert_eq!(
        part(&spec, "level_form_2").props["fields"],
        json!(["tileset", "hard"])
    );

    // A tile sheet is its named tiles, in the view that cuts it.
    let tiles = part(&spec, "tileset_sheet");
    assert_eq!(tiles.component.as_deref(), Some("view.tile_set"));
    assert_eq!(
        serde_json::to_value(&tiles.bind).unwrap(),
        json!({"item": "$tileset", "asset": "sheet"})
    );
    assert_eq!(
        tiles.props,
        *json!({"section": "next", "section_label": "Sheet"})
            .as_object()
            .unwrap()
    );
    assert!(tiles.controllers.is_empty());

    // The command runs once, however it is named; the agent works on the
    // picked item of the kind it makes a piece of.
    let header: Vec<Value> = spec
        .header
        .iter()
        .map(|entry| entry.controllers[0].to_value())
        .collect();
    assert_eq!(
        header,
        [
            json!({"pack": "ctl.run", "command": "command/play", "label": "Run play"}),
            json!({
                "pack": "ctl.invoke",
                "agent": "level-designer",
                "item": "$level",
                "prompt": "Work on {{item.title}}.",
                "label": "Generate map",
                "tip": "Level designer",
                "status": true,
            }),
        ]
    );
}

#[test]
fn a_song_plays_and_its_words_stay_in_the_card() {
    let spec = compiled(&arrangement(MUSIC), &music());
    let split = &spec.layout.to_value()["split"];
    assert_eq!(split["direction"], json!("vertical"));
    assert_eq!(split["ratio"], json!(0.5));
    let songs = part(&spec, "song_list");
    assert_eq!(songs.component.as_deref(), Some("view.lanes"));
    assert!(songs.props.is_empty());

    // Long text is the form's own field unless it is shown as a document.
    let card = part(&spec, "song_form");
    assert_eq!(card.component.as_deref(), Some("view.item_card"));
    assert_eq!(card.props["fields"], json!(["title", "lyrics"]));
    assert_eq!(packs(card), ["ctl.field_edit", "ctl.invoke"]);
    assert_eq!(
        card.controllers[1].params,
        *json!({
            "agent": "lyricist",
            "item": "$song",
            "prompt": "Make {{item.title}}'s lyrics.",
            "label": "Write lyrics",
        })
        .as_object()
        .unwrap()
    );

    let audio = part(&spec, "song_audio");
    assert_eq!(audio.component.as_deref(), Some("view.audio"));
    assert_eq!(packs(audio), ["ctl.transport", "ctl.invoke"]);
    assert_eq!(audio.controllers[1].param_str("slot"), Some("audio"));
    let clip = part(&spec, "song_clip");
    assert_eq!(clip.component.as_deref(), Some("view.video"));
    assert_eq!(packs(clip), ["ctl.transport"]);
    let stage = part(&spec, "song_stage");
    assert_eq!(stage.component.as_deref(), Some("view.model3d"));
    assert!(stage.controllers.is_empty());
    assert_eq!(part(&spec, "song_form_2").props["fields"], json!(["mood"]));
}

#[test]
fn research_keeps_its_values_in_forms_around_a_file_of_any_type() {
    let spec = compiled(&arrangement(RESEARCH), &research());
    let tree = part(&spec, "note_list");
    assert_eq!(tree.component.as_deref(), Some("view.tree"));
    assert_eq!(tree.props, *json!({"path": "title"}).as_object().unwrap());
    assert_eq!(packs(tree), ["ctl.select", "ctl.create"]);

    // A file of any type is shown where it is among the pieces, as what
    // it is called, with its maker's button; the values on either side of
    // it are forms.
    assert_eq!(
        part(&spec, "note_form").props["fields"],
        json!(["title", "source", "tags", "related", "topics"])
    );
    let attachment = part(&spec, "note_attachment");
    assert_eq!(attachment.component.as_deref(), Some("view.file"));
    assert_eq!(
        serde_json::to_value(&attachment.bind).unwrap(),
        json!({"item": "$note", "asset": "attachment"})
    );
    assert_eq!(
        attachment.props,
        *json!({"label": "Attachment", "section": "next", "section_label": "Attachment"})
            .as_object()
            .unwrap()
    );
    assert_eq!(
        attachment.controllers[0].to_value(),
        json!({
            "pack": "ctl.invoke",
            "agent": "archivist",
            "item": "$note",
            "slot": "attachment",
            "prompt": "Make {{item.title}}'s attachment.",
            "label": "Make attachment",
        })
    );
    assert_eq!(
        part(&spec, "note_form_2").props["fields"],
        json!(["lead", "cast", "table", "extra", "done", "weight"])
    );
    // No piece's button is above the panel: each is on its piece.
    assert!(spec.header.is_empty());

    let flow = part(&spec, "note_flow");
    assert_eq!(flow.component.as_deref(), Some("view.diagram"));
    // A diagram is bound to its item and told its field, as a document
    // is: its source is written in place, and only the pack that edits it
    // is told which field that is.
    assert_eq!(
        serde_json::to_value(&flow.bind).unwrap(),
        json!({"item": "$note"})
    );
    assert_eq!(flow.props["field"], json!("flow"));
    assert_eq!(flow.props["section_label"], json!("Flow"));
    assert_eq!(
        serde_json::to_value(&flow.controllers).unwrap(),
        json!([{"pack": "ctl.text_edit", "field": "flow"}, "ctl.navigate"])
    );
    let body = part(&spec, "note_body");
    assert_eq!(
        body.props,
        *json!({"field": "body", "language": "md", "section": "next"})
            .as_object()
            .unwrap()
    );
    assert_eq!(packs(body), ["ctl.text_edit", "ctl.invoke"]);

    // The second list of a kind is in a slot of its own and has no second
    // New button.
    let graph = part(&spec, "note_list_2");
    assert_eq!(graph.component.as_deref(), Some("view.graph"));
    assert_eq!(packs(graph), ["ctl.select"]);
    let web = part(&spec, "web");
    assert_eq!(web.component.as_deref(), Some("view.web"));
    assert_eq!(web.props["entry"], json!("web/index.html"));
}

#[test]
fn every_kind_has_an_automatic_arrangement_that_compiles() {
    let mut seen = Vec::new();
    for model in [storyboard(), game(), music(), research(), odd()] {
        for kind in &model.kinds {
            let auto = automatic(kind, &model);
            let spec = compiled(&auto, &model);
            assert!(spec.components.len() >= 2, "{}", kind.id);
            seen.push((auto.id.clone(), auto.title.clone()));
            assert_eq!(auto.layout, "columns");
            assert_eq!(auto.areas, [Area::list(&kind.id), Area::item(&kind.id)]);
        }
    }
    let has = |id: &str, title: &str| seen.contains(&(id.to_owned(), title.to_owned()));
    assert!(has("beat", "Beats"));
    assert!(has("sound-effect", "Sound effects"));
    assert!(has("game-sprite", "Sprites"));
    // A kind with no name is called by its id.
    assert!(has("person", "Persons"));
}

#[test]
fn a_kind_with_nothing_to_show_is_still_a_list_and_a_form() {
    let model = odd();
    // No pieces: a table with no columns of its own, and the item's form.
    let spec = compiled(&automatic(&model.kinds[0], &model), &model);
    let list = part(&spec, "empty_list");
    assert_eq!(list.component.as_deref(), Some("view.table"));
    assert!(list.props.is_empty());
    let form = part(&spec, "empty_form");
    assert_eq!(form.component.as_deref(), Some("view.field_grid"));
    // With nothing that names the item, its area is headed by what it is.
    let headed = json!({"section": "headed"});
    assert_eq!(Value::Object(form.props.clone()), headed);
    assert_eq!(form.controllers[0].to_value(), json!("ctl.field_edit"));

    // Only files no view of their type takes (an archive, plain text, a
    // slot that says no type): none is left out, each shown as a file.
    let spec = compiled(&automatic(&model.kinds[1], &model), &model);
    let slots: Vec<&str> = spec.layout.slots();
    let files = [
        "sound_effect_pack",
        "sound_effect_notes",
        "sound_effect_loose",
    ];
    assert_eq!(slots[0], "sound_effect_list");
    assert_eq!(slots[1..], files);
    for (slot, piece) in files.into_iter().zip(["pack", "notes", "loose"]) {
        let file = part(&spec, slot);
        assert_eq!(file.component.as_deref(), Some("view.file"));
        assert_eq!(file.bind.as_ref().unwrap().asset.as_deref(), Some(piece));
    }

    // An item told to show nothing is its whole form too.
    let shown = arrangement("{id: a, title: A, areas: [{item: sound_effect, show: []}]}");
    let spec = compiled(&shown, &model);
    assert_eq!(
        Value::Object(part(&spec, "sound_effect_form").props.clone()),
        headed
    );
}

#[test]
fn ids_that_make_the_same_name_get_selections_and_slots_of_their_own() {
    let model = odd();
    let both = arrangement(
        "{id: sprites, title: Sprites, areas: [{list: game.sprite}, {item: game.sprite}, \
         {list: game_sprite}, {item: game_sprite}]}",
    );
    let spec = compiled(&both, &model);
    let names: Vec<&str> = spec.selections.keys().map(String::as_str).collect();
    assert_eq!(names, ["game_sprite", "game_sprite_2"]);
    assert_eq!(
        spec.selections["game_sprite"].kind.as_deref(),
        Some("game.sprite")
    );
    assert_eq!(
        spec.layout.slots(),
        [
            "game_sprite_list",
            "game_sprite_form",
            "game_sprite_2_list",
            "game_sprite_2_form"
        ]
    );
}

#[test]
fn areas_share_a_row_evenly_and_a_list_takes_less_beside_anything_else() {
    let model = storyboard();
    let ratios = |yaml: &str| {
        let spec = compiled(&arrangement(yaml), &model);
        let mut found = Vec::new();
        let mut next = Some(&spec.layout);
        while let Some(Layout::Split(split)) = next {
            found.push((split.direction, split.ratio));
            next = Some(&split.a);
        }
        found
    };
    let across = Direction::Horizontal;
    assert_eq!(
        ratios("{id: a, title: A, areas: [{list: beat}, {item: beat, show: [name]}]}"),
        [(across, 0.28)]
    );
    // Lists alone, or none at all, share evenly.
    assert_eq!(
        ratios("{id: a, title: A, areas: [{list: beat}, {list: frame}, {list: beat}]}"),
        [(across, 0.67), (across, 0.5)]
    );
    assert_eq!(
        ratios("{id: a, title: A, areas: [live, history]}"),
        [(across, 0.5)]
    );
    assert_eq!(
        ratios("{id: a, title: A, layout: rows, areas: [{list: beat}, live, history]}"),
        [(Direction::Vertical, 0.67), (Direction::Vertical, 0.5)]
    );
}

#[test]
fn tabs_are_titled_by_what_they_show_unless_told() {
    let spec = compiled(
        &arrangement(
            "{id: a, title: A, layout: tabs, areas: [{list: beat}, {item: beat}, live, \
             {history: true, title: Changes}, {web: a.html}, {layout: rows, areas: [live]}]}",
        ),
        &storyboard(),
    );
    assert_eq!(
        tab_titles(&spec),
        ["Beats", "Beat", "Live", "Changes", "Web", "Live"]
    );
    assert_eq!(
        spec.layout.slots()[3..],
        ["live", "history", "web", "live_2"]
    );
}

#[test]
fn a_list_picks_only_when_something_follows_its_pick() {
    let model = storyboard();
    // Nothing shows the picked beat: the list makes beats, and picks none.
    let alone = compiled(
        &arrangement("{id: a, title: A, areas: [{list: beat}]}"),
        &model,
    );
    assert_eq!(packs(part(&alone, "beat_list")), ["ctl.create", "ctl.copy"]);
    // A button that works on the picked frame follows it.
    let worked = compiled(
        &arrangement("{id: a, title: A, areas: [{list: frame}, {action: frame-artist}]}"),
        &model,
    );
    assert_eq!(
        packs(part(&worked, "frame_list")),
        ["ctl.select", "ctl.create", "ctl.arrange", "ctl.copy"]
    );
    // An item with no list of its kind is the first one.
    let item = compiled(
        &arrangement("{id: a, title: A, areas: [{item: frame}]}"),
        &model,
    );
    assert_eq!(
        item.selections["frame"].default,
        crate::spec::SelectionDefault::First
    );
}

#[test]
fn rows_drag_into_order_only_when_the_kind_keeps_one() {
    let model = storyboard();
    let listed = |model: &ArrangeModel, kind: &str, way: &str| {
        let yaml =
            format!("{{id: a, title: A, areas: [{{list: {kind}, as: {way}}}, {{item: {kind}}}]}}");
        let spec = compiled(&arrangement(&yaml), model);
        part(&spec, &format!("{kind}_list")).clone()
    };
    // A frame has a number named `order`: its table and its gallery drag,
    // and what the drag writes is that piece.
    for way in ["table", "gallery"] {
        let frames = listed(&model, "frame", way);
        assert_eq!(
            packs(&frames),
            ["ctl.select", "ctl.create", "ctl.arrange", "ctl.copy"],
            "{way}"
        );
        assert_eq!(
            frames.controllers[2].to_value(),
            json!({"pack": "ctl.arrange", "field": "order"})
        );
    }
    // A beat has none: nothing to drag by, so no drag.
    for way in ["table", "gallery"] {
        let beats = listed(&model, "beat", way);
        assert_eq!(packs(&beats), ["ctl.select", "ctl.create", "ctl.copy"]);
    }
    // A piece named `order` that is no number, or a link, keeps no place.
    let mut worded = storyboard();
    worded.kinds[1].pieces[3] = text("order");
    assert!(!packs(&listed(&worded, "frame", "table")).contains(&"ctl.arrange"));
    let mut linked = storyboard();
    linked.kinds[1].pieces[3] = link("order", "beat", false);
    assert!(!packs(&listed(&linked, "frame", "table")).contains(&"ctl.arrange"));
    // A tree, a timeline and a graph place their items by something else.
    for way in ["tree", "timeline", "graph"] {
        assert_eq!(
            packs(&listed(&model, "frame", way)),
            ["ctl.select", "ctl.create"],
            "{way}"
        );
    }
}

#[test]
fn each_row_of_a_table_or_a_gallery_offers_to_duplicate_its_item() {
    let model = storyboard();
    // Two lists of one kind each have their rows' menu, and the panel
    // still passes its check: a row's menu is no second button.
    let spec = compiled(
        &arrangement(
            "{id: a, title: A, layout: tabs, areas: [{list: beat}, {list: beat, as: gallery}, \
             {item: beat}]}",
        ),
        &model,
    );
    for slot in ["beat_list", "beat_list_2"] {
        let copy = part(&spec, slot).controllers.last().unwrap();
        assert_eq!(
            copy.to_value(),
            json!({"pack": "ctl.copy", "rows": true, "select": "beat"}),
            "{slot}"
        );
    }
    // It names no selection to read, so it alone keeps no list picking.
    let alone = compiled(
        &arrangement("{id: a, title: A, areas: [{list: beat}]}"),
        &model,
    );
    assert!(!packs(part(&alone, "beat_list")).contains(&"ctl.select"));
}

#[test]
fn a_list_shows_what_it_is_told_to() {
    let model = storyboard();
    let props = |area: &str| {
        let yaml = format!("{{id: a, title: A, areas: [{area}, {{item: frame}}, {{item: beat}}]}}");
        let spec = compiled(&arrangement(&yaml), &model);
        Value::Object(spec.components[0].props.clone())
    };
    // A file's column says whether it is made.
    assert_eq!(
        props("{list: frame, as: table, show: [shot, image, beat]}"),
        json!({"columns": ["shot", "part_status:image", "beat"], "lead": "shot"})
    );
    // A gallery is captioned by the first shown piece that is no file,
    // and shows the kind's picture whether or not it is named.
    assert_eq!(
        props("{list: frame, show: [image, shot]}"),
        json!({"asset": "image", "caption": "shot", "cards": "items"})
    );
    assert_eq!(
        props("{list: frame, show: [order]}"),
        json!({"asset": "image", "caption": "order", "cards": "items"})
    );
    assert_eq!(
        props("{list: beat, as: gallery}"),
        json!({"cards": "items"})
    );
    // A tree's paths are a text field's.
    assert_eq!(props("{list: beat, as: tree, show: [act]}"), json!({}));
    assert_eq!(props("{list: beat, as: tree}"), json!({}));
    assert_eq!(props("{list: beat, as: timeline, show: [name]}"), json!({}));
}

#[test]
fn a_list_of_a_picked_item_lists_what_points_at_it_and_links_what_it_makes() {
    // Each frame points at its beat: the frames whose `beat` is the
    // picked one, and a new frame points at it too.
    let model = storyboard();
    let of_beat = "{id: a, title: A, areas: [{list: beat}, {list: frame, of: beat}]}";
    let spec = compiled(&arrangement(of_beat), &model);
    let frames = part(&spec, "frame_list");
    assert_eq!(
        serde_json::to_value(&frames.bind).unwrap(),
        json!({"items": ["frame", {"beat": "$beat"}]})
    );
    assert_eq!(
        frames.controllers[0].to_value(),
        json!({
            "pack": "ctl.create",
            "kind": "frame",
            "select": "frame",
            "links": {"beat": "$beat"}
        })
    );
    // The list follows the picked beat, so the beats' list picks.
    assert_eq!(
        packs(part(&spec, "beat_list")),
        ["ctl.select", "ctl.create", "ctl.copy"]
    );
    // A kind may point at its own: the beats under the picked one.
    let mut nested = storyboard();
    nested.kinds[0].pieces.push(link("parent", "beat", false));
    let under = "{id: a, title: A, areas: [{list: beat, of: beat}, {item: beat}]}";
    let spec = compiled(&arrangement(under), &nested);
    assert_eq!(
        serde_json::to_value(&part(&spec, "beat_list").bind).unwrap(),
        json!({"items": ["beat", {"parent": "$beat"}]})
    );
}

#[test]
fn a_list_of_a_picked_item_follows_the_link_it_holds_when_nothing_points_back() {
    // The frames point at nothing: the beat's own `frames` is followed,
    // and a new frame is linked from the picked beat.
    let mut model = storyboard();
    model.kinds[1].pieces.retain(|piece| piece.name != "beat");
    let of_beat = "{id: a, title: A, areas: [{list: beat}, {list: frame, of: beat}]}";
    let spec = compiled(&arrangement(of_beat), &model);
    let frames = part(&spec, "frame_list");
    assert_eq!(
        serde_json::to_value(&frames.bind).unwrap(),
        json!({"linked": ["$beat", "frames"]})
    );
    assert_eq!(
        frames.controllers[0].to_value(),
        json!({"pack": "ctl.create", "kind": "frame", "select": "frame", "link": "$beat.frames"})
    );

    // Two links to the same kind: one is named.
    model.kinds[0].pieces.push(link("drafts", "frame", true));
    assert_eq!(
        problems(&arrangement(of_beat), &model),
        [
            "areas[1]: more than one piece links `frame` and `beat`; name one with `via:` \
             (`frame` links to `beat` by no piece, and `beat` to `frame` by frames, drafts)"
        ]
    );
    let via = "{id: a, title: A, areas: [{list: frame, of: beat, via: drafts}, {item: beat}]}";
    let spec = compiled(&arrangement(via), &model);
    assert_eq!(
        serde_json::to_value(&part(&spec, "frame_list").bind).unwrap(),
        json!({"linked": ["$beat", "drafts"]})
    );
}

#[test]
fn via_names_the_link_on_whichever_kind_has_it() {
    let mut model = storyboard();
    let bound = |yaml: &str, model: &ArrangeModel| {
        let spec = compiled(&arrangement(yaml), model);
        serde_json::to_value(&part(&spec, "frame_list").bind).unwrap()
    };
    // Both link the other: `via` picks the side, the listed kind's first.
    let held = "{id: a, title: A, areas: [{list: frame, of: beat, via: frames}, {item: beat}]}";
    assert_eq!(bound(held, &model), json!({"linked": ["$beat", "frames"]}));
    let own = "{id: a, title: A, areas: [{list: frame, of: beat, via: beat}, {item: beat}]}";
    assert_eq!(
        bound(own, &model),
        json!({"items": ["frame", {"beat": "$beat"}]})
    );
    // A second link of the frame's own: one is named, whatever the beat
    // holds.
    model.kinds[1].pieces.push(link("after", "beat", false));
    let of_beat = "{id: a, title: A, areas: [{list: frame, of: beat}, {item: beat}]}";
    assert_eq!(
        problems(&arrangement(of_beat), &model),
        [
            "areas[0]: more than one piece links `frame` and `beat`; name one with `via:` \
             (`frame` links to `beat` by beat, after, and `beat` to `frame` by frames)"
        ]
    );
    let after = "{id: a, title: A, areas: [{list: frame, of: beat, via: after}, {item: beat}]}";
    assert_eq!(
        bound(after, &model),
        json!({"items": ["frame", {"after": "$beat"}]})
    );
    let wrong = "{id: a, title: A, areas: [{list: frame, of: beat, via: nope}]}";
    assert_eq!(
        problems(&arrangement(wrong), &model),
        [
            "areas[0]: `via: nope` is no link between `frame` and `beat`; `frame` links to \
             `beat` by beat, after, and `beat` to `frame` by frames"
        ]
    );
    // Nothing links them either way.
    let itself = "{id: a, title: A, areas: [{list: beat, of: beat}]}";
    assert_eq!(
        problems(&arrangement(itself), &model),
        [
            "areas[0]: nothing links `beat` and `beat`, so `of: beat` has nothing to follow; \
             give `beat` a piece that links to its `beat`, or leave out `of`"
        ]
    );
}

#[test]
fn every_problem_is_told_in_the_arrangements_words() {
    let wrong = arrangement(
        "
id: Story Board
title: ' '
layout: grid
areas:
  - list: scene
    as: wall
  - list: frame
    show: [picture]
    of: scene
  - item: frame
    as: wall
    show: [picture, shot]
  - item: scene
  - list: beat
    item: beat
  - title: Nothing
  - action: painter
  - web: ' '
  - layout: stack
    areas:
      - layout: rows
        areas:
          - layout: tabs
            areas: [live]
  - layout: rows
  - layout: rows
    areas:
      - action: export
",
    );
    assert_eq!(
        problems(&wrong, &storyboard()),
        [
            "`id: Story Board` is not a panel id; use 1-64 lowercase letters, digits and dashes, \
             such as story-board",
            "the arrangement needs a `title`, shown in its tab",
            "`layout: grid` is not a layout; use columns, rows or tabs",
            "areas[0]: no kind `scene`; the project has beat, frame",
            "areas[0]: `as: wall` is not a way to show a list; use table, gallery, tree, \
             timeline, graph, board or chart",
            "areas[1]: no kind `scene`; the project has beat, frame",
            "areas[1]: `frame` has no piece `picture`; it has beat, shot, image, order",
            "areas[2]: `as: wall` is not a way to show an item; use form or card",
            "areas[2]: `frame` has no piece `picture`; it has beat, shot, image, order",
            "areas[3]: no kind `scene`; the project has beat, frame",
            "areas[4]: an area is one thing, and this one is list and item; give each an area \
             of its own",
            "areas[5]: this area shows nothing; give it one of list, item, action, live, web or \
             history, or a layout with areas",
            "areas[7]: `web:` needs the path of a page the project has, such as web/index.html",
            "areas[8]: `layout: stack` is not a layout; use columns, rows or tabs",
            "areas[8].areas[0].areas[0]: areas nest two levels deep, and this one is inside two \
             others; put its areas beside it, or in a panel of their own",
            "areas[9]: nothing here is shown; give it at least one list, item, live, web or \
             history area",
            "areas[10]: nothing here is shown; give it at least one list, item, live, web or \
             history area",
            "areas[6]: `action: painter` is neither an agent nor a command; the project's \
             agents are frame-artist, screenwriter, and its commands export",
        ]
    );
}

#[test]
fn a_problem_beside_good_areas_still_refuses_the_arrangement() {
    let model = storyboard();
    let mixed = arrangement("{id: a, title: A, areas: [{list: beat}, {item: scene}]}");
    assert_eq!(
        problems(&mixed, &model),
        ["areas[1]: no kind `scene`; the project has beat, frame"]
    );
    // Only buttons: nothing is shown.
    let buttons = arrangement("{id: a, title: A, areas: [{action: export}]}");
    assert_eq!(
        problems(&buttons, &model),
        ["nothing here is shown; give it at least one list, item, live, web or history area"]
    );
}

#[test]
fn a_project_with_nothing_says_so() {
    let nothing = ArrangeModel::default();
    let asks = arrangement("{id: '', title: A, areas: [{list: beat}, {action: go}]}");
    assert_eq!(
        problems(&asks, &nothing),
        [
            "`id: ` is not a panel id; use 1-64 lowercase letters, digits and dashes, such as \
             panel",
            "areas[0]: no kind `beat`; the project has no kinds yet",
            "areas[1]: `action: go` is neither an agent nor a command; the project's agents \
             are none, and its commands none",
        ]
    );
    let model = odd();
    let shows = arrangement("{id: a, title: A, areas: [{item: empty, show: [name]}]}");
    assert_eq!(
        problems(&shows, &model),
        ["areas[0]: `empty` has no piece `name`; it has no pieces"]
    );
}

#[test]
fn an_agent_gets_one_button_for_each_piece_it_makes() {
    let mut model = storyboard();
    model.agents.push(agent(
        "director",
        "Director",
        &[("scene", "plan"), ("beat", "summary"), ("frame", "image")],
    ));
    // The same item twice: its makers' buttons are on the first.
    let twice = "{id: a, title: A, areas: [{item: frame, show: [image]}, {item: frame, show: \
                 [image]}, {action: director}, {action: screenwriter}, {action: director}]}";
    let spec = compiled(&arrangement(twice), &model);
    assert_eq!(
        packs(part(&spec, "frame_image")),
        ["ctl.navigate", "ctl.invoke", "ctl.invoke"]
    );
    assert_eq!(packs(part(&spec, "frame_image_2")), ["ctl.navigate"]);
    // A button above the panel works on the picked item of the first kind
    // its agent makes a piece of that the panel shows, or on none, and
    // says where its agent stands. A piece's own button says only how its
    // own work goes.
    let header: Vec<Value> = spec
        .header
        .iter()
        .map(|entry| entry.controllers[0].to_value())
        .collect();
    assert_eq!(
        header,
        [
            json!({
                "pack": "ctl.invoke",
                "agent": "director",
                "item": "$frame",
                "prompt": "Work on {{item.id}}.",
                "label": "Generate picture",
                "tip": "Director",
                "status": true,
            }),
            json!({
                "pack": "ctl.invoke",
                "agent": "screenwriter",
                "prompt": "Start your work on this project.",
                "label": "Screenwriter",
                "status": true,
            }),
        ]
    );
}

#[test]
fn a_prompt_calls_an_item_by_its_title_or_name_when_that_is_a_line_of_text() {
    let model = ArrangeModel {
        kinds: vec![
            kind(
                "poem",
                "Poem",
                vec![
                    field("title", DataType::LongText),
                    text("name"),
                    field("body {{x}}", DataType::LongText),
                ],
            ),
            kind(
                "credit",
                "Credit",
                vec![link("name", "poem", false), text("role")],
            ),
        ],
        agents: vec![agent(
            "poet",
            "",
            &[("poem", "body {{x}}"), ("credit", "role")],
        )],
        commands: Vec::new(),
    };
    let spec = compiled(
        &arrangement("{id: a, title: A, layout: rows, areas: [{item: poem}, {item: credit}]}"),
        &model,
    );
    let prompt = |slot: &str| {
        let button = part(&spec, slot).controllers.last().unwrap();
        button.param_str("prompt").unwrap().to_owned()
    };
    // A piece's label is said with none of a template's braces.
    assert_eq!(prompt("poem_form"), "Make {{item.name}}'s body x.");
    assert_eq!(prompt("credit_form"), "Make {{item.id}}'s role.");
}

#[test]
fn each_component_a_piece_may_choose_draws_what_can_show_it() {
    let catalog = Catalog::builtin();
    let view = |piece: &Piece| match shown::draw(piece, &catalog) {
        Draw::Form => "form",
        Draw::Surface(surface) => surface.view,
    };
    let long = || field("words", DataType::LongText);
    let number = || field("count", DataType::Number { whole: true });
    let picture = || file("art", &["image/png"], "");

    // Values are the form's, whatever they choose that isn't theirs.
    assert_eq!(view(&long()), "form");
    assert_eq!(view(&shown_by(text("line"), "sparkle", json!({}))), "form");
    for id in [
        "text.line",
        "text.area",
        "choice",
        "tags",
        "number",
        "toggle",
        "date",
        "color",
        "url",
        "link",
        "rows",
        "text.list",
        "data",
        "file",
        "image",
        "grid",
        "audio",
    ] {
        assert_eq!(view(&shown_by(number(), id, json!({}))), "form", "{id}");
    }
    // Text may be a document, code or a diagram; nothing else may.
    for (id, shows) in [
        ("text.doc", "view.text_doc"),
        ("text.code", "view.text_doc"),
        ("text.diagram", "view.diagram"),
    ] {
        assert_eq!(view(&shown_by(long(), id, json!({}))), shows);
        assert_eq!(view(&shown_by(text("line"), id, json!({}))), shows);
        assert_eq!(view(&shown_by(number(), id, json!({}))), "form");
        let linked = Piece::new("line", DataType::ShortText, PieceSource::Link);
        assert_eq!(view(&shown_by(linked, id, json!({}))), "form");
    }

    // A file is on the surface it chooses when that can show it, else on
    // the one its contract or its type has.
    for (id, shows) in [
        ("image", "view.image_canvas"),
        ("image.frames", "view.animation"),
        ("image.tiles", "view.tile_set"),
        ("grid", "view.tile_grid"),
        ("audio", "view.image_canvas"),
        ("video", "view.image_canvas"),
        ("model3d", "view.image_canvas"),
        ("number", "view.image_canvas"),
        ("text.doc", "view.image_canvas"),
        ("file", "view.file"),
    ] {
        assert_eq!(view(&shown_by(picture(), id, json!({}))), shows, "{id}");
    }
    assert_eq!(view(&picture()), "view.image_canvas");
    assert_eq!(view(&file("sound", &["audio/wav"], "")), "view.audio");
    assert_eq!(view(&file("clip", &["video/mp4"], "")), "view.video");
    assert_eq!(view(&file("mesh", &["model/obj"], "")), "view.model3d");
    // A tile sheet is its tiles, by its contract or because it says so;
    // one that is no picture is a file.
    assert_eq!(
        view(&file("sheet", &["image/png"], "tile_sheet@1")),
        "view.tile_set"
    );
    let json_file = |contract: &str| file("made", &["application/json"], contract);
    assert_eq!(view(&json_file("tile_map@1")), "view.tile_grid");
    assert_eq!(view(&json_file("tile_sheet@1")), "view.file");
    // A file nothing else shows is shown as a file: never left out.
    assert_eq!(view(&json_file("sprite_animation@1")), "view.file");
    assert_eq!(view(&json_file("values@1")), "view.file");
    assert_eq!(view(&json_file("")), "view.file");
    assert_eq!(view(&file("notes", &["text/plain"], "")), "view.file");
    // A PDF is read a page at a time; another paged type is a file.
    assert_eq!(
        view(&file("paper", &["application/pdf"], "")),
        "view.document"
    );
    assert_eq!(
        view(&file("book", &["application/epub+zip"], "")),
        "view.file"
    );
    // A file of rows is a table by its type, unless it chooses to be a
    // plain file; no other file can choose to be one.
    assert_eq!(view(&file("table", &["text/csv"], "")), "view.table_file");
    let tabbed = file("table", &["text/tab-separated-values", "text/csv"], "");
    assert_eq!(view(&tabbed), "view.table_file");
    let plain = shown_by(file("table", &["text/csv"], ""), "file", json!({}));
    assert_eq!(view(&plain), "view.file");
    let notes = shown_by(file("notes", &["text/plain"], ""), "table.file", json!({}));
    assert_eq!(view(&notes), "view.file");
    // A file of any type is a file, or what it chooses.
    assert_eq!(view(&file("any", &["*/*"], "")), "view.file");
    assert_eq!(view(&file("any", &[], "")), "view.file");
    let any = shown_by(file("any", &["*/*"], ""), "audio", json!({}));
    assert_eq!(view(&any), "view.audio");
    let sound = shown_by(file("sound", &["audio/wav"], ""), "file", json!({}));
    assert_eq!(view(&sound), "view.file");

    // The table names each id once.
    let ids: std::collections::BTreeSet<&str> =
        shown::COMPONENTS.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), shown::COMPONENTS.len());
}

#[test]
fn a_piece_s_options_reach_its_view_only_as_props_it_takes() {
    let catalog = Catalog::builtin();
    let given = |piece: Piece, component: &str, options: Value, view: &str| {
        let piece = shown_by(piece, component, options);
        Value::Object(shown::options(&piece, view, &catalog))
    };
    let doc = || field("words", DataType::LongText);
    // One it declares is kept; one it doesn't, or one that names a piece
    // of the kind (compiling sets those), is dropped.
    assert_eq!(
        given(
            doc(),
            "text.doc",
            json!({"language": "fountain", "format": "screenplay", "sparkle": 3, "field": "other"}),
            "view.text_doc"
        ),
        json!({"language": "fountain", "format": "screenplay"})
    );
    // A table file's own options are props of its view.
    assert_eq!(
        given(
            file("data", &["text/csv"], ""),
            "table.file",
            json!({"header": "no", "start": "chart", "rows": 3}),
            "view.table_file"
        ),
        json!({"header": "no", "start": "chart"})
    );
    // A value the prop can't hold is dropped.
    let picture = || file("art", &["image/png"], "");
    assert_eq!(
        given(
            picture(),
            "image",
            json!({"grid": false}),
            "view.image_canvas"
        ),
        json!({"grid": false})
    );
    assert_eq!(
        given(
            picture(),
            "image",
            json!({"grid": "yes"}),
            "view.image_canvas"
        ),
        json!({})
    );
    assert_eq!(
        given(
            file("map", &["application/json"], "tile_map@1"),
            "grid",
            json!({"cell_size": 16, "part": "other", "tiles_via_link": "tileset"}),
            "view.tile_grid"
        ),
        json!({"cell_size": 16})
    );
    // A view that takes no props takes none.
    assert_eq!(
        given(
            file("sound", &["audio/wav"], ""),
            "audio",
            json!({"speed": 2}),
            "view.audio"
        ),
        json!({})
    );
    assert!(shown::options(&doc(), "view.text_doc", &catalog).is_empty());
    // A file is called what its piece is, unless its component is told
    // another name.
    let mut model = odd();
    let label = |model: &ArrangeModel| {
        let spec = compiled(&automatic(&model.kinds[1], model), model);
        let props = &part(&spec, "sound_effect_pack").props;
        // Its area says the same over it.
        assert_eq!(props["section_label"], props["label"]);
        props["label"].clone()
    };
    assert_eq!(label(&model), json!("Pack"));
    let told = shown_by(
        model.kinds[1].pieces[0].clone(),
        "file",
        json!({"label": "Sample pack", "size": 3}),
    );
    model.kinds[1].pieces[0] = told;
    assert_eq!(label(&model), json!("Sample pack"));
}

#[test]
fn a_picture_cut_into_frames_shows_what_its_piece_chose_of_it() {
    // Told nothing, its sheet over its frames played; told, the one it
    // says, in the same one part.
    let mut model = game();
    let shows = |model: &ArrangeModel| {
        let spec = compiled(&automatic(&model.kinds[0], model), model);
        let part = part(&spec, "sprite_sheet");
        assert_eq!(part.component.as_deref(), Some("view.animation"));
        part.props["show"].clone()
    };
    assert_eq!(shows(&model), json!("both"));
    for show in ["play", "sheet", "both"] {
        let sheet = model.kinds[0].pieces[1].clone();
        let chosen = shown_by(sheet, "image.frames", json!({"show": show}));
        assert_eq!(check(&chosen.data, chosen.shown.as_ref().unwrap()), Ok(()));
        model.kinds[0].pieces[1] = chosen;
        assert_eq!(shows(&model), json!(show));
    }
    // Anything else is refused where it is chosen, with what it may be.
    let sheet = model.kinds[0].pieces[1].clone();
    let odd = shown_by(sheet, "image.frames", json!({"show": "strip"}));
    assert_eq!(
        check(&odd.data, odd.shown.as_ref().unwrap()).unwrap_err(),
        "image.frames's show is one of: play, sheet, both"
    );
    // And never reaches the view, which shows both.
    model.kinds[0].pieces[1] = odd;
    assert_eq!(shows(&model), json!("both"));
}

#[test]
fn an_arrangement_round_trips_through_yaml_and_json() {
    for (arrangement, _) in examples() {
        let yaml = to_yaml(&arrangement);
        assert_eq!(
            from_yaml::<Arrangement>(&yaml).unwrap(),
            arrangement,
            "{yaml}"
        );
        let json = serde_json::to_string(&arrangement).unwrap();
        assert_eq!(
            serde_json::from_str::<Arrangement>(&json).unwrap(),
            arrangement
        );
        assert_eq!(from_yaml::<Arrangement>(&json).unwrap(), arrangement);
    }
    // An area that is a word alone is written as the map it means.
    let words = arrangement("{id: a, title: A, areas: [live, history, {web: a.html}]}");
    assert_eq!(words.layout, "columns");
    assert_eq!(
        to_yaml(&words),
        "id: a\ntitle: A\nlayout: columns\nareas:\n  - live: true\n  - history: true\n  - web: \
         a.html\n"
    );
    assert_eq!(
        serde_json::to_value(&arrangement(STORYBOARD).areas[2]).unwrap(),
        json!({"list": "frame", "of": "beat", "as": "gallery"})
    );
}

#[test]
fn an_area_that_is_no_area_is_refused_when_read() {
    let read = |yaml: &str| from_yaml::<Arrangement>(yaml).unwrap_err().message;
    let word = read("{id: a, title: A, areas: [live, board]}");
    assert!(
        word.contains(
            "areas[1]: an area is a map such as `list: <kind>`, or the word live or history, \
             not \"board\""
        ),
        "{word}"
    );
    let key = read("{id: a, title: A, areas: [{lst: beat}]}");
    assert!(key.contains("areas[0]: unknown field `lst`"), "{key}");
    let inside = read("{id: a, title: A, areas: [{layout: rows, areas: [3]}]}");
    assert!(
        inside.contains("areas[0]: areas[0]: invalid type"),
        "{inside}"
    );
    assert!(read("{id: a, title: A}").contains("missing field `areas`"));
    let no_list = read("{id: a, title: A, areas: live}");
    assert!(no_list.contains("invalid type"), "{no_list}");
    assert!(Area::from_value(json!("live")).unwrap().live);
    assert_eq!(
        Area::from_value(json!({"item": "beat"})).unwrap(),
        Area::item("beat")
    );
}

#[test]
fn the_schema_takes_every_example_and_refuses_what_compiling_would() {
    let schema = schema();
    crate::schema::check(&schema).unwrap();
    for (arrangement, _) in examples() {
        let value = serde_json::to_value(&arrangement).unwrap();
        let wrong = crate::schema::validate(&schema, &value);
        assert!(wrong.is_empty(), "{wrong:?}");
    }
    let refused = |value: Value| !crate::schema::validate(&schema, &value).is_empty();
    assert!(refused(
        json!({"id": "A b", "title": "A", "layout": "rows", "areas": [{"live": true}]})
    ));
    assert!(refused(
        json!({"id": "a", "title": "A", "layout": "grid", "areas": [{"live": true}]})
    ));
    assert!(refused(
        json!({"id": "a", "title": "A", "layout": "rows", "areas": []})
    ));
    assert!(refused(
        json!({"id": "a", "title": "A", "layout": "rows", "areas": [{"as": "wall"}]})
    ));
    // Areas nest two levels, and no third.
    let nested = |inner: Value| {
        json!({
            "id": "a", "title": "A", "layout": "rows",
            "areas": [{"layout": "tabs", "areas": [inner]}]
        })
    };
    let rows = |inner: Value| json!({"layout": "rows", "areas": [inner]});
    assert!(!refused(nested(json!({"list": "beat", "as": "tree"}))));
    assert!(!refused(nested(rows(json!({"live": true})))));
    assert!(refused(nested(rows(rows(json!({"live": true}))))));
    // What is shown is a list of names at every level; the innermost
    // leaves its items' type to its words, which keeps the schema within
    // the depth a model API takes.
    let shows = |show: Value| json!({"item": "beat", "show": show});
    assert!(refused(nested(shows(json!([3])))));
    assert!(refused(nested(rows(shows(json!("name"))))));
    assert!(!refused(nested(rows(shows(json!(["name"]))))));
    fn depth(schema: &Value) -> usize {
        let props = schema.get("properties").and_then(Value::as_object);
        let inside = props.into_iter().flat_map(|map| map.values());
        let inside = inside.chain(schema.get("items"));
        1 + inside.map(depth).max().unwrap_or(0)
    }
    assert_eq!(depth(&schema), SCHEMA_DEPTH);
    // The ways a schema lists are the ways compiling knows.
    let listed: Vec<&str> = super::compile::LIST_VIEWS
        .iter()
        .map(|(way, _)| *way)
        .collect();
    assert_eq!(listed, list_ways());
    let listed: Vec<&str> = super::compile::ITEM_VIEWS
        .iter()
        .map(|(way, _)| *way)
        .collect();
    assert_eq!(listed, item_ways());
}

#[test]
fn names_and_problems_read_plainly() {
    let model = odd();
    assert_eq!(model.kind("empty").unwrap().called(), "Empty");
    assert_eq!(model.kind("sound_effect").unwrap().called(), "Sound effect");
    assert!(model.kind("nope").is_none());
    assert!(model.kinds[2].piece("title").is_some());
    assert_eq!(panel_id("Game.Sprite v2"), "game-sprite-v2");
    assert_eq!(panel_id(""), "panel");
    assert_eq!(panel_id(&"x".repeat(80)).len(), 64);
    let problem = |at: &str| ArrangeProblem {
        at: at.to_owned(),
        message: "no kind `scene`".to_owned(),
    };
    assert_eq!(problem("").to_string(), "no kind `scene`");
    assert_eq!(problem("areas[2]").to_string(), "areas[2]: no kind `scene`");
}

/// A review's kinds: a finding named by its claim, a figure with a
/// picture and nothing that names it, and a reading of only numbers.
fn review() -> ArrangeModel {
    let number = |name: &str| field(name, DataType::Number { whole: true });
    ArrangeModel {
        kinds: vec![
            kind(
                "finding",
                "Finding",
                vec![
                    text("claim"),
                    choice("confidence", &["low", "high"]),
                    file("chart", &["image/png"], ""),
                    field("argument", DataType::LongText),
                ],
            ),
            kind(
                "reading",
                "Reading",
                vec![
                    number("a"),
                    number("b"),
                    number("c"),
                    number("d"),
                    text("term"),
                ],
            ),
            kind("figure", "Figure", vec![file("plot", &["image/png"], "")]),
        ],
        agents: Vec::new(),
        commands: Vec::new(),
    }
}

#[test]
fn areas_nest_two_levels() {
    let two = "
id: deep
title: Deep
areas:
  - layout: rows
    areas:
      - list: beat
      - layout: tabs
        areas:
          - item: beat
          - history
";
    let spec = compiled(&arrangement(two), &storyboard());
    let slots = spec.layout.slots();
    assert_eq!(slots.first(), Some(&"beat_list"));
    assert_eq!(slots.last(), Some(&"history"));
    // The innermost areas are tabs under the list.
    let layout = spec.layout.to_value();
    assert_eq!(layout["split"]["direction"], json!("vertical"));
    let tabs = layout["split"]["b"]["tabs"].as_array().unwrap();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[1], json!({"title": "History", "content": "history"}));
    assert_eq!(NESTING, 2);
}

#[test]
fn the_parts_of_an_items_area_say_so_and_the_item_is_named_once() {
    let sections = |spec: &PanelSpec, of: &str| -> Vec<(String, Value)> {
        let mine = |component: &&ComponentInstance| {
            let slot = component.slot.as_deref().unwrap_or_default();
            slot.starts_with(of) && !slot.ends_with("_list")
        };
        spec.components
            .iter()
            .filter(mine)
            .map(|component| {
                let mut props = component.props.clone();
                props.remove("fields");
                props.remove("shown");
                (component.slot.clone().unwrap(), Value::Object(props))
            })
            .collect()
    };
    // A form that shows what names the item starts its area unnamed; each
    // part after it carries the area on. Told no order, the beat's plain
    // values are one form, and its screenplay, as long as what is written
    // in it, comes last.
    let model = storyboard();
    let beat = compiled(
        &arrangement("{id: a, title: A, areas: [{item: beat}]}"),
        &model,
    );
    assert_eq!(
        sections(&beat, "beat"),
        [
            ("beat_form".to_owned(), json!({"section": "first"})),
            (
                "beat_screenplay".to_owned(),
                json!({
                    "field": "screenplay", "format": "screenplay", "language": "fountain",
                    "section": "next"
                })
            ),
        ]
    );
    assert_eq!(
        part(&beat, "beat_form").props["fields"],
        json!(["name", "act", "status", "summary", "frames"])
    );
    // A form that leaves the name out is under it, as a surface is; a
    // surface is told what its piece is called.
    let review = review();
    let finding = compiled(
        &arrangement("{id: a, title: A, areas: [{item: finding, show: [confidence, chart]}]}"),
        &review,
    );
    assert_eq!(
        sections(&finding, "finding"),
        [
            (
                "finding_form".to_owned(),
                json!({"section": "headed", "section_title": "claim"})
            ),
            (
                "finding_chart".to_owned(),
                json!({"section": "next", "section_label": "Chart"})
            ),
        ]
    );
    // A card names its item itself, whatever it shows; a kind nothing
    // names is headed by what its item is.
    let card = compiled(
        &arrangement("{id: a, title: A, areas: [{item: finding, as: card, show: [confidence]}]}"),
        &review,
    );
    assert_eq!(
        sections(&card, "finding"),
        [("finding_form".to_owned(), json!({"section": "first"}))]
    );
    let figure = compiled(
        &arrangement("{id: a, title: A, areas: [{item: figure}]}"),
        &review,
    );
    assert_eq!(
        sections(&figure, "figure"),
        [(
            "figure_plot".to_owned(),
            json!({"section": "headed", "section_label": "Plot"})
        )]
    );
    // Every view an item's area may come to takes the props.
    let catalog = Catalog::builtin();
    let mut views: Vec<&str> = shown::COMPONENTS
        .iter()
        .filter_map(|(_, draw)| match draw {
            Draw::Surface(surface) => Some(surface.view),
            Draw::Form => None,
        })
        .chain(super::compile::ITEM_VIEWS.iter().map(|(_, view)| *view))
        .collect();
    views.sort_unstable();
    views.dedup();
    // So does the gallery, which a tile sheet was compiled to once: a
    // panel kept from then still reads.
    let mut sectioned = crate::catalog::SECTIONED.to_vec();
    sectioned.retain(|view| *view != "view.gallery");
    sectioned.sort_unstable();
    assert_eq!(views, sectioned);
    assert_eq!(crate::catalog::SECTIONED.len(), sectioned.len() + 1);
    for view in views {
        let props = &catalog.component(view).unwrap().props["properties"];
        for prop in ["section", "section_title", "section_label"] {
            assert!(props[prop].is_object(), "{view} {prop}");
        }
    }
    let table = &catalog.component("view.table").unwrap().props["properties"];
    assert!(table["section"].is_null() && table["lead"].is_object());
}

#[test]
fn a_table_is_led_by_what_names_its_items() {
    let model = review();
    let props = |area: &str| {
        let yaml = format!("{{id: a, title: A, areas: [{area}]}}");
        let spec = compiled(&arrangement(&yaml), &model);
        Value::Object(spec.components[0].props.clone())
    };
    // No title or name: the first line of text leads, where it is.
    assert_eq!(
        props("{list: finding, as: table}"),
        json!({"columns": ["claim", "confidence"], "lead": "claim"})
    );
    // Left out of what is shown, it is put in front.
    assert_eq!(
        props("{list: finding, as: table, show: [confidence, chart]}"),
        json!({"columns": ["claim", "confidence", "part_status:chart"], "lead": "claim"})
    );
    // Told none, a table keeps to its few columns with it in front.
    assert_eq!(
        props("{list: reading}"),
        json!({"columns": ["term", "a", "b", "c"], "lead": "term"})
    );
    // Nothing names a figure: the view calls each row by its id.
    assert_eq!(props("{list: figure, as: table}"), json!({}));
    // A gallery's cards are called by it too.
    assert_eq!(
        props("{list: finding}"),
        json!({"asset": "chart", "caption": "claim", "cards": "items"})
    );
}

#[test]
fn a_make_button_says_what_it_does_and_who_does_it_on_hover() {
    let says = |piece: Piece| super::compile::make_label(&piece);
    assert_eq!(says(file("art", &["image/png"], "")), "Generate picture");
    assert_eq!(says(file("take", &["audio/*"], "")), "Generate sound");
    assert_eq!(says(file("clip", &["video/mp4"], "")), "Generate video");
    assert_eq!(says(file("mesh", &["model/obj"], "")), "Generate 3D model");
    assert_eq!(says(file("notes", &["text/plain"], "")), "Write notes");
    assert_eq!(says(file("pack", &["application/zip"], "")), "Make pack");
    assert_eq!(says(file("loose", &[], "")), "Make loose");
    assert_eq!(says(text("tag_line")), "Write tag line");
    assert_eq!(says(field("body", DataType::LongText)), "Write body");
    assert_eq!(says(field("hard", DataType::Toggle)), "Make hard");

    // One agent: what it does, its name on hover when it has one. Two for
    // one piece: each says its name too, where it has one.
    let mut model = storyboard();
    model
        .agents
        .push(agent("painter", "Painter", &[("frame", "image")]));
    model
        .agents
        .push(agent("sketcher", " ", &[("frame", "image")]));
    let spec = compiled(
        &arrangement("{id: a, title: A, areas: [{item: frame}, {item: beat}]}"),
        &model,
    );
    let said = |slot: &str| -> Vec<(Option<String>, Option<String>)> {
        let buttons = part(&spec, slot).controllers.iter();
        buttons
            .filter(|pack| pack.id == "ctl.invoke")
            .map(|pack| {
                let text = |name: &str| pack.param_str(name).map(str::to_owned);
                (text("label"), text("tip"))
            })
            .collect()
    };
    let text = |text: &str| Some(text.to_owned());
    assert_eq!(
        said("frame_image"),
        [
            (text("Generate picture"), None),
            (text("Generate picture (Painter)"), text("Painter")),
            (text("Generate picture"), None),
        ]
    );
    assert_eq!(
        said("beat_screenplay"),
        [(text("Write screenplay"), text("Screenwriter"))]
    );
}

/// A character as live run 2026-11-24's game kept it: a reference picture
/// and an animated sprite, each with the values of its spec among the
/// kind's fields, in the order a schema keeps them (by name).
fn character() -> ArrangeKind {
    let tuning = |name: &str, data: DataType, file: &str| {
        let mut piece = field(name, data);
        piece.tunes = Some(file.to_owned());
        piece
    };
    let whole = DataType::Number { whole: true };
    kind(
        "character",
        "Character",
        vec![
            text("name"),
            field("notes", DataType::LongText),
            file("reference", &["image/*"], "image@1"),
            file(
                "sprite",
                &["image/*", "application/json"],
                "sprite_animation@1",
            ),
            tuning("alpha", DataType::Toggle, "reference"),
            tuning("facing", DataType::ShortText, "sprite"),
            tuning("fps", whole.clone(), "sprite"),
            tuning("frame_size", DataType::ShortText, "sprite"),
            tuning("height", whole.clone(), "reference"),
            tuning("pixel_art", DataType::Toggle, "reference"),
            tuning("sprite_extra", DataType::ShortText, "sprite"),
            tuning("states", DataType::Rows, "sprite"),
            tuning("width", whole.clone(), "reference"),
            // A value of a file the kind lacks, or of what is no file, is
            // a field as any other.
            tuning("gone_width", whole.clone(), "gone"),
            tuning("named", whole, "name"),
        ],
    )
}

#[test]
fn a_file_s_spec_values_follow_it_in_its_contract_s_order() {
    // Live: Width 256 and Height 256 stood, apart, under a 16 x 16
    // sprite; they were its reference picture's. Told no order, each
    // file's values are a form right under it, a width beside its height.
    let model = ArrangeModel {
        kinds: vec![character()],
        ..ArrangeModel::default()
    };
    let spec = compiled(
        &arrangement("{id: a, title: A, areas: [{list: character}, {item: character}]}"),
        &model,
    );
    let slots: Vec<&str> = spec.layout.slots()[1..].to_vec();
    assert_eq!(
        slots,
        [
            "character_form",
            "character_reference",
            "character_form_2",
            "character_sprite",
            "character_form_3"
        ]
    );
    let fields = |slot: &str| part(&spec, slot).props["fields"].clone();
    assert_eq!(fields("character_form"), json!(["name", "notes"]));
    assert_eq!(
        fields("character_form_2"),
        json!(["width", "height", "alpha", "pixel_art"])
    );
    // What its contract doesn't name comes after what it does; the fields
    // that follow in the kind's own order share the form.
    assert_eq!(
        fields("character_form_3"),
        json!([
            "frame_size",
            "fps",
            "facing",
            "states",
            "sprite_extra",
            "gone_width",
            "named"
        ])
    );
    // A value of a file's spec is never a column of the kind's list.
    let listed = compiled(
        &arrangement("{id: a, title: A, areas: [{list: character, as: table}]}"),
        &model,
    );
    let columns = &part(&listed, "character_list").props["columns"];
    assert_eq!(*columns, json!(["name"]));
    // Told what to show, an area shows it as listed.
    let told = compiled(
        &arrangement("{id: a, title: A, areas: [{item: character, show: [width, sprite, name]}]}"),
        &model,
    );
    assert_eq!(
        told.layout.slots(),
        ["character_form", "character_sprite", "character_form_2"]
    );
}

#[test]
fn text_written_at_length_comes_after_the_pictures_and_clips() {
    // Live: a beat's clip stood 900 points down, under its screenplay,
    // with the clip's Height and Width as columns of the beats' list.
    let tuning = |name: &str| {
        let mut piece = field(name, DataType::Number { whole: true });
        piece.tunes = Some("clip".to_owned());
        piece
    };
    let screenplay = shown_by(
        field("screenplay", DataType::LongText),
        "text.doc",
        json!({}),
    );
    let model = ArrangeModel {
        kinds: vec![kind(
            "beat",
            "Story beat",
            vec![
                text("title"),
                field("order", DataType::Number { whole: true }),
                screenplay,
                link("characters", "beat", true),
                file("clip", &["video/*"], "video@1"),
                tuning("height"),
                tuning("width"),
            ],
        )],
        ..ArrangeModel::default()
    };
    let spec = compiled(
        &arrangement("{id: a, title: A, areas: [{list: beat}, {item: beat}]}"),
        &model,
    );
    assert_eq!(
        spec.layout.slots(),
        [
            "beat_list",
            "beat_form",
            "beat_clip",
            "beat_form_2",
            "beat_screenplay"
        ]
    );
    assert_eq!(
        part(&spec, "beat_form").props["fields"],
        json!(["title", "order", "characters"])
    );
    assert_eq!(
        part(&spec, "beat_form_2").props["fields"],
        json!(["width", "height"])
    );
    // Its list says how long each clip runs, and nothing of its size.
    assert_eq!(
        part(&spec, "beat_list").props["columns"],
        json!(["title", "order", "part_length:clip"])
    );
}

#[test]
fn a_make_button_says_what_its_file_is_by_its_contract() {
    let label =
        |accepts: &[&str], contract: &str| compile::make_label(&file("made", accepts, contract));
    assert_eq!(
        label(&["image/*", "application/json"], "sprite_animation@1"),
        "Generate sprite sheet"
    );
    assert_eq!(label(&["image/*"], "tile_sheet@1"), "Generate tile set");
    assert_eq!(label(&["application/json"], "tile_map@1"), "Generate map");
    assert_eq!(label(&["image/*"], "image@1"), "Generate picture");
    assert_eq!(label(&["application/json"], "data@1"), "Make made");
    assert_eq!(label(&["application/json"], "nothing@1"), "Make made");
}

#[test]
fn a_form_is_told_the_component_each_of_its_pieces_chose() {
    let pieces = vec![
        text("name"),
        shown_by(
            field("summary", DataType::LongText),
            "text.area",
            json!({"rows": {"min": 2, "max": 6}}),
        ),
        shown_by(
            choice("status", &["draft", "final"]),
            "choice",
            json!({"as": "dropdown"}),
        ),
        // One that chose what can't show its data, or what is no
        // component, is told the one its data gets.
        shown_by(
            field("count", DataType::Number { whole: true }),
            "toggle",
            json!({}),
        ),
        shown_by(text("line"), "sparkle", json!({})),
        shown_by(
            field("due", DataType::Date { time: true }),
            "date",
            json!({}),
        ),
        shown_by(field("accent", DataType::Color), "color", json!({})),
        shown_by(field("source", DataType::Url), "url", json!({})),
    ];
    let mut model = ArrangeModel {
        kinds: vec![kind("note", "Note", pieces)],
        ..ArrangeModel::default()
    };
    let spec = compiled(&automatic(&model.kinds[0], &model), &model);
    let form = part(&spec, "note_form");
    assert_eq!(
        form.props["shown"],
        json!({
            "name": {"component": "text.line"},
            "summary": {"component": "text.area", "options": {"rows": {"min": 2, "max": 6}}},
            "status": {"component": "choice", "options": {"as": "dropdown"}},
            "count": {"component": "number"},
            "line": {"component": "text.line"},
            "due": {"component": "date"},
            "accent": {"component": "color"},
            "source": {"component": "url"}
        })
    );
    // A card is told the same.
    let card = arrangement("id: notes\ntitle: Notes\nareas:\n  - item: note\n    as: card\n");
    let spec = compiled(&card, &model);
    assert_eq!(
        part(&spec, "note_form").props["shown"]["status"],
        json!({"component": "choice", "options": {"as": "dropdown"}})
    );
    // With nothing chosen the form is told the component each piece's
    // data gets, so what the form does by default is the arrangement's.
    for piece in &mut model.kinds[0].pieces {
        piece.shown = None;
    }
    let spec = compiled(&automatic(&model.kinds[0], &model), &model);
    let told = &part(&spec, "note_form").props["shown"];
    assert_eq!(told["summary"], json!({"component": "text.area"}));
    assert_eq!(told["status"], json!({"component": "choice"}));
    assert_eq!(told.as_object().map(serde_json::Map::len), Some(8));
}

#[test]
fn code_that_names_no_language_is_told_it_has_none() {
    let catalog = Catalog::builtin();
    let code = |options: Value| {
        let piece = shown_by(field("script", DataType::LongText), "text.code", options);
        Value::Object(shown::options(&piece, "view.text_doc", &catalog))
    };
    // No language is plain text, never read as prose; one it names is kept.
    assert_eq!(code(json!({})), json!({"language": NO_LANGUAGE}));
    assert_eq!(
        code(json!({"language": "rust"})),
        json!({"language": "rust"})
    );
    // A document says no language, and code on another view is not told.
    let doc = shown_by(field("words", DataType::LongText), "text.doc", json!({}));
    assert!(shown::options(&doc, "view.text_doc", &catalog).is_empty());
    let picture = shown_by(file("art", &["image/png"], ""), "text.code", json!({}));
    assert!(shown::options(&picture, "view.image_canvas", &catalog).is_empty());
}

#[test]
fn a_document_s_rows_reach_its_view_as_a_least_and_a_most() {
    let catalog = Catalog::builtin();
    let given = |rows: Value| {
        let piece = shown_by(
            field("words", DataType::LongText),
            "text.doc",
            json!({"rows": rows}),
        );
        Value::Object(shown::options(&piece, "view.text_doc", &catalog))
    };
    assert_eq!(
        given(json!({"min": 3, "max": 9})),
        json!({"rows": {"min": 3, "max": 9}})
    );
    // What is no least and most is not passed on.
    assert_eq!(given(json!({"min": 0})), json!({}));
    assert_eq!(given(json!({"tall": true})), json!({}));
    assert_eq!(given(json!(9)), json!({}));
}

/// Tasks that move through stages, with a priority beside the stage.
fn tasks() -> ArrangeModel {
    ArrangeModel {
        kinds: vec![
            kind(
                "task",
                "Task",
                vec![
                    text("title"),
                    choice("stage", &["todo", "doing", "done"]),
                    choice("priority", &["low", "high"]),
                    text("owner"),
                    field("estimate", DataType::Number { whole: false }),
                    field("notes", DataType::LongText),
                    field("order", DataType::Number { whole: true }),
                ],
            ),
            kind(
                "note",
                "Note",
                // Its `order` is no number: nothing to order cards by.
                vec![
                    text("heading"),
                    choice("status", &["draft", "final"]),
                    field("order", DataType::LongText),
                ],
            ),
            kind("page", "Page", vec![text("title"), text("stage")]),
        ],
        ..ArrangeModel::default()
    }
}

#[test]
fn a_board_is_cards_in_columns_by_a_choice_piece_that_a_drag_sets() {
    let board = arrangement(
        "{id: tasks, title: Tasks, areas: [{list: task, as: board, by: stage}, {item: task}]}",
    );
    let spec = compiled(&board, &tasks());
    let list = part(&spec, "task_list");
    assert_eq!(list.component.as_deref(), Some("view.board"));
    // Told to show nothing, a card has the kind's first two short pieces
    // under its name, and never the piece the columns are, nor its place.
    assert_eq!(
        Value::Object(list.props.clone()),
        json!({"by": "stage", "caption": "title", "fields": ["priority", "owner"],
               "order": "order"})
    );
    // The kind keeps an order, so its cards drag into another.
    assert_eq!(
        packs(list),
        ["ctl.select", "ctl.field_edit", "ctl.create", "ctl.arrange"]
    );
    assert_eq!(list.controllers[0].param_str("into"), Some("task"));
    assert_eq!(list.controllers[1].params["fields"], json!(["stage"]));
    assert_eq!(list.controllers[3].param_str("field"), Some("order"));
    // A board is no narrow list: it shares the row evenly.
    assert_eq!(spec.layout.to_value()["split"]["ratio"], json!(0.5));

    // The pieces it is told to show, the first two that fit on a card.
    let told = arrangement(
        "{id: tasks, title: Tasks, areas: [{list: task, as: board, by: priority, \
         show: [title, notes, estimate, stage, owner]}]}",
    );
    let spec = compiled(&told, &tasks());
    let list = part(&spec, "task_list");
    assert_eq!(
        Value::Object(list.props.clone()),
        json!({"by": "priority", "caption": "title", "fields": ["estimate", "stage"],
               "order": "order"})
    );
    // Nothing follows its pick, so it picks nothing; a drag still sets.
    assert_eq!(packs(list), ["ctl.field_edit", "ctl.create", "ctl.arrange"]);

    // A kind with one choice piece needs no `by`, and one with nothing
    // else short and no order has a card of its name alone.
    let only = arrangement("{id: notes, title: Notes, areas: [{list: note, as: board}]}");
    let spec = compiled(&only, &tasks());
    assert_eq!(
        Value::Object(part(&spec, "note_list").props.clone()),
        json!({"by": "status", "caption": "heading"})
    );
    // With no order to write a place into, its cards only change column.
    assert_eq!(
        packs(part(&spec, "note_list")),
        ["ctl.field_edit", "ctl.create"]
    );
    // `by` on any other list is left unread.
    let table = arrangement("{id: notes, title: Notes, areas: [{list: note, by: nothing}]}");
    let spec = compiled(&table, &tasks());
    assert_eq!(
        part(&spec, "note_list").component.as_deref(),
        Some("view.table")
    );
}

#[test]
fn a_board_with_no_choice_piece_to_go_by_says_which_there_are() {
    let wrong = |area: &str| {
        let yaml = format!("{{id: b, title: B, areas: [{area}]}}");
        problems(&arrangement(&yaml), &tasks())
    };
    assert_eq!(
        wrong("{list: task, as: board}"),
        [
            "areas[0]: `as: board` needs `by:` naming the choice piece its columns are the values \
          of; `task`'s choice pieces are stage, priority"
        ]
    );
    assert_eq!(
        wrong("{list: task, as: board, by: owner}"),
        [
            "areas[0]: `by: owner` is a short text, and a board's columns are the values of a \
          choice piece; `task`'s choice pieces are stage, priority"
        ]
    );
    assert_eq!(
        wrong("{list: task, as: board, by: phase}"),
        ["areas[0]: `task` has no piece `phase`; `task`'s choice pieces are stage, priority"]
    );
    assert_eq!(
        wrong("{list: page, as: board}"),
        [
            "areas[0]: `as: board` needs `by:` naming the choice piece its columns are the values \
          of; `page`'s choice pieces are none: give it one (a status, a stage), or show it `as: \
          table`"
        ]
    );
}

/// A review's findings, each with the year it was made and what it
/// measured, and its sources, which measure nothing.
fn measures() -> ArrangeModel {
    ArrangeModel {
        kinds: vec![
            kind(
                "finding",
                "Finding",
                vec![
                    text("claim"),
                    field("year", DataType::Number { whole: true }),
                    field("effect", DataType::Number { whole: false }),
                    field("cost", DataType::Number { whole: false }),
                    choice("confidence", &["low", "high"]),
                    field("argument", DataType::LongText),
                    link("sources", "source", true),
                ],
            ),
            kind("source", "Source", vec![text("title"), text("authors")]),
            kind(
                "sample",
                "Sample",
                vec![field("weight", DataType::Number { whole: false })],
            ),
        ],
        ..ArrangeModel::default()
    }
}

#[test]
fn a_chart_plots_number_pieces_across_the_items() {
    let chart = arrangement(
        "{id: effects, title: Effects, areas: [{list: finding, as: chart, x: year, \
         y: [effect, cost], kind: scatter}, {item: finding}]}",
    );
    let spec = compiled(&chart, &measures());
    let list = part(&spec, "finding_list");
    assert_eq!(list.component.as_deref(), Some("view.chart"));
    assert_eq!(
        Value::Object(list.props.clone()),
        json!({"kind": "scatter", "x": "year", "y": ["effect", "cost"]})
    );
    // A click on a mark picks its item, and a chart is no narrow list.
    assert_eq!(packs(list), ["ctl.select", "ctl.create"]);
    assert_eq!(spec.layout.to_value()["split"]["ratio"], json!(0.5));

    // Told nothing: each item by what names it, the kind's first number.
    let bare = arrangement("{id: effects, title: Effects, areas: [{list: finding, as: chart}]}");
    let spec = compiled(&bare, &measures());
    assert_eq!(
        Value::Object(part(&spec, "finding_list").props.clone()),
        json!({"x": "claim", "y": ["year"]})
    );
    // Along a number, the first other number is plotted; an empty `y`
    // is as none.
    let along = arrangement(
        "{id: effects, title: Effects, areas: [{list: finding, as: chart, x: year, y: [], \
         kind: bar}]}",
    );
    let spec = compiled(&along, &measures());
    assert_eq!(
        Value::Object(part(&spec, "finding_list").props.clone()),
        json!({"kind": "bar", "x": "year", "y": ["effect"]})
    );
    // A kind nothing names has no x: each item is called by its id.
    let unnamed = arrangement("{id: weights, title: Weights, areas: [{list: sample, as: chart}]}");
    let spec = compiled(&unnamed, &measures());
    assert_eq!(
        Value::Object(part(&spec, "sample_list").props.clone()),
        json!({"y": ["weight"]})
    );
    // The keys are left unread by any other list.
    let table = arrangement(
        "{id: effects, title: Effects, areas: [{list: finding, x: no, y: [no], kind: no}]}",
    );
    let spec = compiled(&table, &measures());
    assert_eq!(
        part(&spec, "finding_list").component.as_deref(),
        Some("view.table")
    );
    assert_eq!(CHART_KINDS, ["line", "bar", "scatter"]);
    assert_eq!(
        component("chart").unwrap().options[2].choices,
        CHART_KINDS.as_slice()
    );
}

#[test]
fn a_chart_with_nothing_to_plot_says_which_pieces_would_do() {
    let wrong = |area: &str| {
        let yaml = format!("{{id: c, title: C, areas: [{area}]}}");
        problems(&arrangement(&yaml), &measures())
    };
    assert_eq!(
        wrong("{list: finding, as: chart, x: argument, y: [claim, efect], kind: pie}"),
        [
            "areas[0]: `kind: pie` is not a way to draw a chart; use line, bar or scatter",
            "areas[0]: `x: argument` is a long text, and a chart's x axis is a short piece (a \
             line of text, a number, a choice); `finding` has claim, year, effect, cost, \
             confidence",
            "areas[0]: `y: claim` is a short text, and a chart plots number pieces; `finding`'s \
             number pieces are year, effect, cost",
            "areas[0]: `finding` has no piece `efect`; `finding`'s number pieces are year, \
             effect, cost",
        ]
    );
    assert_eq!(
        wrong("{list: finding, as: chart, x: when}"),
        [
            "areas[0]: `finding` has no piece `when` for a chart's x axis; its short pieces are \
          claim, year, effect, cost, confidence"
        ]
    );
    assert_eq!(
        wrong("{list: source, as: chart}"),
        [
            "areas[0]: `as: chart` needs a number piece to plot (`y:`); `source`'s number pieces \
          are none: give it one, or show it `as: table`"
        ]
    );
    // Its only number is its x: nothing is left to plot.
    assert_eq!(
        wrong("{list: sample, as: chart, x: weight}"),
        [
            "areas[0]: `as: chart` needs a number piece to plot (`y:`); `sample`'s number pieces \
          are weight"
        ]
    );
    assert_eq!(
        wrong("{list: sample, as: chart, x: when, y: [what]}"),
        [
            "areas[0]: `sample` has no piece `when` for a chart's x axis; its short pieces are \
             weight",
            "areas[0]: `sample` has no piece `what`; `sample`'s number pieces are weight",
        ]
    );
}

#[test]
fn a_piece_that_asks_to_be_edited_compiles_to_a_panel_that_validates() {
    let art = shown_by(
        file("art", &["image/png"], ""),
        "image",
        json!({"edit": true}),
    );
    let map = shown_by(
        file("map", &["application/json"], "tile_map@1"),
        "grid",
        json!({"paint": false}),
    );
    let model = ArrangeModel {
        kinds: vec![kind("card", "Card", vec![text("name"), art, map])],
        ..ArrangeModel::default()
    };
    let spec = compiled(&automatic(&model.kinds[0], &model), &model);
    assert_eq!(
        packs(part(&spec, "card_art")),
        ["ctl.pixel_edit", "ctl.navigate"]
    );
    assert_eq!(packs(part(&spec, "card_map")), ["ctl.navigate"]);
}

#[test]
fn a_piece_whose_part_is_dragged_out_compiles_to_a_panel_that_validates() {
    let select = json!({"select": true});
    let art = shown_by(file("art", &["image/png"], ""), "image", select.clone());
    let sound = shown_by(file("sound", &["audio/wav"], ""), "audio", select.clone());
    let clip = shown_by(file("clip", &["video/mp4"], ""), "video", select);
    let model = ArrangeModel {
        kinds: vec![kind("card", "Card", vec![text("name"), art, sound, clip])],
        agents: vec![agent(
            "maker",
            "Maker",
            &[("card", "art"), ("card", "sound"), ("card", "clip")],
        )],
        ..ArrangeModel::default()
    };
    let spec = compiled(&automatic(&model.kinds[0], &model), &model);
    assert_eq!(
        packs(part(&spec, "card_art")),
        ["ctl.select_region", "ctl.navigate", "ctl.invoke"]
    );
    assert_eq!(
        packs(part(&spec, "card_sound")),
        ["ctl.select_region", "ctl.transport", "ctl.invoke"]
    );
    assert_eq!(
        packs(part(&spec, "card_clip")),
        ["ctl.select_region", "ctl.transport", "ctl.invoke"]
    );
    let slices: Vec<Option<&str>> = ["card_art", "card_sound", "card_clip"]
        .iter()
        .map(|slot| part(&spec, slot).controllers[2].param_str("slice"))
        .collect();
    assert_eq!(
        slices,
        [
            Some("$card_art_part"),
            Some("$card_sound_part"),
            Some("$card_clip_part")
        ]
    );
}
