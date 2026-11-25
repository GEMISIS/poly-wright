//! Blocks: the hand-written Leviath blueprints project agents are built
//! from.
//!
//! A block does one job (make a picture, judge what was made) and owns
//! everything that job needs inside the run: its regions, tools, routing
//! and models. Whoever uses it gives it typed inputs and reads what it
//! declares it hands back, so nothing about a block is rewritten per agent
//! or per task. A project agent is a block with fixed inputs, or a short
//! blueprint whose stages hand work to blocks.
//!
//! Each block is a template beside this file (`graphs/blocks/*.toml`) in
//! the format of a blueprint's `[graph]` table, with three keys Leviath
//! does not have, because Leviath has no model roles: a stage names
//! `model_role` (a text role, as the built-in agents do), `model_purpose`
//! (`{ mime, purpose }`, what a media stage makes) or `model_reads`
//! (`{ mime, says }`, what a stage that judges media must take).
//! [`Block::render`] turns them into the stage's `models` for one machine:
//!
//! - a role becomes its ranked list
//!   ([`polywright_core::capability::roles`]);
//! - a purpose becomes the connected models that make the type for it, as
//!   [`find_models`](polywright_core::capability::lookup::find_models)
//!   ranks them over Leviath's catalog: unfit ones left out, those not
//!   known to be made for the purpose used only where no connected one is,
//!   at most [`PER_MAKER`] of one maker and [`MAX_MODELS`] in all, so a
//!   provider that stops serving its models leaves the stage somewhere to
//!   go;
//! - what a stage reads becomes the connected models that take the type
//!   and call tools, capped the same way. Where there are none, the stage
//!   keeps the role it names beside it, and the region `says` names is
//!   seeded with which of the two holds: a check that cannot hear a sound
//!   passes it unheard, and says so, since PolyWright measures what lands.
//!
//! Every name is bare: the route is Leviath's, by the user's provider
//! order. A block whose media stage has no connected model cannot be
//! rendered ([`Unrendered`]), and says what to connect.
//!
//! A rendered block is an ordinary built-in
//! ([`SpecialistDefinition::blueprint`]): installed as `polywright-<id>`
//! and named by its digest. Because the list depends on the machine, its
//! digest can change with no new build of PolyWright.
//!
//! One template may be rendered under several names where only the models
//! and a seeded `rules` region differ: a stage's models cannot be chosen by
//! an input, so pictures and sprites are two blocks ([`MAKE_IMAGE_ID`],
//! [`MAKE_SPRITE_ID`]), and music, speech and sound effects three
//! ([`MAKE_MUSIC_ID`], [`MAKE_SPEECH_ID`], [`MAKE_SOUND_ID`]). A block's
//! `model` input still puts the caller's pick first for one run.
//!
//! What a block answers with is one of four things: most hand back a
//! verdict on what they made, beside the file; the text block's answer is
//! the text itself, and the data block's ([`MAKE_DATA_ID`]) the data file
//! itself, held to its part's spec, each landed on its piece by PolyWright;
//! and the code block
//! ([`MAKE_CODE_ID`]) is PolyWright's coder under a block's name, which
//! reports its change.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use polywright_backend::{ShippedBlueprint, SpecialistDefinition};
use polywright_core::blueprints;
use polywright_core::capability::lookup::{Answer as Found, MakerOption, ModelSnapshot, Query};
use polywright_core::capability::roles;
use polywright_core::capability::{Direction, Fitness};
use polywright_core::report::CheckedReport;
use serde_json::{Value, json};

use crate::specialists::{seed, set_schema};

mod coder;
mod rules;

use rules::Rules;

const MAKE_IMAGE: &str = include_str!("graphs/blocks/make_image.toml");
const CHECK: &str = include_str!("graphs/blocks/check.toml");
const MAKE_TEXT: &str = include_str!("graphs/blocks/make_text.toml");
const MAKE_VIDEO: &str = include_str!("graphs/blocks/make_video.toml");
const MAKE_AUDIO: &str = include_str!("graphs/blocks/make_audio.toml");
const MAKE_FRAMES: &str = include_str!("graphs/blocks/make_frames.toml");
const MAKE_PIECES: &str = include_str!("graphs/blocks/make_pieces.toml");
const MAKE_LONG: &str = include_str!("graphs/blocks/make_long.toml");
const MAKE_DATA: &str = include_str!("graphs/blocks/make_data.toml");

