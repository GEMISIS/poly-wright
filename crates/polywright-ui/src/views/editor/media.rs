//! A picture, sound or video on the file page: which item's part it is,
//! when one's is, with a way to that item in the panel that shows it; why
//! it couldn't be read, when it couldn't, with a way to open it elsewhere;
//! then the file itself, as panels show their media
//! ([`crate::screens::project::panels::file_page`]).
//!
//! ```text
//! ┌ Hero’s sheet                                  [Open in Characters] ┐
//! │ ! This video couldn't be read. …                 [Show in Finder]  │
//! │ ┌ the picture, fitted ────────────────────────────────────────┐    │
//! │ └─────────────────────────────────────────────────────────────┘    │
//! └ 512 x 256 px   [−] [+] [Fit]                                       ┘
//! ```

use eframe::egui::{self, Ui, vec2};
use polywright_core::project_file::MediaKind;
use polywright_core::worker::VIDEO_NOT_HERE;

use crate::icons::Icon;
use crate::model::files::Owner;
use crate::screens::ShellRequest;
use crate::screens::project::Ctx;
use crate::theme::{Text, colors, space};
use crate::views::Page;
use crate::widgets::{Button, Size};

/// What the owner line's link says, before the panel's title.
pub(crate) const OPEN_IN: &str = "Open in";

/// What a picture that couldn't be read says beside its button, the
/// picture saying why itself.
pub(crate) const OPEN_ELSEWHERE: &str = "Open it in another app to see it.";

/// The type a picture, sound or video at `path` is sent as when its name
/// says nothing PolyWright knows.
const UNKNOWN_TYPE: &str = "application/octet-stream";

/// The media type of the picture, sound or video at `path`, by its name.
pub(crate) fn mime(path: &str) -> &'static str {
    MediaKind::of(path).map_or(UNKNOWN_TYPE, |(_, mime)| mime)
}

/// What the ask bar on a picture, sound or video called `name` suggests:
/// a change to it can be asked for here.
pub(crate) fn ask_hint(name: &str) -> String {
    format!("Ask for a change to {name}\u{2026}")
}

/// What a `media` that couldn't be read says, with `why`: a picture says
/// why in its own view, so it only points elsewhere; a video this build
/// can't show says so alone, since the file may be fine.
pub(crate) fn unreadable(media: MediaKind, why: &str) -> String {
    match (media, why) {
        (MediaKind::Picture, _) => OPEN_ELSEWHERE.to_owned(),
        (_, VIDEO_NOT_HERE) => why.to_owned(),
        _ => format!("This {} couldn't be read. {why}", media.noun()),
    }
}

/// Open the panel `panel` on the item `key`, selected in its selection
/// `selection`.
pub(crate) fn open_in_panel(ctx: &mut Ctx<'_>, (panel, selection): (&str, &str), key: &str) {
    // A panel not drawn yet opens as it last was.
    let page = ctx.panels.pages.get_mut(panel);
    let _seeded = page.map(|page| page.view.seed_selection(selection, vec![key.to_owned()]));
    ctx.ui_state.page = Page::Panel(panel.to_owned());
}

/// The line naming the item part the file is, with a link to the panel
/// that shows the item, when one does.
fn owner(ui: &mut Ui, ctx: &mut Ctx<'_>, owner: &Owner) {
    let p = colors(ui);
    let mut open = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        crate::icons::show(ui, Icon::Panel, 14.0, p.text_tertiary);
        ui.label(Text::Callout.color(&owner.line, p.text_secondary));
        if let Some((_, title, _)) = &owner.panel {
            open = Button::ghost(format!("{OPEN_IN} {title}"))
                .size(Size::Small)
                .show(ui)
                .clicked();
        }
    });
    if let Some((panel, _, selection)) = owner.panel.as_ref().filter(|_| open) {
        open_in_panel(ctx, (panel, selection), &owner.part.item);
    }
    ui.add_space(space::S12);
}

/// Why the `media` at `path` couldn't be read, `why`, with the button that
/// shows it where another app can open it.
fn unread(ui: &mut Ui, ctx: &mut Ctx<'_>, (path, media): (&str, MediaKind), why: &str) {
    let p = colors(ui);
    let reveal = crate::screens::start::recent::reveal_label(ui.ctx().os());
    let mut shown = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        crate::icons::show(ui, Icon::Warning, 14.0, p.warning);
        let text = unreadable(media, why);
        ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
        shown = Button::secondary(reveal)
            .size(Size::Small)
            .show(ui)
            .clicked();
    });
    if shown {
        let file = ctx.project.root.join(path);
        ctx.requests.push(ShellRequest::Reveal(file));
    }
    ui.add_space(space::S12);
}

/// Draw the picture, sound or video `media` at `path`: its owner line,
/// why it couldn't be read when it couldn't, then the file, filling the
/// room left.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str, media: MediaKind) {
    let (reads, part) = ctx
        .model
        .files
        .get(path)
        .map(|file| (file.reads, file.owner.clone()))
        .unwrap_or_default();
    // What doesn't fit (a video's transport in a short window) scrolls.
    let room = ui.available_height();
    egui::ScrollArea::vertical()
        .id_salt(("polywright-media", path))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(part) = &part {
                owner(ui, ctx, part);
            }
            // Over the view, in sight.
            if let Some(why) = ctx.panels.file_failure((path, reads)) {
                unread(ui, ctx, (path, media), &why);
            }
            let left = room - ui.min_rect().height();
            let size = vec2(ui.available_width(), left.max(least(media)));
            let asks = ui
                .allocate_ui(size, |ui| {
                    ctx.panels.show_file(ui, (path, reads), (media, mime(path)))
                })
                .inner;
            ctx.outbox.extend(asks);
        });
}

/// The least room the file's view of a `media` gets, however short the
/// window, the rest scrolling: a video's whole poster (at most 360 points
/// tall), its strip and its transport under it; a picture's or a sound's
/// least view.
pub(crate) fn least(media: MediaKind) -> f32 {
    match media {
        MediaKind::Video => 600.0,
        MediaKind::Picture | MediaKind::Sound => 240.0,
    }
}

#[cfg(test)]
mod tests;
