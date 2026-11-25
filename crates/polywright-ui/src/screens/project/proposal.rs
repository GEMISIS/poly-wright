//! A panel proposal's window: what the panel would be, its draft drawn
//! with the project's real items, and a conversation of its own with the
//! Panel Proposer, before anything is built
//! ([`polywright_core::panel_proposal`]).
//!
//! ```text
//! ┌ Gameplay ──────────────────────────────────────────────── ✕ ┐
//! │ Play, tune and extend the game.     │ You: a gameplay panel  │
//! │ ┌ the draft, with the real items ─┐ │ Panel Proposer: I put  │
//! │ │                                 │ │  the game on top…      │
//! │ └─────────────────────────────────┘ │                        │
//! │ WHAT IT HOLDS  NEEDS FIRST  CAN'T…  │ [ Say what to change ] │
//! │ Nothing is added until it is built.    [Not now] [Build it] │
//! └──────────────────────────────────────────────────────────────┘
//! ```
//!
//! It opens for a proposal that waits, from the panel list, and only by
//! the user's gesture. The window never opens itself and starts nothing:
//! the proposer works when the user writes to it.
//!
//! "New panel" starts no proposal any more. It asks what the panel is for
//! ([`ProposalUi::asking`]) and sends their words to the panel builder
//! ([`PanelCommand::Build`]), which arranges the panel from the project's
//! kinds: its task shows in the chat, and the panel is shown when it is
//! made. Closing it keeps the proposal as it
//! is, to come back to; "Not now" sets it aside; "Build it" has the panel
//! designer build the panel from the draft as it is drawn, and is off
//! until a draft passed the check and the proposer has stopped working.

use eframe::egui::{self, Align, Align2, Id, Layout, Margin, Stroke, Ui, vec2};
use polywright_core::Command;
use polywright_core::conversation::{MessageContent, Role};
use polywright_core::panel_proposal::{PanelProposal, ProposalBrief, ProposalId, ProposalState};
use polywright_core::worker::{PanelCommand, ProposalCommand};

use super::Ctx;
use super::panels::draft;
use crate::model::proposals::OpenProposal;
use crate::theme::{Text, colors, radius, space};
use crate::views::attachments::Held;
use crate::views::conversation::composer::{Composer, ComposerAction, composer_card};
use crate::views::messages::{self, UserMeta};
use crate::widgets::field::TextArea;
use crate::widgets::{Button, Size, dialog_close, segmented, skeleton};

/// The window's title while it asks what a new panel is for.
pub(crate) const NEW_PANEL: &str = "New panel";
/// What it says under that title.
pub(crate) const NEW_PANEL_ABOUT: &str = "Say what you want to do in it. PolyWright arranges the \
    panel from what your project keeps and shows it to you; how it is going shows in the chat.";
/// What the field says while it is empty, and what it is called.
pub(crate) const NEW_PANEL_HINT: &str = "A place to…";
/// The button that has the panel made.
pub(crate) const CREATE: &str = "Create";
/// The way out of asking.
pub(crate) const CANCEL: &str = "Cancel";
/// Who the user talks to in the window.
pub(crate) const PROPOSER: &str = "Panel Proposer";
/// What the proposal says before the proposer wrote it.
pub(crate) const PROPOSING: &str = "Working out a proposal…";
/// What the draft's place says before a draft passed the check.
pub(crate) const DRAFTING: &str = "The draft appears here once it passes the check.";
/// What the draft's place says when the proposer is not working and
/// there is no draft.
pub(crate) const NO_DRAFT: &str = "No draft yet. Say what you want and the proposer drafts it.";
/// The headings over the parts of a proposal.
pub(crate) const HOLDS: &str = "What it holds";
/// See [`HOLDS`].
pub(crate) const NEEDS: &str = "Needs first";
/// What is said under [`NEEDS`].
pub(crate) const NEEDS_ABOUT: &str =
    "Build it makes these first, in this order, and approves them with the panel.";
/// See [`HOLDS`].
pub(crate) const CANT: &str = "Can't do yet";
/// What making its needs left undone, as a heading.
pub(crate) const LEFT: &str = "Left undone";
/// What that list is.
pub(crate) const LEFT_ABOUT: &str =
    "What the tasks that made these said they did not finish. The panel's build is told.";