/// The block that makes one picture: a whole scene, a cut-out or a tile.
pub const MAKE_IMAGE_ID: &str = "make-image";
/// The block that makes one sprite picture: a subject on a plain
/// background, such as one frame of an animation.
pub const MAKE_SPRITE_ID: &str = "make-sprite";
/// The block that judges one made picture or text.
pub const CHECK_ID: &str = "check";
/// The block that writes one text: prose, a script, a table or a data
/// file.
pub const MAKE_TEXT_ID: &str = "make-text";
/// The block that writes one data file to its part's contract: a level's map,
/// an item's values, any JSON a part keeps.
pub const MAKE_DATA_ID: &str = "make-data";
/// The block that films one clip, from an ordered list of frame pictures
/// when it is given one.
pub const MAKE_VIDEO_ID: &str = "make-video";
/// The block that composes one piece of music.
pub const MAKE_MUSIC_ID: &str = "make-music";
/// The block that speaks one line or passage.
pub const MAKE_SPEECH_ID: &str = "make-speech";
/// The block that makes one sound effect.
pub const MAKE_SOUND_ID: &str = "make-sound";
/// The block that changes the project's code: PolyWright's coder.
pub const MAKE_CODE_ID: &str = "make-code";
/// The set block that draws an animated sprite's frames, a worker a frame.
pub const MAKE_FRAMES_ID: &str = "make-frames";
/// The set block that draws a part's still pictures, a worker a piece.
pub const MAKE_PIECES_ID: &str = "make-pieces";
/// The set block that composes music longer than one request makes.
pub const MAKE_LONG_MUSIC_ID: &str = "make-long-music";
/// The set block that speaks a passage longer than one request makes.
pub const MAKE_LONG_SPEECH_ID: &str = "make-long-speech";
/// The set block that makes a sound effect longer than one request makes.
pub const MAKE_LONG_SOUND_ID: &str = "make-long-sound";
/// The set block that films a clip longer than one request makes.
pub const MAKE_LONG_VIDEO_ID: &str = "make-long-video";

/// The folder of a set block's working directory its runs keep the
/// pictures their workers draw from: the key pose and frames before, the
/// pieces drawn so far, and what PolyWright puts there for them. Never a
/// project file: PolyWright reads what the workers made from the workers.
pub const SETS_FOLDER: &str = ".pw-sets";

/// The most models a media stage is rendered with.
pub const MAX_MODELS: usize = 4;
/// The most of them from one maker, so the list spans makers when more
/// than one is connected.
pub const PER_MAKER: usize = 2;

/// The stage key that names what a media stage makes, in a template.
const PURPOSE_KEY: &str = "model_purpose";
/// The stage key that names what a stage that judges media must take, and
/// the region that is told whether its model does, in a template.
const READS_KEY: &str = "model_reads";

/// One block PolyWright ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    /// Its id, such as `make-image`: installed as `polywright-make-image`.
    pub id: &'static str,
    /// Its display name.
    pub name: &'static str,
    /// What it does and when to use it, for whoever picks a block.
    pub description: &'static str,
    /// Where its graph comes from.
    source: Source,
    /// The purpose its media stages are rendered for, in place of the one
    /// the template names.
    purpose: Option<&'static str>,
    /// What its `rules` region is seeded with, when it has one.
    rules: Option<Rules>,
    /// What it answers with.
    answer: Answer,
    /// For a set block, what its workers make.
    workers: Option<Workers>,
}

/// What a set block's workers make, which PolyWright reads back from each
/// worker by the item it was handed and puts together when the run ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {
    /// An animated sprite's frames, laid out as its sheet.
    Frames,
    /// A part's still pictures, each put in place or packed into its sheet.
    Pieces,
    /// The segments of one sound or clip, joined in order.
    Long(Joined),
}

/// What a long block's segments are joined into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joined {
    /// One sound.
    Audio,
    /// One clip.
    Video,
}

/// The workers of a set block: one a frame, a piece or a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Workers {
    /// What they make.
    pub set: Set,
    /// The block each one runs, by id.
    pub block: &'static str,
    /// The file each one hands back, by name.
    pub artifact: &'static str,
}

