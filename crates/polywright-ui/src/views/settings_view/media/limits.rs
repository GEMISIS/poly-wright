//! How long each media model's sound or clip can run: the limit, the page
//! it came from, and a field to correct it.
//!
//! No catalog says how long a clip a model makes. PolyWright's limit scout
//! looks it up in the model's own documentation, in the background, once a
//! project's design needs the model and the user agreed to web research;
//! what it found shows here with its source, and the user's correction
//! wins over everything ([`Command::CorrectMediaLimit`]). What takes
//! showed (a model making less, or more, than asked) shows beside it, and
//! can be forgotten ([`Command::ForgetSeenLimit`]), with what it made as
//! asked: a model that missed a length it made before is still tried.
//!
//! ```text
//! HOW LONG EACH MODEL'S CLIPS RUN
//! ┌──────────────────────────────────────────────────────────┐
//! │ lyria-3-clip-preview   Up to 30 s · from its documentation│
//! │                        At least 55 s · seen when it made… │
//! │                        Made 48 s when asked for 45 s · …  │
//! │                        Source                             │
//! │                        [ seconds ] [Correct] [Forget…]    │
//! └──────────────────────────────────────────────────────────┘
//! ```

use std::collections::BTreeMap;

use eframe::egui::{self, Ui, vec2};
use polywright_core::Command;
use polywright_core::capability::limits::documented::is_length;
use polywright_core::capability::limits::{Landed, LimitSource, MediaLimit};
use polywright_core::clock::Timestamp;

use super::super::{group, note, row_divider, wide_row};
use crate::model::setup::MediaLimits;
use crate::theme::{Text, colors, space};
use crate::widgets::{Button, Size, link, text_field};

/// The group's title.
pub(crate) const TITLE: &str = "How long each model's clips run";

/// What the group says above its rows.
pub(crate) const LIMITS_INTRO: &str = "No catalog says how long a sound or clip a model \
    makes, so PolyWright looks it up in each model's own documentation and holds designs to \
    it. Correct a number here if it's wrong.";

/// What the group says before the worker answered.
pub(crate) const LOADING: &str = "Reading your media models…";

/// What the group says with no media model set up.
pub(crate) const NONE: &str = "None of your models makes sound or video yet.";

/// A limit found in the documentation.
pub(crate) const FROM_DOCS: &str = "from its documentation";

/// A limit the user set.
pub(crate) const CORRECTED: &str = "you set this";

/// A limit seen when a model made less than it was asked.
pub(crate) const SEEN: &str = "seen when it made less than asked";

/// What a model was seen to make at least, when it made more than asked.
pub(crate) const SEEN_LONG: &str = "seen when it made more than asked";

/// What a model made as asked, beside the takes it missed.
pub(crate) const SEEN_MADE: &str = "seen when it made what was asked";

/// The button that forgets what takes taught of a model.
pub(crate) const FORGET: &str = "Forget what was seen";

/// What that button does, on hover.
pub(crate) const FORGET_HINT: &str =
    "Forget what PolyWright saw this model make. It learns it again from the next take.";

/// A limit nobody can look up yet.
pub(crate) const NO_RESEARCH: &str = "Unknown. Looking it up needs web research, which \
    PolyWright asks you about when it first searches for a model.";

/// A limit no page said.
pub(crate) const NOT_SAID: &str = "Unknown: its documentation doesn't say.";

/// A look-up that didn't finish.
pub(crate) const FAILED: &str = "Unknown: the last look-up didn't finish.";

/// When a model due to be looked up again is.
pub(crate) const WHEN_NEEDED: &str = "PolyWright looks again when a project next needs this model.";

/// A look-up under way.
pub(crate) const LOOKING: &str = "Looking it up in its documentation…";

/// A limit not looked up yet.
pub(crate) const NOT_YET: &str = "Unknown: not looked up yet. PolyWright looks it up when a \
    project needs this model.";

/// The source link's label.
pub(crate) const SOURCE: &str = "Source";