/// See [`HOLDS`].
pub(crate) const ASSUMED: &str = "Assumed";
/// What the composer says while it is empty.
pub(crate) const REPLY_HINT: &str = "Say what to change…";
/// What the window's foot says.
pub(crate) const NOTHING_ADDED: &str = "Nothing is added to the project until the panel is built.";
/// The same, of a set's panels.
pub(crate) const NOTHING_ADDED_SET: &str =
    "Nothing is added to the project until the panels are built.";
/// The button that builds the panel from the draft as it is drawn.
pub(crate) const BUILD: &str = "Build it";
/// Why Build it is off before a draft passed the check.
pub(crate) const BUILD_NO_DRAFT: &str = "Once its draft is drawn, you can build it.";
/// Why Build it is off while the proposer works.
pub(crate) const BUILD_WORKING: &str = "The proposer is still working on it.";
/// What the window's foot says while the proposal is being built.
pub(crate) const BEING_BUILT: &str =
    "The panel designer is building it from this draft. Its task reports in the conversation.";
/// The button that sets the proposal aside.
pub(crate) const NOT_NOW: &str = "Not now";
/// The button that throws the proposal away.
pub(crate) const DISCARD: &str = "Discard";
/// The window's close control.
pub(crate) const CLOSE: &str = "Close proposal";
/// What a waiting proposal's row says before its title.
pub(crate) const WAITING: &str = "Proposal";

/// How wide the window is at most.
const WIDTH: f32 = 1180.0;
/// How tall the window is at most.
const HEIGHT: f32 = 820.0;
/// How wide the window is while it asks what a new panel is for.
const ASK_WIDTH: f32 = 520.0;
/// How far the window keeps from the screen's edges.
const EDGE: f32 = 24.0;
/// How wide the conversation is.
const TALK_WIDTH: f32 = 360.0;
/// How tall the draft's place is.
const DRAFT_HEIGHT: f32 = 440.0;
/// How far below the window's top the asking step sits.
const TOP: f32 = 96.0;

/// What the window remembers between frames.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProposalUi {
    /// What a new panel is for, as typed so far, while the window asks:
    /// `None` when it is not asking.
    pub(crate) asking: Option<String>,
    /// What the user is writing to the proposer.
    pub(crate) reply: String,
}

impl ProposalUi {
    /// Ask what a new panel is for ("New panel").
    pub(crate) fn ask(&mut self) {
        self.asking.get_or_insert_with(String::new);
    }
}

/// What the user did in the window this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Did {
    /// Closed it: the proposal stays as it is.
    Close,
    /// Asked for the panel to be built from the draft.
    Build(ProposalId),
    /// Set the proposal aside.
    Park(ProposalId),
    /// Threw the proposal away.
    Discard(ProposalId),
    /// Chose another panel of the set to look at.
    Show(ProposalId),
}

/// What the tabs of a set's panels are called.
pub(crate) const SET_PANELS: &str = "Panels of this proposal";
/// The button that builds every panel of a set.
pub(crate) const BUILD_SET: &str = "Build them";
/// The button that takes the panel shown out of its set.
pub(crate) const REMOVE_PANEL: &str = "Remove this panel";

/// The dialog's frame.
fn frame(ui: &Ui) -> egui::Frame {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.overlay)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin::same(space::S24 as i8))
}

/// Draw the proposal window, when it is asking what a new panel is for or
/// a proposal is open.
pub(crate) fn show(ui: &Ui, ctx: &mut Ctx<'_>) {
    if ctx.ui_state.proposal.asking.is_some() {
        return asking(ui, ctx);
    }
    // The open proposal is taken out while it is drawn, so the draft and
    // the composer can use the rest of what the window knows.
    let Some(mut open) = ctx.model.proposals.open.take() else {
        ctx.panels.sync_draft(None);
        return;
    };
    let send = |command| Command::Proposal(command);
    // The window moved to another panel of the set: its draft is asked for.
    if std::mem::take(&mut open.moved) {
        ctx.outbox
            .push(send(ProposalCommand::Open(open.id.clone())));
    }
    let did = match ctx.model.proposals.get(&open.id).cloned() {
        Some(proposal) => window(ui, ctx, &open, &proposal),
        // Listed no longer: there is nothing to show.
        None => Some(Did::Close),
    };
    // Showing another panel of the set, or removing one of several,
    // leaves the window open.
    let several = ctx.model.proposals.members(&open.talk).len() > 1;
    let stays = match &did {
        None | Some(Did::Show(_)) => true,
        Some(Did::Discard(_)) => several,
        Some(_) => false,
    };
    let closed = !stays;
    match did {
        None => {}
        Some(Did::Close) => {}
        Some(Did::Show(id)) => ctx.outbox.push(send(ProposalCommand::Open(id))),
        Some(Did::Build(id)) => ctx.outbox.push(send(ProposalCommand::Build(id))),
        Some(Did::Park(id)) => ctx.outbox.push(send(ProposalCommand::Park(id))),
        Some(Did::Discard(id)) => ctx.outbox.push(send(ProposalCommand::Discard(id))),
    }
    if stays {
        ctx.model.proposals.open = Some(open);
    }
    if closed {
        ctx.ui_state.proposal.reply.clear();
        ctx.panels.sync_draft(None);
    }
}

