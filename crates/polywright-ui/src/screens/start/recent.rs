//! One recent project's card: its monogram, kind, name, a two-line
//! description and a footer with its panels and when it was opened, or a
//! quiet cue when it is not ready ("Not set up yet", "Folder missing",
//! "Couldn't read"). A "…" menu, shown under the pointer and on right
//! click, opens it in a new window, shows it in the file manager or
//! forgets it. A missing project's card is dimmed, and clicking it offers
//! to locate the folder or remove it from the list.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use eframe::egui::os::OperatingSystem;
use eframe::egui::{
    self, Align, Layout, Popup, PopupCloseBehavior, Rect, RectAlign, Response, Ui, UiBuilder, Vec2,
    pos2, vec2,
};
use polywright_core::launcher::{CardStatus, LauncherCommand, ProjectCard, WindowRequest};

use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, motion, space};
use crate::widgets::fit;
use crate::widgets::indicator::{TAG_PADDING, initials};
use crate::widgets::{
    Button, CardOpts, Size, card, context_menu, divider, menu_item, monogram, more_menu,
    progress_ring, status_dot, tag,
};

/// A recent project card's height, so a row of them lines up.
pub(crate) const CARD_HEIGHT: f32 = 172.0;

/// The "…" button's side.
const MORE: f32 = 28.0;

/// The monogram's side.
const MONOGRAM: f32 = 40.0;

/// The height of a card footer's line.
const FOOTER_LINE: f32 = 18.0;

/// The space the footer takes at the bottom of a card: a hairline, a gap
/// and a line of text.
pub(crate) const FOOTER: f32 = 1.0 + space::S12 + FOOTER_LINE;

/// Draw a card's footer, `add`'s line under a hairline, at the bottom of a
/// card whose contents began at `top` and are `inner` tall, so a row of
/// cards lines up whatever each one says.
pub(crate) fn card_footer(ui: &mut Ui, top: f32, inner: f32, add: &mut dyn FnMut(&mut Ui)) {
    let footer_top = top + inner - FOOTER;
    ui.add_space((footer_top - ui.cursor().top()).max(space::S8));
    divider(ui);
    ui.add_space(space::S12);
    let size = vec2(ui.available_width(), FOOTER_LINE);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        add(ui);
    });
}

/// How a recent project stands, as its footer says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cue {
    /// Ready: its panels and when it was opened.
    Ready,
    /// The folder is there, but PolyWright is not set up in it.
    NotSetUp,
    /// The folder is gone.
    Missing,
    /// Something is there that could not be read.
    Unreadable,
}

/// How `status` reads on a card: its cue, its words and its tone.
pub(crate) fn card_status(status: &CardStatus) -> (Cue, &'static str, Tone) {
    match status {
        CardStatus::Ready => (Cue::Ready, "Ready", Tone::Success),
        CardStatus::NotSetUp => (Cue::NotSetUp, "Not set up yet", Tone::Warning),
        CardStatus::Missing => (Cue::Missing, "Folder missing", Tone::Danger),
        CardStatus::Unreadable(_) => (Cue::Unreadable, "Couldn’t read", Tone::Danger),
    }
}

/// How many panels a project has, in words.
pub(crate) fn panels_text(count: usize) -> String {
    match count {
        0 => "no panels yet".to_string(),
        1 => "1 project panel".to_string(),
        n => format!("{n} project panels"),
    }
}

/// When something happened, in words: "just now", "5 min ago", "today",
/// "yesterday", "3 days ago", then a short date such as "Mar 4, 2026".
pub(crate) fn relative_time(then: SystemTime, now: SystemTime) -> String {
    let ago = now.duration_since(then).unwrap_or(Duration::ZERO).as_secs();
    let (minute, hour, day) = (60, 60 * 60, 24 * 60 * 60);
    if ago < minute {
        "just now".to_string()
    } else if ago < hour {
        format!("{} min ago", ago / minute)
    } else if ago < day {
        "today".to_string()
    } else if ago < 2 * day {
        "yesterday".to_string()
    } else if ago < 7 * day {
        format!("{} days ago", ago / day)
    } else {
        short_date(then)
    }
}

