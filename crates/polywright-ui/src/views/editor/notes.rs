//! What the editor says about a file besides showing it: a newer version on
//! disk while the user has unsaved edits, and the comparison of the two; a
//! save or reload that was refused; a file shown read-only; and one that
//! could not be opened.

use eframe::egui::{self, Align, Layout, Margin, Stroke, Ui, vec2};
use polywright_core::Command;
use polywright_core::project_file::{FileContent, MAX_EDIT_BYTES};

use super::file_name;
use crate::format::bytes as size_text;
use crate::icons::Icon;
use crate::model::files::{Compare, ReadOnly};
use crate::screens::ShellRequest;
use crate::screens::project::Ctx;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::views::{common, diff_view, messages::icon_tile};
use crate::widgets::{Button, Size, skeleton};

/// The banner's first button.
pub(crate) const KEEP_MINE: &str = "Keep mine";

/// The banner's second button.
pub(crate) const USE_NEWER: &str = "Use the new version";

/// The banner's third button.
pub(crate) const COMPARE: &str = "Compare";

/// The banner's way back from the comparison.
pub(crate) const BACK: &str = "Back to editing";

/// What closes a file removed on disk.
pub(crate) const CLOSE: &str = "Close file";

/// What the banner says about the newer version of `name`, by the task
/// `by` if one changed it, or that it was removed.
pub(crate) fn banner_title(name: &str, by: Option<&str>, removed: bool) -> String {
    match (removed, by) {
        (true, Some(task)) => format!("“{task}” removed {name}"),
        (true, None) => format!("{name} was removed"),
        (false, Some(task)) => format!("“{task}” changed {name} while you were editing"),
        (false, None) => format!("{name} changed on disk while you were editing"),
    }
}

/// The line under the banner's title.
pub(crate) fn banner_body(removed: bool) -> &'static str {
    match removed {
        true => "Keep yours to save it back, or close the file.",
        false => {
            "Your edits aren't saved yet. Keep them to save over the new version, or use the new version instead."
        }
    }
}

/// A calm card: an icon tile in `tone`, a title and a line under it, and
/// what `actions` adds beneath.
fn card(ui: &mut Ui, tone: Tone, title: &str, body: &str, actions: &mut dyn FnMut(&mut Ui)) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                let icon = match tone {
                    Tone::Info => Icon::Info,
                    _ => Icon::Warning,
                };
                icon_tile(ui, icon, 28.0, tone);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.add(egui::Label::new(Text::BodyStrong.color(title, p.text)).wrap());
                    ui.add(egui::Label::new(Text::Callout.color(body, p.text_secondary)).wrap());
                    ui.add_space(space::S8);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(space::S8, space::S8);
                        actions(ui);
                    });
                });
            });
        });
    ui.add_space(space::S8);
}

/// The banner over a file with a newer version on disk while it has
/// unsaved edits.
pub(crate) fn banner(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    let Some(file) = ctx.model.files.get(path) else {
        return;
    };
    let Some(newer) = &file.newer else {
        return;
    };
    let removed = newer.content == FileContent::Missing;
    let theirs = match &newer.content {
        FileContent::Text(text) => Some(text.clone()),
        _ => None,
    };
    let title = banner_title(file_name(path), newer.by.as_deref(), removed);
    let comparing = file.compare.is_some();
    let mine = file.text.clone();
    let now = ctx.now;
    let mut actions = |ui: &mut Ui| {
        if Button::secondary(KEEP_MINE)
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            ctx.model.files.keep_mine(path);
        }
        if removed {
            if Button::secondary(CLOSE)
                .size(Size::Small)
                .show(ui)
                .clicked()
            {
                ctx.outbox.push(Command::CloseFile(path.to_owned()));
                ctx.ui_state.page = crate::views::Page::ProjectStart;
            }
            return;
        }
        if Button::secondary(USE_NEWER)
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            ctx.model.files.use_newer(path, now);
        }
        let (label, shown) = match comparing {
            true => (BACK, true),
            false => (COMPARE, false),
        };
        if Button::ghost(label).size(Size::Small).show(ui).clicked() {
            match (shown, &theirs) {
                (true, _) => ctx.model.files.end_compare(path),
                (false, Some(theirs)) => ctx.outbox.push(Command::CompareFile {
                    path: path.to_owned(),
                    mine: mine.clone(),
                    theirs: theirs.clone(),
                }),
                (false, None) => {}
            }
        }
    };
    card(ui, Tone::Info, &title, banner_body(removed), &mut actions);
}