/// Where a block's graph comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A template beside this file: a blueprint's `[graph]` table.
    Template(&'static str),
    /// The built-in coder's graph ([`coder::definition`]).
    Coder,
    /// The long-media template, for one worker block.
    Long(Long),
}

/// What the long-media template is rendered for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Long {
    /// The block each segment is made by, by id.
    worker: &'static str,
    /// What it makes.
    mime: &'static str,
    /// What one is, in words.
    what: &'static str,
}

impl Long {
    /// The template, rendered for this worker.
    fn template(self) -> String {
        MAKE_LONG
            .replace("@WORKER@", &blueprints::blueprint_name(self.worker))
            .replace("@MIME@", self.mime)
            .replace("@WHAT@", self.what)
    }
}

/// What a block answers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// A verdict on what it made, held to [`CheckedReport`]'s schema.
    Checked,
    /// The text it wrote, in the shape its caller asks for.
    Text,
    /// The data file it wrote, one JSON value held to its part's spec.
    Data,
    /// The coder's report of its change.
    Code,
}

impl Answer {
    /// What it hands back, for whoever picks a block.
    fn words(self) -> &'static str {
        match self {
            Self::Checked => {
                "Hands back a JSON answer (`verdict`: pass or fail, `findings`, `report`)."
            }
            Self::Text => {
                "Hands back the text itself as its answer, and nothing else: PolyWright lands \
                 it on the piece it is for, under the output name `answer`."
            }
            Self::Data => {
                "Hands back the file itself as its answer, one JSON value and nothing else: \
                 PolyWright lands it on the piece it is for, under the output name `answer`, \
                 and holds it to the piece's contract."
            }
            Self::Code => {
                "Hands back a JSON answer (`outcome`, `files`, `verified`, `caveats`). Its \
                 changes are the files it leaves changed in the working directory."
            }
        }
    }
}

/// A long block's entry: the template rendered for `worker`, which makes
/// `mime`, under `id`.
const fn long(
    id: &'static str,
    (name, description): (&'static str, &'static str),
    worker: Long,
    joined: Joined,
) -> Block {
    let artifact = match joined {
        Joined::Audio => "audio",
        Joined::Video => "video",
    };
    Block {
        id,
        name,
        description,
        source: Source::Long(worker),
        purpose: None,
        rules: None,
        answer: Answer::Checked,
        workers: Some(Workers {
            set: Set::Long(joined),
            block: worker.worker,
            artifact,
        }),
    }
}

