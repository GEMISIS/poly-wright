//! The file browser: the project's files and folders at the bottom of the
//! sidebar, under a "Files" header that folds it away.
//!
//! ```text
//! ├──────────── drag to resize ─────────────┤
//! │ ▾ FILES                          ⌕   +  │
//! │ [ Filter files                       ]  │  while filtering
//! │ ▾ ▭ src                                 │
//! │ │  ▸ ▭ components                       │
//! │ │    ▯ App.tsx                          │  follows the editor
//! │   ▯ package.json                        │
//! ```
//!
//! - **Everything shows**: hidden files, build output, `.git`. A folder is
//!   listed only when it opens, and watched only while it shows open, so
//!   `node_modules` costs nothing until the user opens it. What changes on
//!   disk shows by itself.
//! - **Pointer**: a click selects a row, opens a file in the editor and
//!   opens or closes a folder. A right click offers New File, New Folder,
//!   Show in Finder, Copy Path, Copy Relative Path, Ask the agent about
//!   this file, Rename and Delete.
//! - **Keyboard**, once clicked: Up and Down (Home, End) move, Right opens
//!   a folder or steps in, Left closes it or steps out, Enter opens, F2
//!   renames, Delete (or Backspace) deletes after a confirmation.
//! - **Filter**: typing in the filter shows the entries whose names hold
//!   it, from every folder listed so far, with the folders they are in.
//! - **Follows the editor**: the file shown is selected, its folders
//!   opened, and scrolled into view.
//!
//! It is one self-contained section of the sidebar: [`show`] draws it in
//! the room the sidebar gives it, it keeps its own state ([`FilesUi`] in
//! the window's state, [`crate::model::browse::Browse`] in the model), and
//! it reaches the worker only through [`BrowseCommand`]s. A section of the
//! sidebar defined later, by the user or an agent, sits beside it the same
//! way, with an entry like [`show`] and state of its own.

pub(crate) mod edit;
pub(crate) mod rows;

use std::collections::BTreeSet;
use std::rc::Rc;

use eframe::egui::{
    EventFilter, Id, Key, Modifiers, Popup, Rect, Role, ScrollArea, Sense, Ui, UiBuilder,
    WidgetInfo, pos2, vec2,
};
use panel_egui::Theme;
use polywright_core::Command;
use polywright_core::project_dir::{moved, parent, within};
use polywright_core::worker::BrowseCommand;

pub(crate) use edit::Edit;

use super::Ctx;
use crate::icons::Icon;
use crate::model::browse::Done;
use crate::theme::{Text, colors, space};
use crate::views::Page;
use crate::widgets::file_tree::{self, Glyph};
use crate::widgets::{
    FILE_ROW, FileRow, IconButton, SECTION_HEADER, file_row, search_field_sized, section_header,
};
use rows::{Kind, Row};

/// What the section's header says.
pub(crate) const FILES: &str = "Files";

/// What screen readers call the section, and its header: "Files" alone is
/// Project start's list of the folder's top level.
pub(crate) const PROJECT_FILES: &str = "Project files";

/// What screen readers call the rows together.
pub(crate) const TREE: &str = "File tree";

/// What the filter is called, and says while empty.
pub(crate) const FILTER: &str = "Filter files";

/// What the button that makes a new file or folder is called.
pub(crate) const NEW: &str = "New file or folder";

/// What a folder being listed says.
pub(crate) const LOADING: &str = "Loading…";

/// What a filter that matches nothing says.
pub(crate) const NO_MATCH: &str = "No matching files";

/// What the section keeps between frames.
#[derive(Debug, Default)]
pub(crate) struct FilesUi {
    /// The folders the user opened, open or not under a closed folder.
    pub(crate) open: BTreeSet<String>,
    /// The selected file or folder.
    pub(crate) selected: Option<String>,
    /// What the filter holds.
    pub(crate) filter: String,
    /// Whether the filter shows.
    pub(crate) filtering: bool,
    /// A file or folder being named, new or renamed.
    pub(crate) edit: Option<Edit>,
    /// The file or folder whose deletion is being confirmed.
    pub(crate) deleting: Option<String>,
    /// The file the editor showed when the section last followed it.
    followed: Option<String>,
    /// Whether to scroll the selection into view once it shows.
    reveal: bool,
    /// How far the rows are scrolled.
    offset: f32,
    /// Whether the filter has been given the keyboard since it showed.
    filter_focused: bool,
    /// The filtered rows, for the listings and the filter they came from.
    memo: Option<(u64, String, Rc<[Row]>)>,
}

impl FilesUi {
    /// Select `path` and scroll it into view.
    pub(crate) fn select(&mut self, path: &str) {
        self.selected = Some(path.to_owned());
        self.reveal = true;
    }

