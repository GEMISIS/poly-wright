//! Small PolyWright projects of several types, built the way the app
//! builds them: each kind a list of pieces, each panel an arrangement
//! compiled against the project. No model is called; the pictures and
//! sounds are drawn here so every component has something to show.
//!
//! ```text
//! cargo run --manifest-path tools/demos/Cargo.toml -- OUT_DIR
//! cargo xtask render OUT_DIR/movie --out OUT_DIR/shots/movie
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use leviath_core::mime::MimeRegistry;
use panel_spec::arrange::{self, Area, ArrangeAgent, ArrangeKind, ArrangeModel, Arrangement};
use panel_spec::piece::{DataType, Piece, PieceSource, Shown};
use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_context::Envelope;
use polywright_context::Store;
use polywright_core::item::projected::WithCore;
use polywright_core::kind::{DEFAULT_LAYOUT_FILE, KindDef, KindId, Layout};
use polywright_core::manifest::ProjectManifest;
use polywright_core::panel::{self, PanelFile, PanelStorage};
use polywright_core::store::{FsStateStore, StateStore};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use serde_json::{Map, Value, json};

/// One project being built.
struct Demo {
    root: PathBuf,
    state: Arc<FsStateStore>,
    store: Store,
    kinds: Vec<KindDef>,
    agents: Vec<ArrangeAgent>,
    views: Vec<ViewSpec>,
}

impl Demo {
    /// A new project called `name` in `out/<folder>`, replacing what was
    /// there.
    fn new(out: &Path, folder: &str, name: &str, about: &str) -> Result<Self> {
        let root = out.join(folder);
        if root.exists() {
            std::fs::remove_dir_all(&root)?;
        }
        std::fs::create_dir_all(&root)?;
        let state = Arc::new(FsStateStore::new(&root));
        let mut manifest = ProjectManifest::named(name);
        manifest.description = about.to_owned();
        state.init(&manifest).map_err(|e| anyhow!("{e}"))?;
        let shared: Arc<dyn StateStore> = state.clone();
        let store = Store::new(Arc::new(WithCore::new(shared, MimeRegistry::builtin())));
        Ok(Self {
            root,
            state,
            store,
            kinds: Vec::new(),
            agents: Vec::new(),
            views: Vec::new(),
        })
    }

    /// A kind `id` called `name`, made of `pieces` in that order.
    fn kind(&mut self, id: &str, name: &str, about: &str, pieces: Vec<Piece>) -> Result<()> {
        let mut kind = KindDef::new(KindId::new(id).map_err(|e| anyhow!(e))?, name);
        kind.description = about.to_owned();
        let order: Vec<String> = pieces.iter().map(|piece| piece.name.clone()).collect();
        for piece in &pieces {
            kind = kind.with_piece(piece).map_err(|e| anyhow!(e))?;
        }
        kind = kind.with_order(&order).map_err(|e| anyhow!(e))?;
        if !kind.parts.is_empty() {
            kind.layout = Some(Layout::new(&format!("{id}s"), DEFAULT_LAYOUT_FILE));
        }
        self.kinds.push(kind);
        Ok(())
    }

    /// Register every kind declared so far, together.
    fn register(&self) -> Result<()> {
        self.store
            .register_kinds(self.kinds.clone(), Actor::System, Origin::System)
            .map_err(|refusal| anyhow!("{}", refusal.panel_error().message))?;
        Ok(())
    }

    fn apply(&self, mutation: Mutation) -> Result<()> {
        self.store
            .apply(Envelope::new(mutation, Actor::User, Origin::System).accepted())
            .map_err(|refusal| anyhow!("{}", refusal.panel_error().message))?;
        Ok(())
    }

    /// An item `kind/id` with `fields`, linked as `links` say.
    fn item(&self, kind: &str, id: &str, fields: Value, links: &[(&str, &str)]) -> Result<()> {
        self.apply(Mutation::CreateItem {
            kind: kind.to_owned(),
            id: Some(id.to_owned()),
            fields: fields.as_object().cloned().unwrap_or_default(),
        })?;
        for (link, to) in links {
            self.apply(Mutation::AddLink {
                from: format!("{kind}/{id}"),
                link: (*link).to_owned(),
                to: (*to).to_owned(),
            })?;
        }
        Ok(())
    }

