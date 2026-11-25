//! What each stage of a project specialist's graph is for, declared in
//! fields when it was designed (by the old agent creator): its role, its
//! purpose and the types it makes. PolyWright routes, wires and picks models from these, never from
//! the words of a stage's name or description.

use serde::{Deserialize, Serialize};

use crate::capability::overlaps;
use crate::kind::KindRef;

/// The conditions Leviath takes an edge on: what a design's `when` may say.
pub const EDGE_CONDITIONS: [&str; 6] = [
    "always",
    "error",
    "max_iterations",
    "llm_choice",
    "dead_end",
    "stuck",
];

/// What a stage does in its workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageRole {
    /// It plans the work, such as the brief a media stage makes from.
    Plan,
    /// It does the work in text: code, files, data.
    Work,
    /// Its model makes media: pictures, sound, video, 3D models.
    Make,
    /// It checks what was made, with an edge back to what makes it.
    Check,
    /// It reports, and ends the run.
    Report,
}

/// What a stage's output is for: a model must serve it, not only put out
/// its type. One per stage: a stage that makes music and sound effects is
/// two stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// Music: a song, a score, a loop.
    Music,
    /// Speech: a voice, narration, dialogue.
    Speech,
    /// Sound effects.
    SoundEffect,
    /// Sprites and pixel art.
    Sprite,
    /// Illustrations, concept art, pictures.
    Illustration,
    /// Video.
    Video,
    /// 3D models.
    #[serde(rename = "3d_model")]
    Model3d,
    /// Code: programs, scripts, tests, configuration.
    Code,
    /// Prose: writing, plans, reports.
    Prose,
}

impl Purpose {
    /// Every purpose, in the order the schema lists them.
    pub const ALL: [Purpose; 9] = [
        Self::Music,
        Self::Speech,
        Self::SoundEffect,
        Self::Sprite,
        Self::Illustration,
        Self::Video,
        Self::Model3d,
        Self::Code,
        Self::Prose,
    ];

    /// Its name, as the schema and the purposes table spell it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Music => "music",
            Self::Speech => "speech",
            Self::SoundEffect => "sound_effect",
            Self::Sprite => "sprite",
            Self::Illustration => "illustration",
            Self::Video => "video",
            Self::Model3d => "3d_model",
            Self::Code => "code",
            Self::Prose => "prose",
        }
    }

    /// The family of media it makes, such as `audio/*`; `None` for text,
    /// which any text model writes.
    pub fn family(self) -> Option<&'static str> {
        match self {
            Self::Music | Self::Speech | Self::SoundEffect => Some("audio/*"),
            Self::Sprite | Self::Illustration => Some("image/*"),
            Self::Video => Some("video/*"),
            Self::Model3d => Some("model/*"),
            Self::Code | Self::Prose => None,
        }
    }
}

/// One stage of a specialist's graph, as its design declared it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageDecl {
    /// The stage's name in the graph.
    pub name: String,
    /// What it does in the workflow.
    pub role: StageRole,
    /// What its output is for.
    pub purpose: Purpose,
    /// The media types it makes, such as `image/*`: empty for a stage whose
    /// output is text.
    #[serde(default)]
    pub outputs: Vec<String>,
    /// The produced kind it makes, when the specialist produces several:
    /// the task for that kind is routed to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<KindRef>,
}

impl StageDecl {
    /// What is wrong with it against the media types `writes` its stage
    /// makes as the graph says, each in a sentence: its outputs must be
    /// those types, its purpose of their family (or text, with none), and
    /// only a stage that makes media has the make role.
    pub fn problems(&self, writes: &[String]) -> Vec<String> {
        let mut problems = Vec::new();
        let name = &self.name;
        let covered = |mime: &String, by: &[String]| by.iter().any(|other| overlaps(other, mime));
        let unsaid: Vec<&String> = writes
            .iter()
            .filter(|mime| !covered(mime, &self.outputs))
            .collect();
        let unmade: Vec<&String> = self
            .outputs
            .iter()
            .filter(|mime| !covered(mime, writes))
            .collect();
        if !unsaid.is_empty() || !unmade.is_empty() {
            let said = |mimes: &[String]| match mimes.is_empty() {
                true => "none".to_string(),
                false => mimes.join(", "),
            };
            problems.push(format!(
                "Stage '{name}' declares outputs {} but its graph makes {}: declare exactly the \
                 media types it makes.",
                said(&self.outputs),
                said(writes)
            ));
        }
        let purpose = self.purpose.as_str();
        match self.purpose.family() {
            None if !self.outputs.is_empty() => problems.push(format!(
                "Stage '{name}' makes {} but its purpose is {purpose}, which is text: give it the \
                 purpose of what it makes.",
                self.outputs.join(", ")
            )),
            Some(family)
                if self.outputs.is_empty()
                    || self.outputs.iter().any(|mime| !overlaps(family, mime)) =>
            {
                problems.push(format!(
                    "Stage '{name}' is for {purpose}, which is {family}, but it makes {}: one \
                     purpose per stage, of the family it makes.",
                    match self.outputs.is_empty() {
                        true => "no media".to_string(),
                        false => self.outputs.join(", "),
                    }
                ));
            }
            _ => {}
        }
        let makes = !self.outputs.is_empty();
        if makes != (self.role == StageRole::Make) {
            problems.push(match makes {
                true => format!("Stage '{name}' makes media, so its role is make."),
                false => format!("Stage '{name}' makes no media, so its role is not make."),
            });
        }
        problems
    }
}

#[cfg(test)]
mod tests;
