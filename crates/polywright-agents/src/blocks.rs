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
//! the format of a blueprint's `[graph]` table, with two keys Leviath does
//! not have, because Leviath has no model roles: a stage names
//! `model_role` (a text role, as the built-in agents do) or
//! `model_purpose` (`{ mime, purpose }`, what a media stage makes).
//! [`Block::render`] turns both into the stage's `models` for one machine:
//!
//! - a role becomes its ranked list
//!   ([`polywright_core::capability::roles`]);
//! - a purpose becomes the connected models that make the type for it, as
//!   [`find_models`](polywright_core::capability::lookup::find_models)
//!   ranks them over Leviath's catalog: unfit ones left out, at most
//!   [`PER_MAKER`] of one maker and [`MAX_MODELS`] in all, so a provider
//!   that stops serving its models leaves the stage somewhere to go.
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
//! [`MAKE_SPRITE_ID`]). A block's `model` input still puts the caller's
//! pick first for one run.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use polywright_backend::{ShippedBlueprint, SpecialistDefinition};
use polywright_core::blueprints;
use polywright_core::capability::lookup::{Answer, MakerOption, ModelSnapshot, Query};
use polywright_core::capability::roles;
use polywright_core::capability::{Direction, Fitness};
use polywright_core::report::CheckedReport;
use serde_json::{Value, json};

use crate::specialists::{seed, set_schema};

const MAKE_IMAGE: &str = include_str!("graphs/blocks/make_image.toml");
const CHECK: &str = include_str!("graphs/blocks/check.toml");

/// The block that makes one picture: a whole scene, a cut-out or a tile.
pub const MAKE_IMAGE_ID: &str = "make-image";
/// The block that makes one sprite picture: a subject on a plain
/// background, such as one frame of an animation.
pub const MAKE_SPRITE_ID: &str = "make-sprite";
/// The block that judges one made picture or text.
pub const CHECK_ID: &str = "check";

/// The most models a media stage is rendered with.
pub const MAX_MODELS: usize = 4;
/// The most of them from one maker, so the list spans makers when more
/// than one is connected.
pub const PER_MAKER: usize = 2;

/// The stage key that names what a media stage makes, in a template.
const PURPOSE_KEY: &str = "model_purpose";

/// What holds for every picture: PolyWright lays out sheets and scales
/// pictures itself.
const ONE_PICTURE: &str = "Never a sheet, grid or set of several in one picture, even when \
     asked for several things: draw the one `task` asks for, and say in the brief which others \
     are left to draw. PolyWright scales each picture to its size, so never draw it small, and \
     never ask for a size in pixels.";

/// How a cut-out is drawn: one subject on a flat background PolyWright
/// removes.
const CUTOUT: &str = "one subject, whole, centered and filling most of the frame, in the \
     proportions of the size `spec` gives, on a plain flat single-color background that the \
     subject does not use: no checkerboard or transparency pattern, gradient, shadow, ground, \
     border or text, since PolyWright removes the background";

/// How [`MAKE_IMAGE_ID`] draws.
fn image_rules() -> String {
    format!(
        "How a picture is drawn here.\n\n\
         - A picture whose `spec` names no transparent background is a whole scene: draw \
         everything its words describe (the place, the light, who and what is in it), filling \
         the picture edge to edge in the proportions of the size `spec` gives, with no border, \
         margin, caption or text unless its words ask for one.\n\
         - A picture whose `spec` names a transparent background is {CUTOUT}.\n\
         - A picture `task` or `spec` calls a fill, a surface a set repeats side by side \
         (ground, dirt, stone, water, sky), covers its whole picture edge to edge and tiles \
         seamlessly, with no frame, border, outline or margin, whatever its background.\n\
         - {ONE_PICTURE}"
    )
}

/// How [`MAKE_SPRITE_ID`] draws.
fn sprite_rules() -> String {
    format!(
        "How a sprite is drawn here.\n\n\
         - A sprite is {CUTOUT}.\n\
         - Pixel art is asked for in words, never by a size: crisp pixels with hard edges, a \
         dark outline, flat shading with a single highlight, a small palette, no anti-aliasing, \
         blur or soft glow. PolyWright scales the picture down to the frame's size, so shapes \
         are bold and readable small.\n\
         - The view and the way the subject faces are named in words (a side view, facing \
         right), and kept: never turned to face the viewer unless `task` says so.\n\
         - When a reference is the subject's key pose, or the frame before this one: the same \
         subject, seen from the same view and facing the same way, in its colors, the same size \
         and place on the same plain background, changed only by the pose `task` gives this \
         frame.\n\
         - {ONE_PICTURE} PolyWright lays out a sheet from one picture a frame."
    )
}

/// One block PolyWright ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    /// Its id, such as `make-image`: installed as `polywright-make-image`.
    pub id: &'static str,
    /// Its display name.
    pub name: &'static str,
    /// What it does and when to use it, for whoever picks a block.
    pub description: &'static str,
    /// Its template: a blueprint's `[graph]` table.
    template: &'static str,
    /// The purpose its media stages are rendered for, in place of the one
    /// the template names.
    purpose: Option<&'static str>,
    /// What its `rules` region is seeded with, when it has one.
    rules: Option<Rules>,
}

/// Which drawing rules a block's `rules` region is seeded with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rules {
    /// [`image_rules`].
    Image,
    /// [`sprite_rules`].
    Sprite,
}

