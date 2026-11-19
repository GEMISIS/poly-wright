//! The start page's home: the header, the title, the two primary cards
//! (New project and Open a folder) and the recent projects, in a grid of
//! two columns, or one when the window is narrow.
//!
//! Every card takes keyboard focus. The arrow keys move between cards in
//! reading order (up and down by a row) and Enter opens the focused one.

use std::time::SystemTime;

use eframe::egui::{
    self, Align, EventFilter, Key, Layout, Margin, Modifiers, Rect, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::recent::{self, CardAction, CardCtx};
use super::{LOADING, NO_RECENTS, SUBTITLE, StartScreen, TITLE};
use crate::icons::{self, Icon};
use crate::screens::creator::frame;
use crate::theme::{Text, Tone, colors, shell, space};
use crate::widgets::{
    CardOpts, IconButton, card, divider, section_label, spinner, status_dot, tag,
};

/// How wide the page's column grows.
pub(crate) const PAGE_WIDTH: f32 = 960.0;

/// The primary cards' height.
pub(crate) const PRIMARY_HEIGHT: f32 = 224.0;

/// The most recent projects the page shows.
pub(crate) const MAX_RECENTS: usize = 12;

/// The space between cards.
const GAP: f32 = space::S16;

/// What the New project card says.
pub(crate) const NEW_BODY: &str = "Name it and you’re in. Say what you’re making, and the \
    Project Agent suggests panels and agents as you go, or plans the whole workspace with you.";

/// What the Open a folder card says.
pub(crate) const OPEN_BODY: &str = "Open a project you already have. PolyWright looks through \
    it and suggests panels; nothing in your project changes until you say so.";

/// The note at the foot of the page.
pub(crate) const FOOT: &str = "One project per window. The panels inside each window come from \
    that project’s own needs.";

/// How many columns of cards fit in `width`: two, or one when narrow.
pub(crate) fn columns(width: f32) -> usize {
    if width >= shell::READING_WIDTH { 2 } else { 1 }
}

/// Where focus moves from card `from` of `count` in `columns` columns
/// when `key` is pressed, if it moves.
pub(crate) fn step(from: usize, key: Key, columns: usize, count: usize) -> Option<usize> {
    let to = match key {
        Key::ArrowRight => from + 1,
        Key::ArrowLeft => from.checked_sub(1)?,
        Key::ArrowDown => from + columns,
        Key::ArrowUp => from.checked_sub(columns)?,
        _ => return None,
    };
    (to < count).then_some(to)
}

/// Draw the home page.
pub(super) fn show(ui: &mut Ui, screen: &mut StartScreen) {
    let p = colors(ui);
    let bar = egui::Frame::NONE
        .fill(p.canvas)
        .inner_margin(Margin::symmetric(space::S24 as i8, 0));
    egui::Panel::top("polywright-start-header")
        .frame(bar)
        .exact_size(shell::TOOLBAR)
        .show_separator_line(false)
        .show(ui, |ui| header(ui, screen.opening));
    let body = egui::Frame::NONE
        .fill(p.canvas)
        .inner_margin(Margin::symmetric(space::S32 as i8, 0));
    egui::CentralPanel::default().frame(body).show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("polywright-start")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                frame::column(ui, PAGE_WIDTH, &mut |ui| page(ui, screen));
            });
    });
}

/// The header: the logo and name, and a calm status on the right.
fn header(ui: &mut Ui, opening: bool) {
    let p = colors(ui);
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        icons::logo(ui, 24.0);
        ui.label(Text::BodyStrong.color(crate::APP_NAME, p.text));
        crate::launch::sandbox_tag(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if opening {
                ui.label(Text::Mono.color("opening the project…", p.text_secondary));
                spinner(ui, 14.0);
            } else {
                let note = "choose or create one project";
                ui.label(Text::Mono.color(note, p.text_tertiary));
                status_dot(ui, Tone::Success, false);
            }
        });
    });
}

/// What the page's cards asked for this frame.
#[derive(Default)]
struct Asked {
    /// The card with keyboard focus.
    focused: Option<usize>,
    /// What the user asked of a card.
    actions: Vec<CardAction>,
    /// Whether New project was chosen.
    new_project: bool,
    /// Whether Open a folder was chosen.
    open_folder: bool,
}