    /// Open the folders `path` is in.
    fn open_folders(&mut self, path: &str) {
        let mut dir = parent(path);
        while !dir.is_empty() {
            self.open.insert(dir.to_owned());
            dir = parent(dir);
        }
    }
}

/// Draw the section in `ui`'s room: its header, then, unless it is
/// folded, its filter and its rows; and keep the worker watching the
/// folders that show.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    follow(ctx);
    followed_changes(ctx);
    let edit = ctx.ui_state.files.edit.clone();
    let layout = rows::layout(&ctx.model.browse, &ctx.ui_state.files.open, edit.as_ref());
    watch(ctx, &layout.shown);
    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
    header(ui, ctx);
    if ctx.prefs.files.folded {
        return;
    }
    if ctx.ui_state.files.filtering {
        ui.add_space(space::S4);
        filter(ui, ctx);
        ui.add_space(space::S4);
    }
    let query = ctx.ui_state.files.filter.trim().to_owned();
    let rows: Rc<[Row]> = match query.is_empty() {
        true => layout.rows.into(),
        false => filtered(ctx, &query),
    };
    tree(ui, ctx, &rows::renaming(rows, edit.as_ref()));
}

/// The rows the filter leaves, worked out again only when the listings or
/// the filter change.
fn filtered(ctx: &mut Ctx<'_>, query: &str) -> Rc<[Row]> {
    let generation = ctx.model.browse.generation;
    let files = &mut ctx.ui_state.files;
    if let Some((at, kept, rows)) = &files.memo
        && *at == generation
        && kept == query
    {
        return Rc::clone(rows);
    }
    let rows: Rc<[Row]> = rows::filtered(&ctx.model.browse, query).into();
    files.memo = Some((generation, query.to_owned(), Rc::clone(&rows)));
    rows
}

/// Select the file the editor shows, once each time it shows another,
/// opening its folders.
fn follow(ctx: &mut Ctx<'_>) {
    let Page::File(path) = &ctx.ui_state.page else {
        return;
    };
    let files = &mut ctx.ui_state.files;
    if files.followed.as_ref() == Some(path) {
        return;
    }
    files.followed = Some(path.clone());
    files.open_folders(path);
    files.select(path);
}

/// Follow what the worker made, renamed and deleted: select what was made
/// and open a new file; carry what was open and selected to where it was
/// renamed, the file the editor shows too; let go of what was deleted.
fn followed_changes(ctx: &mut Ctx<'_>) {
    for event in ctx.model.browse.take_done() {
        let files = &mut ctx.ui_state.files;
        match event {
            Done::Created { path, folder } => {
                files.open_folders(&path);
                files.select(&path);
                if !folder {
                    ctx.ui_state.open_file(&path);
                }
            }
            Done::Renamed { from, to } => {
                let carry = |path: &str| moved(path, &from, &to);
                let open = std::mem::take(&mut files.open);
                files.open = open
                    .into_iter()
                    .map(|dir| match within(&dir, &from) {
                        true => carry(&dir),
                        false => dir,
                    })
                    .collect();
                if let Some(selected) = files.selected.clone().filter(|at| within(at, &from)) {
                    files.select(&carry(&selected));
                }
                if let Page::File(shown) = &ctx.ui_state.page
                    && within(shown, &from)
                {
                    let shown = carry(shown);
                    files.followed = Some(shown.clone());
                    ctx.ui_state.open_file(&shown);
                }
            }
            Done::Deleted(path) => {
                files.open.retain(|dir| !within(dir, &path));
                files.selected = files.selected.take().filter(|at| !within(at, &path));
            }
        }
    }
}

/// Keep the worker watching exactly the folders that show open: list the
/// ones it doesn't watch yet (but not again one that couldn't be listed),
/// forget the ones no longer shown.
fn watch(ctx: &mut Ctx<'_>, shown: &BTreeSet<String>) {
    let browse = &ctx.model.browse;
    let list = shown
        .iter()
        .filter(|dir| !browse.live.contains(*dir) && !browse.failed.contains_key(*dir))
        .map(|dir| BrowseCommand::List(dir.clone()));
    let forget = browse
        .live
        .iter()
        .filter(|dir| !shown.contains(*dir))
        .map(|dir| BrowseCommand::Forget(dir.clone()));
    let commands: Vec<BrowseCommand> = list.chain(forget).collect();
    ctx.outbox.extend(commands.into_iter().map(Command::Browse));
}

