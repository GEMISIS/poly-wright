use base64::Engine as _;
use leviath_core::mime::MimeRegistry;
use serde_json::json;

use super::*;
use crate::ids::ItemId;
use crate::kind::{AnimationState, KindId};

fn spec(storage: AnimationStorage) -> AnimationSpec {
    AnimationSpec {
        frame_size: "2x2".to_owned(),
        fps: 8,
        storage,
        states: vec![
            AnimationState {
                name: "idle".to_owned(),
                frames: 2,
                looping: true,
                fps: None,
            },
            AnimationState {
                name: "attack".to_owned(),
                frames: 1,
                looping: false,
                fps: Some(12),
            },
        ],
    }
}

fn layout() -> Layout {
    Layout::new("art", "{id}/{slot}.{ext}")
}

fn record() -> ItemRecord {
    ItemRecord::new(KindId::new("hero").unwrap(), ItemId("knight".to_owned()))
}

fn color(value: u8) -> RgbaImage {
    RgbaImage::from_pixel(2, 2, Rgba([value, 0, 0, 255]))
}

fn strip(name: &str, frames: Vec<RgbaImage>) -> Strip {
    Strip {
        name: name.to_owned(),
        fps: None,
        looping: true,
        frames,
    }
}

fn animation() -> Animation {
    Animation {
        key: Some(color(9)),
        states: vec![
            strip("idle", vec![color(1), color(2)]),
            Strip {
                fps: Some(12),
                looping: false,
                ..strip("attack", vec![color(3)])
            },
        ],
    }
}

fn paths(record: &ItemRecord) -> Vec<&str> {
    record.parts.iter().map(|part| part.path.as_str()).collect()
}

#[test]
fn a_sheet_is_written_with_its_index_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Sheet);
    let mut item = record();
    let registry = MimeRegistry::builtin();
    write(
        dir.path(),
        &mut item,
        ("sprite", &spec),
        &layout(),
        &animation(),
        &registry,
    )
    .unwrap();
    assert_eq!(
        paths(&item),
        [
            "art/knight/sprite.json",
            "art/knight/sprite-key.png",
            "art/knight/sprite.png"
        ]
    );
    assert!(item.parts.iter().all(|part| part.slot == "sprite"));
    let (path, index) = load_index(dir.path(), &item, "sprite").unwrap();
    assert_eq!(path.as_str(), "art/knight/sprite.json");
    assert_eq!(index.sheet.as_deref(), Some("sprite.png"));
    assert_eq!(index.key.as_deref(), Some("sprite-key.png"));
    assert_eq!(index.states[0].frames[1], Frame::Cell { x: 2, y: 0 });
    assert_eq!(index.states[1].frames[0], Frame::Cell { x: 0, y: 2 });
    assert_eq!(index.states[1].fps, Some(12));
    assert!(!index.states[1].looping);
    // The sheet is a row a state, a column a frame.
    let sheet = decode(&std::fs::read(dir.path().join("art/knight/sprite.png")).unwrap()).unwrap();
    assert_eq!(sheet.dimensions(), (4, 4));
    assert_eq!(read(dir.path(), &item, "sprite", &spec), animation());
    // An editor sees project paths, and a state the index lacks, blank.
    let mut more = spec.clone();
    more.states.push(AnimationState {
        name: "jump".to_owned(),
        frames: 3,
        looping: true,
        fps: None,
    });
    let doc = editor_doc(dir.path(), &item, "sprite", &more);
    assert_eq!(doc["sheet"], "art/knight/sprite.png");
    assert_eq!(doc["key"], "art/knight/sprite-key.png");
    assert_eq!(doc["states"][0]["frames"][1], json!({"x": 2, "y": 0}));
    // Its frames in the index's shape: the cells of the third row, with
    // no picture yet, never a count.
    assert_eq!(
        doc["states"][2],
        json!({"name": "jump", "loop": true,
               "frames": [{"x": 0, "y": 4}, {"x": 2, "y": 4}, {"x": 4, "y": 4}]})
    );
}