/// `time` as a short date, such as "Mar 4, 2026", in universal time.
pub(crate) fn short_date(time: SystemTime) -> String {
    let secs = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let days = (secs / 86_400) as i64;
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {day}, {year}", MONTHS[(month - 1) as usize])
}

/// What the file manager is called on `os`.
pub(crate) fn reveal_label(os: OperatingSystem) -> &'static str {
    match os {
        OperatingSystem::Mac | OperatingSystem::IOS => "Show in Finder",
        OperatingSystem::Windows => "Show in Explorer",
        _ => "Show in Files",
    }
}

/// What the user did with a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CardAction {
    /// Open the project in this window.
    Open(PathBuf),
    /// Something for the launcher.
    Launcher(LauncherCommand),
    /// Choose where a missing project's folder went.
    Locate(PathBuf),
}

/// A project still being set up in this window's background: what its
/// card's footer says, and how far it has come.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Busy {
    /// Such as "Setting up · Starting setup".
    pub(crate) text: String,
    /// How far setting up has come, from 0 to 1.
    pub(crate) fraction: f32,
}

/// What a card shows besides its project.
pub(crate) struct CardCtx<'a> {
    /// The wall clock, for "opened today".
    pub(crate) now: SystemTime,
    /// The platform, which names the file manager.
    pub(crate) os: OperatingSystem,
    /// The card's slot.
    pub(crate) slot: Rect,
    /// How setting it up stands, while it runs in the background.
    pub(crate) busy: Option<&'a Busy>,
}

/// Draw `recent`'s card in its slot. Returns the card, and what the user
/// asked of it.
pub(crate) fn show(
    ui: &mut Ui,
    recent: &ProjectCard,
    cx: &CardCtx<'_>,
) -> (Response, Option<CardAction>) {
    let (cue, words, tone) = card_status(&recent.status);
    let name = format!("Open {}", recent.name);
    let opts = CardOpts {
        interactive: true,
        padding: space::S20,
        name: &name,
        ..CardOpts::default()
    };
    let mut action = None;
    let hovered = ui.rect_contains_pointer(cx.slot);
    let response = ui
        .scope(|ui| {
            if cue == Cue::Missing {
                ui.multiply_opacity(0.6);
            }
            card(ui, opts, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let top = ui.cursor().top();
                if let Some(chosen) = header(ui, recent, cue, hovered) {
                    action = Some(chosen);
                }
                description(ui, recent);
                let inner = CARD_HEIGHT - 2.0 * space::S20;
                card_footer(ui, top, inner, &mut |ui| match cx.busy {
                    Some(busy) => busy_footer(ui, busy),
                    None => footer(ui, recent, cx.now, (cue, words, tone)),
                });
            })
        })
        .inner;
    context_menu(&response, |ui| {
        if let Some(chosen) = menu(ui, recent, cue, cx.os) {
            action = Some(chosen);
        }
    });
    if response.clicked() {
        match cue {
            Cue::Missing => Popup::open_id(ui.ctx(), missing_id(&response)),
            _ => action = Some(CardAction::Open(recent.path.clone())),
        }
    }
    if let Some(chosen) = missing_prompt(&response, recent) {
        action = Some(chosen);
    }
    (response, action)
}

/// The popover a missing project's card opens.
fn missing_id(card: &Response) -> egui::Id {
    card.id.with("missing")
}

