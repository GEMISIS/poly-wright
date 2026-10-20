//! The editor's menus: the right-click menu over the text (the clipboard,
//! Select All, then the Project Agent) and the page's "…" menu, with what
//! their items do to the text and its selection.

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, Ui, ViewportCommand};
use polywright_core::conversation::FileContext;

use super::{CHANGE_PROMPT, field_id, find, save_file};
use crate::icons::Icon;
use crate::screens::ShellRequest;
use crate::screens::project::Ctx;
use crate::widgets::{divider, menu_item, menu_item_keys};

/// The menu item that opens the drawer with the selection attached.
pub(crate) const CHAT: &str = "Chat with agent about this";

/// The menu item that starts a request to change the selection.
pub(crate) const CHANGE: &str = "Ask the agent to change this…";

/// How wide the editor's menus are.
const MENU_WIDTH: f32 = 260.0;

/// The menu item that throws unsaved edits away.
pub(crate) const DISCARD: &str = "Discard changes";

/// The byte range of `range`'s characters in `text`.
pub(crate) fn bytes(text: &str, range: CCursorRange) -> std::ops::Range<usize> {
    let [from, to] = range.sorted_cursors();
    let at = |index: usize| {
        text.char_indices()
            .nth(index)
            .map_or(text.len(), |(at, _)| at)
    };
    at(from.index.0)..at(to.index.0)
}

/// The text `range` selects in `text`, when it selects any.
pub(crate) fn selected_text(text: &str, range: CCursorRange) -> Option<String> {
    let bytes = bytes(text, range);
    (!bytes.is_empty()).then(|| text.get(bytes).unwrap_or_default().to_owned())
}

/// What `range` selects in the file at `path`, holding `text`: its lines
/// and its text; `None` when it selects nothing.
pub(crate) fn selection(path: &str, text: &str, range: CCursorRange) -> Option<FileContext> {
    let bytes = bytes(text, range);
    if bytes.is_empty() {
        return None;
    }
    let before = text.get(..bytes.start).unwrap_or_default();
    let selected = text.get(bytes).unwrap_or_default();
    let first = before.matches('\n').count() + 1;
    let last = first + selected.trim_end_matches('\n').matches('\n').count();
    Some(FileContext::selected(path, (first, last), selected))
}

/// A shortcut's keys as this system writes them, such as `⌘C`.
fn keys(ui: &Ui, key: Key) -> String {
    ui.ctx()
        .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key))
}

/// The right-click menu over the text of the file at `path`.
pub(crate) fn items(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    ui.set_min_width(MENU_WIDTH);
    ui.set_max_width(MENU_WIDTH);
    let editable = ctx
        .model
        .files
        .get(path)
        .is_some_and(|file| file.read_only.is_none());
    let range = ctx.ui_state.editor.selection;
    let selected = range.is_some_and(|range| !range.is_empty());
    let cut = ui
        .add_enabled_ui(editable && selected, |ui| {
            menu_item_keys(ui, None, "Cut", &keys(ui, Key::X)).clicked()
        })
        .inner;
    let copy = ui
        .add_enabled_ui(selected, |ui| {
            menu_item_keys(ui, None, "Copy", &keys(ui, Key::C)).clicked()
        })
        .inner;
    let paste = ui
        .add_enabled_ui(editable, |ui| {
            menu_item_keys(ui, None, "Paste", &keys(ui, Key::V)).clicked()
        })
        .inner;
    let all = menu_item_keys(ui, None, "Select All", &keys(ui, Key::A)).clicked();
    ui.add_space(2.0);
    divider(ui);
    ui.add_space(2.0);
    let chat = menu_item(ui, Some(Icon::Chat), CHAT, false).clicked();
    let change = ui
        .add_enabled_ui(editable, |ui| {
            menu_item(ui, Some(Icon::Sparkle), CHANGE, false).clicked()
        })
        .inner;
    if cut || copy {
        clipboard(ui, ctx, path, range.unwrap_or_default(), cut);
    }
    if paste {
        ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
        refocus(ui, path);
    }
    if all {
        let length = ctx
            .model
            .files
            .get(path)
            .map_or(0, |file| file.text.chars().count());
        find::select(ui, path, 0, length);
        refocus(ui, path);
    }
    if chat || change {
        let file = super::context(ctx, path);
        ctx.ui_state.editor.selection = None;
        ctx.ui_state
            .ask_about(file, change.then_some(CHANGE_PROMPT));
    }
}

/// Give the text field of the file at `path` the keyboard back.
fn refocus(ui: &Ui, path: &str) {
    ui.memory_mut(|memory| memory.request_focus(field_id(path)));
}

/// Copy `range` of the file at `path`, and remove it too when `cut`, then
/// give the field the keyboard back with the selection it had, or, after a
/// cut, the cursor where the selection was.
pub(crate) fn clipboard(ui: &Ui, ctx: &mut Ctx<'_>, path: &str, range: CCursorRange, cut: bool) {
    let [from, _] = range.sorted_cursors();
    let after = match cut {
        true => CCursorRange::one(CCursor::new(from.index.0)),
        false => range,
    };
    if let Some(file) = ctx.model.files.get_mut(path) {
        let span = bytes(&file.text, range);
        let copied = file.text.get(span.clone()).unwrap_or_default().to_owned();
        ui.ctx().copy_text(copied);
        if cut {
            file.text.replace_range(span, "");
        }
    }
    let id = field_id(path);
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(after));
    state.store(ui.ctx(), id);
    ctx.ui_state.editor.selection = Some(after);
    refocus(ui, path);
}

/// The page's "…" menu for the file at `path`.
pub(crate) fn file_menu(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    ui.set_min_width(MENU_WIDTH);
    ui.set_max_width(MENU_WIDTH);
    let file = ctx.model.files.get(path);
    let dirty = file.is_some_and(crate::model::files::OpenFile::dirty);
    let editable = file.is_some_and(|file| file.read_only.is_none());
    if menu_item(
        ui,
        Some(Icon::Sparkle),
        "Ask the agent about this file",
        false,
    )
    .clicked()
    {
        ctx.ui_state.ask_about(FileContext::whole(path), None);
    }
    let found = ui
        .add_enabled_ui(editable, |ui| {
            menu_item_keys(ui, Some(Icon::Search), "Find", &keys(ui, Key::F)).clicked()
        })
        .inner;
    if found {
        find::open(&mut ctx.ui_state.editor, None);
    }
    let save = ui
        .add_enabled_ui(dirty, |ui| {
            menu_item_keys(ui, None, "Save", &keys(ui, Key::S)).clicked()
        })
        .inner;
    if save {
        save_file(ctx, path);
    }
    let reveal = crate::screens::start::recent::reveal_label(ui.ctx().os());
    if menu_item(ui, Some(Icon::Folder), reveal, false).clicked() {
        let file = ctx.project.root.join(path);
        ctx.requests.push(ShellRequest::Reveal(file));
    }
    let discard = ui
        .add_enabled_ui(dirty, |ui| menu_item(ui, None, DISCARD, true).clicked())
        .inner;
    if discard {
        self::discard(ctx, path);
    }
}

/// Throw away the unsaved edits to the file at `path`.
pub(crate) fn discard(ctx: &mut Ctx<'_>, path: &str) {
    if let Some(file) = ctx.model.files.get_mut(path) {
        file.text.clone_from(&file.saved);
    }
}

#[cfg(test)]
mod tests;
