//! The editor (contract §17.5): a project file on its own page, made for
//! asking the Project Agent about it first and changing it by hand second.
//!
//! ```text
//! ┌ header: App.tsx  src/App.tsx        [Edited] [Edit|Preview] [Save] [⋯] ┐
//! │ banner: "Add auth" changed App.tsx …  [Keep mine] [Use the new] [Compare]│
//! │ find:   [Find in App.tsx ] 2 of 7  ↑ ↓  Done                             │
//! │ ┌ gutter ┬ code ────────────────────────────────────────────────────┐   │
//! │ │   12   │ export function App() {      right click: Cut, Copy,     │   │
//! │ │   13   │   return <main />;           Paste, Select All, Chat     │   │
//! │ └────────┴──────────────────────────────with agent about this, Ask…─┘   │
//! └ ask bar: Ask the agent about App.tsx…                         [Ask]   ┘
//! ```
//!
//! The file is read, saved and watched on the worker; the page shows where
//! each of those stands. A file opens from anywhere a project path is
//! shown: a graph's node, a panel's "Open file", a web view's
//! `openFile`, a link in the conversation, a file a task changed. Views
//! that cannot reach the window's state ask for one with [`open_later`].
//! A file the user leaves without unsaved edits closes, so the worker
//! stops watching it; one with unsaved edits stays open, listed in the
//! nav ([`nav_group`]) until it is saved or its edits are discarded.

pub(crate) mod find;
pub(crate) mod highlight;
pub(crate) mod media;
pub(crate) mod menu;
pub(crate) mod notes;
pub(crate) mod syntax;

use std::collections::BTreeSet;

use eframe::egui::text::CCursorRange;
use eframe::egui::{self, Align, Context, Id, Key, KeyboardShortcut, Layout, Modifiers, Ui, Vec2};
use polywright_core::Command;
use polywright_core::conversation::FileContext;
use polywright_core::project_file;

use super::messages::{self, Prose};
use super::{Page, UiState, Unsent, graph};
use crate::icons::Icon;
use crate::model::files::{Load, OpenFile};
use crate::screens::project::Ctx;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{
    Button, CodeEditor, NavItem, Size, context_menu, menu_item, more_menu, nav_row, section_label,
    segmented, skeleton, spinner, tag,
};

/// What "Ask the agent to change this…" starts the composer with, for the
/// user to finish.
pub(crate) const CHANGE_PROMPT: &str = "Change this so that ";

/// What the header says while a file has unsaved edits.
pub(crate) const EDITED: &str = "Edited";

/// What the header says while a save is on its way.
pub(crate) const SAVING: &str = "Saving…";

/// What the header says for a moment after a save.
pub(crate) const SAVED: &str = "Saved";

/// How long "Saved" shows, in seconds.
pub(crate) const SAVED_SECS: f64 = 2.5;

/// The Markdown views' names, in the header's switch.
pub(crate) const VIEWS: [&str; 2] = ["Edit", "Preview"];

/// What the nav says beside a file with unsaved edits.
pub(crate) const UNSAVED: &str = "edited";

/// What the nav's group of open files is called.
pub(crate) const FILES: &str = "Open files";

/// What the editor keeps between frames.
#[derive(Debug, Default)]
pub(crate) struct EditorUi {
    /// The find bar, while it is open.
    pub(crate) find: Option<find::Find>,
    /// The Markdown files shown as their preview, by path.
    pub(crate) preview: BTreeSet<String>,
    /// The file the page showed last frame.
    pub(crate) shown: Option<String>,
    /// The selection in the file shown, as it was at the end of the frame.
    pub(crate) selection: Option<CCursorRange>,
    /// Where to put the cursor in a file once it is shown.
    pub(crate) go_to: Option<GoTo>,
}

/// A place in a file to put the cursor, as a panel's `open` asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GoTo {
    /// The file.
    pub(crate) path: String,
    /// The line, from 1.
    pub(crate) line: u32,
    /// The column on that line, from 1.
    pub(crate) column: u32,
}