/// The step that asks what a new panel is for.
fn asking(ui: &Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let mut words = ctx.ui_state.proposal.asking.take().unwrap_or_default();
    let (mut propose, mut cancel) = (false, false);
    let id = Id::unique("polywright-new-panel");
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, TOP));
    let response = egui::Modal::new(id)
        .area(area)
        .frame(frame(ui))
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            ui.set_width(ASK_WIDTH - 2.0 * space::S24);
            ui.add_space(space::S20);
            ui.label(Text::Headline.color(NEW_PANEL, p.text));
            ui.add_space(space::S4);
            ui.add(egui::Label::new(Text::Callout.color(NEW_PANEL_ABOUT, p.text_secondary)).wrap());
            ui.add_space(space::S12);
            let field = TextArea::new(&mut words, NEW_PANEL)
                .placeholder(NEW_PANEL_HINT)
                .rows(3, 8)
                .submit_on_enter()
                .show(ui);
            propose |= field.submitted;
            ui.add_space(space::S20);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = !words.trim().is_empty();
                propose |= Button::primary(CREATE).enabled(ready).show(ui).clicked();
                cancel |= Button::ghost(CANCEL).size(Size::Small).show(ui).clicked();
            });
            let dialog = ui.min_rect().expand(space::S24);
            cancel |= dialog_close(ui, dialog, CLOSE).clicked();
        });
    cancel |= response.should_close();
    let asked = words.trim().to_owned();
    if propose && !asked.is_empty() {
        ctx.outbox.push(Command::Panel(PanelCommand::Build {
            request: asked,
            panel: None,
        }));
    } else if !cancel {
        ctx.ui_state.proposal.asking = Some(words);
    }
}