/// Every block, in the order they are described.
const BLOCKS: [Block; 16] = [
    Block {
        id: MAKE_IMAGE_ID,
        name: "Make image",
        description: "Makes one picture from words and reference pictures: a whole scene (a \
            storyboard frame, a background, concept art), a single subject to cut out, or one \
            tile. It plans the prompt, draws, looks at the result and redraws at most twice. \
            One picture a run, never a sheet.",
        source: Source::Template(MAKE_IMAGE),
        purpose: None,
        rules: Some(Rules::Image),
        answer: Answer::Checked,
        workers: None,
    },
    Block {
        id: MAKE_SPRITE_ID,
        name: "Make sprite",
        description: "Makes one sprite picture: a single game subject (a character, an enemy, \
            a prop) on a plain background PolyWright cuts out, such as one frame of an \
            animation drawn from its key pose. It plans the prompt, draws, looks at the result \
            and redraws at most twice. One picture a run: PolyWright lays out sheets.",
        source: Source::Template(MAKE_IMAGE),
        purpose: Some("sprite"),
        rules: Some(Rules::Sprite),
        answer: Answer::Checked,
        workers: None,
    },
    Block {
        id: CHECK_ID,
        name: "Check",
        description: "Judges one made picture or text against what was asked for, with a \
            model that looks at it, and hands back pass or fail with what is wrong and what \
            would fix it. It judges content only: sizes, lengths and formats are measured by \
            PolyWright when the file lands.",
        source: Source::Template(CHECK),
        purpose: None,
        rules: None,
        answer: Answer::Checked,
        workers: None,
    },
    Block {
        id: MAKE_TEXT_ID,
        name: "Make text",
        description: "Writes one text from words and the files it is given to read: prose, a \
            script, a document, notes or a source file. It reads its references and the \
            project's files, asks the user only what they alone can answer, and hands the text \
            back as its answer, which lands on the piece it is for. Also the block for work \
            that only reads the project and reports.",
        source: Source::Template(MAKE_TEXT),
        purpose: None,
        rules: None,
        answer: Answer::Text,
        workers: None,
    },
    Block {
        id: MAKE_DATA_ID,
        name: "Make data",
        description: "Writes one data file to its piece's contract: a level's map painted from \
            its tile set with the things placed on it, an item's values, or any JSON a piece \
            keeps. It is told the piece's whole spec (its file's schema, and a map's tiles), \
            reads its references and the project's files, and hands the file back as its \
            answer; PolyWright holds it to the contract where it lands, and a file that breaks \
            it comes back to the same run with what was found.",
        source: Source::Template(MAKE_DATA),
        purpose: None,
        rules: None,
        answer: Answer::Data,
        workers: None,
    },
    Block {
        id: MAKE_VIDEO_ID,
        name: "Make video",
        description: "Films one clip from words and, when it is given them, an ordered list \
            of frame pictures: the first opens the clip and the last can close it. Reference \
            pictures are described to the video model, never shown to it. It plans the prompt, \
            films, watches the result where a connected model can, and films again at most \
            twice. One clip a run, as long as one request of its model makes.",
        source: Source::Template(MAKE_VIDEO),
        purpose: None,
        rules: None,
        answer: Answer::Checked,
        workers: None,
    },
    Block {
        id: MAKE_MUSIC_ID,
        name: "Make music",
        description: "Composes one piece of music from words: a theme, a loop, a jingle. It \
            plans the prompt, makes the music, listens to it where a connected model can, and \
            makes it again at most twice. Music only: speech and sound effects have blocks of \
            their own.",
        source: Source::Template(MAKE_AUDIO),
        purpose: Some("music"),
        rules: Some(Rules::Music),
        answer: Answer::Checked,
        workers: None,
    },
    Block {
        id: MAKE_SPEECH_ID,
        name: "Make speech",
        description: "Speaks one line or passage in one voice, from the words to say, or \
            from what the line should say when the words are left to it. It runs as long as \
            its words. Speech only: music and sound effects have blocks of their own.",
        source: Source::Template(MAKE_AUDIO),
        purpose: Some("speech"),
        rules: Some(Rules::Speech),
        answer: Answer::Checked,
        workers: None,
    },
    Block {
        id: MAKE_SOUND_ID,
        name: "Make sound",
        description: "Makes one sound effect from words: a single sound such as a hit, a \
            door or a chime. It plans the prompt, makes the sound, listens to it where a \
            connected model can, and makes it again at most twice. One sound a run; music \
            and speech have blocks of their own.",
        source: Source::Template(MAKE_AUDIO),
        purpose: Some("sound_effect"),
        rules: Some(Rules::Sound),
        answer: Answer::Checked,
        workers: None,
    },
    Block {
        id: MAKE_CODE_ID,
        name: "Make code",
        description: "Makes one bounded change to the project's code, as PolyWright's coder: \
            it reads the project, plans the change, makes it with the tests that prove it, \
            runs them and reports what changed. It hands back no file: its changes are what \
            it leaves in the run's working directory. Each shell command it runs, such as its \
            test command, waits for the user to approve it.",
        source: Source::Coder,
        purpose: None,
        rules: None,
        answer: Answer::Code,
        workers: None,
    },
    Block {
        id: MAKE_FRAMES_ID,
        name: "Make frames",
        description: "Draws an animated sprite's frames, for a part kept as a sheet with an \
            index. PolyWright works out each state's frames and their poses; the run draws a \
            key pose first, or keeps the part's own, then each state's frames in order, one \
            worker a frame, each from the key pose and the frame before it; PolyWright cuts \
            them out and lays out the sheet. It also redraws one state, one frame or only the \
            missing frames, or changes what the part has. For a sprite animation, never for \
            one picture.",
        source: Source::Template(MAKE_FRAMES),
        purpose: None,
        rules: Some(Rules::Sprite),
        answer: Answer::Checked,
        workers: Some(Workers {
            set: Set::Frames,
            block: MAKE_SPRITE_ID,
            artifact: "image",
        }),
    },
    Block {
        id: MAKE_PIECES_ID,
        name: "Make pieces",
        description: "Draws a part made of several still pictures in one look: a tile set's \
            tiles, packed into its sheet, or a set of cards or icons, a file each. PolyWright \
            works out the pieces; the run plans the look they share and draws them in order, \
            one worker a piece, each shown the pieces drawn before it; PolyWright cuts each \
            to the part's rules and lays them out. It also draws only the missing pieces. For \
            a part of many pictures, never for one picture.",
        source: Source::Template(MAKE_PIECES),
        purpose: None,
        rules: None,
        answer: Answer::Checked,
        workers: Some(Workers {
            set: Set::Pieces,
            block: MAKE_IMAGE_ID,
            artifact: "image",
        }),
    },
    long(
        MAKE_LONG_MUSIC_ID,
        (
            "Make long music",
            "Composes music longer than one request of its model makes, in segments. \
            PolyWright works out how many from the longest a connected model was seen to make; \
            the run plans how each carries on from the last and makes them in order, one \
            worker a segment; PolyWright joins them, a short crossfade at each seam, at the \
            length asked. Only for music longer than one request: the music block makes the \
            rest.",
        ),
        Long {
            worker: MAKE_MUSIC_ID,
            mime: "audio/*",
            what: "piece of music",
        },
        Joined::Audio,
    ),
    long(
        MAKE_LONG_SPEECH_ID,
        (
            "Make long speech",
            "Speaks a passage longer than one request of its model makes, in segments, one \
            worker a segment, in order and in one voice; PolyWright joins them, a short \
            crossfade at each seam. Only for speech longer than one request: the speech block \
            speaks the rest.",
        ),
        Long {
            worker: MAKE_SPEECH_ID,
            mime: "audio/*",
            what: "spoken passage",
        },
        Joined::Audio,
    ),
    long(
        MAKE_LONG_SOUND_ID,
        (
            "Make long sound",
            "Makes a sound effect longer than one request of its model makes, such as an \
            ambience, in segments, one worker a segment, in order; PolyWright joins them, a \
            short crossfade at each seam, at the length asked. Only for a sound longer than one \
            request: the sound block makes the rest.",
        ),
        Long {
            worker: MAKE_SOUND_ID,
            mime: "audio/*",
            what: "sound",
        },
        Joined::Audio,
    ),
    long(
        MAKE_LONG_VIDEO_ID,
        (
            "Make long video",
            "Films a clip longer than one request of its model makes, in segments, one worker \
            a segment, in order, each carrying on from where the last ended; PolyWright joins \
            them cut to cut at the length asked, which it can do on macOS. Only for a clip \
            longer than one request: the video block films the rest.",
        ),
        Long {
            worker: MAKE_VIDEO_ID,
            mime: "video/*",
            what: "clip",
        },
        Joined::Video,
    ),
];

