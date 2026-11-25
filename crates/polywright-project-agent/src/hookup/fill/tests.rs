use std::collections::BTreeMap;

use leviath_core::mime::{Blob, MimeType};
use panel_spec::path::ProjectPath;
use polywright_context::testing::Seed;
use polywright_core::ItemId;
use polywright_core::item::ItemRef;
use polywright_core::kind::KindId;
use polywright_core::manifest::ProjectManifest;
use polywright_core::store::{FsStateStore, StateStore};
use serde_json::json;

use super::*;
use crate::hookup::tests::{
    artifact, catalog, choice, file, frame_artist, input, kind_id, list, make_image, movie,
};

/// A movie project on disk: its kinds, and a folder for items and files.
struct World {
    temp: tempfile::TempDir,
    items: FsStateStore,
    catalog: KindCatalog,
    registry: MimeRegistry,
}

impl World {
    fn new() -> Self {
        Self::with(movie())
    }

    fn with(catalog: KindCatalog) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let items = FsStateStore::new(temp.path());
        items.init(&ProjectManifest::named("movie")).unwrap();
        Self {
            temp,
            items,
            catalog,
            registry: MimeRegistry::builtin(),
        }
    }

    fn project(&self) -> Project<'_> {
        Project {
            catalog: &self.catalog,
            registry: &self.registry,
            store: &self.items,
            root: self.temp.path(),
        }
    }

    /// The file at `path` holding `bytes`, as the part filling `slot`,
    /// recorded as `mime`.
    fn part(&self, slot: &str, path: &str, mime: &str, bytes: &[u8]) -> PartRef {
        let on_disk = self.temp.path().join(path);
        std::fs::create_dir_all(on_disk.parent().unwrap()).unwrap();
        std::fs::write(on_disk, bytes).unwrap();
        self.record(slot, path, mime, bytes)
    }

    /// A part's record alone, with no file behind it.
    fn record(&self, slot: &str, path: &str, mime: &str, bytes: &[u8]) -> PartRef {
        let blob = Blob::new(MimeType::parse(mime).unwrap(), bytes.to_vec());
        PartRef::describe(slot, ProjectPath::new(path).unwrap(), &blob, &self.registry)
    }

    /// Save the item `key` (`kind/id`) with `fields`, `parts` and links
    /// (each a link's name and the item linked).
    fn item(
        &self,
        key: &str,
        fields: serde_json::Value,
        parts: Vec<PartRef>,
        links: &[(&str, &str)],
    ) -> ItemKey {
        let key = ItemKey::parse(key).unwrap();
        let mut item = ItemRecord::new(key.kind.clone(), key.id.clone());
        item.fields = fields.as_object().unwrap().clone();
        item.parts = parts;
        item.refs = links
            .iter()
            .map(|(name, to)| {
                let to = ItemKey::parse(to).unwrap();
                ItemRef {
                    name: (*name).to_owned(),
                    kind: to.kind,
                    id: to.id,
                }
            })
            .collect();
        self.items.save_item(&item).unwrap();
        key
    }

    /// The story so far: a beat with three characters, and a frame of it.
    fn story(&self) -> ItemKey {
        self.item(
            "character/mira",
            json!({"name": "Mira", "order": 2, "aliases": ["M", "", "Keeper"]}),
            vec![
                self.part("reference", "character/mira.png", "image/png", b"mira"),
                self.part("poses", "character/mira-1.png", "image/png", b"one"),
                self.part("poses", "character/mira-2.png", "image/png", b"two"),
                self.part(
                    "bio",
                    "character/mira.txt",
                    "text/plain",
                    b"Keeps the light.\n",
                ),
            ],
            &[],
        );
        self.item(
            "character/zed",
            json!({"name": "Zed", "order": 1, "traits": {"kind": "gull", "age": null}}),
            vec![self.part("reference", "character/zed.png", "image/png", b"zed")],
            &[],
        );
        self.item(
            "character/ann",
            json!({"name": "Ann"}),
            vec![self.part("reference", "other/mira.png", "image/png", b"ann")],
            &[],
        );
        self.item("location/cove", json!({"name": "The cove"}), vec![], &[]);
        self.item(
            "beat/b1",
            json!({
                "title": "Dawn", "order": 1, "summary": "The keeper wakes.", "mood": "tense",
                "final": true, "cues": [{"at": 0, "what": "wave"}, {"at": 4}],
            }),
            vec![self.part(
                "screenplay",
                "beat/b1.md",
                "text/markdown",
                b"INT. LIGHTHOUSE\n",
            )],
            &[
                ("characters", "character/mira"),
                ("characters", "character/zed"),
            ],
        );
        self.item(
            "frame/f1",
            json!({"title": "Opening", "order": 1, "shot": "Wide on the cove."}),
            vec![self.part("picture", "frame/f1.png", "image/png", b"old")],
            &[
                ("beat", "beat/b1"),
                ("characters", "character/ann"),
                ("characters", "character/mira"),
                ("characters", "character/ghost"),
                ("characters", "character/zed"),
                ("location", "location/cove"),
            ],
        )
    }
}