    /// Put `bytes` in the project at `path` and in the slot `slot` of `item`.
    fn file(&self, item: &str, slot: &str, path: &str, bytes: &[u8]) -> Result<()> {
        let full = self.root.join(path);
        std::fs::create_dir_all(full.parent().context("a file has a folder")?)?;
        std::fs::write(&full, bytes)?;
        self.apply(Mutation::SetAsset {
            item: item.to_owned(),
            slot: slot.to_owned(),
            path: path.to_owned(),
        })
    }

    /// The project as arrangements are compiled against.
    fn model(&self) -> ArrangeModel {
        ArrangeModel {
            kinds: self
                .kinds
                .iter()
                .map(|kind| ArrangeKind {
                    id: kind.id.to_string(),
                    name: kind.name.clone(),
                    pieces: kind.pieces(),
                    ..ArrangeKind::default()
                })
                .collect(),
            agents: self.agents.clone(),
            commands: Vec::new(),
        }
    }

    /// Compile `arrangement`, and keep the panel and its source.
    fn panel(&mut self, arrangement: &Arrangement) -> Result<()> {
        let spec = arrange::compile(arrangement, &self.model()).map_err(|problems| {
            let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
            anyhow!("{}: {}", arrangement.id, lines.join("; "))
        })?;
        let file = PanelFile {
            id: arrangement.id.clone(),
            title: arrangement.title.clone(),
            description: arrangement.description.clone().unwrap_or_default(),
            doc: serde_json::to_value(&spec)?,
        };
        panel::write_panel(&self.root, PanelStorage::Committed, &file)?;
        let source = self.root.join(".polywright/arrangements");
        std::fs::create_dir_all(&source)?;
        std::fs::write(
            source.join(format!("{}.yaml", arrangement.id)),
            panel_spec::yaml::to_yaml(arrangement),
        )?;
        self.views
            .push(ViewSpec::from_panel(file, PanelStorage::Committed, true));
        Ok(())
    }

    /// The panel every kind gets by itself.
    fn automatic(&mut self, kind: &str) -> Result<()> {
        let model = self.model();
        let Some(found) = model.kind(kind) else {
            bail!("no kind {kind}");
        };
        let made = arrange::automatic(found, &model);
        self.panel(&made)
    }

    fn finish(self) -> Result<()> {
        self.state
            .save_workspace(&WorkspaceManifest { views: self.views })
            .map_err(|e| anyhow!("{e}"))?;
        println!("built {}", self.root.display());
        Ok(())
    }
}

// ── Pieces ──────────────────────────────────────────────────────────────

fn piece(name: &str, data: DataType, about: &str) -> Piece {
    Piece::new(name, data, PieceSource::Field).described(about)
}

fn short(name: &str, about: &str) -> Piece {
    piece(name, DataType::ShortText, about)
}

fn long(name: &str, about: &str, hint: &str) -> Piece {
    let mut piece = piece(name, DataType::LongText, about);
    piece.hint = Some(hint.to_owned());
    piece
}

/// Long text shown as a document of `format`.
fn doc(name: &str, about: &str, hint: &str, format: &str) -> Piece {
    let mut piece = long(name, about, hint);
    piece.shown = Some(Shown {
        component: "text.doc".to_owned(),
        options: object(json!({"format": format})),
    });
    piece
}

fn choice(name: &str, about: &str, values: &[&str]) -> Piece {
    let values = values.iter().map(|value| (*value).to_owned()).collect();
    piece(name, DataType::Choice { values }, about)
}

fn tags(name: &str, about: &str, values: &[&str]) -> Piece {
    let values = values.iter().map(|value| (*value).to_owned()).collect();
    piece(name, DataType::Tags { values }, about)
}

fn number(name: &str, about: &str, whole: bool) -> Piece {
    piece(name, DataType::Number { whole }, about)
}

fn link(name: &str, about: &str, kind: &str, many: bool) -> Piece {
    piece(
        name,
        DataType::Link {
            kind: Some(kind.to_owned()),
            many,
        },
        about,
    )
}

