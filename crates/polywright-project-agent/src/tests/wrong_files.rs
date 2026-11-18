//! The same wrong files, for every path a part's file takes into the
//! project: landing, a run's proposal and the gap review each hold a file
//! to its contract with the one check, so each refuses these with the same
//! [`ContractError`].

use panel_spec::contract::ContractError;
use polywright_core::item::ItemRecord;
use polywright_core::kind::KindDef;
use serde_json::json;

use super::kinds::{item, link};

/// A hop game's kinds: a creature whose sprite hops in 6 frames, a tile set,
/// a level whose map is drawn from it and whose music runs 60 s, and a
/// portrait of exactly 32x32.
pub(crate) fn hop_kinds() -> Vec<KindDef> {
    [
        r#"
id = "creature"
name = "Creature"
[[parts]]
name = "sprite"
accepts = ["image/*", "application/json"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "16x16"
states = [{ name = "hop", frames = 6 }]
"#,
        r#"
id = "tileset"
name = "Tile set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "tile_sheet@1"
spec = { tile_size = 16 }
"#,
        r#"
id = "level"
name = "Level"
[[parts]]
name = "map"
accepts = ["application/json"]
contract = "tile_map@1"
spec = { width = 3, height = 1, tileset = "tileset" }
[[parts]]
name = "music"
accepts = ["audio/*"]
contract = "audio@1"
spec = { seconds = 60, loop = true }
[[refs]]
name = "tileset"
kind = "tileset"
"#,
        r#"
id = "portrait"
name = "Portrait"
[[parts]]
name = "picture"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 32, height = 32 }
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect()
}

/// The hop game's items, with no files yet: the meadow tile set (grass
/// alone), level one drawn from it, the frog and its portrait.
pub(crate) fn hop_items() -> Vec<ItemRecord> {
    let mut meadow = item("tileset/meadow");
    meadow.fields.insert(
        "tiles".to_owned(),
        json!([{"name": "grass", "shape": "fill"}]),
    );
    let mut one = item("level/one");
    one.refs.push(link("tileset", "tileset/meadow"));
    vec![meadow, one, item("creature/frog"), item("portrait/frog")]
}

/// A mono 16-bit WAV of `seconds` (a fraction allowed) at 8 kHz, silent.
pub(crate) fn wav(seconds: f64) -> Vec<u8> {
    let rate = 8000_u32;
    let samples = (f64::from(rate) * seconds).round() as usize;
    let data = vec![0_u8; samples * 2];
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// An opaque PNG of `width` x `height`.
pub(crate) fn png_of(width: u32, height: u32) -> Vec<u8> {
    let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([9, 8, 7, 255]));
    let mut bytes = Vec::new();
    picture
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

/// One wrong file: the item it is for, the slot, the file and what the
/// one check says of it.
pub(crate) struct WrongFile {
    /// The item, `kind/id`.
    pub(crate) item: &'static str,
    /// The slot.
    pub(crate) slot: &'static str,
    /// A name for the file, with its extension.
    pub(crate) name: &'static str,
    /// Its type.
    pub(crate) mime: &'static str,
    /// Its bytes.
    pub(crate) bytes: Vec<u8>,
    /// The problem every path refuses it with.
    pub(crate) error: ContractError,
}

/// The four wrong files: a 4-frame hop index against a 6-frame spec, a
/// 61 s WAV against `seconds: 60`, a 48x48 PNG against a 32x32 `image@1`,
/// and a map naming a tile the linked set lacks.
pub(crate) fn wrong_files() -> Vec<WrongFile> {
    let frames: Vec<_> = (0..4).map(|n| json!({"x": n * 16, "y": 0})).collect();
    let index = json!({
        "frame_size": "16x16", "fps": 8, "sheet": "hop.png",
        "states": [{"name": "hop", "frames": frames}],
    });
    let map = json!({
        "width": 3, "height": 1, "tileset": "meadow",
        "grid": [["grass", "lava", null]], "entities": [],
    });
    vec![
        WrongFile {
            item: "creature/frog",
            slot: "sprite",
            name: "hop.json",
            mime: "application/json",
            bytes: index.to_string().into_bytes(),
            error: ContractError::new("/states/0/frames", "6 frames", "4 frames")
                .held_by(&["states"]),
        },
        WrongFile {
            item: "level/one",
            slot: "music",
            name: "one.wav",
            mime: "audio/wav",
            bytes: wav(70.0),
            error: ContractError::new(
                "",
                "a sound of about 60 s (within 10%, 54.0-66.0\u{a0}s)",
                "one of 70.0 s",
            )
            .fix("make it again at the spec's length")
            .held_by(&["seconds"])
            .off(panel_spec::contract::Off::Over),
        },
        WrongFile {
            item: "portrait/frog",
            slot: "picture",
            name: "frog.png",
            mime: "image/png",
            bytes: png_of(48, 48),
            error: ContractError::new("", "a picture of exactly 32x32 pixels", "48x48 pixels")
                .fix("make it again at the spec's size")
                .held_by(&["width", "height"]),
        },
        WrongFile {
            item: "level/one",
            slot: "map",
            name: "one.json",
            mime: "application/json",
            bytes: map.to_string().into_bytes(),
            error: ContractError::new(
                "/grid/0/1",
                "null or one of the tile set's tiles (grass)",
                "\"lava\"",
            )
            .fix("name a tile of the linked tile set, or null for an empty cell"),
        },
    ]
}
