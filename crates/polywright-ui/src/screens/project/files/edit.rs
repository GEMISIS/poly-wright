//! What the file browser changes: the menus over its rows, a new file or
//! folder named in place, a rename in place, and a deletion once it is
//! confirmed. Each is a [`BrowseCommand`] the worker carries out, fenced to
//! the project; nothing changes inside `.git`, so those items are off
//! there.

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{self, Key, Rect, Response, Sense, Ui, UiBuilder, pos2, vec2};
use polywright_core::conversation::FileContext;
use polywright_core::project_dir::{self, child, name_refusal, parent};
use polywright_core::worker::BrowseCommand;
use polywright_core::{Command, EntryKind, project_file};

use super::rows::{Row, stem};
use super::{Ctx, folder_of, indent};
use crate::icons::Icon;
use crate::model::alerts::Alert;
use crate::screens::ShellRequest;
use crate::screens::project::nav::MENU_WIDTH;
use crate::screens::start::recent::reveal_label;
use crate::widgets::{Confirm, TREE_ROW, compact_field, confirm_popover, divider, menu_item};

/// The menu item that makes a new file.
pub(crate) const NEW_FILE: &str = "New File…";
/// The menu item that makes a new folder.
pub(crate) const NEW_FOLDER: &str = "New Folder…";
/// The menu item that copies a file's full path.
pub(crate) const COPY_PATH: &str = "Copy Path";
/// The menu item that copies a file's path from the project root.
pub(crate) const COPY_RELATIVE: &str = "Copy Relative Path";
/// The menu item that asks the Project Agent about a file.
pub(crate) const ASK: &str = "Ask the agent about this file";
/// The menu item that renames a file or folder in place.
pub(crate) const RENAME: &str = "Rename…";
/// The menu item that deletes a file or folder, once confirmed.
pub(crate) const DELETE: &str = "Delete…";
/// What the deletion's confirming button says.
pub(crate) const DELETE_BUTTON: &str = "Delete";
/// What the field a new file is named in is called.
pub(crate) const NEW_FILE_NAME: &str = "New file name";
/// What the field a new folder is named in is called.
pub(crate) const NEW_FOLDER_NAME: &str = "New folder name";

/// A file or folder being named in place: which, and the name as typed
/// so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    /// What is being named.
    pub(crate) target: Target,
    /// The name as typed so far.
    pub(crate) draft: String,
    /// Whether the field has been given the keyboard yet.
    pub(crate) focused: bool,
}

/// What an [`Edit`] names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// A new file, or a new folder, in `dir`.
    New {
        /// The folder it goes in.
        dir: String,
        /// Whether it is a folder.
        folder: bool,
    },
    /// The file or folder at the path, renamed.
    Rename(String),
}

impl Edit {
    /// An edit of `target`, starting from `draft`.
    fn of(target: Target, draft: &str) -> Self {
        Self {
            target,
            draft: draft.to_owned(),
            focused: false,
        }
    }
}

/// Whether nothing may change in folder `dir`: it is in `.git`.
fn locked(dir: &str) -> bool {
    project_file::refusal(&child(dir, "x")).is_some()
}

/// Start naming a new file, or folder, at the top of `dir`, opening it,
/// with the filter put away so the field shows where it goes.
pub(crate) fn start_new(ctx: &mut Ctx<'_>, dir: &str, folder: bool) {
    let files = &mut ctx.ui_state.files;
    files.open.insert(dir.to_owned());
    files.open_folders(dir);
    files.filter.clear();
    files.filtering = false;
    let target = Target::New {
        dir: dir.to_owned(),
        folder,
    };
    files.edit = Some(Edit::of(target, ""));
}

/// Start renaming `row` in place, unless it is inside `.git`.
pub(crate) fn start_rename(ctx: &mut Ctx<'_>, row: &Row) {
    if project_file::refusal(&row.path).is_none() {
        let target = Target::Rename(row.path.clone());
        ctx.ui_state.files.edit = Some(Edit::of(target, &row.name));
    }
}