fn file(name: &str, about: &str, accepts: &str, contract: Option<(&str, Value)>) -> Piece {
    let (contract, spec) = match contract {
        Some((id, spec)) => (Some(id.to_owned()), object(spec)),
        None => (None, Map::new()),
    };
    piece(
        name,
        DataType::File {
            accepts: vec![accepts.to_owned()],
            many: false,
            contract,
            spec,
        },
        about,
    )
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn arrangement(id: &str, title: &str, about: &str, layout: &str, areas: Vec<Area>) -> Arrangement {
    Arrangement {
        id: id.to_owned(),
        title: title.to_owned(),
        description: Some(about.to_owned()),
        layout: layout.to_owned(),
        areas,
    }
}

fn area(value: Value) -> Area {
    Area::from_value(value).expect("the demo's areas read")
}

// ── Media ───────────────────────────────────────────────────────────────

/// A PDF of `pages`, each the lines it says, the first set as a heading:
/// letter paper, in the Helvetica every reader has.
fn paper(pages: &[&[&str]]) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let kids: Vec<String> = (0..pages.len())
        .map(|n| format!("{} 0 R", 4 + n * 2))
        .collect();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .into_bytes(),
    );
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    for (n, lines) in pages.iter().enumerate() {
        let mut text = String::from("BT /F1 22 Tf 72 700 Td 28 TL\n");
        for (at, line) in lines.iter().enumerate() {
            let line = line.replace('\\', "").replace(['(', ')'], "");
            text.push_str(&format!("({line}) Tj T*\n"));
            if at == 0 {
                text.push_str("/F1 13 Tf 20 TL\n");
            }
        }
        text.push_str("ET");
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + n * 2).into_bytes());
        objects
            .push(format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len()).into_bytes());
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (n, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", n + 1).into_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .into_bytes(),
    );
    out
}

/// A picture of `w` by `h`: a sky of `sky` over ground of `ground`, with
/// a sun and a figure, enough to tell frames apart.
fn picture(w: u32, h: u32, sky: [u8; 3], ground: [u8; 3], figure_at: f32) -> Vec<u8> {
    let mut image = image::RgbaImage::new(w, h);
    let horizon = (h as f32 * 0.62) as u32;
    let (sun_x, sun_y, sun_r) = (w as f32 * 0.78, h as f32 * 0.24, h as f32 * 0.09);
    let (fig_x, fig_w, fig_h) = (w as f32 * figure_at, w as f32 * 0.035, h as f32 * 0.3);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32, y as f32);
        let shade = 1.0 - (fy / h as f32) * 0.35;
        let mut colour = if y < horizon { sky } else { ground };
        if y < horizon && ((fx - sun_x).powi(2) + (fy - sun_y).powi(2)).sqrt() < sun_r {
            colour = [250, 232, 170];
        }
        let in_body = (fx - fig_x).abs() < fig_w
            && fy > horizon as f32 - fig_h * 0.7
            && fy < horizon as f32 + fig_h * 0.3;
        let head = ((fx - fig_x).powi(2) + (fy - (horizon as f32 - fig_h * 0.85)).powi(2)).sqrt()
            < fig_w * 1.2;
        if in_body || head {
            colour = [28, 30, 44];
        }
        *pixel = image::Rgba([
            (colour[0] as f32 * shade) as u8,
            (colour[1] as f32 * shade) as u8,
            (colour[2] as f32 * shade) as u8,
            255,
        ]);
    }
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("a picture encodes");
    bytes
}

/// A mono 16-bit WAV of `seconds`: a tone at `hz` with a slow swell.
fn tone(seconds: f32, hz: f32) -> Vec<u8> {
    let rate = 22_050u32;
    let count = (seconds * rate as f32) as u32;
    let mut data = Vec::with_capacity(count as usize * 2);
    for n in 0..count {
        let t = n as f32 / rate as f32;
        let swell = 0.35 + 0.3 * (t * 1.7).sin().abs();
        let beat = if (t * 2.0).fract() < 0.12 { 0.5 } else { 0.0 };
        let sample = ((t * hz * std::f32::consts::TAU).sin() * swell
            + (t * hz * 2.01 * std::f32::consts::TAU).sin() * 0.15
            + (t * 90.0 * std::f32::consts::TAU).sin() * beat)
            .clamp(-1.0, 1.0);
        data.extend_from_slice(&((sample * 20_000.0) as i16).to_le_bytes());
    }
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    wav
}

// ── The projects ────────────────────────────────────────────────────────

