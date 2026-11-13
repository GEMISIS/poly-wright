//! `view.text_doc`: prose or code.
//!
//! The text is a field of the bound item (the `field` prop, else the first
//! of the usual names), a single field, or a plain value. With a
//! `language` prop it is code, in mono on an inset well, as is a project
//! file whose extension isn't prose's (`scripts/player.gd`, not
//! `README.md`: live run 7's scripts read in a proportional font);
//! otherwise it is Markdown. With `ctl.text_edit` attached, and an item whose edit policy
//! permits it, it can be edited in a text area; the edit is committed
//! when the area loses focus and reported, never written here.

use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Margin, Rect, Stroke, TextFormat, Ui, vec2};
use panel_spec::slice::{ModelSlice, MutationKind, SliceItem, SlicePart};
use serde_json::{Value, json};

use crate::controls::{self, settled};
use crate::fields::lookup;
use crate::mdparse::{self, Block, Span};
use crate::states;
use crate::theme::Theme;
use crate::view::{
    ComponentState, FieldEdit, FileEdit, Props, ViewComponent, ViewCx, ViewResponse,
};

/// The fields a document is looked for in, when the `field` prop names none.
pub const DOC_FIELDS: [&str; 5] = ["text", "body", "content", "description", "notes"];
/// What the tabs of an editable document say.
pub const MODES: [&str; 2] = ["Edit", "Preview"];
/// How many lines a document filling its pane shows at least.
pub const READ_LINES: f32 = 8.0;

/// `view.text_doc`.
pub struct TextDoc;

/// The text to show, and where it lives, if it can be edited.
struct Source {
    /// The text.
    text: String,
    /// The item and JSON Pointer to edit, when it is a field of an item.
    target: Option<(String, String)>,
    /// Whether the item's edit policy permits editing it.
    permitted: bool,
    /// Identifies what the text is now, so a draft is dropped when it moves.
    base: Value,
    /// For a project file read as an item, the SHA-256 of the file as it
    /// is now: an edit saves its whole text, from that version.
    file: Option<String>,
}

/// The project path of the file `slice` is, when it is a project file
/// read as an item (`file/<path>`).
pub fn file_path(slice: &ModelSlice) -> Option<&str> {
    let (ModelSlice::Item { item } | ModelSlice::Asset { item, .. }) = slice else {
        return None;
    };
    item.key
        .strip_prefix("file/")
        .filter(|_| item.kind == "file")
}

/// The SHA-256 of the file `item` is, when it is a project file read as
/// an item (`file/<path>`, its part that file).
fn file_sha(item: &SliceItem) -> Option<String> {
    let is_file = |part: &&SlicePart| {
        let path = part.path.as_deref().unwrap_or_default();
        item.kind == "file" && item.key == format!("file/{path}")
    };
    item.parts
        .iter()
        .find(is_file)
        .and_then(|part| part.sha256.clone())
}

/// The extensions of files that are prose, shown as Markdown.
pub const PROSE: [&str; 7] = ["md", "markdown", "mdx", "txt", "text", "rst", "adoc"];

/// Whether `slice` is a project file of code (or data): one read as an
/// item (`file/<path>`) whose name has an extension, not prose's
/// ([`PROSE`]).
fn is_code_file(slice: &ModelSlice) -> bool {
    let Some(path) = file_path(slice) else {
        return false;
    };
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name
        .rsplit_once('.')
        .map(|(stem, ext)| (stem, ext.to_ascii_lowercase()));
    ext.is_some_and(|(stem, ext)| !stem.is_empty() && !PROSE.contains(&ext.as_str()))
}