/// Every block PolyWright ships.
pub fn all() -> &'static [Block] {
    &BLOCKS
}

/// The block with `id`.
pub fn block(id: &str) -> Option<&'static Block> {
    BLOCKS.iter().find(|block| block.id == id)
}

/// One input a block declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockInput {
    /// Its name.
    pub name: String,
    /// Its type in words, such as `text` or `list of file (image/*)`.
    pub kind: String,
    /// Whether a run is refused without it.
    pub required: bool,
    /// What it is for.
    pub description: String,
}

/// One file a block declares it hands back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockArtifact {
    /// Its name.
    pub name: String,
    /// Its type, such as `image/*`.
    pub mime: String,
    /// Whether the run fails without it.
    pub required: bool,
    /// What it is.
    pub description: String,
}

/// Why a block cannot be rendered on this machine: no connected model
/// makes what one of its stages makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unrendered {
    /// The block's id.
    pub block: String,
    /// The stage with no model.
    pub stage: String,
    /// The type it makes.
    pub mime: String,
    /// What it makes it for.
    pub purpose: String,
    /// The providers made for the purpose that are not connected.
    pub makers: Vec<MakerOption>,
}

impl Unrendered {
    /// What is missing and what would supply it, for the user.
    pub fn words(&self) -> String {
        let mut words = format!(
            "No connected model makes {} for {}, which the {} block's {} stage needs.",
            self.mime,
            self.purpose.replace('_', " "),
            self.block,
            self.stage
        );
        if !self.makers.is_empty() {
            let makers: Vec<String> = self
                .makers
                .iter()
                .map(|maker| format!("{} ({})", maker.provider, maker.family))
                .collect();
            let _ = write!(
                words,
                " Connecting one of these would: {}.",
                makers.join(", ")
            );
        }
        words
    }
}