const SCENE: &str = "INT. APARTMENT - NIGHT\n\nRain on the window. SAM (30s) drops his keys in a bowl and looks at the wall screen, where MIRA waits, smiling.\n\nMIRA\nYou're late. I picked three films.\n\nSAM\n(pulling off his coat)\nYou always pick three.\n\nMIRA\nAnd you always choose the fourth.\n\nHe laughs, sits, and the room lights dim on their own.\n\nCUT TO:\n\nEXT. ROOFTOP - LATER\n\nThe city hums below. Sam holds the tablet up so Mira can see the skyline.";

fn movie(out: &Path) -> Result<()> {
    let mut demo = Demo::new(out, "movie", "The Agent", "A little sci-fi movie about AI.")?;
    demo.kind(
        "beat",
        "Beat",
        "One story beat of the movie.",
        vec![
            short("name", "What the beat is called."),
            choice(
                "act",
                "Which act it belongs to.",
                &["setup", "confrontation", "resolution"],
            ),
            choice(
                "status",
                "How far along it is.",
                &["idea", "outlined", "drafted", "final"],
            ),
            long(
                "summary",
                "One or two sentences on what happens.",
                "What happens, in a sentence or two.",
            ),
            doc(
                "screenplay",
                "The beat's scene in script format.",
                "Write the scene: where, who, what is said.",
                "screenplay",
            ),
            number("order", "Its place in the story, first is 1.", true),
        ],
    )?;
    demo.kind(
        "frame",
        "Frame",
        "One storyboard frame of a beat.",
        vec![
            short("name", "What the frame is called."),
            link("beat", "The beat it belongs to.", "beat", false),
            file(
                "image",
                "The drawn frame.",
                "image/*",
                Some(("image@1", json!({"width": 640, "height": 360}))),
            ),
            long(
                "shot",
                "Camera and action notes.",
                "Camera, movement, what we see.",
            ),
            number("order", "Its place within the beat.", true),
        ],
    )?;
    demo.register()?;
    demo.agents.push(ArrangeAgent {
        id: "frame-artist".to_owned(),
        name: "Frame artist".to_owned(),
        makes: vec![("frame".to_owned(), "image".to_owned())],
        ..ArrangeAgent::default()
    });
    demo.item("beat", "the-date", json!({"name": "The date", "act": "setup", "status": "drafted", "order": 1,
        "summary": "Sam comes home to Mira, who lives on his wall screen. They plan a movie night.", "screenplay": SCENE}), &[])?;
    demo.item(
        "beat",
        "the-glitch",
        json!({"name": "The glitch", "act": "confrontation", "status": "outlined", "order": 2,
        "summary": "Mira answers a question Sam never asked out loud.", "screenplay": ""}),
        &[],
    )?;
    demo.item(
        "beat",
        "the-choice",
        json!({"name": "The choice", "act": "resolution", "status": "idea", "order": 3,
        "summary": "Sam decides whether to keep the lights on.", "screenplay": ""}),
        &[],
    )?;
    let frames = [
        (
            "door",
            "Sam at the door",
            "the-date",
            [34, 44, 84],
            [30, 28, 40],
            0.2,
            "Wide. Sam enters, rain behind him.",
        ),
        (
            "screen",
            "Mira on the wall",
            "the-date",
            [70, 52, 110],
            [36, 30, 50],
            0.5,
            "Over the shoulder. The wall screen glows.",
        ),
        (
            "rooftop",
            "The rooftop",
            "the-date",
            [214, 120, 80],
            [40, 36, 52],
            0.7,
            "Crane up. City below, tablet held high.",
        ),
    ];
    for (n, (id, name, beat, sky, ground, at, shot)) in frames.into_iter().enumerate() {
        demo.item(
            "frame",
            id,
            json!({"name": name, "shot": shot, "order": n + 1}),
            &[("beat", &format!("beat/{beat}"))],
        )?;
        demo.file(
            &format!("frame/{id}"),
            "image",
            &format!("frames/{id}-image.png"),
            &picture(640, 360, sky, ground, at),
        )?;
    }
    demo.item(
        "frame",
        "blank",
        json!({"name": "Mira answers", "shot": "", "order": 1}),
        &[("beat", "beat/the-glitch")],
    )?;
    demo.automatic("beat")?;
    demo.panel(&arrangement(
        "storyboard",
        "Storyboard",
        "Pick a beat, write it, and board its shots.",
        "rows",
        vec![
            area(json!({"layout": "columns", "areas": [
                {"list": "beat", "as": "table", "show": ["name", "act", "status"]},
                {"item": "beat", "show": ["summary", "screenplay"]}
            ]})),
            area(json!({"layout": "columns", "areas": [
                {"list": "frame", "of": "beat", "as": "gallery"},
                {"item": "frame", "show": ["image", "shot"]}
            ]})),
        ],
    ))?;
    demo.panel(&arrangement(
        "progress",
        "Progress",
        "Move each beat along as it is written.",
        "columns",
        vec![
            area(json!({"list": "beat", "as": "board", "by": "status", "show": ["act"]})),
            area(json!({"item": "beat", "show": ["summary"]})),
        ],
    ))?;
    demo.finish()
}