/// Where `slice` keeps its text, or `None` if it has none.
fn source(slice: &ModelSlice, props: &Props<'_>) -> Option<Source> {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => {
            let field = props
                .str("field")
                .map(str::to_owned)
                .or_else(|| {
                    DOC_FIELDS
                        .iter()
                        .find(|name| item.fields.get(**name).is_some_and(Value::is_string))
                        .map(|name| (*name).to_owned())
                })
                .or_else(|| {
                    item.fields
                        .iter()
                        .find(|(_, value)| value.is_string())
                        .map(|(name, _)| name.clone())
                })?;
            let pointer = format!("/{field}");
            let text = lookup(&item.fields, &pointer)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            Some(Source {
                base: json!({"key": item.key, "version": item.version, "field": field}),
                target: Some((item.key.clone(), pointer)),
                permitted: item.policy.permits(MutationKind::SetField),
                file: file_sha(item),
                text,
            })
        }
        ModelSlice::Field { item, path, value } => Some(Source {
            text: value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned),
            target: Some((item.clone(), path.clone())),
            permitted: true,
            base: json!({"key": item, "path": path, "value": value}),
            file: None,
        }),
        ModelSlice::Value { value } => Some(Source {
            text: value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned),
            target: None,
            permitted: false,
            base: value.clone(),
            file: None,
        }),
        _ => None,
    }
}

/// The text `slice` holds (for a view that shows it another way).
pub fn text_of(slice: &ModelSlice, props: &Props<'_>) -> Option<String> {
    source(slice, props).map(|source| source.text)
}

impl ViewComponent for TextDoc {
    fn id(&self) -> &'static str {
        "view.text_doc"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let Some(source) = source(slice, props) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let top = ui.cursor().top();
        // A project file says which it is: in a grid of files, nothing
        // else does (live run 10's Code & Data tab).
        if let Some(path) = file_path(slice) {
            ui.label(
                egui::RichText::new(path)
                    .size(cx.theme.caption_size)
                    .color(cx.theme.text_secondary),
            );
        }
        let editable = cx.needs.edits && source.permitted && source.target.is_some();
        if state.get("base") != Some(&source.base) {
            *state = json!({"base": source.base, "mode": 0});
        }
        let mode = state.get("mode").and_then(Value::as_u64).unwrap_or(0);
        if editable {
            let mut at = mode as usize;
            let labels: Vec<String> = MODES.iter().map(|m| (*m).to_owned()).collect();
            if controls::tabs(ui, cx.id.with("mode"), &labels, &mut at).changed() {
                state["mode"] = json!(at);
            }
            ui.add_space(cx.theme.gap);
        }
        let code = props.str("language").is_some() || is_code_file(slice);
        if let (true, 0, Some(target)) = (editable, mode, source.target.clone()) {
            // The editor grows: in its pane it needs what stands over it
            // and its rows at least, for the pane to be sized by it: in an
            // equal share of a stack it showed four lines of code (live
            // run 13's Godot Build & Code).
            let rows = ui.text_style_height(&egui::TextStyle::Monospace) * controls::TEXT_ROWS;
            crate::view::keep_least_height(ui, cx, ui.cursor().top() - top + rows);
            return edit(ui, cx, &source, target, code, state);
        }
        let read = |ui: &mut Ui| match code {
            true => code_block(ui, cx.theme, &source.text),
            false => markdown(ui, cx.theme, &source.text),
        };
        // Filling its pane, a document grows: it needs a few lines and
        // scrolls its own past the pane's height.
        let room = ui.available_height();
        if cx.fill && room.is_finite() {
            let lines = ui.text_style_height(&egui::TextStyle::Body) * READ_LINES;
            crate::view::keep_least_height(ui, cx, ui.cursor().top() - top + lines);
            egui::ScrollArea::vertical()
                .id_salt(cx.id.with("read"))
                .max_height(room.max(lines))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    read(ui);
                });
        } else {
            read(ui);
        }
        ViewResponse::default()
    }
}