impl Block {
    /// The name it is installed under, such as `polywright-make-image`.
    pub fn blueprint_name(&self) -> String {
        blueprints::blueprint_name(self.id)
    }

    /// Its `[graph]` table as its source writes it: a template's with the
    /// keys Leviath does not have, the coder's as the built-in runs it.
    fn template_graph(&self) -> Value {
        match self.source {
            Source::Template(template) => {
                let mut file: Value = toml::from_str(template).expect("a block is valid TOML");
                file["graph"].take()
            }
            Source::Coder => coder::definition().graph,
            Source::Long(long) => {
                let mut file: Value =
                    toml::from_str(&long.template()).expect("a block is valid TOML");
                file["graph"].take()
            }
        }
    }

    /// Its `[graph]` table as it is written, before it is rendered for a
    /// machine. What it declares (its inputs, where each is bound, and the
    /// files it hands back) is the same on every machine, so a hookup can
    /// be checked against this with no model connected. The schema of its
    /// answer is not in it: rendering adds that.
    pub fn declared(&self) -> Value {
        self.template_graph()
    }

    /// What the media it makes is for, as a part's `purpose` says it
    /// (`illustration`, `sprite`, `music`): the purpose its media stage's
    /// models are picked for. `None` for a block that makes no media.
    pub fn purpose(&self) -> Option<String> {
        let graph = self.template_graph();
        let stages = graph["stages"].as_array().into_iter().flatten();
        let mut named = stages.filter_map(|stage| stage[PURPOSE_KEY]["purpose"].as_str());
        let template = named.next()?;
        Some(self.purpose.unwrap_or(template).to_string())
    }

    /// For a set block, what its workers make: PolyWright plans the items
    /// before the run and reads each worker's file back after it.
    pub fn workers(&self) -> Option<Workers> {
        self.workers
    }

    /// What it answers with: a verdict, the text or data file it wrote, or
    /// the coder's report.
    pub fn answer(&self) -> Answer {
        self.answer
    }

    /// Whether its answer is the piece it wrote, whole: the text and data
    /// blocks', which land on the piece under the output name `answer`.
    pub fn writes_answer(&self) -> bool {
        matches!(self.answer, Answer::Text | Answer::Data)
    }

    /// The inputs it declares, in order.
    pub fn inputs(&self) -> Vec<BlockInput> {
        let graph = self.template_graph();
        let inputs = graph["inputs"].as_array().into_iter().flatten();
        inputs
            .map(|input| BlockInput {
                name: text(&input["name"]),
                kind: type_words(&input["type"]),
                required: input["required"] == true,
                description: text(&input["description"]),
            })
            .collect()
    }

