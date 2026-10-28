//! Sounds' and videos' timelines and working copies' layers: WAV headers
//! and samples of every width, QuickTime box walks, and what the worker
//! answers for an item's file or layer.

use std::fs::File;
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
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);
    }
    out
}

/// `bytes` written to a file named `name` in a fresh folder, decoded.
fn sound(name: &str, bytes: &[u8]) -> Result<TrackInfo, String> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let extension = name.rsplit('.').next().unwrap();
    decode(Box::new(File::open(path).unwrap()), extension, LIMITS)
}

#[test]
fn wavs_of_every_width_give_their_length_and_peaks() {
    // 16-bit stereo at 4 Hz: two frames, the second loud on the right.
    let mut samples = Vec::new();
    for value in [0_i16, 0, 1_000, -32_768] {
        samples.extend_from_slice(&value.to_le_bytes());
    }
    let track = sound(
        "a.wav",
        &riff(&[
            (b"LIST", b"INFO".to_vec()),
            (b"fmt ", fmt(1, 2, 4, 16, false)),
            (b"data", samples),
        ]),
    )
    .unwrap();
    assert_eq!(track.duration_ms, Some(500));
    assert_eq!(track.peaks, vec![1.0]);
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
        let track = sound("b.wav", &file).unwrap();
        let peak = track.peaks.iter().copied().fold(0.0, f32::max);
        assert!((peak - loudest).abs() < 1e-3, "{bits} bits: {peak}");
    }
    // A long sound is folded into PEAKS spans: a loud second at the end.
    let mut long = vec![0_u8; SPAN * PEAKS * 4 * 2];
    let end = long.len();
    long[end - 2..].copy_from_slice(&16_384_i16.to_le_bytes());
    let track = sound(
        "c.wav",
        &riff(&[(b"fmt ", fmt(1, 1, 8_000, 16, false)), (b"data", long)]),
    )
    .unwrap();
    assert_eq!(track.peaks.len(), PEAKS);
    assert_eq!(track.peaks[PEAKS - 1], 0.5);
    assert_eq!(track.peaks[0], 0.0);
}

#[test]
fn what_isnt_a_readable_sound_is_an_error_not_a_panic() {
    let data = (b"data", vec![0_u8; 4]);
    for file in [
        b"RIFX....WAVE".to_vec(),
        b"".to_vec(),
        b"not a sound at all, just text".repeat(100),
        riff(std::slice::from_ref(&data)),
        // An empty one has no sound, and a format nobody decodes none.
        riff(&[(b"fmt ", fmt(1, 1, 8_000, 16, false)), (b"data", vec![])]),
        riff(&[(b"fmt ", fmt(2, 1, 8_000, 16, false)), data.clone()]),
        riff(&[(b"fmt ", vec![1, 0, 1]), data.clone()]),
    ] {
        assert!(sound("x.wav", &file).is_err());
    }
}

/// The committed fixture `name`: a second of a tone, a few KB.
fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/panel_host/track/fixtures")
        .join(name);
    std::fs::read(path).unwrap()
}

#[test]
fn compressed_sounds_give_their_length_and_waveform() {
    for name in ["tone.mp3", "tone.flac", "tone.ogg", "tone.m4a"] {
        let track = sound(name, &fixture(name)).unwrap();
        let length = track.duration_ms.unwrap();
        assert!((900..=1_250).contains(&length), "{name}: {length} ms");
        assert!(
            !track.peaks.is_empty() && track.peaks.len() <= PEAKS,
            "{name}"
        );
        let loudest = track.peaks.iter().copied().fold(0.0, f32::max);
        assert!(loudest > 0.05, "{name}: {loudest}");
    }
}

