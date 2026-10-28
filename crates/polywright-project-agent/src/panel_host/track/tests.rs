//! Sounds' and videos' timelines and working copies' layers: WAV headers
//! and samples of every width, QuickTime box walks, and what the worker
//! answers for an item's file or layer.

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use panel_spec::slice::{Actor, EditLayer, LayerKind, Mutation, Origin};
use polywright_context::Envelope;
use polywright_testkit::TempProject;
use serde_json::json;

use super::*;
use crate::tests::support::{Rig, Unit};

/// A RIFF/WAVE file of `chunks` (id, body).
fn riff(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = b"WAVE".to_vec();
    for (id, chunk) in chunks {
        body.extend_from_slice(*id);
        body.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        body.extend_from_slice(chunk);
        if chunk.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}

/// A `fmt ` chunk of `tag`, `channels`, `rate` and `bits`, extensible
/// (naming `tag` in its sub-format) when `extensible`.
fn fmt(tag: u16, channels: u16, rate: u32, bits: u16, extensible: bool) -> Vec<u8> {
    let block = channels * bits / 8;
    let mut out = Vec::new();
    out.extend_from_slice(&(if extensible { 0xFFFE } else { tag }).to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    out.extend_from_slice(&block.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    if extensible {
        out.extend_from_slice(&22_u16.to_le_bytes());
        out.extend_from_slice(&[0; 6]);
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&[0; 14]);
    }
    out
}

#[test]
fn wavs_of_every_width_give_their_length_and_peaks() {
    // 16-bit stereo at 4 Hz: two frames, the second loud on the right.
    let mut samples = Vec::new();
    for value in [0_i16, 0, 1_000, -32_768] {
        samples.extend_from_slice(&value.to_le_bytes());
    }
    let track = wav(&riff(&[
        (b"LIST", vec![1, 2, 3]),
        (b"fmt ", fmt(1, 2, 4, 16, false)),
        (b"data", samples),
    ]))
    .unwrap();
    assert_eq!(track.duration_ms, Some(500));
    assert_eq!(track.peaks, vec![0.0, 1.0]);
    // 8-bit unsigned, 24-bit, 32-bit integer and 32-bit float, mono.
    let cases: [(u16, u16, bool, Vec<u8>, f32); 4] = [
        (1, 8, false, vec![128, 255], 127.0 / 128.0),
        (1, 24, true, vec![0, 0, 0x40, 0, 0, 0], 0.5),
        (
            1,
            32,
            false,
            (-1_073_741_824_i32).to_le_bytes().to_vec(),
            0.5,
        ),
        (3, 32, true, 0.25_f32.to_le_bytes().to_vec(), 0.25),
    ];
    for (tag, bits, extensible, data, loudest) in cases {
        let file = riff(&[
            (b"fmt ", fmt(tag, 1, 1_000, bits, extensible)),
            (b"data", data),
        ]);
        let track = wav(&file).unwrap();
        let peak = track.peaks.iter().copied().fold(0.0, f32::max);
        assert!((peak - loudest).abs() < 1e-6, "{bits} bits: {peak}");
    }
    // A long sound is kept in PEAKS spans.
    let long = vec![0_u8; PEAKS * 4];
    let track = wav(&riff(&[
        (b"fmt ", fmt(1, 1, 8_000, 16, false)),
        (b"data", long),
    ]))
    .unwrap();
    assert_eq!(track.peaks.len(), PEAKS);
    // A silent, empty one has one span.
    let empty = wav(&riff(&[
        (b"fmt ", fmt(1, 1, 8_000, 16, false)),
        (b"data", Vec::new()),
    ]));
    assert_eq!(empty.unwrap().peaks, vec![0.0]);
}

#[test]
fn what_isnt_a_wav_this_build_reads_is_none() {
    let data = (b"data", vec![0_u8; 4]);
    for file in [
        b"RIFX....WAVE".to_vec(),
        b"RIFF....AVI ".to_vec(),
        b"RIFF".to_vec(),
        riff(std::slice::from_ref(&data)),
        riff(&[(b"fmt ", fmt(1, 1, 8_000, 16, false))]),
        riff(&[(b"fmt ", fmt(2, 1, 8_000, 16, false)), data.clone()]),
        riff(&[(b"fmt ", fmt(3, 1, 8_000, 16, false)), data.clone()]),
        riff(&[(b"fmt ", fmt(1, 0, 8_000, 16, false)), data.clone()]),
        riff(&[(b"fmt ", fmt(1, 1, 0, 16, false)), data.clone()]),
        b"RI".to_vec(),
        riff(&[(b"fmt ", vec![1]), data.clone()]),
        riff(&[(b"fmt ", vec![1, 0, 1]), data.clone()]),
        riff(&[(b"fmt ", vec![1, 0, 1, 0, 0, 0]), data.clone()]),
        riff(&[
            (b"fmt ", fmt(1, 1, 8_000, 16, false)[..10].to_vec()),
            data.clone(),
        ]),
        riff(&[(b"fmt ", fmt(1, 1, 8_000, 16, false)[..16].to_vec())]),
    ] {
        assert_eq!(wav(&file), None);
    }
    // An extensible header cut short is none too, and so is a chunk whose
    // size runs past the file's end.
    let cut = fmt(1, 1, 8_000, 16, true)[..20].to_vec();
    assert_eq!(wav(&riff(&[(b"fmt ", cut), data])), None);
    let mut short = riff(&[(b"fmt ", fmt(1, 1, 8_000, 16, false))]);
    short.extend_from_slice(b"data");
    assert_eq!(wav(&short), None);
}

/// A box of `kind` holding `body`.
fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

/// A version 0 movie header of `scale` and `length`.
fn mvhd0(scale: u32, length: u32) -> Vec<u8> {
    let mut body = vec![0_u8; 12];
    body.extend_from_slice(&scale.to_be_bytes());
    body.extend_from_slice(&length.to_be_bytes());
    body.extend_from_slice(&[0; 12]);
    mp4_box(b"mvhd", &body)
}

/// The length `file` says.
fn length(file: Vec<u8>) -> Option<u64> {
    movie_duration(&mut Cursor::new(file)).unwrap()
}

#[test]
fn a_movies_length_is_read_from_its_header() {
    let ftyp = mp4_box(b"ftyp", b"isomiso2");
    let moov = mp4_box(
        b"moov",
        &[mp4_box(b"trak", &[0; 8]), mvhd0(600, 1_200)].concat(),
    );
    assert_eq!(length([ftyp.clone(), moov].concat()), Some(2_000));
    // Version 1, in a 64-bit sized box after a free box sized to the end.
    let mut body = vec![1_u8, 0, 0, 0];
    body.extend_from_slice(&[0; 16]);
    body.extend_from_slice(&1_000_u32.to_be_bytes());
    body.extend_from_slice(&3_500_u64.to_be_bytes());
    let header = mp4_box(b"mvhd", &body);
    let mut big = 1_u32.to_be_bytes().to_vec();
    big.extend_from_slice(b"moov");
    big.extend_from_slice(&((header.len() + 16) as u64).to_be_bytes());
    big.extend(header);
    assert_eq!(length([ftyp.clone(), big].concat()), Some(3_500));
    let cut_v1 = mp4_box(b"mvhd", &body[..28]);
    assert_eq!(length(mp4_box(b"moov", &cut_v1)), None);
    let mut rest = 0_u32.to_be_bytes().to_vec();
    rest.extend_from_slice(b"moov");
    rest.extend(mvhd0(10, 25));
    assert_eq!(length([ftyp.clone(), rest].concat()), Some(2_500));
    // No header; a zero scale; a header cut short; a box too small to be
    // one; a 64-bit size cut short; and nothing at all.
    assert_eq!(length(ftyp.clone()), None);
    assert_eq!(length(mp4_box(b"moov", &mvhd0(0, 5))), None);
    assert_eq!(length(mp4_box(b"moov", &mvhd0(600, 5)[..20])), None);
    let mut tiny = 4_u32.to_be_bytes().to_vec();
    tiny.extend_from_slice(b"free");
    tiny.extend_from_slice(&[0; 8]);
    assert_eq!(length(tiny), None);
    let mut cut = 1_u32.to_be_bytes().to_vec();
    cut.extend_from_slice(b"moov");
    cut.extend_from_slice(&[0; 4]);
    assert_eq!(length(cut), None);
    assert_eq!(length(Vec::new()), None);
    // A walk that never finds one stops.
    let frees = mp4_box(b"free", &[]).repeat(MAX_BOXES + 1);
    assert_eq!(length(frees), None);
}

/// A unit with a `clip` kind whose items have a `content` file, and
/// `clip/<id>` for each of `files` (id, path, bytes).
fn clips(files: &[(&str, &str, &[u8])]) -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    let model = unit.service.model();
    let user = |mutation| Envelope::new(mutation, Actor::User, Origin::System);
    let kind = Mutation::RegisterType {
        kind: "clip".to_owned(),
        definition: json!({"name": "Clip", "parts": [{"name": "content", "accepts": ["*/*"]}]}),
    };
    model.apply(user(kind)).unwrap();
    for (id, path, bytes) in files {
        let full = unit.service.project.root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, bytes).unwrap();
        let create = Mutation::CreateItem {
            kind: "clip".to_owned(),
            id: Some((*id).to_owned()),
            fields: serde_json::Map::new(),
        };
        model.apply(user(create)).unwrap();
        let attach = Mutation::SetAsset {
            item: format!("clip/{id}"),
            slot: "content".to_owned(),
            path: (*path).to_owned(),
        };
        model.apply(user(attach)).unwrap();
    }
    unit
}