fn text(value: &str) -> InputValue {
    InputValue::Text(value.to_owned())
}

fn texts(values: &[&str]) -> InputValue {
    InputValue::List(values.iter().map(|value| text(value)).collect())
}

fn record(fields: &[(&str, InputValue)]) -> InputValue {
    let fields: BTreeMap<String, InputValue> = fields
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    InputValue::Record(fields)
}

fn wires<T: From<PieceRef>>(pairs: &[(&str, &str)]) -> BTreeMap<String, T> {
    pairs
        .iter()
        .map(|(name, at)| ((*name).to_owned(), at.parse::<PieceRef>().unwrap().into()))
        .collect()
}

fn values(filled: &Filled) -> Vec<(&str, &InputValue)> {
    filled
        .inputs
        .iter()
        .map(|input| (input.name.as_str(), &input.value))
        .collect()
}

#[test]
fn the_frame_artist_is_handed_its_frames_pieces_in_order() {
    let world = World::new();
    let frame = world.story();
    let asked = Asked {
        note: Some("At dusk."),
        task: Some("unused: the shot fills the task"),
        focus: Some("unused: the block declares no focus"),
    };
    let filled = fill(
        &frame_artist(),
        &make_image(),
        &world.project(),
        &frame,
        &asked,
    )
    .unwrap();
    let spec = record(&[
        ("piece", text("picture")),
        ("contract", text("image@1")),
        (
            "spec",
            InputValue::from_json(
                &world
                    .catalog
                    .part_spec("frame", "picture", &Default::default())
                    .unwrap()
                    .unwrap()
                    .spec,
            )
            .unwrap(),
        ),
    ]);
    // Zed says he comes first, Mira second; Ann says nothing and comes
    // after them; the character with no record is passed over. Ann's file
    // shares its name with Mira's.
    let references = texts(&["zed.png", "mira.png", "mira-2.png"]);
    assert_eq!(
        values(&filled),
        [
            ("task", &text("Wide on the cove.")),
            (
                "instructions",
                &text("Wide cinematic frames, muted palette.")
            ),
            ("context", &text("The keeper wakes.")),
            ("spec", &spec),
            ("note", &text("At dusk.")),
            ("references", &references),
        ]
    );
    let zed = &filled.files[0];
    assert_eq!(
        *zed,
        FilledFile {
            name: "zed.png".to_owned(),
            input: "references".to_owned(),
            path: "character/zed.png".to_owned(),
            mime: "image/png".to_owned(),
            size: 3,
            sha256: zed.sha256.clone(),
            region: Some("references".to_owned()),
            content: FileContent::Project,
            caption: "character/zed: its reference".to_owned(),
        }
    );
    assert_eq!(zed.sha256.len(), 64);
    let paths: Vec<&str> = filled.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(
        paths,
        ["character/zed.png", "character/mira.png", "other/mira.png"]
    );
    assert_eq!(filled.left_out, vec![]);
    // Filling again gives the same.
    let again = fill(
        &frame_artist(),
        &make_image(),
        &world.project(),
        &frame,
        &asked,
    )
    .unwrap();
    assert_eq!(again, filled);
}