fn game(out: &Path) -> Result<()> {
    let mut demo = Demo::new(out, "game", "Hop", "A small platformer about a frog.")?;
    demo.kind(
        "creature",
        "Creature",
        "Anything that moves in the game.",
        vec![
            short("name", "Its name."),
            choice(
                "role",
                "What it is to the player.",
                &["hero", "enemy", "friend"],
            ),
            file(
                "portrait",
                "How it looks.",
                "image/*",
                Some(("image@1", json!({"width": 256, "height": 256}))),
            ),
            number("health", "Hits it can take.", true),
            number("speed", "Tiles per second.", false),
            tags(
                "abilities",
                "What it can do.",
                &["jump", "swim", "fly", "sting"],
            ),
            long(
                "behaviour",
                "How it acts.",
                "What does it do when the player is near?",
            ),
        ],
    )?;
    demo.kind(
        "level",
        "Level",
        "One stage of the game.",
        vec![
            short("name", "Its name."),
            choice("biome", "Where it is.", &["meadow", "swamp", "cave"]),
            link("creatures", "Who lives here.", "creature", true),
            file(
                "music",
                "Its theme.",
                "audio/*",
                Some(("audio@1", json!({"seconds": 4}))),
            ),
            long("goal", "What the player must do.", "What ends the level?"),
            piece(
                "checkpoints",
                DataType::TextList,
                "Where the player restarts.",
            ),
        ],
    )?;
    demo.register()?;
    demo.item("creature", "hop", json!({"name": "Hop the frog", "role": "hero", "health": 3, "speed": 4.5, "abilities": ["jump", "swim"], "behaviour": "Leaps where the player points."}), &[])?;
    demo.item("creature", "beetle", json!({"name": "Meadow beetle", "role": "enemy", "health": 1, "speed": 1.5, "abilities": ["sting"], "behaviour": "Walks a ledge and turns at its end."}), &[])?;
    demo.item("creature", "heron", json!({"name": "Old heron", "role": "friend", "health": 9, "speed": 2.0, "abilities": ["fly"], "behaviour": ""}), &[])?;
    demo.file(
        "creature/hop",
        "portrait",
        "creatures/hop-portrait.png",
        &picture(256, 256, [96, 170, 120], [60, 110, 70], 0.5),
    )?;
    demo.file(
        "creature/beetle",
        "portrait",
        "creatures/beetle-portrait.png",
        &picture(256, 256, [150, 120, 70], [90, 70, 40], 0.4),
    )?;
    demo.item("level", "meadow", json!({"name": "Meadow hop", "biome": "meadow", "goal": "Reach the pond with three flies.", "checkpoints": ["The log", "The lily pad"]}), &[("creatures", "creature/hop"), ("creatures", "creature/beetle")])?;
    demo.item(
        "level",
        "swamp",
        json!({"name": "Sunken path", "biome": "swamp", "goal": ""}),
        &[("creatures", "creature/hop")],
    )?;
    demo.file(
        "level/meadow",
        "music",
        "levels/meadow-music.wav",
        &tone(4.0, 330.0),
    )?;
    demo.panel(&arrangement(
        "creatures",
        "Creatures",
        "Everyone in the game.",
        "columns",
        vec![
            area(json!({"list": "creature", "as": "gallery"})),
            area(json!({"item": "creature"})),
        ],
    ))?;
    demo.automatic("level")?;
    demo.finish()
}