/// The character at `line` and `column` of `text`, both from 1: the end of
/// the line for a column past it, the end of the text for a line past it.
pub(crate) fn char_at(text: &str, line: u32, column: u32) -> usize {
    let mut at = 0;
    for (index, shown) in text.split('\n').enumerate() {
        let length = shown.chars().count();
        if index + 1 == line.max(1) as usize {
            return at + length.min(column.max(1) as usize - 1);
        }
        at += length + 1;
    }
    at - 1
}

/// Show the file at `path` with the cursor at `line` and `column` (from 1),
/// as its code rather than its preview.
pub(crate) fn go_to(ui_state: &mut UiState, path: &str, line: u32, column: u32) {
    ui_state.open_file(path);
    ui_state.editor.preview.remove(path);
    ui_state.editor.go_to = Some(GoTo {
        path: path.to_owned(),
        line,
        column,
    });
}

/// The name of the file at `path`: its last part.
pub(crate) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Where views that cannot reach the window's state leave files to open.
fn requested() -> Id {
    Id::unique("polywright-open-files")
}

/// Ask the project window to open the project file at `path` once the
/// frame is drawn.
pub(crate) fn open_later(ctx: &Context, path: &str) {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<String>>(requested())
            .push(path.to_owned());
    });
}

/// The project path a link in the conversation leads to, when it leads to
/// one: a relative path, optionally `./`-led, with no scheme and nothing
/// the editor refuses.
pub(crate) fn file_link(url: &str) -> Option<&str> {
    let path = url.strip_prefix("./").unwrap_or(url);
    let plain = !path.contains(':') && !path.starts_with(['#', '/', '?']);
    (plain && project_file::refusal(path).is_none()).then_some(path)
}

/// After the frame: open the files views asked for, and close each open
/// file the page no longer shows that has nothing unsaved.
pub(crate) fn after_frame(egui: &Context, ctx: &mut Ctx<'_>) {
    let asked = egui.data_mut(|data| data.remove_temp::<Vec<String>>(requested()));
    for path in asked.unwrap_or_default() {
        ctx.ui_state.open_file(&path);
    }
    let showing = match &ctx.ui_state.page {
        Page::File(path) => Some(path.clone()),
        _ => None,
    };
    let editor = &mut ctx.ui_state.editor;
    if editor.go_to.as_ref().map(|to| &to.path) != showing.as_ref() {
        editor.go_to = None;
    }
    if ctx.ui_state.editor.shown != showing {
        ctx.ui_state.editor.find = None;
        ctx.ui_state.editor.selection = None;
        ctx.ui_state.editor.shown.clone_from(&showing);
    }
    // A picture, sound or video no longer shown lets its textures go.
    if ctx.panels.file.as_ref().map(|page| &page.path) != showing.as_ref() {
        ctx.panels.file = None;
    }
    let idle: Vec<String> = ctx
        .model
        .files
        .open
        .iter()
        .filter(|(path, file)| Some(*path) != showing.as_ref() && closes(file))
        .map(|(path, _)| path.clone())
        .collect();
    ctx.outbox.extend(idle.into_iter().map(Command::CloseFile));
}

/// Whether a file not shown closes: nothing unsaved and nothing on its way.
fn closes(file: &OpenFile) -> bool {
    !file.dirty() && file.saving.is_none() && file.newer.is_none() && file.load != Load::Loading
}

/// The id of the text field the file at `path` is edited in.
pub(crate) fn field_id(path: &str) -> Id {
    Id::unique(("polywright-editor", path))
}