/// What one row says of where its limit comes from, at `now`: the caption
/// beside the number, or the sentence in its place when it is unknown.
/// `web_research` says whether the web tools a look-up needs are there.
pub(crate) fn said(row: &MediaLimit, web_research: bool, now: Timestamp) -> String {
    let words = source_words(row, web_research, now);
    // Beside the least it makes, what is unknown is the most.
    match (row.least, words.strip_prefix(UNKNOWN)) {
        (Some(_), Some(rest)) => format!("{MOST_UNKNOWN}{rest}"),
        _ => words,
    }
}

/// How an unknown limit's sentence begins.
const UNKNOWN: &str = "Unknown";

/// How it begins on a row that shows the least the model makes.
pub(crate) const MOST_UNKNOWN: &str = "The most it makes is unknown";

/// [`said`], before it says which side is unknown.
fn source_words(row: &MediaLimit, web_research: bool, now: Timestamp) -> String {
    match &row.source {
        LimitSource::Corrected { .. } => CORRECTED.to_string(),
        LimitSource::Documented { .. } => FROM_DOCS.to_string(),
        LimitSource::Seen => SEEN.to_string(),
        LimitSource::Looking => LOOKING.to_string(),
        LimitSource::NotSaid { again } => format!("{NOT_SAID} {}", again_in(*again, now)),
        LimitSource::Failed { again } => format!("{FAILED} {}", again_in(*again, now)),
        LimitSource::Unknown if !web_research => NO_RESEARCH.to_string(),
        LimitSource::Unknown => NOT_YET.to_string(),
    }
}

/// When a model looked up before is looked up again, from `now`: in so
/// many days, or when a project next needs it once that time has come.
pub(crate) fn again_in(again: Timestamp, now: Timestamp) -> String {
    let hours = (again - now).whole_hours();
    if hours <= 0 {
        return WHEN_NEEDED.to_string();
    }
    match (hours + 23) / 24 {
        1 => "PolyWright looks again in a day.".to_string(),
        days => format!("PolyWright looks again in {days} days."),
    }
}

/// The page a row's limit came from, when there is one.
pub(crate) fn source(row: &MediaLimit) -> Option<&str> {
    match &row.source {
        LimitSource::Documented { source_url } => Some(source_url.as_str()),
        LimitSource::Corrected { source_url } => source_url.as_deref(),
        _ => None,
    }
    .filter(|url| !url.is_empty())
}

/// `seconds` as a row says the most a model makes: "Up to 30 s", "Up to
/// 30.8 s".
pub(crate) fn length(seconds: f64) -> String {
    said_seconds("Up to", seconds)
}

/// `seconds` as a row says the least a model makes: "At least 55 s".
pub(crate) fn least(seconds: f64) -> String {
    said_seconds("At least", seconds)
}

/// What a model made as asked, from the takes it landed `landed`,
/// shortest asked first: "Made 48.2 s when asked for 45 s" for one, "Made
/// 30 s and 45 s as asked" for more. `None` with none.
pub(crate) fn made(landed: &[Landed]) -> Option<String> {
    let lengths: Vec<String> = landed.iter().map(|take| seconds(take.asked)).collect();
    match (landed, lengths.split_last()?) {
        ([take], _) => Some(format!(
            "Made {} when asked for {}",
            seconds(take.made),
            seconds(take.asked)
        )),
        (_, (last, rest)) => Some(format!("Made {} and {last} as asked", rest.join(", "))),
    }
}

/// `seconds` alone, whole when it is, else to a tenth: "45 s", "48.2 s".
fn seconds(seconds: f64) -> String {
    let rounded = (seconds * 10.0).round() / 10.0;
    match rounded.fract() == 0.0 {
        true => format!("{rounded:.0} s"),
        false => format!("{rounded:.1} s"),
    }
}

/// `seconds` after `lead` ([`seconds`]).
fn said_seconds(lead: &str, seconds: f64) -> String {
    format!("{lead} {}", self::seconds(seconds))
}