#[test]
fn each_piece_becomes_the_value_its_input_takes() {
    let world = World::new();
    world.story();
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![
            input("title", InputKind::Text, true),
            input("order", InputKind::Int, true),
            input("ratio", InputKind::Float, true),
            input("final", InputKind::Bool, true),
            input("mood", choice(&["calm", "tense"]), true),
            input("order_said", InputKind::Text, true),
            input("final_said", InputKind::Text, true),
            input("cues", list(InputKind::Record), true),
            input("names", list(InputKind::Text), true),
            input("aliases", list(InputKind::Text), true),
            input("traits", list(InputKind::Record), true),
            input("poses", list(file(&[])), true),
            input("paths", list(InputKind::Path), true),
            input("script", InputKind::Text, true),
            input("script_path", InputKind::Path, true),
            input("bios", list(InputKind::Text), true),
            input("unwired", InputKind::Text, false),
            input("focus", InputKind::Text, false),
            input("spec", InputKind::Record, false),
            input("task", InputKind::Int, false),
        ],
        artifacts: vec![artifact("document", "text/markdown", false)],
        answer_fields: Vec::new(),
    };
    let mut hookup = Hookup::new("probe", "Probe", "probe", kind_id("beat"));
    hookup.inputs = wires(&[
        ("title", "beat.title"),
        ("order", "beat.order"),
        ("ratio", "beat.order"),
        ("final", "beat.final"),
        ("mood", "beat.mood"),
        ("order_said", "beat.order"),
        ("final_said", "beat.final"),
        ("cues", "beat.cues"),
        ("names", "beat.characters.name"),
        ("aliases", "beat.characters.aliases"),
        ("traits", "beat.characters.traits"),
        ("poses", "beat.characters.poses"),
        ("paths", "beat.characters.reference"),
        ("script", "beat.screenplay"),
        ("script_path", "beat.screenplay"),
        ("bios", "beat.characters.bio"),
    ]);
    // The document lands on a slot with no contract, so there is no spec.
    hookup.outputs = wires(&[("document", "beat.screenplay")]);
    let beat = ItemKey::parse("beat/b1").unwrap();
    let asked = Asked {
        focus: Some("The opening."),
        task: Some("not a number, so not for a whole-number `task`"),
        note: None,
    };
    let filled = fill(&hookup, &shape, &world.project(), &beat, &asked).unwrap();
    let cue = |fields: &[(&str, InputValue)]| record(fields);
    assert_eq!(
        values(&filled),
        [
            ("title", &text("Dawn")),
            ("order", &InputValue::Int(1)),
            ("ratio", &InputValue::Float(1.0)),
            ("final", &InputValue::Bool(true)),
            ("mood", &text("tense")),
            ("order_said", &text("1")),
            ("final_said", &text("true")),
            (
                "cues",
                &InputValue::List(vec![
                    cue(&[("at", InputValue::Int(0)), ("what", text("wave"))]),
                    cue(&[("at", InputValue::Int(4))]),
                ])
            ),
            ("names", &texts(&["Zed", "Mira"])),
            // Zed has none; Mira's blank one is left out.
            ("aliases", &texts(&["M", "Keeper"])),
            // Zed's own, without its null; Mira's is her kind's default.
            (
                "traits",
                &InputValue::List(vec![
                    cue(&[("kind", text("gull"))]),
                    cue(&[("kind", text("human"))]),
                ])
            ),
            ("poses", &texts(&["mira-1.png", "mira-2.png"])),
            (
                "paths",
                &texts(&["character/zed.png", "character/mira.png"])
            ),
            ("script", &text("INT. LIGHTHOUSE\n")),
            ("script_path", &text("beat/b1.md")),
            ("bios", &texts(&["Keeps the light.\n"])),
            ("focus", &text("The opening.")),
        ]
    );
    // Only `file` inputs attach; paths and text are read in place.
    let attached: Vec<(&str, &str)> = filled
        .files
        .iter()
        .map(|file| (file.input.as_str(), file.path.as_str()))
        .collect();
    assert_eq!(
        attached,
        [
            ("poses", "character/mira-1.png"),
            ("poses", "character/mira-2.png")
        ]
    );
    assert_eq!(filled.files[0].region, None);
}

#[test]
fn a_list_piece_of_the_item_itself_gives_its_values() {
    let world = World::new();
    world.story();
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![
            input("aliases", list(InputKind::Text), false),
            input("traits", list(InputKind::Record), false),
            input("poses", list(file(&["image/*"])), false),
            input("pose_paths", list(InputKind::Path), false),
            input("bio", InputKind::Text, false),
            input("voice", file(&["audio/*"]), false),
        ],
        ..BlueprintShape::default()
    };
    let mut hookup = Hookup::new("probe", "Probe", "probe", kind_id("character"));
    hookup.inputs = wires(&[
        ("aliases", "character.aliases"),
        ("traits", "character.traits"),
        ("poses", "character.poses"),
        ("pose_paths", "character.poses"),
        ("bio", "character.bio"),
        ("voice", "character.voice"),
    ]);
    let fill_for = |key: &str| {
        let key = ItemKey::parse(key).unwrap();
        fill(&hookup, &shape, &world.project(), &key, &Asked::default()).unwrap()
    };
    let mira = fill_for("character/mira");
    assert_eq!(
        values(&mira),
        [
            ("aliases", &texts(&["M", "Keeper"])),
            // A data piece holding one record gives a list of one.
            (
                "traits",
                &InputValue::List(vec![record(&[("kind", text("human"))])])
            ),
            ("poses", &texts(&["mira-1.png", "mira-2.png"])),
            (
                "pose_paths",
                &texts(&["character/mira-1.png", "character/mira-2.png"])
            ),
            ("bio", &text("Keeps the light.\n")),
        ]
    );
    // An item with nothing in a piece leaves its input out.
    let ann = fill_for("character/ann");
    assert_eq!(
        values(&ann),
        [(
            "traits",
            &InputValue::List(vec![record(&[("kind", text("human"))])])
        )]
    );
    assert_eq!(ann.files, vec![]);
}