/// A PNG `width` by `height` of one `color`.
fn png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let picture = image::RgbaImage::from_pixel(width, height, image::Rgba(color));
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn an_items_file_and_layers_are_read_for_its_panel() {
    let sound = riff(&[
        (b"fmt ", fmt(1, 1, 1_000, 8, false)),
        (b"data", vec![255; 500]),
    ]);
    let movie = mp4_box(b"moov", &mvhd0(1_000, 4_000));
    let unit = clips(&[
        ("take", "audio/take.WAV", &sound),
        ("noise", "audio/noise.wav", b"not a wav"),
        ("film", "media/film.mov", &movie),
        ("song", "audio/song.mp3", b"ID3"),
        ("art", "art/a.png", &png(2, 2, [255, 0, 0, 255])),
    ]);
    let (root, store) = (&unit.service.project.root, unit.service.model());
    let take = load(root, store, "clip/take", "content").unwrap();
    assert_eq!(take.duration_ms, Some(500));
    assert!(take.peaks.iter().all(|peak| *peak > 0.99));
    let noise = load(root, store, "clip/noise", "content").unwrap_err();
    assert!(noise.contains("isn't a WAV"), "{noise}");
    let film = load(root, store, "clip/film", "content").unwrap();
    assert_eq!((film.duration_ms, film.peaks.len()), (Some(4_000), 0));
    assert_eq!(
        load(root, store, "clip/song", "content").unwrap(),
        TrackInfo::default()
    );
    for (item, slot, why) in [
        ("clip/gone", "content", "There is no item"),
        ("not a key", "content", ""),
        ("clip/take", "other", "has no other"),
    ] {
        let error = load(root, store, item, slot).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    // A file gone from disk.
    std::fs::remove_file(root.join("audio/take.WAV")).unwrap();
    assert!(
        load(root, store, "clip/take", "content")
            .unwrap_err()
            .contains("isn't made")
    );
    std::fs::remove_file(root.join("media/film.mov")).unwrap();
    assert!(load(root, store, "clip/film", "content").is_err());
}

#[test]
fn a_working_copys_image_layer_is_decoded_for_its_panel() {
    let dir = TempProject::new();
    let items = polywright_context::FsItems::new(dir.path());
    std::fs::create_dir_all(items.dir()).unwrap();
    let store = Store::new(std::sync::Arc::new(items));
    let user = |mutation| Envelope::new(mutation, Actor::User, Origin::System);
    let kind = Mutation::RegisterType {
        kind: "clip".to_owned(),
        definition: json!({"name": "Clip", "parts": [{"name": "content", "accepts": ["*/*"]}]}),
    };
    store.apply(user(kind)).unwrap();
    std::fs::create_dir_all(dir.path().join("art")).unwrap();
    std::fs::write(dir.path().join("art/a.png"), png(2, 2, [255, 0, 0, 255])).unwrap();
    for id in ["art", "bare"] {
        let create = Mutation::CreateItem {
            kind: "clip".to_owned(),
            id: Some(id.to_owned()),
            fields: serde_json::Map::new(),
        };
        store.apply(user(create)).unwrap();
        let attach = Mutation::SetAsset {
            item: format!("clip/{id}"),
            slot: "content".to_owned(),
            path: "art/a.png".to_owned(),
        };
        store.apply(user(attach)).unwrap();
    }
    let encoded = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        png(1, 1, [0, 255, 0, 255]),
    );
    let add = |id: &str, kind: LayerKind, payload: serde_json::Value| Mutation::AddEditLayer {
        item: "clip/art".to_owned(),
        slot: "content".to_owned(),
        layer: EditLayer {
            id: id.to_owned(),
            kind,
            payload,
            visible: true,
        },
    };
    let image = add(
        "pasted",
        LayerKind::Image,
        json!({"base64": encoded, "x": 0, "y": 0}),
    );
    store.apply(user(image)).unwrap();
    store
        .apply(user(add("lines", LayerKind::Strokes, json!({"ops": []}))))
        .unwrap();
    let picture = layer(&store, "clip/art", "content", "pasted").unwrap();
    assert_eq!((picture.width, picture.height), (1, 1));
    assert_eq!(&picture.rgba[..], &[0, 255, 0, 255]);
    // A layer with no picture, one not there, an item with no edits, and
    // one not there at all.
    let none = layer(&store, "clip/art", "content", "lines").unwrap_err();
    assert!(none.contains("names no picture"), "{none}");
    let missing = layer(&store, "clip/art", "content", "nope").unwrap_err();
    assert!(missing.contains("has no layer nope"), "{missing}");
    let bare = layer(&store, "clip/bare", "content", "x").unwrap_err();
    assert!(bare.contains("has no edits"), "{bare}");
    assert!(layer(&store, "clip/gone", "content", "x").is_err());
}