/// Ask whether to delete `row`.
pub(crate) fn ask_delete(ctx: &mut Ctx<'_>, row: &Row) {
    if project_file::refusal(&row.path).is_none() {
        ctx.ui_state.files.deleting = Some(row.path.clone());
        ctx.ui_state.files.select(&row.path);
    }
}

/// Whether the entry at `path` is a folder, as its folder's listing says.
fn is_folder(ctx: &Ctx<'_>, path: &str) -> bool {
    let listing = ctx.model.browse.listed.get(parent(path));
    let name = project_dir::name(path);
    listing.is_some_and(|listing| {
        listing
            .entries
            .iter()
            .any(|entry| entry.name == name && entry.kind == EntryKind::Dir)
    })
}

/// New File and New Folder, in `dir`, or else in the folder of what is
/// selected.
pub(crate) fn new_items(ui: &mut Ui, ctx: &mut Ctx<'_>, dir: Option<String>) {
    ui.set_min_width(MENU_WIDTH);
    let dir = dir.unwrap_or_else(|| match ctx.ui_state.files.selected.clone() {
        Some(selected) if is_folder(ctx, &selected) => selected,
        Some(selected) => parent(&selected).to_owned(),
        None => String::new(),
    });
    let open = !locked(&dir);
    let (file, folder) = ui
        .add_enabled_ui(open, |ui| {
            let file = menu_item(ui, Some(Icon::File), NEW_FILE, false).clicked();
            let folder = menu_item(ui, Some(Icon::Folder), NEW_FOLDER, false).clicked();
            (file, folder)
        })
        .inner;
    if file || folder {
        start_new(ctx, &dir, folder);
    }
}

/// The menu over the rows' background: new files and folders at the top,
/// and the project in the file manager.
pub(crate) fn root_items(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    new_items(ui, ctx, Some(String::new()));
    menu_divider(ui);
    reveal_item(ui, ctx, "");
}

/// A divider between a menu's groups.
fn menu_divider(ui: &mut Ui) {
    ui.add_space(2.0);
    divider(ui);
    ui.add_space(2.0);
}

/// The item that shows `path` in the file manager.
fn reveal_item(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    let label = reveal_label(ui.ctx().os());
    if menu_item(ui, Some(Icon::External), label, false).clicked() {
        let full = ctx.project.root.join(path);
        ctx.requests.push(ShellRequest::Reveal(full));
    }
}

/// The menu over `row`.
pub(crate) fn items(ui: &mut Ui, ctx: &mut Ctx<'_>, row: &Row) {
    ui.set_min_width(MENU_WIDTH);
    ui.set_max_width(MENU_WIDTH);
    new_items(ui, ctx, Some(folder_of(Some(row))));
    menu_divider(ui);
    reveal_item(ui, ctx, &row.path);
    if menu_item(ui, None, COPY_PATH, false).clicked() {
        let full = ctx.project.root.join(&row.path);
        ui.ctx().copy_text(full.display().to_string());
    }
    if menu_item(ui, None, COPY_RELATIVE, false).clicked() {
        ui.ctx().copy_text(row.path.clone());
    }
    if !row.is_folder() {
        menu_divider(ui);
        if menu_item(ui, Some(Icon::Sparkle), ASK, false).clicked() {
            ctx.ui_state.ask_about(FileContext::whole(&row.path), None);
        }
    }
    menu_divider(ui);
    let changeable = project_file::refusal(&row.path).is_none();
    let (rename, delete) = ui
        .add_enabled_ui(changeable, |ui| {
            let rename = menu_item(ui, None, RENAME, false).clicked();
            let delete = menu_item(ui, None, DELETE, true).clicked();
            (rename, delete)
        })
        .inner;
    if rename {
        start_rename(ctx, row);
    }
    if delete {
        ask_delete(ctx, row);
    }
}