#[test]
fn a_run_is_refused_with_every_problem_said() {
    let world = World::new();
    let frame = world.story();
    let project = world.project();
    let shape = make_image();
    let asked = Asked::default();
    let refused = |hookup: &Hookup, key: &str, asked: &Asked<'_>| {
        let key = ItemKey::parse(key).unwrap();
        fill(hookup, &shape, &project, &key, asked).unwrap_err()
    };
    // An unsound hookup: the check's own words.
    let mut unsound = frame_artist();
    unsound.outputs.clear();
    assert_eq!(
        refused(&unsound, "frame/f1", &asked),
        [
            "the artifact `image` (image/png) lands on no piece: name a file piece of `frame` for \
          it in [outputs]"
        ]
    );
    assert_eq!(
        refused(&frame_artist(), "beat/b1", &asked),
        ["the agent `frame-artist` works on `frame` items, and beat/b1 is a `beat`"]
    );
    assert_eq!(
        refused(&frame_artist(), "frame/nope", &asked),
        ["There is no item frame/nope in this project."]
    );
    // A frame with no shot: the request stands in, and without one the
    // required input has nothing.
    world.item("frame/f2", json!({"shot": "  "}), vec![], &[]);
    let request = Asked {
        task: Some("Draw the cove."),
        ..asked
    };
    let key = ItemKey::parse("frame/f2").unwrap();
    let filled = fill(&frame_artist(), &shape, &project, &key, &request).unwrap();
    assert_eq!(
        values(&filled)[..2],
        [
            ("task", &text("Draw the cove.")),
            (
                "instructions",
                &text("Wide cinematic frames, muted palette.")
            ),
        ]
    );
    let blank = Asked {
        task: Some(" "),
        ..asked
    };
    assert_eq!(
        refused(&frame_artist(), "frame/f2", &blank),
        ["frame/f2 has nothing in `frame.shot` for the required input `task`"]
    );
    let mut unwired = frame_artist();
    unwired.inputs.remove("task");
    assert_eq!(
        refused(&unwired, "frame/f2", &asked),
        [
            "the required input `task` has no value for this run, and no piece of frame/f2 is \
          wired to it"
        ]
    );
    // Records that can't be read: the picked item's, and a linked one's.
    let items = world.temp.path().join(".polywright/items");
    std::fs::write(items.join("character/zed.yaml"), "{ not yaml").unwrap();
    let problems = refused(&frame_artist(), "frame/f1", &asked);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("PolyWright couldn't read the item character/zed: "),
        "{problems:?}"
    );
    std::fs::write(items.join("frame/f1.yaml"), "{ not yaml").unwrap();
    let problems = refused(&frame_artist(), "frame/f1", &asked);
    assert!(
        problems[0].starts_with("PolyWright couldn't read the item frame/f1: "),
        "{problems:?}"
    );
    assert_eq!(frame.to_string(), "frame/f1");
}

#[test]
fn a_piece_holding_what_its_input_cant_take_is_a_problem() {
    let world = World::new();
    world.item(
        "beat/odd",
        json!({"order": "three", "mood": "wild", "cues": [{"at": 1}, 7, null]}),
        vec![],
        &[],
    );
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![
            input("order", InputKind::Int, false),
            input("mood", choice(&["calm", "tense"]), false),
            input("cues", list(InputKind::Record), false),
            input("title", InputKind::Text, false),
        ],
        ..BlueprintShape::default()
    };
    let mut hookup = Hookup::new("probe", "Probe", "probe", kind_id("beat"));
    hookup.inputs = wires(&[
        ("order", "beat.order"),
        ("mood", "beat.mood"),
        ("cues", "beat.cues"),
        ("title", "beat.title"),
    ]);
    let key = ItemKey::parse("beat/odd").unwrap();
    assert_eq!(
        fill(&hookup, &shape, &world.project(), &key, &Asked::default()).unwrap_err(),
        [
            "beat/odd holds \"three\" in `order`, and the input `order` takes a whole number",
            "beat/odd holds \"wild\" in `mood`, and the input `mood` takes one of calm, tense",
            "beat/odd holds 7 in `cues`, and the input `cues` takes a record",
        ]
    );
}