/// The text area editing `source`, its draft kept in `state`: what was
/// typed, from which version of a file, and what was last saved. An edit
/// is reported once, when the area loses focus. A draft is dropped once
/// the text is what it says (it was saved), and, for a file, once the
/// file moved under a draft no longer being typed into: that draft was
/// saved and refused, and what was refused is kept by the host to settle.
/// `code` is edited in mono.
fn edit(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    source: &Source,
    (item, path): (String, String),
    code: bool,
    state: &mut ComponentState,
) -> ViewResponse {
    let mut out = ViewResponse::default();
    let id = cx.id.with("edit");
    let typing = ui.memory(|memory| memory.has_focus(id));
    let draft = state.get("draft").and_then(Value::as_str);
    let from = state.get("from").and_then(Value::as_str);
    let saved = draft == Some(source.text.as_str());
    let moved = !typing && source.file.is_some() && from != source.file.as_deref();
    if (saved || (draft.is_some() && moved))
        && let Some(kept) = state.as_object_mut()
    {
        for key in ["draft", "from", "sent"] {
            kept.remove(key);
        }
    }
    let mut text = state
        .get("draft")
        .and_then(Value::as_str)
        .unwrap_or(&source.text)
        .to_owned();
    // Code is edited in the mono it is shown in.
    if code {
        ui.style_mut().override_font_id = Some(cx.theme.mono());
    }
    // In a slot of its own, the editor is the slot's height.
    let response = match cx.fill {
        true => controls::text_area_filling(ui, id, &mut text),
        false => controls::text_field(ui, id, "", "", true, &mut text),
    };
    if response.changed() {
        if state.get("draft").is_none() {
            state["from"] = json!(source.file);
        }
        state["draft"] = json!(text);
    }
    let sent = state.get("sent").and_then(Value::as_str) == Some(text.as_str());
    if !settled(&response) || text == source.text || sent {
        return out;
    }
    state["sent"] = json!(text);
    match state.get("from").and_then(Value::as_str) {
        Some(from) => out.file_edits.push(FileEdit {
            item,
            text,
            base_sha256: from.to_owned(),
        }),
        _ => out.edits.push(FieldEdit {
            item,
            path,
            value: Value::String(text),
        }),
    }
    out
}

/// Source in mono, on the inset background, wrapped to the room.
pub fn code_block(ui: &mut Ui, theme: &Theme, code: &str) {
    egui::Frame::NONE
        .fill(theme.inset)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = egui::RichText::new(code)
                .font(theme.mono())
                .color(theme.text);
            ui.add(egui::Label::new(text).wrap());
        });
}

/// Rendered Markdown.
pub fn markdown(ui: &mut Ui, theme: &Theme, source: &str) {
    let blocks = parsed(ui.ctx(), source);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        for (index, block) in blocks.iter().enumerate() {
            // A heading after other blocks opens a section: room above it.
            if index > 0 && matches!(block, Block::Heading(..)) {
                ui.add_space(theme.gap);
            }
            ui.push_id(index, |ui| self::block(ui, theme, block));
        }
    });
}

/// Parses Markdown for [`parsed`]'s cache.
#[derive(Default)]
struct Parser;

impl egui::cache::ComputerMut<&str, Arc<Vec<Block>>> for Parser {
    fn compute(&mut self, source: &str) -> Arc<Vec<Block>> {
        Arc::new(mdparse::parse(source))
    }
}

/// `source`'s blocks, parsed once while it is shown unchanged rather than
/// every frame (egui keeps them while some frame asks for them).
pub fn parsed(ctx: &egui::Context, source: &str) -> Arc<Vec<Block>> {
    ctx.memory_mut(|memory| {
        memory
            .caches
            .cache::<egui::cache::FrameCache<Arc<Vec<Block>>, Parser>>()
            .get(source)
            .clone()
    })
}