/// The card's top row: the monogram, the name and stack, the kind, and the
/// "…" menu, which fades in under the pointer.
fn header(ui: &mut Ui, recent: &ProjectCard, cue: Cue, hovered: bool) -> Option<CardAction> {
    let p = colors(ui);
    let mut action = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        let id = ui.scope_id().with(("more", &recent.path));
        let open = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
        let fade = ui
            .ctx()
            .animate_bool_with_time(id, hovered || open, motion::HOVER);
        let stack = if recent.tools.is_empty() {
            home_relative(&recent.path)
        } else {
            recent.tools.join(" · ")
        };
        // The name and stack share the row with the kind, so a long stack
        // is cut rather than squeezing the kind down to "…".
        let lead = fit::natural(ui, &recent.name, Text::Headline.font()).max(fit::natural(
            ui,
            &stack,
            Text::Mono.font(),
        ));
        let kind = recent.kind.as_deref().map_or(0.0, |kind| {
            fit::natural(ui, kind, Text::Mono.font()) + TAG_PADDING
        });
        let trail = kind + fade * (MORE + space::S4);
        let room = ui.available_width() - MONOGRAM - space::S12;
        let (lead, _) = fit::share(room, lead, trail, space::S12);
        monogram(ui, &initials(&recent.name), &recent.name, MONOGRAM);
        ui.vertical(|ui| {
            ui.set_max_width(lead);
            ui.spacing_mut().item_spacing.y = space::S2;
            ui.add_space(space::S2);
            for (text, font, color) in [
                (recent.name.as_str(), Text::Headline.font(), p.text),
                (stack.as_str(), Text::Mono.font(), p.text_tertiary),
            ] {
                let (galley, cut) = fit::line(ui, text, font, lead);
                ui.visuals_mut().override_text_color = Some(color);
                let label = ui.label(galley);
                if cut {
                    label.on_hover_text(text);
                }
            }
        });
        let corner = Rect::from_min_size(
            pos2(ui.max_rect().right() - MORE, ui.min_rect().top()),
            Vec2::splat(MORE),
        );
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.add_space(fade * (MORE + space::S4));
            if let Some(kind) = &recent.kind {
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.add_space(space::S4);
                    tag(ui, kind, Tone::Secondary);
                });
            }
        });
        ui.scope_builder(UiBuilder::new().max_rect(corner), |ui| {
            ui.multiply_opacity(fade);
            let more = more_menu(ui, &format!("{} actions", recent.name), |ui| {
                if let Some(chosen) = menu(ui, recent, cue, os_of(ui)) {
                    action = Some(chosen);
                }
            });
            let open =
                Popup::is_id_open(ui.ctx(), Popup::default_response_id(&more)) || more.has_focus();
            ui.data_mut(|data| data.insert_temp(id, open));
        });
    });
    action
}

/// `path` for a caption: the home folder shortened to `~`.
pub(crate) fn home_relative(path: &std::path::Path) -> String {
    let path = path.display().to_string();
    for home in ["/Users/", "/home/"] {
        if let Some(rest) = path.strip_prefix(home)
            && let Some((_, inside)) = rest.split_once('/')
        {
            return format!("~/{inside}");
        }
    }
    path
}

/// The platform `ui` runs on.
fn os_of(ui: &Ui) -> OperatingSystem {
    ui.ctx().os()
}

/// Up to two lines about the project, ending with "…" when there is more.
fn description(ui: &mut Ui, recent: &ProjectCard) {
    let p = colors(ui);
    ui.add_space(space::S12);
    let (text, color) = if recent.description.trim().is_empty() {
        ("No description yet.", p.text_tertiary)
    } else {
        (recent.description.trim(), p.text_secondary)
    };
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat::simple(Text::Callout.font(), color),
    );
    job.wrap = egui::text::TextWrapping {
        max_width: ui.available_width(),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
    let elided = galley.elided;
    let label = ui.label(galley);
    if elided {
        label.on_hover_text(text);
    }
}

/// The footer of a project being set up in the background: a small ring
/// for how far it has come, and the step it is on.
fn busy_footer(ui: &mut Ui, busy: &Busy) {
    let p = colors(ui);
    progress_ring(ui, busy.fraction, 14.0);
    ui.label(Text::Callout.color(&busy.text, p.text_secondary));
}

/// The footer's line: how the project stands on the left, and when it was
/// opened on the right.
fn footer(ui: &mut Ui, recent: &ProjectCard, now: SystemTime, status: (Cue, &str, Tone)) {
    let p = colors(ui);
    let (cue, words, tone) = status;
    match cue {
        Cue::Ready => {
            ui.label(Text::Mono.color(panels_text(recent.panels), p.text_tertiary));
        }
        Cue::NotSetUp => {
            status_dot(ui, tone, false);
            ui.label(Text::Callout.color(words, p.text_secondary));
        }
        Cue::Missing | Cue::Unreadable => {
            icons::show(ui, Icon::Close, 12.0, p.danger);
            let label = ui.label(Text::Callout.color(words, p.text_secondary));
            if let CardStatus::Unreadable(why) = &recent.status {
                label.on_hover_text(format!("Details: {why}"));
            }
        }
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let when = format!("opened {} →", relative_time(recent.last_opened, now));
        ui.label(Text::Mono.color(when, p.text_secondary));
    });
}