impl Rules {
    /// The rules, as the region holds them.
    fn words(self) -> String {
        match self {
            Self::Image => image_rules(),
            Self::Sprite => sprite_rules(),
        }
    }
}

/// Every block, in the order they are described.
const BLOCKS: [Block; 3] = [
    Block {
        id: MAKE_IMAGE_ID,
        name: "Make image",
        description: "Makes one picture from words and reference pictures: a whole scene (a \
            storyboard frame, a background, concept art), a single subject to cut out, or one \
            tile. It plans the prompt, draws, looks at the result and redraws at most twice. \
            One picture a run, never a sheet.",
        template: MAKE_IMAGE,
        purpose: None,
        rules: Some(Rules::Image),
    },
    Block {
        id: MAKE_SPRITE_ID,
        name: "Make sprite",
        description: "Makes one sprite picture: a single game subject (a character, an enemy, \
            a prop) on a plain background PolyWright cuts out, such as one frame of an \
            animation drawn from its key pose. It plans the prompt, draws, looks at the result \
            and redraws at most twice. One picture a run: PolyWright lays out sheets.",
        template: MAKE_IMAGE,
        purpose: Some("sprite"),
        rules: Some(Rules::Sprite),
    },
    Block {
        id: CHECK_ID,
        name: "Check",
        description: "Judges one made picture or text against what was asked for, with a \
            model that looks at it, and hands back pass or fail with what is wrong and what \
            would fix it. It judges content only: sizes, lengths and formats are measured by \
            PolyWright when the file lands.",
        template: CHECK,
        purpose: None,
        rules: None,
    },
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
            self.mime, self.purpose, self.block, self.stage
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

    /// Its `[graph]` table as the template writes it, with the keys
    /// Leviath does not have.
    fn template_graph(&self) -> Value {
        let mut file: Value = toml::from_str(self.template).expect("a block is valid TOML");
        file["graph"].take()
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

    /// The block for the machine `models` describes: every stage's role or
    /// purpose turned into its bare model names, its `rules` seeded, and
    /// its answer held to [`CheckedReport`]'s schema.
    ///
    /// # Errors
    ///
    /// [`Unrendered`], when a media stage has no connected model.
    pub fn render(&self, models: &ModelSnapshot) -> Result<SpecialistDefinition, Unrendered> {
        let mut graph = self.template_graph();
        graph["title"] = json!(format!("PolyWright {}", self.name.to_lowercase()));
        graph["description"] = json!(self.description);
        if let Some(rules) = self.rules {
            seed(&mut graph, "rules", rules.words());
        }
        let stages = graph["stages"].as_array_mut().into_iter().flatten();
        for stage in stages {
            let Some(wanted) = stage.as_object_mut().and_then(|s| s.remove(PURPOSE_KEY)) else {
                continue;
            };
            let mime = text(&wanted["mime"]);
            let purpose = self
                .purpose
                .map_or_else(|| text(&wanted["purpose"]), str::to_string);
            let (names, makers) = purpose_models(models, &mime, &purpose);
            if names.is_empty() {
                return Err(Unrendered {
                    block: self.id.to_string(),
                    stage: text(&stage["name"]),
                    mime,
                    purpose,
                    makers,
                });
            }
            stage["model"]["models"] = names.iter().map(|name| json!({ "model": name })).collect();
        }
        let roles = roles::expand(&mut graph).expect("a block's roles expand");
        set_schema(&mut graph, CheckedReport::schema());
        let stages = graph["stages"].as_array_mut().into_iter().flatten();
        for stage in stages.filter(|stage| stage["mode"] == "output") {
            stage["output"]["example"] = json!(CheckedReport::example());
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

/// The bare names of the connected models that make `mime` for `purpose`
/// on the machine `models` describes, best first, at most [`PER_MAKER`] of
/// one maker and [`MAX_MODELS`] in all, the unfit left out; and the
/// providers made for the purpose that are not connected.
fn purpose_models(
    models: &ModelSnapshot,
    mime: &str,
    purpose: &str,
) -> (Vec<String>, Vec<MakerOption>) {
    let query = Query {
        mime: mime.to_string(),
        direction: Direction::Write,
        purpose: Some(purpose.to_string()),
        needs_tools: false,
        family: None,
    };
    let Answer::Candidates {
        candidates, makers, ..
    } = models.find(&query)
    else {
        return (Vec::new(), Vec::new());
    };
    let mut names: Vec<String> = Vec::new();
    let mut by_maker: BTreeMap<String, usize> = BTreeMap::new();
    let usable = candidates
        .into_iter()
        .filter(|candidate| candidate.configured && candidate.fitness != Fitness::Unfit);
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

/// Every block as whoever builds an agent from them reads it: its
/// installed name and what it is for, then each input and each file it
/// hands back. Every block also answers with a JSON object of `verdict`
/// (`pass` or `fail`), `findings` and `report`.
pub fn describe() -> String {
    let mut words = String::new();
    for block in all() {
        let _ = writeln!(
            words,
            "## {}\n\n{}\n\nInputs:",
            block.blueprint_name(),
            block.description
        );
        for input in block.inputs() {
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
        let _ = writeln!(
            words,
            "\nHands back a JSON answer (`verdict`: pass or fail, `findings`, `report`)."
        );
        for artifact in block.artifacts() {
            let _ = writeln!(
                words,
                "Hands back the file `{}` ({}): {}",
                artifact.name, artifact.mime, artifact.description
            );
        }
        words.push('\n');
    }
    words.trim_end().to_string() + "\n"
}

#[cfg(test)]
mod tests;