/// A movie that fails its `fail`th read or seek.
struct Failing {
    file: Cursor<Vec<u8>>,
    fail: usize,
}

impl Failing {
    /// Count one read or seek, failing the `fail`th.
    fn count(&mut self) -> io::Result<()> {
        self.fail -= 1;
        match self.fail {
            0 => Err(io::Error::other("the disk went away")),
            _ => Ok(()),
        }
    }
}

impl Read for Failing {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.count()?;
        self.file.read(out)
    }
}

impl Seek for Failing {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.count()?;
        self.file.seek(to)
    }
}

#[test]
fn a_movie_that_cant_be_read_says_so() {
    let movie = mp4_box(b"moov", &mvhd0(1_000, 4_000));
    // The end, the box's place, its head, the header's place, the header.
    for fail in 1..=7 {
        let mut file = Failing {
            file: Cursor::new(movie.clone()),
            fail,
        };
        assert!(movie_duration(&mut file).is_err(), "failing at {fail}");
    }
    let mut whole = Failing {
        file: Cursor::new(movie),
        fail: 100,
    };
    assert_eq!(movie_duration(&mut whole).unwrap(), Some(4_000));
}

#[test]
fn a_folder_where_a_file_should_be_cant_be_read() {
    let unit = clips(&[]);
    let root = &unit.service.project.root;
    let model = unit.service.model();
    let user = |mutation| Envelope::new(mutation, Actor::User, Origin::System);
    for (id, path) in [("dir", "media/dir.mov"), ("wavdir", "audio/dir.wav")] {
        std::fs::create_dir_all(root.join(path)).unwrap();
        let create = Mutation::CreateItem {
            kind: "clip".to_owned(),
            id: Some(id.to_owned()),
            fields: serde_json::Map::new(),
        };
        model.apply(user(create)).unwrap();
        let attach = Mutation::SetAsset {
            item: format!("clip/{id}"),
            slot: "content".to_owned(),
            path: path.to_owned(),
        };
        // The store may refuse a folder as a file; then there is nothing
        // to read either way.
        if model.apply(user(attach)).is_ok() {
            assert!(load(root, model, &format!("clip/{id}"), "content").is_err());
        }
    }
}