#[test]
fn a_cut_short_sound_gives_what_was_read_and_a_cut_header_none() {
    let flac = fixture("tone.flac");
    let cut = sound("cut.flac", &flac[..flac.len() - 100]).unwrap();
    assert!(cut.duration_ms.unwrap() < 950, "{cut:?}");
    // Corrupt frames in the middle are skipped, not fatal.
    let mut worn = flac.clone();
    for byte in &mut worn[flac.len() / 3..flac.len() / 2] {
        *byte = !*byte;
    }
    assert!(sound("worn.flac", &worn).is_ok());
    for name in ["tone.mp3", "tone.m4a", "tone.ogg"] {
        let whole = fixture(name);
        let mut worn = whole.clone();
        for (at, byte) in worn.iter_mut().enumerate().skip(whole.len() / 3) {
            *byte = (at * 31) as u8;
        }
        let _ = sound(name, &worn);
    }
    assert!(sound("head.flac", &flac[..20]).is_err());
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
        ("tune", "audio/tune.mp3", &fixture("tone.mp3")),
        ("show", "media/show.mp4", &fixture("clip.mp4")),
        ("mute", "media/mute.mp4", &fixture("silent.mp4")),
        ("film", "media/film.mov", &movie),
        ("song", "audio/song.xyz", b"ID3"),
        ("art", "art/a.png", &png(2, 2, [255, 0, 0, 255])),
    ]);
    let (root, store) = (&unit.service.project.root, unit.service.model());
    let take = load(root, store, "clip/take", "content").unwrap();
    assert_eq!(take.duration_ms, Some(500));
    assert!(take.peaks.iter().all(|peak| *peak > 0.99));
    let noise = load(root, store, "clip/noise", "content").unwrap_err();
    assert!(noise.contains("audio/noise.wav"), "{noise}");
    let tune = load(root, store, "clip/tune", "content").unwrap();
    assert!(tune.duration_ms.unwrap() > 900 && !tune.peaks.is_empty());
    // A video with a soundtrack has a waveform, one without only a length.
    let show = load(root, store, "clip/show", "content").unwrap();
    assert!(show.duration_ms.unwrap() > 900 && !show.peaks.is_empty());
    let mute = load(root, store, "clip/mute", "content").unwrap();
    assert!(mute.duration_ms.unwrap() > 900 && mute.peaks.is_empty());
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
            .contains("doesn't exist")
    );
    std::fs::remove_file(root.join("media/film.mov")).unwrap();
    assert!(load(root, store, "clip/film", "content").is_err());
    // A file there that can't be opened says which.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let noise = root.join("audio/noise.wav");
        // Changed since it was read, so it is opened again.
        let file = File::options().write(true).open(&noise).unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        let locked = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(&noise, locked).unwrap();
        let error = load(root, store, "clip/noise", "content").unwrap_err();
        let open = std::fs::Permissions::from_mode(0o644);
        std::fs::set_permissions(&noise, open).unwrap();
        assert!(error.starts_with("audio/noise.wav: "), "{error}");
    }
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

/// A movie that fails its `fail`th read or seek, and every one after when
/// `sticky`.
struct Failing {
    file: Cursor<Vec<u8>>,
    fail: usize,
    sticky: bool,
}

impl Failing {
    /// A movie of `bytes` that fails only its `fail`th read or seek.
    fn once(bytes: Vec<u8>, fail: usize) -> Self {
        let file = Cursor::new(bytes);
        Self {
            file,
            fail,
            sticky: false,
        }
    }

    /// Count one read or seek, failing the `fail`th (and on, when sticky).
    fn count(&mut self) -> io::Result<()> {
        match self.fail {
            0 if !self.sticky => Ok(()),
            0 | 1 => {
                self.fail = 0;
                Err(io::Error::other("the disk went away"))
            }
            _ => {
                self.fail -= 1;
                Ok(())
            }
        }
    }
}

impl MediaSource for Failing {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.file.get_ref().len() as u64)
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
        let mut file = Failing::once(movie.clone(), fail);
        assert!(movie_duration(&mut file).is_err(), "failing at {fail}");
    }
    let mut whole = Failing::once(movie, 100);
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