#[test]
fn files_that_dont_go_with_the_run_are_left_out_and_listed() {
    let world = World::new();
    let folder = world.temp.path().join("character/dir.png");
    std::fs::create_dir_all(&folder).unwrap();
    let local = ".polywright/local/blobs/abc.png";
    let mut big = world.part("poses", "character/big.png", "image/png", b"big");
    big.blob.size = MAX_BYTES - 10;
    let mut second = world.part("poses", "character/second.png", "image/png", b"second");
    second.blob.size = 100;
    world.item(
        "character/kit",
        json!({"name": "Kit"}),
        vec![
            // A sound recorded where pictures go.
            world.part("poses", "character/hum.wav", "audio/wav", b"hum"),
            big,
            second,
            // Gone from the project: passed over.
            world.record("poses", "character/gone.png", "image/png", b"gone"),
            world.part("poses", "character/ok.png", "image/png", b"ok"),
            world.part("reference", local, "image/png", b"local"),
            world.record("bio", "character/dir.png", "text/plain", b""),
            world.record("voice", "character/gone.wav", "audio/wav", b""),
        ],
        &[],
    );
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![
            input("poses", list(file(&["image/*"])), false),
            input("reference", file(&[]), false),
            input("reference_path", InputKind::Path, false),
            input("bio", InputKind::Text, false),
            input("voice", file(&[]), false),
        ],
        ..BlueprintShape::default()
    };
    let mut hookup = Hookup::new("probe", "Probe", "probe", kind_id("character"));
    hookup.inputs = wires(&[
        ("poses", "character.poses"),
        ("reference", "character.reference"),
        ("reference_path", "character.reference"),
        ("bio", "character.bio"),
        ("voice", "character.voice"),
    ]);
    let key = ItemKey::parse("character/kit").unwrap();
    let filled = fill(&hookup, &shape, &world.project(), &key, &Asked::default()).unwrap();
    assert_eq!(
        values(&filled),
        [
            ("poses", &texts(&["big.png", "ok.png"])),
            ("reference", &text("abc.png")),
        ]
    );
    // A file kept on this machine alone goes as its bytes.
    assert_eq!(
        filled.files[2].content,
        FileContent::Bytes(b"local".to_vec())
    );
    assert_eq!(filled.files[2].path, local);
    let left: Vec<(&str, &str, &str)> = filled
        .left_out
        .iter()
        .map(|left| (left.input.as_str(), left.path.as_str(), left.why.as_str()))
        .collect();
    let unread = &filled.left_out[3].why;
    assert!(unread.starts_with("it couldn't be read ("), "{unread}");
    assert_eq!(
        left,
        [
            (
                "poses",
                "character/hum.wav",
                "it is audio/wav, and the input takes image/*"
            ),
            (
                "poses",
                "character/second.png",
                "at most 8 MB of files go with one run"
            ),
            (
                "reference_path",
                local,
                "it is kept on this machine alone, so it is not in the run's copy of the project"
            ),
            ("bio", "character/dir.png", unread.as_str()),
        ]
    );
    // A local file that can't be read is left out too, and a required
    // input it leaves empty says so.
    let on_disk = world.temp.path().join(local);
    std::fs::remove_file(&on_disk).unwrap();
    std::fs::create_dir_all(&on_disk).unwrap();
    let mut required = shape.clone();
    required.inputs[1].required = true;
    let problems = fill(
        &hookup,
        &required,
        &world.project(),
        &key,
        &Asked::default(),
    )
    .unwrap_err();
    assert_eq!(problems.len(), 1, "{problems:?}");
    let expected = format!(
        "character/kit has nothing in `character.reference` for the required input `reference`: \
         {local} was left out, since it couldn't be read ("
    );
    assert!(problems[0].starts_with(&expected), "{problems:?}");
}

#[test]
fn at_most_sixteen_files_go_with_one_run_each_under_its_own_name() {
    let world = World::new();
    let poses: Vec<PartRef> = (0..MAX_FILES + 2)
        .map(|n| world.part("poses", &format!("poses/{n}/pose"), "image/png", b"p"))
        .collect();
    world.item("character/many", json!({}), poses, &[]);
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![input("poses", list(file(&["image/*"])), true)],
        ..BlueprintShape::default()
    };
    let mut hookup = Hookup::new("probe", "Probe", "probe", kind_id("character"));
    hookup.inputs = wires(&[("poses", "character.poses")]);
    let key = ItemKey::parse("character/many").unwrap();
    let filled = fill(&hookup, &shape, &world.project(), &key, &Asked::default()).unwrap();
    let names: Vec<&str> = filled.files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names.len(), MAX_FILES);
    assert_eq!(names[..3], ["pose", "pose-2", "pose-3"]);
    assert_eq!(names[MAX_FILES - 1], "pose-16");
    let left: Vec<(&str, &str)> = filled
        .left_out
        .iter()
        .map(|left| (left.path.as_str(), left.why.as_str()))
        .collect();
    assert_eq!(
        left,
        [
            ("poses/16/pose", "at most 16 files go with one run"),
            ("poses/17/pose", "at most 16 files go with one run"),
        ]
    );
}

/// The pieces `texts` name, in order.
fn several(texts: &[&str]) -> InputPieces {
    let pieces = texts.iter().map(|text| text.parse().unwrap()).collect();
    InputPieces::new(pieces).unwrap()
}

