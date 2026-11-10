//! Models & media: finding a model for some content.
//!
//! Leviath holds every model and provider; PolyWright keeps no table of its
//! own. When none of the user's models fits some content, they name it here:
//! its content type, whether a model makes it or reads it, and what it is
//! for. Find a model sends [`Command::FindModel`], which opens a capability
//! request in the conversation: it offers a provider Leviath knows, or the
//! provider scout, and what the user picks is connected in Leviath.
//!
//! ```text
//! FIND A MODEL FOR…
//! ┌──────────────────────────────────────────────────────────┐
//! │ Content type     [audio/*                ]               │
//! │                  [ Makes | Reads ]                       │
//! │──────────────────────────────────────────────────────────│
//! │ What it is for   [sound effects          ]               │
//! │                  [Find a model]                          │
//! └──────────────────────────────────────────────────────────┘
//! ```

use eframe::egui::Ui;
use polywright_core::Command;
use polywright_core::capability::{ContentNeed, Direction, purposes};

pub(crate) mod limits;

use super::{ProjectCtx, group, note, refusal, row_divider, wide_row};
use crate::theme::{Text, colors, space};
use crate::widgets::{Button, Size, segmented, text_field};

/// What Models & media says above the form.
pub(crate) const INTRO: &str = "Leviath holds your models and providers. When none of them \
    can handle some content, PolyWright finds a model that can, sets its provider up in \
    Leviath, and walks you through its key or sign-in.";

/// What the form says under a content type that does not read as one.
pub(crate) const NOT_A_TYPE: &str = "Write it as type/subtype, such as audio/* or image/png.";

/// What the section says once a request is open.
pub(crate) const ASKED: &str = "PolyWright opened a request in the conversation: it offers a \
    provider to connect, or searches the web for one.";

/// The directions the form offers, in order.
const DIRECTIONS: [Direction; 2] = [Direction::Write, Direction::Read];

/// What the form remembers between frames.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MediaUi {
    /// The content type, as typed.
    pub(crate) mime: String,
    /// Which of [`DIRECTIONS`].
    pub(crate) direction: usize,
    /// What it is for, as typed.
    pub(crate) purpose: String,
    /// Whether a request was opened from here.
    pub(crate) asked: bool,
    /// The pass the media models' limits were last drawn in: a section
    /// not drawn in the pass before asks for them again.
    pub(crate) limits_drawn: Option<u64>,
    /// The corrections typed, by model.
    pub(crate) drafts: std::collections::BTreeMap<String, String>,
}

/// Draw Models & media.
pub(crate) fn show(ui: &mut Ui, project: &mut ProjectCtx<'_, '_>) {
    let p = colors(ui);
    if let Some(why) = &project.setup.refusal {
        refusal(ui, why);
    }
    note(ui, INTRO);
    ui.add_space(space::S12);
    let media = &mut project.ui_state.media;
    let ok = mime_ok(&media.mime);
    let mut find = false;
    group(ui, Some("Find a model for…"), |ui| {
        wide_row(ui, "Content type", |ui| {
            text_field(ui, &mut media.mime, "Content type", "audio/* or image/png");
            if !media.mime.trim().is_empty() && !ok {
                ui.label(Text::Caption.color(NOT_A_TYPE, p.warning));
            }
            segmented(ui, &mut media.direction, &["Makes", "Reads"], "Direction");
        });
        row_divider(ui);
        wide_row(ui, "What it is for", |ui| {
            text_field(
                ui,
                &mut media.purpose,
                "What it is for",
                "sound effects, music, speech",
            );
            find = Button::primary("Find a model")
                .size(Size::Small)
                .enabled(ok)
                .show(ui)
                .clicked();
        });
    });
    if find {
        let need = need(media);
        media.asked = true;
        project.out.outbox.push(Command::FindModel(need));
    }
    if project.ui_state.media.asked {
        ui.add_space(space::S8);
        note(ui, ASKED);
    }
    // The limits are read each time the section opens, a frame it was not
    // drawn in before this one: a read, no run.
    let media = &mut project.ui_state.media;
    let pass = ui.ctx().cumulative_pass_nr();
    if media.limits_drawn.is_none_or(|last| last + 1 < pass) {
        project.out.outbox.push(Command::LoadMediaLimits);
    }
    media.limits_drawn = Some(pass);
    ui.add_space(space::S20);
    let limits = project.setup.media_limits.as_ref();
    limits::show(ui, limits, &mut media.drafts, project.out.outbox);
}

/// The content `media` asks a model for. What it is for is read as one of
/// the purposes PolyWright knows when its words name one ("sound effects"
/// is `sound_effect`), else as written.
fn need(media: &MediaUi) -> ContentNeed {
    let mime = media.mime.trim().to_string();
    let words = media.purpose.trim();
    let purpose = match words.is_empty() {
        true => None,
        false => purposes::infer(&mime, words).or_else(|| Some(purposes::normalize(words))),
    };
    ContentNeed {
        why: words.to_string(),
        direction: DIRECTIONS[media.direction],
        mime,
        purpose,
    }
}

/// Whether `text` reads as a content type: type/subtype.
pub(crate) fn mime_ok(text: &str) -> bool {
    text.trim()
        .split_once('/')
        .is_some_and(|(kind, sub)| !kind.is_empty() && !sub.is_empty() && !sub.contains('/'))
}

#[cfg(test)]
mod tests;