/// The page's body: the state of the file at `path`, and the file.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    if let Some(why) = project_file::refusal(path) {
        notes::failed(ui, ctx, path, &why, false);
        return;
    }
    let Some(file) = ctx.model.files.get(path) else {
        ctx.outbox.push(Command::OpenFile(path.to_owned()));
        loading(ui);
        return;
    };
    match &file.load {
        Load::Loading => return loading(ui),
        Load::Failed(why) => {
            let why = why.clone();
            return notes::failed(ui, ctx, path, &why, true);
        }
        Load::Loaded => {}
    }
    keys(ui, ctx, path);
    notes::banner(ui, ctx, path);
    notes::refusal(ui, ctx, path);
    if notes::read_only(ui, ctx, path) {
        return;
    }
    if notes::compare(ui, ctx, path) {
        return;
    }
    if ctx.ui_state.editor.preview.contains(path) {
        return preview(ui, ctx, path);
    }
    find::bar(ui, ctx, path);
    editor(ui, ctx, path);
}

/// A file being read: a few shimmering lines.
fn loading(ui: &mut Ui) {
    ui.add_space(space::S8);
    for width in [0.5, 0.8, 0.65, 0.9, 0.4, 0.7] {
        skeleton(ui, Vec2::new(ui.available_width() * width, 14.0));
        ui.add_space(space::S8);
    }
}

/// The page's keys: ⌘S saves, ⌘F finds.
fn keys(ui: &Ui, ctx: &mut Ctx<'_>, path: &str) {
    let save = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
    let find = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
    if ui.input_mut(|input| input.consume_shortcut(&save)) {
        save_file(ctx, path);
    }
    if ui.input_mut(|input| input.consume_shortcut(&find)) {
        let text = ctx.model.files.get(path).map(|file| file.text.as_str());
        let selected = text
            .zip(ctx.ui_state.editor.selection)
            .and_then(|(text, range)| menu::selected_text(text, range))
            .filter(|text| !text.contains('\n'));
        find::open(&mut ctx.ui_state.editor, selected);
    }
}

/// Save the file at `path`, when it has unsaved edits.
pub(crate) fn save_file(ctx: &mut Ctx<'_>, path: &str) {
    let Some(file) = ctx.model.files.get(path) else {
        return;
    };
    if file.dirty() && file.saving.is_none() {
        ctx.outbox.push(Command::SaveFile {
            path: path.to_owned(),
            text: file.text.clone(),
            base: file.saved.clone(),
        });
    }
}

/// The file in the code editor. Its selection is kept for the menus and
/// the ask bar when the keyboard leaves it, which egui would collapse, and
/// shown in a quiet tint meanwhile.
fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    let id = field_id(path);
    let language = syntax::language(path);
    let dark = ui.visuals().dark_mode;
    let focused = ui.memory(|memory| memory.has_focus(id));
    let editor = &mut ctx.ui_state.editor;
    let mut reveal = find::take_reveal(editor);
    if let Some(to) = editor.go_to.take_if(|to| to.path == path) {
        let file = ctx.model.files.get(path).expect("the page read the file");
        let at = char_at(&file.text, to.line, to.column);
        find::select(ui, path, at, at);
        ui.memory_mut(|memory| memory.request_focus(id));
        reveal = Some(at);
    }
    let query = editor
        .find
        .as_ref()
        .map(|find| (find.query.clone(), find.current));
    let kept = editor.selection.filter(|_| !focused);
    let file = ctx
        .model
        .files
        .get_mut(path)
        .expect("the page reads the file before drawing it");
    let marks = highlight::Marks {
        found: query
            .as_ref()
            .map(|(query, _)| find::matches(&file.text, query))
            .unwrap_or_default(),
        current: query.as_ref().map(|(_, current)| *current),
        kept: kept
            .map(|range| menu::bytes(&file.text, range))
            .filter(|bytes| !bytes.is_empty()),
    };
    let salt = highlight::salt(dark, language, &marks);
    let colors = crate::theme::syntax(ui);
    let job = |text: &str| highlight::job(text, language, colors, &marks);
    let name = format!("{} contents", file_name(path));
    let mut field = |buffer: &mut dyn egui::TextBuffer| {
        CodeEditor::new(buffer, id, &name)
            .layout(&job, salt)
            .reveal(reveal)
            .show(ui)
    };
    let output = match file.read_only {
        Some(_) => field(&mut file.text.as_str()),
        None => field(&mut file.text),
    };
    let response = output.response;
    if response.has_focus() {
        ctx.ui_state.editor.selection = output.cursor;
    }
    context_menu(&response, |ui| menu::items(ui, ctx, path));
}