/// The page's column.
fn page(ui: &mut Ui, screen: &mut StartScreen) {
    let p = colors(ui);
    ui.add_space(space::S32);
    ui.label(Text::Display.color(TITLE, p.text));
    ui.add_space(space::S8);
    ui.add(egui::Label::new(Text::Body.color(SUBTITLE, p.text_secondary)).wrap());
    ui.add_space(space::S32);
    if let Some(refusal) = &screen.refusal
        && notice(ui, refusal)
    {
        screen.refusal = None;
    }
    let width = ui.available_width();
    let columns = columns(width);
    let request = screen.focus.take();
    let recents: &[polywright_core::launcher::ProjectCard] = screen
        .recents
        .as_deref()
        .map_or(&[], |cards| &cards[..cards.len().min(MAX_RECENTS)]);
    let count = 2 + recents.len();
    let mut frame = Asked::default();
    grid(ui, columns, PRIMARY_HEIGHT, 2, &mut |ui, index, _slot| {
        let response = primary(ui, index == 0);
        if response.clicked() {
            frame.new_project |= index == 0;
            frame.open_folder |= index == 1;
        }
        focus(ui, &response, index, request, &mut frame.focused);
    });
    ui.add_space(space::S48);
    section_label(ui, "Recent");
    ui.add_space(space::S12);
    match &screen.recents {
        None => loading(ui, columns),
        Some(cards) if cards.is_empty() => first_run(ui),
        Some(_) => {
            let now = SystemTime::now();
            let os = ui.ctx().os();
            grid(
                ui,
                columns,
                recent::CARD_HEIGHT,
                recents.len(),
                &mut |ui, index, slot| {
                    let busy = screen.busy.get(&recents[index].path);
                    let cx = CardCtx {
                        now,
                        os,
                        slot,
                        busy,
                    };
                    let (response, action) = recent::show(ui, &recents[index], &cx);
                    frame.actions.extend(action);
                    focus(ui, &response, index + 2, request, &mut frame.focused);
                },
            );
        }
    }
    ui.add_space(space::S48);
    divider(ui);
    ui.add_space(space::S16);
    ui.add(egui::Label::new(Text::Caption.color(FOOT, p.text_tertiary)).wrap());
    ui.add_space(space::S32);
    keys(ui, screen, &frame, columns, count);
    apply(screen, frame);
}

/// Move focus between cards with the arrow keys; with no card focused, the
/// first arrow focuses the first card.
fn keys(ui: &mut Ui, screen: &mut StartScreen, frame: &Asked, columns: usize, count: usize) {
    let arrows = [
        Key::ArrowRight,
        Key::ArrowLeft,
        Key::ArrowDown,
        Key::ArrowUp,
    ];
    let free = ui.ctx().memory(|memory| memory.focused().is_none());
    for key in arrows {
        match frame.focused {
            Some(from) if ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) => {
                screen.focus = step(from, key, columns, count).or(Some(from));
            }
            None if free && ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) => {
                screen.focus = Some(0);
            }
            _ => {}
        }
    }
}

/// Do what the cards asked.
fn apply(screen: &mut StartScreen, frame: Asked) {
    if frame.new_project {
        screen.new_project();
    }
    if frame.open_folder {
        screen.pick_folder();
    }
    for action in frame.actions {
        match action {
            CardAction::Open(path) => screen.open(path),
            CardAction::Launcher(command) => screen.outbox.push(command),
            CardAction::Locate(path) => {
                screen.locating = Some(path);
                screen.pick_folder();
            }
        }
    }
}

/// Give card `index` keyboard focus if it was asked for, and keep the arrow
/// keys for moving between cards while it has it.
fn focus(
    ui: &mut Ui,
    response: &egui::Response,
    index: usize,
    request: Option<usize>,
    focused: &mut Option<usize>,
) {
    if request == Some(index) {
        response.request_focus();
        response.scroll_to_me(None);
    }
    if response.has_focus() {
        *focused = Some(index);
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
    }
}