/// The header: the section's name, folding it, and while it is open the
/// filter's toggle and the button that makes a new file or folder.
fn header(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let folded = ctx.prefs.files.folded;
    ui.horizontal(|ui| {
        let actions = match folded {
            true => 0.0,
            false => 2.0 * (SECTION_HEADER + 2.0),
        };
        let width = ui.available_width() - actions;
        if section_header(ui, (FILES, PROJECT_FILES), !folded, width).clicked() {
            ctx.prefs.files.folded = !folded;
        }
        if folded {
            return;
        }
        let files = &mut ctx.ui_state.files;
        let toggle = IconButton::new(Icon::Search, FILTER)
            .selected(files.filtering)
            .show(ui);
        if toggle.clicked() {
            files.filtering = !files.filtering;
            files.filter_focused = false;
            files.filter.clear();
        }
        let new = IconButton::new(Icon::Plus, NEW).show(ui);
        Popup::menu(&new).show(|ui| edit::new_items(ui, ctx, None));
    });
}

/// The filter: Escape clears and hides it.
fn filter(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let files = &mut ctx.ui_state.files;
    let field = search_field_sized(ui, &mut files.filter, FILTER, SECTION_HEADER);
    if !files.filter_focused {
        files.filter_focused = true;
        field.request_focus();
    }
    if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
        files.filter.clear();
        files.filtering = false;
    }
}

/// The id the rows' background takes the keyboard under.
fn focus_id() -> Id {
    Id::unique("polywright-files-tree")
}

/// The rows, scrolling in what room is left, with the keyboard once
/// clicked.
fn tree(ui: &mut Ui, ctx: &mut Ctx<'_>, rows: &[Row]) {
    let focus = focus_id();
    let focused = ui.memory(|memory| memory.has_focus(focus));
    // As the Finder does: the selection in the accent while the rows have
    // the keyboard, a quiet grey otherwise.
    let mut theme = crate::theme::panel::panel_theme(ui.ctx());
    if !focused {
        theme.accent = colors(ui).text_secondary;
    }
    let rect = ui.available_rect_before_wrap();
    let background = ui.interact(rect, focus, Sense::click());
    background.widget_info(|| WidgetInfo::labeled(Role::Tree, true, TREE));
    if background.clicked() || background.secondary_clicked() {
        background.request_focus();
    }
    crate::widgets::context_menu(&background, |ui| edit::root_items(ui, ctx));
    if focused && ctx.ui_state.files.edit.is_none() {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(focus, filter));
        keys(ui, ctx, rows);
    }
    let reveal = reveal(&mut ctx.ui_state.files, rows, rect.height());
    let mut inner = ui.new_child(UiBuilder::new().max_rect(rect));
    inner.spacing_mut().item_spacing = vec2(0.0, 0.0);
    // The rows keep to their room however little the pages leave them,
    // rather than run on past the nav's foot.
    let scroll = ScrollArea::vertical()
        .id_salt("polywright-files-rows")
        .min_scrolled_height(0.0)
        .auto_shrink([false, false]);
    let scroll = match reveal {
        Some(offset) => scroll.vertical_scroll_offset(offset),
        None => scroll,
    };
    let shown = rows.len().max(1);
    let output = scroll.show_rows(&mut inner, FILE_ROW, shown, |ui, range| {
        if rows.is_empty() {
            note(ui, 0, NO_MATCH, Id::unique("polywright-files-empty"));
        }
        for at in range.filter(|at| *at < rows.len()) {
            row(ui, ctx, &theme, &rows[at]);
        }
    });
    ctx.ui_state.files.offset = output.state.clamped_offset().y;
    ui.advance_cursor_after_rect(rect);
}

/// Where to scroll so the selection shows, when asked to and it does.
fn reveal(files: &mut FilesUi, rows: &[Row], height: f32) -> Option<f32> {
    if !files.reveal {
        return None;
    }
    let selected = files.selected.as_deref()?;
    let at = rows
        .iter()
        .position(|row| row.is_entry() && row.path == selected)?;
    files.reveal = false;
    let top = at as f32 * FILE_ROW;
    // In less room than a row, its top shows.
    let least = (top + FILE_ROW - height).min(top);
    Some(files.offset.clamp(least, top))
}