/// A Markdown file as it reads: the app's Markdown, its Mermaid blocks
/// drawn as graphs, whose nodes open what they link to. It reads in a
/// column no wider than [`READING_WIDTH`](crate::theme::shell::READING_WIDTH)
/// nor than the page, so a narrow window wraps it rather than cutting it.
fn preview(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    let text = ctx
        .model
        .files
        .get(path)
        .map(|file| file.text.clone())
        .unwrap_or_default();
    let mut asked = Vec::new();
    egui::ScrollArea::vertical()
        .id_salt(("polywright-preview", path))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let column = ui.available_width().min(crate::theme::shell::READING_WIDTH);
            ui.set_max_width(column);
            let mut draw = |ui: &mut Ui, index: usize, source: &str| {
                let key = Id::unique(("polywright-preview-graph", path, index));
                asked.extend(graph::show(ui, key, source));
            };
            let prose = Prose {
                heading: messages::document_heading,
                diagram: &mut draw,
            };
            messages::markdown_with(ui, &text, prose);
            ui.add_space(space::S24);
        });
    for request in asked {
        crate::screens::project::open::request(ui.ctx(), ctx, &request);
    }
}

/// The header's actions for the file at `path`, right to left: its menu,
/// Save, the Markdown switch, and where its save stands.
pub(crate) fn header_actions(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    let name = file_name(path).to_owned();
    more_menu(ui, &format!("{name} actions"), |ui| {
        menu::file_menu(ui, ctx, path);
    });
    let Some(file) = ctx.model.files.get(path) else {
        return;
    };
    let save = file.dirty()
        && Button::secondary("Save")
            .size(Size::Small)
            .name(format!("Save {name}"))
            .show(ui)
            .clicked();
    if syntax::language(path) == syntax::Language::Markdown && file.read_only.is_none() {
        let editor = &mut ctx.ui_state.editor;
        let mut view = usize::from(editor.preview.contains(path));
        if segmented(ui, &mut view, &VIEWS, "Markdown view").changed() {
            match view {
                1 => editor.preview.insert(path.to_owned()),
                _ => editor.preview.remove(path),
            };
        }
    }
    save_state(ui, file, ctx.now);
    if let Some((by, at)) = &file.updated_by {
        let opacity = crate::screens::project::panel::updated_opacity(ctx.now - at);
        if opacity > 0.0 {
            ui.scope(|ui| {
                ui.multiply_opacity(opacity);
                tag(ui, &updated_by(by), Tone::Secondary);
            });
            ui.ctx()
                .request_repaint_after_secs(crate::widgets::indicator::FRAME_SECS);
        }
    }
    if save {
        save_file(ctx, path);
    }
}

/// What the header says after a task changed the file: `Updated by “Add
/// auth”`.
pub(crate) fn updated_by(task: &str) -> String {
    format!("Updated by “{task}”")
}

/// Where the file's save stands: a spinner while saving, a check for a
/// moment after, a dot while there are unsaved edits.
fn save_state(ui: &mut Ui, file: &OpenFile, now: f64) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        if file.saving.is_some() {
            ui.label(Text::Caption.color(SAVING, p.text_tertiary));
            spinner(ui, 12.0);
        } else if file.dirty() {
            ui.label(Text::Caption.color(EDITED, p.text_secondary));
            crate::widgets::status_dot(ui, Tone::Neutral, false);
        } else if file.saved_at.is_some_and(|at| now - at < SAVED_SECS) {
            ui.label(Text::Caption.color(SAVED, p.success));
            crate::icons::show(ui, Icon::Check, 12.0, p.success);
            ui.ctx()
                .request_repaint_after_secs(crate::widgets::indicator::FRAME_SECS);
        }
    });
}