/// The window of the open proposal `open`, listed as `proposal`: what the
/// user did in it, if anything.
fn window(
    ui: &Ui,
    ctx: &mut Ctx<'_>,
    open: &OpenProposal,
    proposal: &PanelProposal,
) -> Option<Did> {
    let p = colors(ui);
    let drawn = ctx.panels.sync_draft(Some(open));
    let screen = ui.ctx().content_rect().size();
    let width = WIDTH.min(screen.x - 2.0 * EDGE).max(TALK_WIDTH);
    let height = HEIGHT.min(screen.y - 2.0 * EDGE).max(DRAFT_HEIGHT / 2.0);
    let mut did = None;
    let id = Id::unique("polywright-panel-proposal");
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0));
    let response = egui::Modal::new(id)
        .area(area)
        .frame(frame(ui))
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            let inner = vec2(width - 2.0 * space::S24, height - 2.0 * space::S24);
            ui.set_width(inner.x);
            ui.set_height(inner.y);
            ui.add_space(space::S20);
            ui.label(Text::Headline.color(proposal.title(), p.text));
            ui.add_space(space::S12);
            // A set's panels, each a tab: choosing one shows its proposal
            // and its draft beside the same conversation.
            let members = ctx.model.proposals.members(&open.talk);
            let several = members.len() > 1;
            if several {
                let titles: Vec<String> = members.iter().map(|member| member.title()).collect();
                let labels: Vec<&str> = titles.iter().map(String::as_str).collect();
                let shown = members.iter().position(|member| member.id == open.id);
                let mut chosen = shown.unwrap_or_default();
                segmented(ui, &mut chosen, &labels, SET_PANELS);
                if Some(chosen) != shown {
                    did = Some(Did::Show(members[chosen].id.clone()));
                }
                ui.add_space(space::S12);
            }
            let busy = |member: &&PanelProposal| {
                matches!(
                    member.state,
                    ProposalState::Building { .. } | ProposalState::Queued
                )
            };
            let building = members.iter().any(busy);
            let undrafted = members.iter().any(|member| member.draft.is_none());
            let foot = 44.0;
            let body = (ui.available_height() - foot).max(0.0);
            ui.horizontal_top(|ui| {
                let left = (inner.x - TALK_WIDTH - space::S20).max(0.0);
                ui.allocate_ui_with_layout(vec2(left, body), Layout::top_down(Align::Min), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("polywright-proposal-brief")
                        .auto_shrink([false, false])
                        .show(ui, |ui| brief(ui, ctx, open, proposal, drawn.as_deref()));
                });
                ui.add_space(space::S20);
                let right = vec2(TALK_WIDTH, body);
                ui.allocate_ui_with_layout(right, Layout::top_down(Align::Min), |ui| {
                    talk(ui, ctx, open);
                });
            });
            ui.add_space(space::S12);
            ui.horizontal(|ui| {
                let note = match (building, several) {
                    (true, _) => BEING_BUILT,
                    (false, true) => NOTHING_ADDED_SET,
                    (false, false) => NOTHING_ADDED,
                };
                ui.label(Text::Callout.color(note, p.text_tertiary));
                // Built or not, its buttons are the build's from here.
                if building {
                    return;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let off = build_off(open, undrafted);
                    let label = if several { BUILD_SET } else { BUILD };
                    let build = Button::primary(label).enabled(off.is_none()).show(ui);
                    if build
                        .on_disabled_hover_text(off.unwrap_or_default())
                        .clicked()
                    {
                        did = Some(Did::Build(open.id.clone()));
                    }
                    if Button::secondary(NOT_NOW).show(ui).clicked() {
                        did = Some(Did::Park(open.id.clone()));
                    }
                    let discard = if several { REMOVE_PANEL } else { DISCARD };
                    if Button::ghost(discard).size(Size::Small).show(ui).clicked() {
                        did = Some(Did::Discard(open.id.clone()));
                    }
                });
            });
            let dialog = ui.min_rect().expand(space::S24);
            if dialog_close(ui, dialog, CLOSE).clicked() {
                did = Some(Did::Close);
            }
        });
    if response.should_close() && did.is_none() {
        did = Some(Did::Close);
    }
    did
}

/// Why the proposal open as `open` can't be built yet, `undrafted` saying
/// whether it, or a panel of its set, has no draft that passed the check:
/// nothing when Build it is on. What it needs first is no reason: Build
/// it makes that first.
fn build_off(open: &OpenProposal, undrafted: bool) -> Option<&'static str> {
    if open.conversation.turn.is_some() {
        Some(BUILD_WORKING)
    } else if undrafted || open.draft.is_none() {
        Some(BUILD_NO_DRAFT)
    } else {
        None
    }
}

/// A section's heading.
fn heading(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.add_space(space::S16);
    ui.label(Text::Label.color(text.to_uppercase(), p.text_tertiary));
    ui.add_space(space::S4);
}

/// One line of a list, wrapped.
fn line(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.add(egui::Label::new(Text::Callout.color(format!("• {text}"), p.text_secondary)).wrap());
}

/// The left of the window: what the panel is for, its draft, and what the
/// proposal says of it.
fn brief(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    open: &OpenProposal,
    proposal: &PanelProposal,
    drawn: Option<&str>,
) {
    let p = colors(ui);
    let working = open.conversation.turn.is_some();
    match &proposal.brief {
        Some(brief) => {
            ui.add(egui::Label::new(Text::Body.color(&brief.purpose, p.text)).wrap());
        }
        None if working => {
            ui.label(Text::Callout.color(PROPOSING, p.text_tertiary));
        }
        None => {}
    }
    ui.add_space(space::S12);
    let width = ui.available_width();
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(width - 2.0 * space::S8);
            ui.set_height(DRAFT_HEIGHT);
            match drawn {
                Some(id) => {
                    egui::ScrollArea::both()
                        .id_salt("polywright-proposal-draft")
                        .auto_shrink([false, false])
                        .show(ui, |ui| draft::body(ui, ctx, id));
                }
                None if working => {
                    skeleton(ui, vec2(ui.available_width(), DRAFT_HEIGHT - 40.0));
                    ui.add_space(space::S8);
                    ui.label(Text::Callout.color(DRAFTING, p.text_tertiary));
                }
                None => {
                    ui.label(Text::Callout.color(NO_DRAFT, p.text_tertiary));
                }
            }
        });
    if let Some(brief) = &proposal.brief {
        parts(ui, brief, &proposal.left);
    }
}