/// The card's menu: open in a new window, show in the file manager, or
/// forget it; for a missing project, locate it or forget it.
fn menu(ui: &mut Ui, recent: &ProjectCard, cue: Cue, os: OperatingSystem) -> Option<CardAction> {
    ui.set_max_width(240.0);
    let path = &recent.path;
    let mut action = None;
    if cue == Cue::Missing {
        if menu_item(ui, Some(Icon::Folder), "Locate…", false).clicked() {
            action = Some(CardAction::Locate(path.clone()));
        }
    } else {
        if menu_item(ui, Some(Icon::External), "Open in New Window", false).clicked() {
            let request = WindowRequest::Project(path.clone());
            action = Some(CardAction::Launcher(LauncherCommand::OpenWindow(request)));
        }
        if menu_item(ui, Some(Icon::Folder), reveal_label(os), false).clicked() {
            action = Some(CardAction::Launcher(LauncherCommand::Reveal(path.clone())));
        }
    }
    if menu_item(ui, Some(Icon::Close), "Remove from Recent", true).clicked() {
        action = Some(CardAction::Launcher(LauncherCommand::Forget(path.clone())));
    }
    action
}

/// The popover a missing project's card opens: where did the folder go?
fn missing_prompt(card: &Response, recent: &ProjectCard) -> Option<CardAction> {
    let mut action = None;
    // It opens over the card it is about, never over its neighbours: no
    // flipping to the other side, only sliding back onto the screen.
    Popup::from_response(card)
        .at_position(card.rect.min + vec2(space::S12, space::S12))
        .align(RectAlign::BOTTOM_START)
        .align_alternatives(&[RectAlign::BOTTOM_START])
        .id(missing_id(card))
        .open_memory(None)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(320.0)
        .show(|ui| {
            let p = colors(ui);
            ui.add_space(space::S4);
            let title = format!("Where is “{}”?", recent.name);
            ui.label(Text::Headline.color(title, p.text));
            ui.add_space(space::S4);
            let body = "Its folder was moved or deleted. Locate it to keep it in your recent \
                        projects, or remove it from the list.";
            ui.add(egui::Label::new(Text::Callout.color(body, p.text_secondary)).wrap());
            ui.add_space(space::S12);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Button::primary("Locate…")
                    .size(Size::Small)
                    .show(ui)
                    .clicked()
                {
                    action = Some(CardAction::Locate(recent.path.clone()));
                }
                let remove = Button::secondary("Remove from list").size(Size::Small);
                if remove.show(ui).clicked() {
                    let forget = LauncherCommand::Forget(recent.path.clone());
                    action = Some(CardAction::Launcher(forget));
                }
            });
        });
    if action.is_some() {
        Popup::close_id(&card.ctx, missing_id(card));
    }
    action
}

/// A placeholder card while the recents load.
pub(crate) fn skeleton_card(ui: &mut Ui) -> Response {
    use crate::widgets::skeleton;
    let opts = CardOpts {
        padding: space::S20,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.set_min_height(CARD_HEIGHT - 2.0 * space::S20);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            skeleton(ui, vec2(40.0, 40.0));
            ui.vertical(|ui| {
                ui.add_space(space::S4);
                skeleton(ui, vec2(140.0, 14.0));
                ui.add_space(space::S8);
                skeleton(ui, vec2(96.0, 10.0));
            });
        });
        ui.add_space(space::S16);
        let width = ui.available_width();
        skeleton(ui, vec2(width, 10.0));
        ui.add_space(space::S8);
        skeleton(ui, vec2(width * 0.62, 10.0));
    })
}

#[cfg(test)]
mod tests;