/// A correction as typed, when it is a length: a number of seconds above
/// zero.
pub(crate) fn typed(text: &str) -> Option<f64> {
    let seconds: f64 = text.trim().trim_end_matches('s').trim().parse().ok()?;
    is_length(seconds).then_some(seconds)
}

/// The name of the correction field of `model`.
pub(crate) fn field_name(model: &str) -> String {
    format!("Seconds {model} makes at most")
}

/// The name of the button that saves `model`'s correction.
pub(crate) fn save_name(model: &str) -> String {
    format!("Correct the limit of {model}")
}

/// The name of the button that forgets what takes taught of `model`.
pub(crate) fn forget_name(model: &str) -> String {
    format!("Forget what {model} was seen to make")
}

/// Draw the group: `limits` once the worker said, the corrections typed in
/// `drafts`; the commands a correction sends go to `outbox`.
pub(crate) fn show(
    ui: &mut Ui,
    limits: Option<&MediaLimits>,
    drafts: &mut BTreeMap<String, String>,
    outbox: &mut Vec<Command>,
) {
    note(ui, LIMITS_INTRO);
    ui.add_space(space::S8);
    let Some(limits) = limits else {
        return note(ui, LOADING);
    };
    if limits.rows.is_empty() {
        return note(ui, NONE);
    }
    group(ui, Some(TITLE), |ui| {
        for (at, row) in limits.rows.iter().enumerate() {
            if at > 0 {
                row_divider(ui);
            }
            wide_row(ui, &row.model, |ui| {
                model_row(ui, (row, limits.web_research), drafts, outbox);
            });
        }
    });
}

/// One side of what a model makes: `length` ("Up to 30 s"), then where
/// it comes from, `caption`, smaller.
fn side(ui: &mut Ui, length: &str, caption: &str) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.label(Text::Body.color(length, p.text));
        ui.label(Text::Caption.color(format!("· {caption}"), p.text_secondary));
    });
}

/// One model's limit, its source and its correction field.
fn model_row(
    ui: &mut Ui,
    (row, web_research): (&MediaLimit, bool),
    drafts: &mut BTreeMap<String, String>,
    outbox: &mut Vec<Command>,
) {
    let p = colors(ui);
    let words = said(row, web_research, Timestamp::now());
    // Both sides of what it makes read as one block, closer together than
    // the row's other parts.
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S4;
        match row.seconds {
            Some(seconds) => side(ui, &length(seconds), &words),
            None => {
                ui.add(egui::Label::new(Text::Callout.color(words, p.text_secondary)).wrap());
            }
        }
        if let Some(seconds) = row.least {
            side(ui, &least(seconds), SEEN_LONG);
        }
        if let Some(made) = made(&row.landed) {
            side(ui, &made, SEEN_MADE);
        }
    });
    if let Some(url) = source(row) {
        let opened = link(ui, SOURCE).on_hover_text(url).clicked();
        if opened {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }
    ui.add_space(space::S4);
    let draft = drafts.entry(row.model.clone()).or_default();
    let mut save = false;
    ui.horizontal(|ui| {
        let height = Size::Small.height();
        ui.allocate_ui(vec2(112.0, height), |ui| {
            let field = text_field(ui, draft, &field_name(&row.model), "seconds");
            save = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        });
        save |= Button::secondary("Correct")
            .size(Size::Small)
            .name(save_name(&row.model))
            .enabled(typed(draft).is_some())
            .show(ui)
            .clicked();
        if row.learned {
            let forget = Button::secondary(FORGET)
                .size(Size::Small)
                .name(forget_name(&row.model))
                .show(ui)
                .on_hover_text(FORGET_HINT);
            if forget.clicked() {
                outbox.push(Command::ForgetSeenLimit {
                    model: row.model.clone(),
                });
            }
        }
    });
    if let Some(seconds) = typed(draft).filter(|_| save) {
        outbox.push(Command::CorrectMediaLimit {
            model: row.model.clone(),
            seconds,
        });
        drafts.remove(&row.model);
    }
}

#[cfg(test)]
mod tests;