/// Lay `count` cards out in rows of `columns`, each card `height` tall,
/// drawing card `index` in its slot with `draw`.
fn grid(
    ui: &mut Ui,
    columns: usize,
    height: f32,
    count: usize,
    draw: &mut dyn FnMut(&mut Ui, usize, Rect),
) {
    let width = ui.available_width();
    let card_width = ((width - GAP * (columns as f32 - 1.0)) / columns as f32).floor();
    let spacing = ui.spacing().item_spacing;
    for start in (0..count).step_by(columns) {
        if start > 0 {
            ui.add_space(GAP);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for index in start..(start + columns).min(count) {
                let layout = Layout::top_down(Align::Min);
                ui.allocate_ui_with_layout(vec2(card_width, height), layout, |ui| {
                    ui.spacing_mut().item_spacing = spacing;
                    let slot = Rect::from_min_size(ui.max_rect().min, vec2(card_width, height));
                    draw(ui, index, slot);
                });
            }
        });
    }
}

/// A primary card: New project (in the accent) or Open a folder.
fn primary(ui: &mut Ui, new: bool) -> egui::Response {
    let (title, body, hint, go) = if new {
        ("New project", NEW_BODY, "guided setup", "create →")
    } else {
        (
            "Open a folder",
            OPEN_BODY,
            "existing folder",
            "choose folder →",
        )
    };
    let opts = CardOpts {
        interactive: true,
        accent: new,
        padding: space::S20,
        name: title,
    };
    card(ui, opts, |ui| {
        let p = colors(ui);
        let inner = PRIMARY_HEIGHT - 2.0 * space::S20;
        ui.spacing_mut().item_spacing.y = 0.0;
        let top = ui.cursor().top();
        ui.horizontal(|ui| {
            let (tile, _) = ui.allocate_exact_size(egui::Vec2::splat(40.0), egui::Sense::hover());
            let (fill, mark) = if new {
                (p.accent, p.on_accent)
            } else {
                (p.raised_hover, p.text_secondary)
            };
            ui.painter().rect_filled(tile, 10, fill);
            icons::paint(ui.painter(), tile.shrink(11.0), icon(new), mark);
            if new {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    tag(ui, "Project Creator", Tone::Accent);
                });
            }
        });
        ui.add_space(space::S16);
        ui.label(Text::Headline.color(title, p.text));
        ui.add_space(space::S8);
        ui.add(egui::Label::new(Text::Callout.color(body, p.text_secondary)).wrap());
        recent::card_footer(ui, top, inner, &mut |ui| {
            ui.label(Text::Mono.color(hint, p.text_tertiary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let color = if new { p.accent_text } else { p.text_secondary };
                ui.label(Text::Mono.color(go, color));
            });
        });
    })
}

/// The primary card's icon.
fn icon(new: bool) -> Icon {
    if new { Icon::Plus } else { Icon::Folder }
}

/// Placeholder cards while the recents load, named for screen readers.
fn loading(ui: &mut Ui, columns: usize) {
    grid(
        ui,
        columns,
        recent::CARD_HEIGHT,
        2,
        &mut |ui, index, _slot| {
            let response = recent::skeleton_card(ui);
            if index == 0 {
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, LOADING)
                });
            }
        },
    );
}

/// A quiet message from the launcher above the cards, with a way to
/// dismiss it. Returns whether it was dismissed.
fn notice(ui: &mut Ui, text: &str) -> bool {
    let p = colors(ui);
    let mut dismissed = false;
    let opts = CardOpts {
        padding: space::S12,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        let (right, top) = (ui.max_rect().right(), ui.cursor().top());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            ui.add_space(space::S4);
            icons::show(ui, Icon::Info, 16.0, p.text_secondary);
            let width = ui.available_width() - DISMISS - space::S8;
            ui.scope(|ui| {
                ui.set_max_width(width);
                ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
            });
        });
        let corner = Rect::from_min_size(
            pos2(right - DISMISS, top + 8.0 - DISMISS / 2.0),
            Vec2::splat(DISMISS),
        );
        ui.scope_builder(UiBuilder::new().max_rect(corner), |ui| {
            dismissed = IconButton::new(Icon::Close, "Dismiss").show(ui).clicked();
        });
    });
    ui.add_space(GAP);
    dismissed
}

/// The side of the notice's dismiss button.
const DISMISS: f32 = 28.0;

/// What the Recent section shows before there are recent projects: a quiet
/// outline where they will be.
fn first_run(ui: &mut Ui) {
    let p = colors(ui);
    egui::Frame::NONE
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(crate::theme::radius::CARD)
        .inner_margin(Margin::symmetric(space::S20 as i8, space::S20 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                icons::show(ui, Icon::Folder, 16.0, p.text_tertiary);
                ui.label(Text::Callout.color(NO_RECENTS, p.text_secondary));
            });
        });
}