#[test]
fn a_list_filled_from_several_pieces_gets_each_s_values_in_the_order_named() {
    let world = World::new();
    let frame = world.story();
    world.item(
        "location/cove",
        json!({"name": "The cove"}),
        vec![world.part("reference", "location/cove.png", "image/png", b"cove")],
        &[],
    );
    let mut hookup = frame_artist();
    hookup.inputs.insert(
        "references".to_owned(),
        several(&["frame.characters.reference", "frame.location.reference"]),
    );
    let filled = fill(
        &hookup,
        &make_image(),
        &world.project(),
        &frame,
        &Asked::default(),
    )
    .unwrap();
    // The cast in their order, then the location's one picture.
    let found = values(&filled)
        .into_iter()
        .find(|(name, _)| *name == "references");
    assert_eq!(
        found,
        Some((
            "references",
            &texts(&["zed.png", "mira.png", "mira-2.png", "cove.png"])
        ))
    );
    let paths: Vec<&str> = filled.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "character/zed.png",
            "character/mira.png",
            "other/mira.png",
            "location/cove.png"
        ]
    );
    // Named the other way round, the location comes first.
    hookup.inputs.insert(
        "references".to_owned(),
        several(&["frame.location.reference", "frame.characters.reference"]),
    );
    let filled = fill(
        &hookup,
        &make_image(),
        &world.project(),
        &frame,
        &Asked::default(),
    )
    .unwrap();
    let names: Vec<&str> = filled.files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["cove.png", "zed.png", "mira.png", "mira-2.png"]);
    // Text from a link to many, the item's own and one link away: each
    // in turn, a piece of one value giving one.
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![input("lines", list(InputKind::Text), true)],
        ..BlueprintShape::default()
    };
    let mut probe = Hookup::new("probe", "Probe", "probe", kind_id("frame"));
    probe.inputs.insert(
        "lines".to_owned(),
        several(&["frame.characters.name", "frame.title", "frame.beat.summary"]),
    );
    let filled = fill(&probe, &shape, &world.project(), &frame, &Asked::default()).unwrap();
    assert_eq!(
        values(&filled),
        [(
            "lines",
            &texts(&["Zed", "Mira", "Ann", "Opening", "The keeper wakes."])
        )]
    );
}

#[test]
fn a_list_of_several_pieces_is_held_to_one_run_s_files_and_says_what_it_left_out() {
    let world = World::new();
    let poses: Vec<PartRef> = (0..MAX_FILES)
        .map(|n| world.part("poses", &format!("poses/{n}/pose"), "image/png", b"p"))
        .collect();
    let mut parts = poses;
    parts.push(world.part("reference", "character/many.png", "image/png", b"r"));
    world.item("character/many", json!({}), parts, &[]);
    world.item("character/none", json!({}), Vec::new(), &[]);
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![input("pictures", list(file(&["image/*"])), true)],
        ..BlueprintShape::default()
    };
    let mut hookup = Hookup::new("probe", "Probe", "probe", kind_id("character"));
    hookup.inputs.insert(
        "pictures".to_owned(),
        several(&["character.poses", "character.reference"]),
    );
    let key = ItemKey::parse("character/many").unwrap();
    let filled = fill(&hookup, &shape, &world.project(), &key, &Asked::default()).unwrap();
    // The limit is the whole list's: the poses named first fill it, and
    // the reference after them is left out, and said.
    assert_eq!(filled.files.len(), MAX_FILES);
    assert_eq!(
        filled.left_out,
        [LeftOut {
            input: "pictures".to_owned(),
            path: "character/many.png".to_owned(),
            why: "at most 16 files go with one run".to_owned(),
        }]
    );
    // Nothing in any of them is said as the list of pieces it named.
    let none = ItemKey::parse("character/none").unwrap();
    let refused = fill(&hookup, &shape, &world.project(), &none, &Asked::default());
    assert_eq!(
        refused,
        Err(vec![
            "character/none has nothing in `[character.poses, character.reference]` for the \
             required input `pictures`"
                .to_owned()
        ])
    );
}