/// One block.
fn block(ui: &mut Ui, theme: &Theme, block: &Block) {
    let body = theme.font(theme.body_size);
    match block {
        Block::Paragraph(spans) => runs(ui, theme, spans, &body),
        Block::Heading(level, spans) => {
            let size = match level {
                1 => theme.title_size,
                2 => theme.heading_size,
                _ => theme.body_size + 1.0,
            };
            runs(ui, theme, spans, &theme.font(size));
        }
        Block::Bullet(spans) => item(ui, theme, "-", spans),
        Block::Numbered(number, spans) => item(ui, theme, number, spans),
        Block::Code(code) | Block::Diagram(code) => code_block(ui, theme, code),
        Block::Quote(spans) => {
            let shown = egui::Frame::NONE
                .inner_margin(Margin {
                    left: 12,
                    ..Margin::ZERO
                })
                .show(ui, |ui| runs(ui, theme, spans, &body));
            let rect = shown.response.rect;
            let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
            ui.painter().rect_filled(bar, 2.0, theme.border);
        }
        Block::Table { header, rows } => table(ui, theme, header, rows),
        Block::Rule => {
            ui.separator();
        }
    }
}

/// A table as equal columns, the cells' text wrapping within.
fn table(ui: &mut Ui, theme: &Theme, header: &[String], rows: &[Vec<String>]) {
    let count = header.len().max(1);
    let width = ((ui.available_width() - 12.0 * count as f32) / count as f32).max(40.0);
    egui::Grid::new(ui.scope_id().with("table"))
        .spacing(vec2(12.0, 4.0))
        .striped(true)
        .show(ui, |ui| {
            for text in header {
                cell(
                    ui,
                    width,
                    egui::RichText::new(text).strong().color(theme.text),
                );
            }
            ui.end_row();
            for row in rows {
                for text in row {
                    cell(ui, width, egui::RichText::new(text).color(theme.text));
                }
                ui.end_row();
            }
        });
}

/// One table cell: its text wrapped to `width`, asking the grid for the
/// height the wrapped text takes. A grid centres each cell on its row by
/// the size the cell asks for, so a cell asking for no height (as
/// `add_sized([width, 0.0])` did) started half way down a tall row and ran
/// out of it, over the row below and cut off at the table's end.
fn cell(ui: &mut Ui, width: f32, text: egui::RichText) {
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        width,
        egui::TextStyle::Body,
    );
    let layout = egui::Layout::top_down(egui::Align::Min);
    ui.allocate_ui_with_layout(vec2(width, galley.size().y), layout, |ui| {
        ui.set_width(width);
        ui.add(egui::Label::new(galley));
    });
}

/// A list item: its marker in a hanging column, its text beside.
fn item(ui: &mut Ui, theme: &Theme, marker: &str, spans: &[Span]) {
    ui.horizontal_top(|ui| {
        ui.label(egui::RichText::new(marker).color(theme.text_tertiary));
        ui.vertical(|ui| runs(ui, theme, spans, &theme.font(theme.body_size)));
    });
}

/// One wrapped block of runs: code in mono on a soft tint, bold brighter,
/// italics slanted, links accented, images as their alt text.
fn runs(ui: &mut Ui, theme: &Theme, spans: &[Span], font: &egui::FontId) {
    let mut job = LayoutJob::default();
    for span in spans {
        let mut format = TextFormat::simple(font.clone(), theme.text);
        let text = match span {
            Span::Code(code) => {
                format.font_id = egui::FontId::monospace(font.size - 1.0);
                format.background = theme.hairline;
                code.clone()
            }
            Span::Strong(text) => {
                format.color = theme.text.gamma_multiply(1.1);
                text.clone()
            }
            Span::Emphasis(text) => {
                format.italics = true;
                text.clone()
            }
            Span::Link { text, .. } => {
                format.color = theme.accent;
                text.clone()
            }
            Span::Image { alt, .. } => format!("[{alt}]"),
            Span::Text(text) => text.clone(),
        };
        job.append(&text, 0.0, format);
    }
    ui.add(egui::Label::new(job).wrap());
}

#[cfg(test)]
mod tests;