#[test]
fn a_sound_that_does_not_say_how_fast_it_plays_is_refused() {
    let data = (b"data", vec![0_u8; 8]);
    let silent = riff(&[(b"fmt ", fmt(1, 1, 0, 16, false)), data]);
    assert_eq!(
        sound("x.wav", &silent).unwrap_err(),
        "it doesn't say how fast it plays"
    );
}

/// A box of `kind` whose 64-bit size says `size`, holding `body`.
fn big_box(kind: &[u8; 4], size: u64, body: &[u8]) -> Vec<u8> {
    let mut out = 1_u32.to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(body);
    out
}

#[test]
fn crafted_box_sizes_and_lengths_never_overflow() {
    let header = mvhd0(1_000, 4_000);
    // A free box claiming nearly all of a 64-bit file hides what follows.
    let free = big_box(b"free", 0xFFFF_FFFF_FFFF_FFF0, &[]);
    assert_eq!(length([free, mp4_box(b"moov", &header)].concat()), None);
    // A moov claiming more than the file is read to the file's end.
    let moov = big_box(b"moov", u64::MAX, &header);
    assert_eq!(length(moov), Some(4_000));
    let wide = [u32::MAX.to_be_bytes().to_vec(), b"moov".to_vec(), header].concat();
    assert_eq!(length(wide), Some(4_000));
    // A version 1 length too long to count in milliseconds is no length.
    let mut body = vec![1_u8, 0, 0, 0];
    body.extend_from_slice(&[0; 16]);
    body.extend_from_slice(&1_u32.to_be_bytes());
    body.extend_from_slice(&u64::MAX.to_be_bytes());
    assert_eq!(length(mp4_box(b"moov", &mp4_box(b"mvhd", &body))), None);
}

#[test]
fn a_movie_header_that_fails_to_read_does_not_hide_its_soundtrack() {
    // The header's first seek fails; the soundtrack still reads.
    let clip = fixture("clip.mp4");
    let info = movie_info(Box::new(Failing::once(clip.clone(), 1)), "mp4");
    assert!(info.duration_ms.unwrap() > 900, "{info:?}");
    assert!(!info.peaks.is_empty());
    // Nothing reads at all: neither a length nor a waveform.
    let dead = Failing {
        file: Cursor::new(clip),
        fail: 1,
        sticky: true,
    };
    assert_eq!(movie_info(Box::new(dead), "mp4"), TrackInfo::default());
}

/// A sound whose reads fail once `left` bytes have been read.
struct Breaking {
    file: Cursor<Vec<u8>>,
    left: usize,
}

impl Read for Breaking {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(io::Error::other("the disk went away"));
        }
        let room = out.len().min(self.left);
        let read = self.file.read(&mut out[..room])?;
        self.left -= read;
        Ok(read)
    }
}

impl Seek for Breaking {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

impl MediaSource for Breaking {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.file.get_ref().len() as u64)
    }
}

#[test]
fn a_read_that_fails_partway_is_an_error_not_a_short_sound() {
    // Far longer than the stream reads ahead, so the break comes mid-sound.
    let wav = riff(&[
        (b"fmt ", fmt(1, 1, 8_000, 16, false)),
        (b"data", vec![0; 1_000_000]),
    ]);
    let left = wav.len() / 2;
    let breaking = Breaking {
        file: Cursor::new(wav),
        left,
    };
    let error = decode(Box::new(breaking), "wav", LIMITS).unwrap_err();
    assert!(error.contains("couldn't be read to the end"), "{error}");
}

#[test]
fn a_sound_too_long_to_read_is_refused_not_read_for_ever() {
    let long = riff(&[
        (b"fmt ", fmt(1, 1, 8_000, 16, false)),
        (b"data", vec![0; 64_000]),
    ]);
    let read = |limits| {
        let file = Cursor::new(long.clone());
        decode(Box::new(file), "wav", limits)
    };
    let few = Limits {
        packets: 1,
        ..LIMITS
    };
    assert_eq!(read(few).unwrap_err(), "it is too long to read");
    let none = Limits {
        budget: Duration::ZERO,
        ..LIMITS
    };
    assert_eq!(read(none).unwrap_err(), "it is too long to read");
    assert_eq!(read(LIMITS).unwrap().duration_ms, Some(4_000));
}