#[test]
fn frames_are_written_one_file_each_and_old_ones_go() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Frames);
    let mut item = record();
    let registry = MimeRegistry::builtin();
    let mut drawn = animation();
    drawn.key = None;
    write(
        dir.path(),
        &mut item,
        ("sprite", &spec),
        &layout(),
        &drawn,
        &registry,
    )
    .unwrap();
    assert_eq!(
        paths(&item),
        [
            "art/knight/sprite.json",
            "art/knight/sprite-idle-1.png",
            "art/knight/sprite-idle-2.png",
            "art/knight/sprite-attack-1.png"
        ]
    );
    assert_eq!(read(dir.path(), &item, "sprite", &spec), drawn);
    let doc = editor_doc(dir.path(), &item, "sprite", &spec);
    assert_eq!(
        doc["states"][0]["frames"][0],
        json!({"file": "art/knight/sprite-idle-1.png"})
    );
    assert_eq!(doc.get("sheet"), None);
    // One frame fewer: its file is removed, the rest are written again.
    drawn.states[0].frames.pop();
    write(
        dir.path(),
        &mut item,
        ("sprite", &spec),
        &layout(),
        &drawn,
        &registry,
    )
    .unwrap();
    assert!(!dir.path().join("art/knight/sprite-idle-2.png").exists());
    assert_eq!(item.parts.len(), 3);
}

#[test]
fn a_part_without_an_index_reads_as_its_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Sheet);
    let item = record();
    assert_eq!(
        read(dir.path(), &item, "sprite", &spec),
        Animation::default()
    );
    assert_eq!(
        editor_doc(dir.path(), &item, "sprite", &spec),
        json!({"frame_size": "2x2", "fps": 8, "states": [
            {"name": "idle", "loop": true, "frames": [{"x": 0, "y": 0}, {"x": 2, "y": 0}]},
            {"name": "attack", "fps": 12, "loop": false, "frames": [{"x": 0, "y": 2}]}]})
    );
    assert_eq!(
        index_path(&item, "sprite", &layout()).unwrap().as_str(),
        "art/knight/sprite.json"
    );
}

/// A record whose `slot` index is `path`, holding `text`, in `dir`.
fn indexed(dir: &Path, path: &str, text: &str) -> ItemRecord {
    std::fs::write(dir.join(path), text).unwrap();
    let mut item = record();
    let registry = MimeRegistry::builtin();
    let path = ProjectPath::new(path).unwrap();
    item.parts.push(PartRef::detect(
        "sprite",
        path,
        text.as_bytes().to_vec(),
        &registry,
    ));
    item
}

#[test]
fn missing_pictures_read_blank_and_odd_sizes_are_framed() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Frames);
    // Bigger than a frame: cut to it; the sheet is missing.
    let big = RgbaImage::from_pixel(3, 1, Rgba([5, 5, 5, 255]));
    std::fs::write(dir.path().join("big.png"), encode(&big)).unwrap();
    let text = json!({"frame_size": "2x2", "fps": 8, "sheet": "gone.png",
        "states": [{"name": "idle", "frames": [{"file": "big.png"}, {"file": "nope.png"},
                                                {"x": 0, "y": 0}]}]});
    let item = indexed(dir.path(), "hero.json", &text.to_string());
    let read = read(dir.path(), &item, "sprite", &spec);
    let frames = &read.states[0].frames;
    assert_eq!(frames[0].get_pixel(1, 0), &Rgba([5, 5, 5, 255]));
    assert_eq!(frames[0].get_pixel(0, 1), &Rgba([0, 0, 0, 0]));
    assert_eq!(frames[1], blank((2, 2)));
    assert_eq!(frames[2], blank((2, 2)));
    assert!(read.states[0].looping);
    // At the project's root, names stay bare.
    let doc = editor_doc(dir.path(), &item, "sprite", &spec);
    assert_eq!(doc["sheet"], "gone.png");
    assert_eq!(doc["states"][0]["frames"][0], json!({"file": "big.png"}));
    // An index that isn't one reads as none.
    let item = indexed(dir.path(), "bad.json", "not json");
    assert_eq!(load_index(dir.path(), &item, "sprite"), None);
    assert_eq!(index_part(&item, "other"), None);
    // One whose file is gone reads as none too.
    std::fs::remove_file(dir.path().join("bad.json")).unwrap();
    assert_eq!(load_index(dir.path(), &item, "sprite"), None);
}