/// What a proposal says of its panel: its sections, what it needs first
/// with what making that has `left` undone so far, what it can't do yet
/// and what was assumed.
fn parts(ui: &mut Ui, brief: &ProposalBrief, left: &[String]) {
    let p = colors(ui);
    if !brief.sections.is_empty() {
        heading(ui, HOLDS);
        for section in &brief.sections {
            ui.label(Text::BodyStrong.color(&section.name, p.text));
            ui.add(egui::Label::new(Text::Callout.color(&section.shows, p.text_secondary)).wrap());
            for control in &section.controls {
                line(ui, control);
            }
            ui.add_space(space::S8);
        }
    }
    if !brief.needs_first.is_empty() {
        heading(ui, NEEDS);
        ui.label(Text::Caption.color(NEEDS_ABOUT, p.text_tertiary));
        ui.add_space(space::S4);
        for (at, need) in brief.needs_first.iter().enumerate() {
            let said = format!("{}. {}", at + 1, need.said());
            ui.add(egui::Label::new(Text::Callout.color(said, p.text_secondary)).wrap());
        }
    }
    if !left.is_empty() {
        heading(ui, LEFT);
        ui.label(Text::Caption.color(LEFT_ABOUT, p.text_tertiary));
        ui.add_space(space::S4);
        for undone in left {
            line(ui, undone);
        }
    }
    if !brief.cant_do_yet.is_empty() {
        heading(ui, CANT);
        for limit in &brief.cant_do_yet {
            line(ui, &format!("{}: {}", limit.what, limit.why));
        }
    }
    if !brief.assumptions.is_empty() {
        heading(ui, ASSUMED);
        for assumption in &brief.assumptions {
            line(ui, assumption);
        }
    }
}

/// The right of the window: the conversation with the proposer, and the
/// composer under it.
fn talk(ui: &mut Ui, ctx: &mut Ctx<'_>, open: &OpenProposal) {
    let conversation = &open.conversation;
    let composer_room = 120.0;
    let room = (ui.available_height() - composer_room).max(0.0);
    egui::ScrollArea::vertical()
        .id_salt("polywright-proposal-talk")
        .max_height(room)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for message in &conversation.messages {
                let MessageContent::Text { text } = &message.content else {
                    // A notice: why a turn stopped early.
                    if let MessageContent::Notice { text, .. } = &message.content {
                        messages::refusal(ui, text);
                        ui.add_space(space::S12);
                    }
                    continue;
                };
                match message.role {
                    Role::User => messages::user_message(ui, text, UserMeta::default()),
                    _ => messages::agent_message(ui, PROPOSER, &mut |ui| {
                        messages::markdown(ui, text);
                    }),
                }
                ui.add_space(space::S12);
            }
            for sent in &conversation.outgoing {
                let meta = UserMeta {
                    state: Some(crate::views::conversation::SENDING),
                    ..UserMeta::default()
                };
                messages::user_message(ui, sent, meta);
                ui.add_space(space::S12);
            }
            if let Some(turn) = &conversation.turn {
                messages::agent_message(ui, PROPOSER, &mut |ui| {
                    let line = match conversation.stopping {
                        true => "Stopping…".to_owned(),
                        false => messages::thinking_line(&turn.thinking),
                    };
                    messages::thinking(ui, &line);
                    if !turn.reply.is_empty() {
                        ui.add_space(space::S8);
                        messages::markdown(ui, &turn.reply);
                    }
                });
            }
        });
    ui.add_space(space::S8);
    let composer = Composer {
        text: &mut ctx.ui_state.proposal.reply,
        placeholder: REPLY_HINT,
        focus: false,
        running: conversation.turn.is_some(),
        stopping: conversation.stopping,
        held: Held::Nothing,
    };
    let conversation = open.talk.clone();
    match composer_card(ui, composer) {
        Some(ComposerAction::Send(text)) => ctx.outbox.push(Command::SendMessage {
            conversation,
            text,
            panel: None,
            attachments: Vec::new(),
        }),
        Some(ComposerAction::Stop) => ctx.outbox.push(Command::StopTurn(conversation)),
        None => {}
    }
}