#[test]
fn the_spec_is_of_the_first_artifact_whose_slot_has_a_complete_one() {
    let kinds = catalog(vec![json!({
        "id": "hero", "name": "Hero",
        "fields": {"type": "object", "properties": {"name": {"type": "string"}}},
        "parts": [
            {"name": "notes", "accepts": ["text/plain"]},
            {
                "name": "portrait", "accepts": ["image/*"],
                "contract": "image@1", "spec": {"width": 64, "height": 64},
            },
        ],
    })]);
    let world = World::with(kinds);
    let key = world.item("hero/ada", json!({"name": "Ada"}), vec![], &[]);
    let odd = world.item("hero/odd", json!({"width": "wide"}), vec![], &[]);
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![input("spec", InputKind::Record, false)],
        artifacts: vec![
            artifact("unlanded", "image/png", false),
            artifact("notes", "text/plain", false),
            artifact("portrait", "image/png", false),
        ],
        answer_fields: Vec::new(),
    };
    let mut hookup = Hookup::new("probe", "Probe", "probe", KindId::new("hero").unwrap());
    hookup.outputs = wires(&[("notes", "hero.notes"), ("portrait", "hero.portrait")]);
    let filled = fill(&hookup, &shape, &world.project(), &key, &Asked::default()).unwrap();
    let InputValue::Record(spec) = &filled.inputs[0].value else {
        unreachable!("a spec is a record")
    };
    assert_eq!(spec.get("piece"), Some(&text("portrait")));
    assert_eq!(spec.get("contract"), Some(&text("image@1")));
    let InputValue::Record(values) = &spec["spec"] else {
        unreachable!("a spec's values are a record")
    };
    assert_eq!(values.get("width"), Some(&InputValue::Int(64)));
    // A blueprint that takes its spec as text is given the same, written
    // out; and nothing where there is none.
    let worded = BlueprintShape {
        inputs: vec![input("spec", InputKind::Text, false)],
        ..shape.clone()
    };
    let filled = fill(&hookup, &worded, &world.project(), &key, &Asked::default()).unwrap();
    let InputValue::Text(written) = &filled.inputs[0].value else {
        unreachable!("a spec in words is text")
    };
    let read: serde_json::Value = serde_json::from_str(written).unwrap();
    assert_eq!(
        (&read["piece"], &read["contract"], &read["spec"]["width"]),
        (&json!("portrait"), &json!("image@1"), &json!(64))
    );
    let filled = fill(&hookup, &worded, &world.project(), &odd, &Asked::default()).unwrap();
    assert_eq!(filled, Filled::default());
    // An item whose own values break the spec has none to hand over.
    let fields = json!({"width": "wide"});
    let broken = world
        .catalog
        .part_spec("hero", "portrait", fields.as_object().unwrap());
    assert_eq!(broken.map(|spec| spec.is_err()), Some(true));
    let filled = fill(&hookup, &shape, &world.project(), &odd, &Asked::default()).unwrap();
    assert_eq!(filled, Filled::default());
    // With no slot to describe, the input is left out.
    hookup.outputs = wires(&[("notes", "hero.notes")]);
    let filled = fill(&hookup, &shape, &world.project(), &key, &Asked::default()).unwrap();
    assert_eq!(filled, Filled::default());
    assert_eq!(key.id, ItemId("ada".to_owned()));
}

#[test]
fn a_merged_away_item_and_an_empty_link_give_nothing() {
    let world = World::new();
    world.item("character/old", json!({"name": "Old"}), vec![], &[]);
    let survivor = world.item("character/new", json!({"name": "New"}), vec![], &[]);
    let mut old = world
        .items
        .load_item(&ItemKey::parse("character/old").unwrap())
        .unwrap()
        .unwrap();
    old.tombstone = Some(survivor);
    world.items.save_item(&old).unwrap();
    let key = world.item(
        "frame/f3",
        json!({"shot": "Close."}),
        vec![],
        &[("characters", "character/old")],
    );
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![
            input("names", list(InputKind::Text), false),
            input("context", InputKind::Text, false),
        ],
        ..BlueprintShape::default()
    };
    let mut hookup = Hookup::new("probe", "Probe", "probe", kind_id("frame"));
    hookup.inputs = wires(&[
        ("names", "frame.characters.name"),
        ("context", "frame.beat.summary"),
    ]);
    let filled = fill(&hookup, &shape, &world.project(), &key, &Asked::default()).unwrap();
    assert_eq!(filled, Filled::default());
    let asked = Asked::default();
    assert_eq!(asked.clone(), asked);
    assert!(format!("{asked:?}").contains("task"));
}