#[test]
fn the_frames_a_part_s_files_do_not_hold_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Frames);
    // A sheet of two 2x2 cells, a frame file there and one gone: the
    // index names four walk frames, the files hold two.
    let sheet = RgbaImage::from_pixel(4, 2, Rgba([5, 5, 5, 255]));
    std::fs::write(dir.path().join("walk.png"), encode(&sheet)).unwrap();
    std::fs::write(dir.path().join("w3.png"), encode(&sheet)).unwrap();
    let text = json!({"frame_size": "2x2", "fps": 8, "sheet": "walk.png",
        "states": [{"name": "walk", "frames": [{"x": 0, "y": 0}, {"x": 2, "y": 0},
                                                {"file": "w3.png"}, {"x": 4, "y": 0},
                                                {"x": 0, "y": 2}, {"file": "gone.png"}]}]});
    let item = indexed(dir.path(), "hero.json", &text.to_string());
    assert_eq!(
        unheld(dir.path(), &item, "sprite", &spec),
        [
            ("walk".to_owned(), 4),
            ("walk".to_owned(), 5),
            ("walk".to_owned(), 6)
        ]
    );
    // A sheet that can't be read holds no cell; no index, no frames.
    std::fs::remove_file(dir.path().join("walk.png")).unwrap();
    assert_eq!(unheld(dir.path(), &item, "sprite", &spec).len(), 5);
    assert!(unheld(dir.path(), &record(), "sprite", &spec).is_empty());
}

/// A bundle of `rows` (each a state's frames) as an editor saves it.
fn bundle(rows: &[&[u8]]) -> Value {
    let columns = rows.iter().map(|row| row.len()).max().unwrap() as u32;
    let mut sheet = blank((2 * columns, 2 * rows.len() as u32));
    let mut states = Vec::new();
    for (row, colors) in rows.iter().enumerate() {
        for (column, value) in colors.iter().enumerate() {
            let at = (column as i64 * 2, row as i64 * 2);
            image::imageops::replace(&mut sheet, &color(*value), at.0, at.1);
        }
        states.push(json!({"name": format!("s{row}"), "frames": colors.len()}));
    }
    let sheet = base64::engine::general_purpose::STANDARD.encode(encode(&sheet));
    json!({"frame_size": "2x2", "fps": 8, "states": states, "sheet": sheet})
}

#[test]
fn an_editor_s_bundle_is_cut_into_its_states_frames() {
    let spec = spec(AnimationStorage::Sheet);
    let read = from_bundle(&bundle(&[&[1, 2], &[3]]), &spec).unwrap();
    assert_eq!(read.key, None);
    assert_eq!(read.states[0], strip("s0", vec![color(1), color(2)]));
    assert_eq!(read.states[1].frames, vec![color(3)]);
    let problem = |bundle: Value| from_bundle(&bundle, &spec).unwrap_err();
    assert!(problem(json!({"states": []})).starts_with("this is not an animation"));
    assert!(problem(json!({"states": [], "sheet": "%%"})).starts_with("its sheet is not base64"));
    assert_eq!(
        problem(json!({"states": [], "sheet": "AAAA"})),
        "its sheet is not a picture"
    );
}

#[test]
fn an_animation_finds_or_makes_its_states() {
    let spec = spec(AnimationStorage::Sheet);
    let mut drawn = animation();
    assert_eq!(drawn.strip("idle", &spec).frames.len(), 2);
    let attack = Animation::default().strip("attack", &spec).clone();
    assert_eq!((attack.fps, attack.looping), (Some(12), false));
    let odd = drawn.strip("wave", &spec);
    assert_eq!((odd.fps, odd.looping, odd.frames.len()), (None, true, 0));
}

#[test]
fn a_part_that_can_t_be_written_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Sheet);
    let registry = MimeRegistry::builtin();
    let outside = Layout::new("../out", "{id}.{ext}");
    let at = ("sprite", &spec);
    assert!(
        write(
            dir.path(),
            &mut record(),
            at,
            &outside,
            &animation(),
            &registry
        )
        .is_err()
    );
    // A file where its folder goes.
    std::fs::write(dir.path().join("art"), "").unwrap();
    let problem = write(
        dir.path(),
        &mut record(),
        at,
        &layout(),
        &animation(),
        &registry,
    );
    assert!(
        problem
            .unwrap_err()
            .starts_with("couldn't write art/knight/sprite.json")
    );
    // An animation with no states still writes one blank cell.
    let empty = Animation::default();
    let other = tempfile::tempdir().unwrap();
    write(
        other.path(),
        &mut record(),
        at,
        &layout(),
        &empty,
        &registry,
    )
    .unwrap();
    let sheet = std::fs::read(other.path().join("art/knight/sprite.png")).unwrap();
    assert_eq!(decode(&sheet).unwrap().dimensions(), (2, 2));
}