#[test]
fn a_sound_whose_rate_changes_is_counted_at_each_rate() {
    // A second at 1 kHz, a second at 48 kHz, then half a second at 1 kHz:
    // one rate for all of it would make this 49.5 s.
    let mut clock = Clock::default();
    clock.add(1_000, 1_000);
    clock.add(48_000, 48_000);
    clock.add(500, 1_000);
    assert_eq!(clock.ms(), 2_500);
    assert_eq!(Clock::default().ms(), 0);
}

#[test]
fn an_unchanged_file_is_read_once_and_a_changed_one_again() {
    let wav = riff(&[
        (b"fmt ", fmt(1, 1, 1_000, 8, false)),
        (b"data", vec![255; 500]),
    ]);
    let unit = clips(&[("kept", "audio/kept.wav", &wav)]);
    let (root, store) = (&unit.service.project.root, unit.service.model());
    let path = root.join("audio/kept.wav");
    let first = load(root, store, "clip/kept", "content").unwrap();
    assert_eq!(first.duration_ms, Some(500));
    // The same length and time: the kept timeline, not a fresh read.
    let when = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::fs::write(&path, vec![0_u8; wav.len()]).unwrap();
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(when).unwrap();
    assert_eq!(load(root, store, "clip/kept", "content").unwrap(), first);
    // A new time is a new file, read again.
    file.set_modified(when + Duration::from_secs(5)).unwrap();
    assert!(load(root, store, "clip/kept", "content").is_err());
}

#[test]
fn only_the_last_few_timelines_are_kept() {
    let wav = riff(&[
        (b"fmt ", fmt(1, 1, 1_000, 8, false)),
        (b"data", vec![255; 100]),
    ]);
    let names: Vec<(String, String)> = (0..=MAX_KEPT)
        .map(|n| (format!("many{n}"), format!("audio/many{n}.wav")))
        .collect();
    let files: Vec<(&str, &str, &[u8])> = names
        .iter()
        .map(|(id, path)| (id.as_str(), path.as_str(), wav.as_slice()))
        .collect();
    let unit = clips(&files);
    let (root, store) = (&unit.service.project.root, unit.service.model());
    for (id, _) in &names {
        load(root, store, &format!("clip/{id}"), "content").unwrap();
    }
    let kept = lock(&KEPT);
    assert!(kept.len() <= MAX_KEPT);
    let newest = root.join(&names[MAX_KEPT].1);
    assert!(kept.iter().any(|(print, _)| print.path == newest));
}

#[test]
fn a_sound_in_a_codec_nobody_decodes_is_refused() {
    // Apple Lossless in an M4A: the container reads, the codec doesn't.
    let error = sound("alac.m4a", &fixture("alac.m4a")).unwrap_err();
    assert!(
        error.starts_with("it isn't a sound PolyWright reads"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_fifo_named_like_a_sound_is_never_opened() {
    let unit = clips(&[("pipe", "audio/pipe.mp3", b"")]);
    let root = unit.service.project.root.clone();
    let pipe = root.join("audio/pipe.mp3");
    std::fs::remove_file(&pipe).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());
    let (send, answer) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _ = send.send(load(&root, unit.service.model(), "clip/pipe", "content"));
        });
        let read = answer.recv_timeout(Duration::from_secs(10));
        // Unblock a reader stuck on the FIFO, so the scope can end.
        if read.is_err() {
            let _ = std::fs::write(&pipe, b"");
        }
        let error = read.expect("load blocked on a FIFO").unwrap_err();
        assert!(error.contains("isn't a file"), "{error}");
    });
}