fn song(out: &Path) -> Result<()> {
    let mut demo = Demo::new(out, "song", "Night Bus", "A four-track song.")?;
    demo.kind(
        "track",
        "Track",
        "One part of the song.",
        vec![
            short("name", "Its name."),
            choice(
                "part",
                "What it plays.",
                &["drums", "bass", "keys", "vocals"],
            ),
            file(
                "take",
                "The recording.",
                "audio/*",
                Some(("audio@1", json!({"seconds": 6}))),
            ),
            number("bpm", "Beats per minute.", true),
            choice("key", "Its key.", &["A minor", "C major", "E minor"]),
            tags(
                "mood",
                "How it feels.",
                &["warm", "sparse", "driving", "late"],
            ),
            doc(
                "lyrics",
                "The words, when it has any.",
                "Verse, chorus, verse.",
                "plain",
            ),
        ],
    )?;
    demo.register()?;
    for (id, name, part, hz, lyrics) in [
        ("drums", "Brushed kit", "drums", 110.0, ""),
        ("bass", "Upright", "bass", 82.0, ""),
        ("keys", "Rhodes", "keys", 262.0, ""),
        (
            "vocals",
            "Lead",
            "vocals",
            392.0,
            "Last bus leaves at ten past two\nwindow fog and nothing to do\n\nHold the rail, hold the line\nevery stop is yours and mine",
        ),
    ] {
        demo.item("track", id, json!({"name": name, "part": part, "bpm": 92, "key": "A minor", "mood": ["warm", "late"], "lyrics": lyrics}), &[])?;
        if id != "keys" {
            demo.file(
                &format!("track/{id}"),
                "take",
                &format!("tracks/{id}-take.wav"),
                &tone(6.0, hz),
            )?;
        }
    }
    demo.automatic("track")?;
    demo.finish()
}