#[test]
fn a_slots_picture_is_the_sheet_its_index_names_not_the_key_pose() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Sheet);
    let mut item = record();
    let registry = MimeRegistry::builtin();
    write(
        dir.path(),
        &mut item,
        ("sprite", &spec),
        &layout(),
        &animation(),
        &registry,
    )
    .unwrap();
    let path = |at: Option<usize>| at.map(|at| item.parts[at].path.as_str());
    // The key pose is the first picture recorded, yet the sheet is shown.
    let root = Some(dir.path());
    assert_eq!(
        path(picture_part(root, &item, "sprite", "image/")),
        Some("art/knight/sprite.png")
    );
    // The index itself, asked for as JSON.
    assert_eq!(
        path(picture_part(root, &item, "sprite", "application/json")),
        Some("art/knight/sprite.json")
    );
    // With no project to read the index from: the first picture.
    assert_eq!(
        path(picture_part(None, &item, "sprite", "image/")),
        Some("art/knight/sprite-key.png")
    );
    // A type the slot holds none of: its first file; no slot, nothing.
    assert_eq!(
        path(picture_part(root, &item, "sprite", "audio/")),
        Some("art/knight/sprite.json")
    );
    assert_eq!(picture_part(root, &item, "nope", "image/"), None);
    // An index naming a sheet that is not a part: the first picture.
    std::fs::write(
        dir.path().join("art/knight/sprite.json"),
        r#"{"frame_size": "2x2", "fps": 8, "sheet": "gone.png", "states": []}"#,
    )
    .unwrap();
    assert_eq!(
        path(picture_part(root, &item, "sprite", "image/")),
        Some("art/knight/sprite-key.png")
    );
    // An index that names no sheet, isn't JSON, or isn't there.
    let index = dir.path().join("art/knight/sprite.json");
    for text in [r#"{"sheet": 3}"#, "not json"] {
        std::fs::write(&index, text).unwrap();
        assert_eq!(
            path(picture_part(root, &item, "sprite", "image/")),
            Some("art/knight/sprite-key.png")
        );
    }
    std::fs::remove_file(&index).unwrap();
    assert_eq!(
        path(picture_part(root, &item, "sprite", "image/")),
        Some("art/knight/sprite-key.png")
    );
    // A slot with no index.
    let mut plain = item.clone();
    plain.parts.remove(0);
    assert_eq!(picture_part(root, &plain, "sprite", "image/"), Some(0));
}

#[test]
fn a_bare_slot_is_the_sheet_and_a_place_the_file_there_as_the_panel_numbers_them() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Sheet);
    let mut item = record();
    let registry = MimeRegistry::builtin();
    write(
        dir.path(),
        &mut item,
        ("sprite", &spec),
        &layout(),
        &animation(),
        &registry,
    )
    .unwrap();
    let root = Some(dir.path());
    let path = |address: &str| media_part(root, &item, address).map(|at| paths(&item)[at]);
    // The index, the key pose and the sheet, as recorded.
    assert_eq!(
        paths(&item),
        [
            "art/knight/sprite.json",
            "art/knight/sprite-key.png",
            "art/knight/sprite.png"
        ]
    );
    assert_eq!(path("sprite"), Some("art/knight/sprite.png"));
    assert_eq!(path("sprite#1"), Some("art/knight/sprite.json"));
    assert_eq!(path("sprite#2"), Some("art/knight/sprite-key.png"));
    assert_eq!(path("sprite#3"), Some("art/knight/sprite.png"));
    assert_eq!(path("sprite#4"), None);
    assert_eq!(path("nope"), None);
}

#[test]
fn an_index_is_read_only_when_the_answer_depends_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Sheet);
    let mut item = record();
    let registry = MimeRegistry::builtin();
    write(
        dir.path(),
        &mut item,
        ("sprite", &spec),
        &layout(),
        &animation(),
        &registry,
    )
    .unwrap();
    let reads = std::cell::Cell::new(0);
    let read = |path: &ProjectPath| {
        reads.set(reads.get() + 1);
        std::fs::read(dir.path().join(path.as_str())).ok()
    };
    // With no project the first picture shows.
    assert_eq!(media_part(None, &item, "sprite"), Some(1));
    // A place, whatever the type asked for: no index is read.
    for address in ["sprite#1", "sprite#2", "sprite#3", "sprite#9"] {
        media_part_with(&read, &item, address);
        picture_part_with(&read, &item, address, "image/");
    }
    // A bare slot asked for as something that is no picture: none either.
    picture_part_with(&read, &item, "sprite", "audio/");
    picture_part_with(&read, &item, "sprite", "application/json");
    assert_eq!(reads.get(), 0);
    // A bare slot as a picture reads the index, once.
    assert_eq!(media_part_with(&read, &item, "sprite"), Some(2));
    assert_eq!(reads.get(), 1);
}