/// One row: a file or folder, the field one is named in, or a quiet
/// note.
fn row(ui: &mut Ui, ctx: &mut Ctx<'_>, theme: &Theme, row: &Row) {
    let note_id = Id::unique(("polywright-files-note", &row.path));
    let (folder, open) = match &row.kind {
        Kind::Entry { folder, open } => (*folder, *open),
        Kind::Loading => return note(ui, row.depth, LOADING, note_id),
        Kind::Note(why) => return note(ui, row.depth, why, note_id),
        Kind::More(more) => {
            let text = format!("{more} more not shown");
            return note(ui, row.depth, &text, note_id);
        }
        Kind::Field(edit) => return edit::name_field(ui, ctx, row, edit.clone()),
    };
    let glyph = match folder {
        true => Glyph::Folder,
        false => Glyph::for_path(&row.name),
    };
    let spec = FileRow {
        row: file_tree::Row {
            label: &row.name,
            depth: row.depth,
            folder,
            glyph,
        },
        open,
        // The selection's accent says the rows have the keyboard; there is
        // no ring as well.
        selected: ctx.ui_state.files.selected.as_deref() == Some(row.path.as_str()),
    };
    let response = file_row(ui, theme, Id::unique(("polywright-file", &row.path)), spec);
    if response.clicked() {
        ui.memory_mut(|memory| memory.request_focus(focus_id()));
        activate(ctx, row);
    }
    if response.secondary_clicked() {
        ctx.ui_state.files.selected = Some(row.path.clone());
    }
    crate::widgets::context_menu(&response, |ui| edit::items(ui, ctx, row));
    edit::confirm_delete(ctx, &response, row);
}

/// Select `row`, and open it: a file in the editor, a folder in place (or
/// close it).
fn activate(ctx: &mut Ctx<'_>, row: &Row) {
    ctx.ui_state.files.selected = Some(row.path.clone());
    match row.is_folder() {
        true => toggle(ctx, &row.path),
        false => ctx.ui_state.open_file(&row.path),
    }
}

/// Open the folder `path`, or close it. A folder that couldn't be listed
/// is listed again the next time it opens.
fn toggle(ctx: &mut Ctx<'_>, path: &str) {
    let files = &mut ctx.ui_state.files;
    if !files.open.remove(path) {
        files.open.insert(path.to_owned());
    }
    ctx.model.browse.failed.remove(path);
}

/// A quiet line for a row that stands for no file, `depth` deep, named
/// `id` for screen readers.
fn note(ui: &mut Ui, depth: usize, text: &str, id: Id) {
    let size = vec2(ui.available_width(), FILE_ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let x = indent(rect, depth);
    let color = colors(ui).text_tertiary;
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), Text::Caption.font(), color);
    let at = pos2(x, rect.center().y - galley.size().y / 2.0);
    let shown = Rect::from_min_size(at, galley.size());
    ui.painter().galley(at, galley, color);
    let response = ui.interact(shown, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}

/// Where a label `depth` deep starts in a row at `rect`: past the indent,
/// the chevron and the icon, as [`file_tree`] lays it out.
fn indent(rect: Rect, depth: usize) -> f32 {
    rect.left() + 6.0 + depth as f32 * file_tree::INDENT + 16.0 + 2.0 + 16.0 + 6.0
}

/// The keys the rows take while they have the keyboard.
fn keys(ui: &Ui, ctx: &mut Ctx<'_>, rows: &[Row]) {
    let entries: Vec<&Row> = rows.iter().filter(|row| row.is_entry()).collect();
    let Some(last) = entries.len().checked_sub(1) else {
        return;
    };
    let cursor = ctx
        .ui_state
        .files
        .selected
        .as_deref()
        .and_then(|selected| entries.iter().position(|row| row.path == selected));
    let key = |key: Key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let to = if key(Key::ArrowDown) {
        Some(cursor.map_or(0, |at| (at + 1).min(last)))
    } else if key(Key::ArrowUp) {
        Some(cursor.map_or(0, |at| at.saturating_sub(1)))
    } else if key(Key::Home) {
        Some(0)
    } else if key(Key::End) {
        Some(last)
    } else {
        None
    };
    if let Some(to) = to {
        return ctx.ui_state.files.select(&entries[to].path);
    }
    let Some(row) = cursor.map(|at| entries[at]) else {
        return;
    };
    let open = matches!(row.kind, Kind::Entry { open: true, .. });
    let command = ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Backspace));
    if key(Key::ArrowRight) && row.is_folder() {
        match (open, entries.get(cursor.unwrap_or(0) + 1)) {
            (false, _) => toggle(ctx, &row.path),
            (true, Some(next)) if next.depth > row.depth => ctx.ui_state.files.select(&next.path),
            (true, _) => {}
        }
    } else if key(Key::ArrowLeft) {
        let up = parent(&row.path);
        match (open, up.is_empty()) {
            (true, _) => toggle(ctx, &row.path),
            (false, false) => ctx.ui_state.files.select(up),
            (false, true) => {}
        }
    } else if key(Key::Enter) {
        activate(ctx, row);
    } else if key(Key::F2) {
        edit::start_rename(ctx, row);
    } else if key(Key::Delete) || key(Key::Backspace) || command {
        edit::ask_delete(ctx, row);
    }
}

/// The folder new files go in when made from `row`: the folder itself, or
/// the file's.
fn folder_of(row: Option<&Row>) -> String {
    match row {
        Some(row) if row.is_folder() => row.path.clone(),
        Some(row) => parent(&row.path).to_owned(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