    /// The files it declares it hands back, in order.
    pub fn artifacts(&self) -> Vec<BlockArtifact> {
        let graph = self.template_graph();
        let stages = graph["stages"].as_array().into_iter().flatten();
        stages
            .flat_map(|stage| {
                stage["output"]["artifacts"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .map(|artifact| BlockArtifact {
                name: text(&artifact["name"]),
                mime: text(&artifact["mime_type"]),
                required: artifact["required"] == true,
                description: text(&artifact["description"]),
            })
            .collect()
    }

    /// The block for the machine `models` describes: every stage's role,
    /// purpose or reading turned into its bare model names, its `rules`
    /// seeded, and, for a block that answers with a verdict, its answer
    /// held to [`CheckedReport`]'s schema. The code block is the coder as
    /// the built-in runs it, on any machine.
    ///
    /// # Errors
    ///
    /// [`Unrendered`], when a media stage has no connected model, its own or
    /// that of the block a set block's workers run.
    pub fn render(&self, models: &ModelSnapshot) -> Result<SpecialistDefinition, Unrendered> {
        // A set block hands its work to a block of its own: where that one
        // can't be rendered, none of its workers could start.
        let worker = self.workers.and_then(|workers| block(workers.block));
        if let Some(worker) = worker {
            worker.render(models)?;
        }
        let mut graph = self.template_graph();
        graph["title"] = json!(format!("PolyWright {}", self.name.to_lowercase()));
        graph["description"] = json!(self.description);
        if self.source == Source::Coder {
            return Ok(SpecialistDefinition {
                id: self.id.to_string(),
                name: self.name.to_string(),
                description: self.description.to_string(),
                graph,
                ..coder::definition()
            });
        }
        if let Some(rules) = self.rules {
            seed(&mut graph, "rules", rules.words());
        }
        let take = |stage: &mut Value, key: &str| stage.as_object_mut().and_then(|s| s.remove(key));
        let listed = |names: &[String]| -> Value {
            names.iter().map(|name| json!({ "model": name })).collect()
        };
        // Each region that is told whether its check stage perceives.
        let mut said: Vec<(String, String)> = Vec::new();
        let stages = graph["stages"].as_array_mut().into_iter().flatten();
        for stage in stages {
            if let Some(wanted) = take(stage, PURPOSE_KEY) {
                let mime = text(&wanted["mime"]);
                let purpose = self
                    .purpose
                    .map_or_else(|| text(&wanted["purpose"]), str::to_string);
                let (names, makers) = connected(models, &making(&mime, &purpose));
                if names.is_empty() {
                    return Err(Unrendered {
                        block: self.id.to_string(),
                        stage: text(&stage["name"]),
                        mime,
                        purpose,
                        makers,
                    });
                }
                stage["model"]["models"] = listed(&names);
            }
            if let Some(wanted) = take(stage, READS_KEY) {
                let mime = text(&wanted["mime"]);
                let (names, _) = connected(models, &reading(&mime));
                let words = match names.is_empty() {
                    true => rules::unperceived(&mime),
                    false => {
                        // Its own list, in place of the role's.
                        take(stage, "model_role");
                        stage["model"]["models"] = listed(&names);
                        rules::perceived(&mime)
                    }
                };
                said.push((text(&wanted["says"]), words));
            }
        }
        for (region, words) in said {
            seed(&mut graph, &region, words);
        }
        let roles = roles::expand(&mut graph).expect("a block's roles expand");
        if self.answer == Answer::Checked {
            set_schema(&mut graph, CheckedReport::schema());
            let stages = graph["stages"].as_array_mut().into_iter().flatten();
            for stage in stages.filter(|stage| stage["mode"] == "output") {
                stage["output"]["example"] = json!(CheckedReport::example());
            }
        }
        Ok(SpecialistDefinition {
            id: self.id.to_string(),
            name: self.name.to_string(),
            description: self.description.to_string(),
            read_only: false,
            graph,
            roles,
        })
    }

    /// The blueprint it is installed as on the machine `models` describes,
    /// at `version`.
    ///
    /// # Errors
    ///
    /// [`Unrendered`], as [`Block::render`] says.
    pub fn shipped(
        &self,
        models: &ModelSnapshot,
        version: &str,
    ) -> Result<ShippedBlueprint, Unrendered> {
        let rendered = self.render(models)?;
        // A template is TOML, and what rendering adds is plain values.
        Ok(rendered
            .blueprint(version)
            .expect("a block is written as TOML"))
    }
}

/// `value` as text; nothing for a value that is not text.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// An input's declared `type` in words: its kind, a list's item, and the
/// types a file takes.
fn type_words(declared: &Value) -> String {
    let kind = declared.as_str().or_else(|| declared["kind"].as_str());
    match kind.unwrap_or_default() {
        "list" => format!("list of {}", type_words(&declared["item"])),
        "file" => {
            let accepts = declared["accepts"].as_array().into_iter().flatten();
            let accepts: Vec<&str> = accepts.filter_map(Value::as_str).collect();
            format!("file ({})", accepts.join(", "))
        }
        "path" => "path in the working directory".to_string(),
        kind => kind.to_string(),
    }
}

/// What a stage that makes `mime` for `purpose` asks of the catalog.
fn making(mime: &str, purpose: &str) -> Query {
    Query {
        mime: mime.to_string(),
        direction: Direction::Write,
        purpose: Some(purpose.to_string()),
        needs_tools: false,
        family: None,
    }
}

/// What a stage that judges `mime` asks of the catalog: a model that takes
/// the type and calls tools.
fn reading(mime: &str) -> Query {
    Query {
        mime: mime.to_string(),
        direction: Direction::Read,
        purpose: None,
        needs_tools: true,
        family: None,
    }
}

/// The bare names of the connected models that answer `query` on the
/// machine `models` describes, best first, at most [`PER_MAKER`] of one
/// maker and [`MAX_MODELS`] in all, the unfit left out, and those not known
/// to be made for its purpose too unless no connected one is; and the
/// providers made for its purpose that are not connected.
fn connected(models: &ModelSnapshot, query: &Query) -> (Vec<String>, Vec<MakerOption>) {
    let Found::Candidates {
        candidates, makers, ..
    } = models.find(query)
    else {
        return (Vec::new(), Vec::new());
    };
    let mut names: Vec<String> = Vec::new();
    let mut by_maker: BTreeMap<String, usize> = BTreeMap::new();
    let usable: Vec<_> = candidates
        .into_iter()
        .filter(|candidate| candidate.configured && candidate.fitness != Fitness::Unfit)
        .collect();
    // A model not known to be made for the purpose is used only where no
    // connected one is: a music model never stands behind one that speaks.
    let verified = usable
        .iter()
        .any(|candidate| candidate.fitness == Fitness::Verified);
    let usable = usable
        .into_iter()
        .filter(|candidate| !verified || candidate.fitness == Fitness::Verified);
    for candidate in usable {
        // A model set up on two providers is two candidates of one name.
        if names.len() == MAX_MODELS || names.contains(&candidate.name) {
            continue;
        }
        let maker =
            roles::table().maker_of_route(&candidate.route.provider, &candidate.route.model);
        let count = by_maker.entry(maker).or_default();
        if *count < PER_MAKER {
            *count += 1;
            names.push(candidate.name);
        }
    }
    (names, makers)
}

impl Block {
    /// The block as whoever builds an agent from it reads it: its
    /// installed name and what it is for, then each input and each file it
    /// hands back, its answer first.
    pub fn described(&self) -> String {
        let mut words = String::new();
        let _ = writeln!(
            words,
            "## {}\n\n{}\n\nInputs:",
            self.blueprint_name(),
            self.description
        );
        for input in self.inputs() {
            let required = match input.required {
                true => ", required",
                false => "",
            };
            let _ = writeln!(
                words,
                "- `{}` ({}{required}): {}",
                input.name, input.kind, input.description
            );
        }
        let _ = writeln!(words, "\n{}", self.answer.words());
        for artifact in self.artifacts() {
            let _ = writeln!(
                words,
                "Hands back the file `{}` ({}): {}",
                artifact.name, artifact.mime, artifact.description
            );
        }
        words
    }
}

/// `blocks` as whoever builds an agent from them reads them: each as
/// [`Block::described`], a blank line between.
pub fn describe_these<'a>(blocks: impl IntoIterator<Item = &'a Block>) -> String {
    let described: Vec<String> = blocks.into_iter().map(Block::described).collect();
    described.join("\n").trim_end().to_string() + "\n"
}

/// Every block as whoever builds an agent from them reads it
/// ([`describe_these`]).
pub fn describe() -> String {
    describe_these(all())
}

/// The blocks that hand back a file, in the order they are described: what
/// an agent that makes one file piece is a preset of.
pub fn file_makers() -> Vec<&'static Block> {
    let makes = |block: &&Block| !block.artifacts().is_empty();
    all().iter().filter(makes).collect()
}

/// The blocks an agent that makes one piece can be, in the order they are
/// described: those that hand back a file, and those whose answer is the
/// piece they wrote ([`Block::writes_answer`]).
pub fn piece_makers() -> Vec<&'static Block> {
    let makes = |block: &&Block| !block.artifacts().is_empty() || block.writes_answer();
    all().iter().filter(makes).collect()
}

#[cfg(test)]
mod tests;