#[test]
fn an_index_is_a_json_the_slice_can_carry_for_every_reader_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(AnimationStorage::Sheet);
    let mut item = record();
    let registry = MimeRegistry::builtin();
    write(
        dir.path(),
        &mut item,
        ("sprite", &spec),
        &layout(),
        &animation(),
        &registry,
    )
    .unwrap();
    let root = Some(dir.path());
    let seen = |item: &ItemRecord| {
        (
            index_part(item, "sprite").map(|part| part.path.to_string()),
            load_index(dir.path(), item, "sprite").is_some(),
            picture_part(root, item, "sprite", "image/"),
        )
    };
    assert_eq!(
        seen(&item),
        (Some("art/knight/sprite.json".to_owned()), true, Some(2))
    );
    // Recorded as `.json` but over what the slice carries: no index on any
    // side, so the slot's picture is its first.
    let mut large = item.clone();
    large.parts[0].blob.size = panel_spec::address::MAX_INLINE_JSON + 1;
    assert_eq!(seen(&large), (None, false, Some(1)));
    // A `+json` type is an index, whatever its name.
    let mut other = item.clone();
    other.parts[0].blob.mime_type =
        leviath_core::mime::MimeType::parse("application/vnd.sprite+json").unwrap();
    assert_eq!(seen(&other), seen(&item));
    // A part that is not JSON is none, `.json` name or not.
    let mut text = item.clone();
    text.parts[0].blob.mime_type = leviath_core::mime::MimeType::parse("text/plain").unwrap();
    assert_eq!(seen(&text), (None, false, Some(1)));
}

#[test]
fn an_index_moved_names_its_files_after_where_it_is_now() {
    let path = |text: &str| ProjectPath::new(text).unwrap();
    let (old, new) = (path("art/frog-sprite.json"), path("art/boss/body.json"));
    let index = br#"{"frame_size": "2x2", "fps": 8, "sheet": "frog-sprite.png",
        "key": "frog-sprite-key.png",
        "states": [{"name": "idle", "frames": [{"x": 0, "y": 0}, {"file": "pose.png"}]}]}"#;
    let moved: serde_json::Value =
        serde_json::from_slice(&renamed(index, &old, &new).unwrap()).unwrap();
    assert_eq!(moved["sheet"], "body.png");
    assert_eq!(moved["key"], "body-key.png");
    // A file not named after the old index keeps its name behind the new.
    assert_eq!(moved["states"][0]["frames"][1]["file"], "body-pose.png");
    assert_eq!(moved["states"][0]["frames"][0], json!({"x": 0, "y": 0}));
    // Each file goes where the index names it.
    let beside = |file: &str| moved_beside(&old, &new, &path(file));
    assert_eq!(beside("art/frog-sprite.png"), "art/boss/body.png");
    assert_eq!(beside("art/pose.png"), "art/boss/body-pose.png");
    assert_eq!(beside("elsewhere/pose.png"), "art/boss/body-pose.png");
    // At the project's root there is no folder to be beside.
    let (old, new) = (path("frog.json"), path("toad.json"));
    assert_eq!(
        moved_beside(&old, &new, &path("frog-key.png")),
        "toad-key.png"
    );
    // What is no index is not renamed.
    assert_eq!(renamed(b"{\"tiles\": []}", &old, &new), None);
}

#[test]
fn a_slot_with_no_picture_reads_no_index_for_its_bare_address() {
    let registry = MimeRegistry::builtin();
    let mut item = record();
    for (name, bytes) in [
        ("art/take.json", br#"{"sheet": "take.wav"}"#.to_vec()),
        ("art/take.wav", b"RIFF".to_vec()),
    ] {
        let path = ProjectPath::new(name).unwrap();
        let mut part = PartRef::detect("take", path, bytes, &registry);
        if name.ends_with(".wav") {
            part.blob.mime_type = leviath_core::mime::MimeType::parse("audio/wav").unwrap();
        }
        item.parts.push(part);
    }
    let reads = std::cell::Cell::new(0);
    let read = |_: &ProjectPath| {
        reads.set(reads.get() + 1);
        None
    };
    assert_eq!(media_part_with(&read, &item, "take"), Some(1));
    assert_eq!(reads.get(), 0);
}