/// What the file at `path`'s selection is about, or the whole file when
/// nothing is selected.
pub(crate) fn context(ctx: &Ctx<'_>, path: &str) -> FileContext {
    let text = ctx.model.files.get(path).map(|file| file.text.as_str());
    text.zip(ctx.ui_state.editor.selection)
        .and_then(|(text, range)| menu::selection(path, text, range))
        .unwrap_or_else(|| whole(ctx, path))
}

/// The whole of the file at `path`, as a message is about it. A picture,
/// sound or video comes with its type and the item part it is, so an ask
/// about it reaches its maker or the media editor, as the ask is.
pub(crate) fn whole(ctx: &Ctx<'_>, path: &str) -> FileContext {
    match ctx
        .model
        .files
        .get(path)
        .filter(|file| file.media().is_some())
    {
        Some(file) => {
            let part = file.owner.as_ref().map(|owner| owner.part.clone());
            FileContext::media(path, media::mime(path), part)
        }
        None => FileContext::whole(path),
    }
}

/// Send `text` to the Project Agent about `file`, opening the drawer on
/// the conversation.
pub(crate) fn send(ctx: &mut Ctx<'_>, text: String, file: FileContext) {
    ctx.ui_state.editor.selection = None;
    ctx.ui_state.drawer_open = true;
    ctx.ui_state.drawer_tab = super::DrawerTab::Chat;
    match &ctx.model.conversation.id {
        Some(conversation) => ctx.outbox.push(Command::AskAboutFile {
            conversation: conversation.clone(),
            text,
            file,
            attachments: Vec::new(),
        }),
        None => ctx.ui_state.unsent.push(Unsent {
            text,
            panel: None,
            file: Some(file),
            attachments: Vec::new(),
        }),
    }
}

/// The files the nav's open-files group lists: those with unsaved edits,
/// and the one shown.
pub(crate) fn nav_listed(ctx: &Ctx<'_>) -> Vec<String> {
    let mut listed: Vec<String> = ctx.model.files.unsaved();
    if let Page::File(path) = &ctx.ui_state.page
        && !listed.contains(path)
    {
        listed.push(path.clone());
    }
    listed
}

/// The nav's group of open files, the `listed` ones ([`nav_listed`]),
/// under their label, each with its own menu.
pub(crate) fn nav_group(ui: &mut Ui, ctx: &mut Ctx<'_>, listed: Vec<String>) {
    ui.add_space(space::S12);
    section_label(ui, FILES);
    ui.add_space(space::S8);
    for path in listed {
        let page = Page::File(path.clone());
        let dirty = ctx.model.files.get(&path).is_some_and(OpenFile::dirty);
        let item = NavItem {
            label: file_name(&path),
            selected: ctx.ui_state.page == page,
            icon: Some(Icon::File),
            badge: dirty.then_some(UNSAVED),
            ..NavItem::default()
        };
        let row = nav_row(ui, item).on_hover_text(path.as_str());
        if item.selected {
            ctx.ui_state.nav_reveal.reveal(&row);
        }
        if row.clicked() {
            ctx.ui_state.page = page;
        }
        context_menu(&row, |ui| {
            ui.set_max_width(crate::screens::project::nav::MENU_WIDTH);
            if menu_item(ui, None, "Save", false).clicked() {
                save_file(ctx, &path);
            }
            if menu_item(ui, None, menu::DISCARD, true).clicked() {
                menu::discard(ctx, &path);
            }
        });
    }
}

/// The chip over the composer naming the part of a file the next message
/// is about, with a way to take it off.
pub(crate) fn attached(ui: &mut Ui, ui_state: &mut UiState) {
    let Some(file) = &ui_state.attached else {
        return;
    };
    let label = file.label();
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        crate::icons::show(ui, Icon::File, 14.0, p.text_tertiary);
        ui.label(Text::Caption.color(format!("About {label}"), p.text_secondary));
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let remove = crate::widgets::IconButton::new(Icon::Close, "Don't attach the file")
                .size(Size::Small)
                .show(ui);
            if remove.clicked() {
                ui_state.attached = None;
            }
        });
    });
    ui.add_space(space::S4);
}

#[cfg(test)]
mod tests;