/// While `row`'s deletion is being confirmed, ask beside `anchor`; delete
/// it once the user agrees.
pub(crate) fn confirm_delete(ctx: &mut Ctx<'_>, anchor: &Response, row: &Row) {
    if ctx.ui_state.files.deleting.as_deref() != Some(row.path.as_str()) {
        return;
    }
    let title = format!("Delete \u{201c}{}\u{201d}?", row.name);
    let body = match row.is_folder() {
        true => {
            "The folder and everything in it are deleted from disk for good, not moved to the Trash."
        }
        false => "It's deleted from disk for good, not moved to the Trash.",
    };
    let confirm = Confirm {
        title: &title,
        body,
        confirm: DELETE_BUTTON,
        destructive: true,
    };
    let mut open = true;
    if confirm_popover(anchor, &mut open, confirm) == Some(true) {
        let delete = BrowseCommand::Delete(row.path.clone());
        ctx.outbox.push(Command::Browse(delete));
    }
    if !open {
        ctx.ui_state.files.deleting = None;
    }
}

/// The field `edit` is named in, at `row`: Enter or clicking away takes
/// the name, Escape gives it up.
pub(crate) fn name_field(ui: &mut Ui, ctx: &mut Ctx<'_>, row: &Row, mut edit: Edit) {
    let (name, placeholder, selected) = match &edit.target {
        Target::New { folder: true, .. } => (NEW_FOLDER_NAME.to_owned(), "Folder name", 0),
        Target::New { folder: false, .. } => (NEW_FILE_NAME.to_owned(), "File name", 0),
        Target::Rename(_) => (
            format!("Rename {}", row.name),
            row.name.as_str(),
            stem(&row.name),
        ),
    };
    let field = field(ui, row.depth, &mut edit.draft, (&name, placeholder));
    let Some(taken) = finished(ui, &field, edit.focused, selected) else {
        edit.focused = true;
        ctx.ui_state.files.edit = Some(edit);
        return;
    };
    ctx.ui_state.files.edit = None;
    let before = match &edit.target {
        Target::New { .. } => None,
        Target::Rename(_) => Some(row.name.as_str()),
    };
    let name = match taken {
        true => accepted(ctx, &edit.draft, before),
        false => None,
    };
    let Some(name) = name else {
        return;
    };
    let command = match edit.target {
        Target::New { dir, folder } => BrowseCommand::Create {
            path: child(&dir, &name),
            folder,
        },
        Target::Rename(from) => {
            let to = child(parent(&from), &name);
            BrowseCommand::Rename { from, to }
        }
    };
    ctx.outbox.push(Command::Browse(command));
}

/// A name field in a row `depth` deep, where its label would be.
fn field(ui: &mut Ui, depth: usize, draft: &mut String, names: (&str, &str)) -> Response {
    let size = vec2(ui.available_width(), TREE_ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let left = indent(rect, depth) - 8.0;
    let room = Rect::from_min_max(
        pos2(left, rect.top() + 1.0),
        pos2(rect.right() - 2.0, rect.bottom() - 1.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(room), |ui| {
        compact_field(ui, draft, names, room.height())
    })
    .inner
}

/// Whether naming in `field` is over: `None` while it goes on (giving it
/// the keyboard at first, with its first `selected` characters selected),
/// `Some(true)` once the name is taken (Enter, or clicking away), and
/// `Some(false)` when it is given up (Escape).
fn finished(ui: &Ui, field: &Response, focused: bool, selected: usize) -> Option<bool> {
    if !focused {
        field.request_focus();
        let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
        let range = CCursorRange::two(CCursor::new(0), CCursor::new(selected));
        state.cursor.set_char_range(Some(range));
        state.store(ui.ctx(), field.id);
        return None;
    }
    if !field.lost_focus() {
        return None;
    }
    Some(!ui.input(|input| input.key_pressed(Key::Escape)))
}

/// The name `draft` makes, trimmed, when it is one to send: not `before`,
/// and a name a file can have (said in a toast when it can't).
fn accepted(ctx: &mut Ctx<'_>, draft: &str, before: Option<&str>) -> Option<String> {
    let name = draft.trim();
    if name.is_empty() || Some(name) == before {
        return None;
    }
    if let Some(why) = name_refusal(name) {
        ctx.model.alert(Alert::CantChange {
            why: why.to_owned(),
        });
        return None;
    }
    Some(name.to_owned())
}