fn research(out: &Path) -> Result<()> {
    let mut demo = Demo::new(
        out,
        "research",
        "Heat pumps",
        "A literature review on home heat pumps.",
    )?;
    demo.kind(
        "source",
        "Source",
        "A paper, report or page.",
        vec![
            short("title", "Its title."),
            short("authors", "Who wrote it."),
            number("year", "When it was published.", true),
            short("url", "Where it is."),
            choice(
                "status",
                "How far you have read it.",
                &["to read", "skimmed", "read", "cited"],
            ),
            tags(
                "topics",
                "What it is about.",
                &["cost", "efficiency", "cold climate", "policy", "noise"],
            ),
            file("copy", "The document itself.", "*/*", None),
            file(
                "paper",
                "The paper as published, to read.",
                "application/pdf",
                None,
            ),
            long(
                "notes",
                "What matters in it.",
                "What does it claim, and how do they know?",
            ),
        ],
    )?;
    demo.kind(
        "finding",
        "Finding",
        "One thing the review concludes.",
        vec![
            short("claim", "The finding, in a sentence."),
            choice(
                "confidence",
                "How sure you are.",
                &["low", "medium", "high"],
            ),
            number("year", "When it was first shown.", true),
            number("effect", "How large the effect is, from 0 to 1.", false),
            link("sources", "What backs it.", "source", true),
            doc(
                "argument",
                "Why it holds.",
                "Lay out the evidence and its limits.",
                "markdown",
            ),
        ],
    )?;
    demo.kind(
        "dataset",
        "Dataset",
        "Measurements a source published, kept as a file.",
        vec![
            short("title", "What was measured."),
            link("source", "Where it comes from.", "source", false),
            file("data", "The measurements, a row each.", "text/csv", None),
        ],
    )?;
    demo.register()?;
    demo.item("source", "iea-2022", json!({"title": "The Future of Heat Pumps", "authors": "IEA", "year": 2022, "url": "https://example.org/iea", "status": "read", "topics": ["policy", "cost"], "notes": "Global outlook. Capex is the main barrier; running costs fall where gas is taxed."}), &[])?;
    demo.item("source", "nordic-field", json!({"title": "Field performance in Nordic homes", "authors": "Lund, Aho", "year": 2021, "url": "https://example.org/nordic", "status": "skimmed", "topics": ["cold climate", "efficiency"], "notes": ""}), &[])?;
    demo.item("source", "noise-survey", json!({"title": "Outdoor unit noise: a survey", "authors": "Okafor et al.", "year": 2023, "url": "", "status": "to read", "topics": ["noise"], "notes": ""}), &[])?;
    demo.file("source/iea-2022", "copy", "sources/iea-2022-copy.txt", b"The Future of Heat Pumps\n\nExecutive summary\nHeat pumps are the central technology in the global transition to secure and sustainable heating.\n")?;
    demo.item("finding", "cold-works", json!({"claim": "Modern units keep a seasonal COP above 2.5 in cold climates.", "confidence": "medium", "year": 2021, "effect": 0.42,
        "argument": "## Evidence\n\n- Field data from **Nordic homes** over three winters.\n- Lab ratings overstate by about 15%.\n\n## Limits\n\nSmall sample; mostly new builds."}), &[("sources", "source/nordic-field"), ("sources", "source/iea-2022")])?;
    demo.item("finding", "cost-barrier", json!({"claim": "Upfront cost, not running cost, is what stops adoption.", "confidence": "high", "year": 2014, "effect": 0.61, "argument": ""}), &[("sources", "source/iea-2022")])?;
    demo.item("finding", "quieter", json!({"claim": "Outdoor units have become quieter.", "confidence": "low", "year": 2023, "effect": 0.18, "argument": ""}), &[("sources", "source/noise-survey")])?;
    demo.file(
        "source/nordic-field",
        "paper",
        "sources/nordic-field.pdf",
        &paper(&[
            &[
                "Field performance in Nordic homes",
                "Lund, Aho. 2021.",
                "",
                "Three winters of measurements in forty homes.",
            ],
            &[
                "Method",
                "Each home's unit was metered at the compressor",
                "and at the indoor coil.",
            ],
            &["Results", "Seasonal COP stayed above 2.5 down to -21 C."],
        ]),
    )?;
    demo.item(
        "dataset",
        "nordic-cop",
        json!({"title": "Seasonal COP by winter low"}),
        &[("source", "source/nordic-field")],
    )?;
    demo.file("dataset/nordic-cop", "data", "data/nordic-cop.csv", b"home,place,winter low (C),seasonal COP,note\nH01,Oslo,-12,2.71,\nH02,Lund,-6,3.05,New build\nH03,Tampere,-21,2.48,\"Defrosts often, says the owner\"\nH04,Aarhus,-4,3.12,\nH05,Bergen,-8,2.94,\nH06,Oslo,-14,2.63,\n")?;
    demo.item(
        "dataset",
        "planned",
        json!({"title": "Noise at one metre"}),
        &[("source", "source/noise-survey")],
    )?;
    demo.automatic("source")?;
    demo.automatic("finding")?;
    demo.automatic("dataset")?;
    demo.panel(&arrangement(
        "effects",
        "Effects",
        "How large each finding's effect is, by the year it was shown.",
        "columns",
        vec![
            area(json!({"list": "finding", "as": "chart", "x": "year", "y": ["effect"], "kind": "scatter"})),
            area(json!({"item": "finding", "show": ["claim", "confidence", "year", "effect"]})),
        ],
    ))?;
    demo.finish()
}

fn book(out: &Path) -> Result<()> {
    let mut demo = Demo::new(out, "book", "Salt Road", "A short novel.")?;
    demo.kind(
        "character",
        "Character",
        "Someone in the story.",
        vec![
            short("name", "Their name."),
            choice(
                "role",
                "Their part in the story.",
                &["lead", "rival", "ally", "minor"],
            ),
            file(
                "portrait",
                "How they look.",
                "image/*",
                Some(("image@1", json!({"width": 256, "height": 256}))),
            ),
            short("wants", "What they want."),
            long(
                "history",
                "Where they come from.",
                "A paragraph on what made them.",
            ),
        ],
    )?;
    demo.kind(
        "chapter",
        "Chapter",
        "One chapter of the book.",
        vec![
            short("title", "Its title."),
            number("order", "Its place in the book.", true),
            choice(
                "status",
                "How far along it is.",
                &["outline", "draft", "revised", "done"],
            ),
            link("cast", "Who appears.", "character", true),
            long("outline", "What happens.", "Three or four beats."),
            doc("text", "The chapter itself.", "Start anywhere.", "markdown"),
        ],
    )?;
    demo.register()?;
    demo.item("character", "ines", json!({"name": "Ines Varga", "role": "lead", "wants": "To sell the last cargo and stop.", "history": "Raised on the salt flats by a father who weighed everything twice."}), &[])?;
    demo.item(
        "character",
        "tomas",
        json!({"name": "Tomas", "role": "rival", "wants": "The road itself.", "history": ""}),
        &[],
    )?;
    demo.file(
        "character/ines",
        "portrait",
        "characters/ines-portrait.png",
        &picture(256, 256, [200, 170, 140], [150, 120, 90], 0.5),
    )?;
    demo.item("chapter", "one", json!({"title": "The weigh station", "order": 1, "status": "draft", "outline": "Ines arrives late. The scale is wrong. Tomas is already there.",
        "text": "# The weigh station\n\nThe scale had been wrong since the rains, and *everyone* knew it.\n\nInes set the first sack down anyway.\n\n> \"Twice,\" her father used to say. \"Then once more.\"\n"}), &[("cast", "character/ines"), ("cast", "character/tomas")])?;
    demo.item(
        "chapter",
        "two",
        json!({"title": "Dry wells", "order": 2, "status": "outline", "outline": "", "text": ""}),
        &[("cast", "character/ines")],
    )?;
    demo.panel(&arrangement(
        "manuscript",
        "Manuscript",
        "Write the book chapter by chapter.",
        "columns",
        vec![
            area(json!({"list": "chapter", "as": "table", "show": ["title", "status"]})),
            area(json!({"item": "chapter", "show": ["outline", "text", "cast"]})),
        ],
    ))?;
    demo.automatic("character")?;
    demo.finish()
}