#[test]
fn the_pieces_of_the_items_that_link_to_the_picked_one_come_in_the_items_order() {
    let world = World::new();
    let beat = world.item("beat/b1", json!({"title": "Dawn"}), vec![], &[]);
    let other = world.item("beat/b2", json!({"title": "Dusk"}), vec![], &[]);
    let empty = world.item("beat/b3", json!({"title": "Night"}), vec![], &[]);
    // The beat's frames, saved out of order: three that say where they
    // come, one that doesn't, and one with no picture yet. A frame of
    // another beat, and one merged away, are none of them.
    let frame = |id: &str, fields: serde_json::Value, of: &str, drawn: bool| {
        let path = format!("frame/{id}.png");
        let picture = world.part("picture", &path, "image/png", id.as_bytes());
        let parts = match drawn {
            true => vec![picture],
            false => vec![],
        };
        world.item(&format!("frame/{id}"), fields, parts, &[("beat", of)])
    };
    frame(
        "wide",
        json!({"title": "Wide", "order": 2}),
        "beat/b1",
        true,
    );
    frame(
        "close",
        json!({"title": "Close", "order": 1}),
        "beat/b1",
        true,
    );
    frame("end", json!({"title": "End", "order": 3}), "beat/b1", true);
    frame("zoom", json!({"title": "Zoom"}), "beat/b1", true);
    frame("aside", json!({"title": "Aside"}), "beat/b1", true);
    frame(
        "blank",
        json!({"title": "Blank", "order": 0}),
        "beat/b1",
        false,
    );
    frame(
        "dusk",
        json!({"title": "Dusk", "order": 1}),
        "beat/b2",
        true,
    );
    let mut old = ItemRecord::new(kind_id("frame"), ItemId("old".to_owned()));
    old.tombstone = Some(ItemKey::parse("frame/wide").unwrap());
    old.refs = vec![ItemRef {
        name: "beat".to_owned(),
        kind: beat.kind.clone(),
        id: beat.id.clone(),
    }];
    world.items.save_item(&old).unwrap();
    let shape = BlueprintShape {
        name: "clip".to_owned(),
        inputs: vec![
            input("frames", list(file(&["image/*"])), true),
            input("titles", list(InputKind::Text), false),
        ],
        ..BlueprintShape::default()
    };
    let mut hookup = Hookup::new("clip-maker", "Clip maker", "clip", kind_id("beat"));
    hookup.inputs = wires(&[
        ("frames", "beat<frame.picture"),
        ("titles", "beat<frame.beat.title"),
    ]);
    let asked = Asked::default();
    let filled = fill(&hookup, &shape, &world.project(), &beat, &asked).unwrap();
    // By their order, then the ones that say none, by id.
    assert_eq!(
        values(&filled),
        vec![
            (
                "frames",
                &texts(&["close.png", "wide.png", "end.png", "aside.png", "zoom.png"])
            ),
            (
                "titles",
                &texts(&["Blank", "Close", "Wide", "End", "Aside", "Zoom"])
            ),
        ]
    );
    let captions: Vec<&str> = filled.files.iter().map(|f| f.caption.as_str()).collect();
    assert_eq!(captions[0], "frame/close: its picture");
    // Another beat gets its own frame alone.
    let filled = fill(&hookup, &shape, &world.project(), &other, &asked).unwrap();
    assert_eq!(values(&filled)[0], ("frames", &texts(&["dusk.png"])));
    // A beat no frame links to has nothing for the frames it requires.
    assert_eq!(
        fill(&hookup, &shape, &world.project(), &empty, &asked),
        Err(vec![
            "beat/b3 has nothing in `beat<frame.picture` for the required input `frames`"
                .to_owned()
        ])
    );
    // Frames that can't be read are a problem said, never an empty list.
    let items = world.temp.path().join(".polywright/items");
    std::fs::remove_dir_all(items.join("frame")).unwrap();
    std::fs::write(items.join("frame"), "not a folder").unwrap();
    let problems = fill(&hookup, &shape, &world.project(), &beat, &asked).unwrap_err();
    assert!(
        problems
            .iter()
            .any(|problem| problem.starts_with("PolyWright couldn't read the `frame` items: ")),
        "{problems:?}"
    );
}

#[test]
fn an_agent_for_the_whole_project_is_filled_from_words_alone() {
    let mut whole = Hookup::for_project("reviewer", "Reviewer", "polywright-make-image");
    whole.with.insert(
        "instructions".to_owned(),
        InputValue::Text("Be brief.".to_owned()),
    );
    let mut shape = make_image();
    shape.artifacts.clear();
    shape.inputs.push(input("focus", InputKind::Text, false));
    let asked = Asked {
        task: Some("Read it"),
        note: Some("Only the first act"),
        focus: Some("the pacing"),
    };
    let filled = fill_project(&whole, &shape, &asked, Some("The items: beat/one")).unwrap();
    let said: Vec<(&str, &InputValue)> = filled
        .inputs
        .iter()
        .map(|input| (input.name.as_str(), &input.value))
        .collect();
    let text = |said: &str| InputValue::Text(said.to_owned());
    assert_eq!(
        said,
        [
            ("task", &text("Read it")),
            ("instructions", &text("Be brief.")),
            ("context", &text("The items: beat/one")),
            ("note", &text("Only the first act")),
            ("focus", &text("the pacing")),
        ]
    );
    assert_eq!((filled.files.len(), filled.left_out.len()), (0, 0));
    // With no words for its task, and a piece wired, it says each.
    whole.inputs.insert(
        "context".to_owned(),
        "frame.shot".parse::<PieceRef>().unwrap().into(),
    );
    let problems = fill_project(&whole, &shape, &Asked::default(), None).unwrap_err();
    assert_eq!(
        problems,
        [
            "the input `context` reads `frame.shot`, and an agent for the whole project picks \
             no item to read a piece of: leave it out, or set it in [with]",
            "the required input `task` has no value for this run: say it in the task's words, \
             or set it in [with]",
        ]
    );
    // Started on an item, it is refused, saying it takes none.
    whole.inputs.clear();
    let world = World::new();
    let key = ItemKey::parse("frame/one").unwrap();
    let problems = fill(&whole, &shape, &world.project(), &key, &asked).unwrap_err();
    assert_eq!(
        problems,
        [
            "the agent `reviewer` works on the project as a whole, so it is started on no item, \
          and frame/one was named"
        ]
    );
}