/// Why the file's last save or reload was refused, until the next one.
pub(crate) fn refusal(ui: &mut Ui, ctx: &Ctx<'_>, path: &str) {
    if let Some(refused) = ctx
        .model
        .files
        .get(path)
        .and_then(|file| file.refusal.as_ref())
    {
        common::refusal(ui, refused);
        ui.add_space(space::S8);
    }
}

/// What a file shown read-only says: one too large to change shows its
/// first part under a note; one that is not text is the note alone.
/// Returns whether the file is shown as nothing but the note.
pub(crate) fn read_only(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) -> bool {
    let Some(read_only) = ctx.model.files.get(path).and_then(|file| file.read_only) else {
        return false;
    };
    let name = file_name(path);
    let reveal = crate::screens::start::recent::reveal_label(ui.ctx().os());
    let (title, body, alone) = match read_only {
        ReadOnly::TooLarge(size) => (
            too_large_title(name, size),
            "Its beginning shows here, read-only. You can still ask the agent about it.",
            false,
        ),
        ReadOnly::Binary(size) => (
            format!("{name} isn't text ({})", size_text(size)),
            "PolyWright shows text files. Open it in another app to see it.",
            true,
        ),
        // A picture, sound or video is shown as itself, not noted.
        ReadOnly::Media(media) => {
            super::media::show(ui, ctx, path, media);
            return true;
        }
    };
    let mut actions = |ui: &mut Ui| {
        if Button::secondary(reveal)
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            let file = ctx.project.root.join(path);
            ctx.requests.push(ShellRequest::Reveal(file));
        }
    };
    card(ui, Tone::Info, &title, body, &mut actions);
    alone
}

/// What a file too large to change says.
pub(crate) fn too_large_title(name: &str, size: u64) -> String {
    format!(
        "{name} is {}, more than the editor changes ({})",
        size_text(size),
        size_text(MAX_EDIT_BYTES)
    )
}

/// The comparison of the user's text with the newer version, while it is
/// asked for. Returns whether it is shown in the editor's place.
pub(crate) fn compare(ui: &mut Ui, ctx: &Ctx<'_>, path: &str) -> bool {
    let Some(compare) = ctx
        .model
        .files
        .get(path)
        .and_then(|file| file.compare.as_ref())
    else {
        return false;
    };
    let p = colors(ui);
    match compare {
        Compare::Loading => {
            for _ in 0..6 {
                skeleton(ui, vec2(ui.available_width(), 14.0));
                ui.add_space(space::S8);
            }
        }
        Compare::Loaded(lines) => {
            let said = "Lines marked − are yours; lines marked + are the new version's.";
            ui.label(Text::Caption.color(said, p.text_tertiary));
            ui.add_space(space::S8);
            diff_view::lines_view(ui, lines, "editor-compare", f32::INFINITY);
        }
    }
    true
}

/// A file that could not be opened: why, and, when it might open on a
/// second try, Try again.
pub(crate) fn failed(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str, why: &str, retry: bool) {
    let title = format!("{} can't be opened", file_name(path));
    let mut actions = |ui: &mut Ui| {
        if retry
            && Button::secondary("Try again")
                .size(Size::Small)
                .show(ui)
                .clicked()
        {
            ctx.outbox.push(Command::OpenFile(path.to_owned()));
        }
    };
    card(ui, Tone::Warning, &title, why, &mut actions);
}