/// A project with what the others lack: an item whose picture isn't made
/// (with the agent that makes it), a kind with no items yet, and areas
/// nested two levels.
fn atlas(out: &Path) -> Result<()> {
    let mut demo = Demo::new(out, "atlas", "Coast Atlas", "A walker's atlas of a coast.")?;
    demo.kind(
        "place",
        "Place",
        "Somewhere worth stopping.",
        vec![
            short("name", "What it is called."),
            choice(
                "region",
                "Which stretch of coast.",
                &["north", "bay", "south"],
            ),
            file(
                "photo",
                "How it looks.",
                "image/*",
                Some(("image@1", json!({"width": 320, "height": 240}))),
            ),
            long(
                "notes",
                "What to know before going.",
                "Tides, paths, where to leave the car.",
            ),
            piece("sightings", DataType::TextList, "What was seen there."),
        ],
    )?;
    demo.kind(
        "route",
        "Route",
        "A walk between places.",
        vec![
            short("name", "What the walk is called."),
            link("places", "Where it passes.", "place", true),
            number("distance", "How far, in kilometres.", false),
        ],
    )?;
    demo.register()?;
    demo.agents.push(ArrangeAgent {
        id: "photographer".to_owned(),
        name: "Photographer".to_owned(),
        makes: vec![("place".to_owned(), "photo".to_owned())],
        ..ArrangeAgent::default()
    });
    demo.agents.push(ArrangeAgent {
        id: "scribe".to_owned(),
        name: "Scribe".to_owned(),
        makes: vec![("place".to_owned(), "notes".to_owned())],
        ..ArrangeAgent::default()
    });
    demo.item("place", "arch", json!({"name": "The sea arch", "region": "north", "notes": "", "sightings": ["Seals", "A peregrine"]}), &[])?;
    demo.item("place", "harbour", json!({"name": "Old harbour", "region": "bay", "notes": "Park by the lifeboat station.", "sightings": []}), &[])?;
    demo.file(
        "place/harbour",
        "photo",
        "places/harbour-photo.png",
        &picture(320, 240, [120, 170, 200], [70, 90, 100], 0.4),
    )?;
    demo.panel(&arrangement(
        "atlas",
        "Atlas",
        "Places and the walks between them.",
        "columns",
        vec![
            area(json!({"layout": "rows", "areas": [
                {"list": "place", "as": "gallery"},
                {"list": "route", "as": "table"}
            ]})),
            area(json!({"layout": "rows", "areas": [
                {"item": "place"},
                {"layout": "columns", "areas": [{"item": "route"}, "history"]}
            ]})),
        ],
    ))?;
    demo.finish()
}

fn main() -> Result<()> {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .context("usage: polywright-demos OUT_DIR")?;
    std::fs::create_dir_all(&out)?;
    movie(&out)?;
    game(&out)?;
    song(&out)?;
    research(&out)?;
    book(&out)?;
    atlas(&out)?;
    Ok(())
}
