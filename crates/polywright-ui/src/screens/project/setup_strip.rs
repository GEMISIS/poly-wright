//! The workspace's word that setting the project up is paused, and the
//! action that carries it on.
//!
//! A setup read back when its project opens starts no step by itself: it
//! pauses where one would start, and the setup card says so, with Continue
//! setting up ([`crate::screens::creator::generation`]). The project can
//! be opened before its setting up is over, though, and a pause that
//! comes then (the run that was going ends, and the step after it waits)
//! finds the user in the workspace, past the card. This strip, under the
//! toolbar, says it there and has the same action; it goes once setting
//! up is continued, or over. It is part of the window's frame, like the
//! toolbar: the drawer that floats over the content in a narrow window
//! starts under it, so the action is never covered.

use eframe::egui::{self, Align, Label, Layout, Margin, Ui};
use polywright_core::Command;

use super::Ctx;
use crate::icons::Icon;
use crate::screens::creator::generation::CONTINUE;
use crate::theme::{Text, Tone, colors, space};
use crate::views::setup_text::{paused_note, paused_rest};
use crate::widgets::{Button, Size, status_dot};

/// The strip's height, in points.
pub(crate) const HEIGHT: f32 = 40.0;

/// What it leads with.
pub(crate) const TITLE: &str = "Setting up is paused";

/// Draw the strip while setting up is paused; nothing otherwise.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if !ctx.model.creation.paused {
        return;
    }
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.tone_subtle(Tone::Warning))
        .inner_margin(Margin::symmetric(space::S12 as i8, 0));
    egui::Panel::top("polywright-setup-paused")
        .frame(frame)
        .exact_size(HEIGHT)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| contents(ui, ctx));
        });
}

fn contents(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let running = ctx.model.creation.running();
    let why = ctx.model.creation.pause;
    // The action first, from the right: in a narrow window the sentence
    // gives way to it, and is whole in its tooltip.
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let carry_on = Button::primary(CONTINUE)
            .trailing_icon(Icon::ArrowRight)
            .size(Size::Small);
        if carry_on.show(ui).clicked() {
            ctx.outbox.push(Command::ContinueSetup);
        }
        ui.add_space(space::S8);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            status_dot(ui, Tone::Warning, false);
            ui.label(Text::BodyStrong.color(TITLE, p.text));
            let rest = Text::Callout.color(paused_rest(why, running), p.text_secondary);
            ui.add(Label::new(rest).truncate())
                .on_hover_text(paused_note(why, running));
        });
    });
}
