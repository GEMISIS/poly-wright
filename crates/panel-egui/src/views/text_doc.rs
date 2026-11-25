//! `view.text_doc`: prose, a screenplay or code.
//!
//! The text is a field of the bound item (the one its `ctl.text_edit`
//! names, else the `field` prop, else the first of the usual names), a
//! single field, or a plain value. With a `language` prop it is code, in
//! mono on an inset well, as is a project file whose extension isn't
//! prose's (`scripts/player.gd`, not `README.md`: live run 7's scripts
//! read in a proportional font); otherwise it reads as its `format` prop
//! says ([`Format`]): Markdown, plain text, or a screenplay laid out as a
//! script page. With `ctl.text_edit` attached, and an item whose edit
//! policy permits it, it can be written in a text area; the edit is
//! committed when the area loses focus and reported, never written here.
//!
//! It says what it is and what it wants: its field's name stands over it
//! (from the data, never a prop: the catalog refuses a component a title
//! of its own), and while its text is empty the box says what to write
//! and the page says nothing is written yet (issue #407: an empty
//! screenplay was a blank panel that changed colour between its tabs).

use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Margin, Rect, Stroke, Ui, vec2};
use panel_spec::arrange::NO_LANGUAGE;
use panel_spec::catalog::SECTION;
use panel_spec::slice::{ModelSlice, MutationKind, SliceItem, SlicePart};
use serde_json::{Value, json};

use crate::controls::{self, Rows, settled};
use crate::fields::{humanize, lookup};
use crate::mdparse::{self, Block, Span};
use crate::states;
use crate::theme::Theme;
use crate::view::{
    ComponentState, FieldEdit, FileEdit, Props, ViewComponent, ViewCx, ViewResponse,
};

/// The fields a document is looked for in, when the `field` prop names none.
pub const DOC_FIELDS: [&str; 5] = ["text", "body", "content", "description", "notes"];
/// What the tabs of an editable document say: where it is written, and
/// where it is read as it will look.
pub const MODES: [&str; 2] = ["Write", "Read"];
/// What an empty text's box says, when nothing says what to put in it.
pub const WRITE_HERE: &str = "Write here";
/// What an empty text says where it is read.
pub const NOTHING_WRITTEN: &str = "Nothing written yet";
/// How many lines a document filling its pane shows at least.
pub const READ_LINES: f32 = 8.0;
/// Where the view's state keeps that its text was typed into here, for
/// as long as it shows that text.
const WRITING: &str = "writing";

/// The tab (of [`MODES`]) a document opens on when nobody chose one: where
/// it is read when it has `text`, where it is written when it has none or
/// is being written (`writing`: typed into here, or code, or a document
/// that is no piece of an item's area, which open as they always did).
pub fn open_mode(text: &str, writing: bool) -> u64 {
    u64::from(!writing && !text.trim().is_empty())
}

/// `view.text_doc`.
pub struct TextDoc;

/// The text to show, and where it lives, if it can be edited.
pub(crate) struct Source {
    /// The text.
    pub(crate) text: String,
    /// The item and JSON Pointer to edit, when it is a field of an item.
    pub(crate) target: Option<(String, String)>,
    /// The field it is, by name, when it is one.
    field: Option<String>,
    /// The kind of the item it is a field of, when the slice says.
    kind: Option<String>,
    /// Whether the item's edit policy permits editing it.
    pub(crate) permitted: bool,
    /// Identifies where the text lives, so a draft is dropped when the
    /// view moves to another item or field.
    pub(crate) base: Value,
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

/// The extension of the project file of code (or data) `slice` is: one
/// read as an item (`file/<path>`) whose name has an extension, not
/// prose's ([`PROSE`]). `None` for anything else.
fn code_extension(slice: &ModelSlice) -> Option<String> {
    let path = file_path(slice)?;
    let name = path.rsplit('/').next().unwrap_or(path);
    let (stem, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    (!stem.is_empty() && !PROSE.contains(&ext.as_str())).then_some(ext)
}

/// The language `slice`'s text is code in, which it is colored by
/// ([`crate::highlight`]): what its `language` prop says, else the
/// extension of a file of code. `None` for text that is no code.
fn language_of(slice: &ModelSlice, props: &Props<'_>) -> Option<String> {
    let said = props.str("language").map(str::to_owned);
    said.or_else(|| code_extension(slice))
}

/// How a document reads: as code, or in the format its `format` prop
/// names ([`formats`]).
#[derive(Debug, Clone, Copy)]
pub enum Format {
    /// Code, as written, in mono on a well.
    Code,
    /// Text laid out by one of the formats a document can be read in:
    /// Markdown (the default), plain text, a screenplay, or one a host
    /// added.
    Text(TextFormat),
}

impl Format {
    /// How `slice` reads with `props`: code with a `language` or for a
    /// file of code, else as `format` says.
    fn of(slice: &ModelSlice, props: &Props<'_>) -> Self {
        if language_of(slice, props).is_some() {
            return Self::Code;
        }
        Self::Text(formats::of(props.str("format")))
    }

    /// Whether it is code.
    fn is_code(self) -> bool {
        matches!(self, Self::Code)
    }

    /// Whether it is written in mono: code, and a format whose lines are
    /// told apart by where they stand (a screenplay).
    fn mono(self) -> bool {
        match self {
            Self::Code => true,
            Self::Text(format) => format.mono,
        }
    }
}

/// Where `slice` keeps its text, or `None` if it has none; of an item,
/// in `field` when it names one.
pub(crate) fn source(slice: &ModelSlice, field: Option<&str>) -> Option<Source> {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => {
            let field = field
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
                base: json!({"key": item.key, "field": field}),
                target: Some((item.key.clone(), pointer)),
                permitted: item.policy.permits(MutationKind::SetField),
                file: file_sha(item),
                kind: Some(item.kind.clone()),
                field: Some(field),
                text,
            })
        }
        ModelSlice::Field { item, path, value } => Some(Source {
            text: value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned),
            target: Some((item.clone(), path.clone())),
            field: path.rsplit('/').next().map(str::to_owned),
            kind: None,
            permitted: true,
            base: json!({"key": item, "path": path}),
            file: None,
        }),
        ModelSlice::Value { value } => Some(Source {
            text: value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned),
            target: None,
            field: None,
            kind: None,
            permitted: false,
            base: Value::Null,
            file: None,
        }),
        _ => None,
    }
}

/// Start `state` again when the view moved to the text at `base` (another
/// item or field): its draft is that text's alone. The tab chosen is the
/// view's, and is kept.
pub(crate) fn rebase(state: &mut ComponentState, base: &Value) {
    let chosen = state.get("mode").and_then(Value::as_u64);
    if state.get("base") != Some(base) {
        *state = json!({"base": base});
        if let Some(chosen) = chosen {
            state["mode"] = json!(chosen);
        }
    }
}

/// What a text's kind says of it.
#[derive(Default)]
struct Said {
    /// What it is called: its field's `title`, else the field's name in
    /// words (the rule a form labels its fields by). `None` for a text
    /// that is no field.
    label: Option<String>,
    /// What to put in it: its piece's hint
    /// ([`panel_spec::piece::PIECES_MARK`]).
    hint: Option<String>,
}

/// What `source`'s kind says of its text, as `host` knows the kind.
fn said(host: &dyn crate::view::ViewHost, source: &Source) -> Said {
    let Some(field) = source.field.as_deref().filter(|field| !field.is_empty()) else {
        return Said::default();
    };
    let schema = source
        .kind
        .as_deref()
        .and_then(|kind| host.kind_schema(kind));
    let title = schema
        .as_ref()
        .and_then(|schema| schema.pointer(&format!("/properties/{field}/title")))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let hint = panel_spec::piece::notes(schema.as_ref())
        .remove(field)
        .and_then(|note| note.hint);
    Said {
        label: Some(title.unwrap_or_else(|| humanize(field))),
        hint,
    }
}

/// An empty text, where it is read: a quiet line, and what to put in it
/// when something says.
fn nothing_written(ui: &mut Ui, theme: &Theme, hint: Option<&str>) {
    states::empty(ui, theme, NOTHING_WRITTEN);
    if let Some(hint) = hint {
        ui.vertical_centered(|ui| {
            let text = egui::RichText::new(hint)
                .size(theme.caption_size)
                .color(theme.text_tertiary);
            ui.add(egui::Label::new(text).wrap());
        });
    }
}

/// A caption over the text: the file it is, or the field.
fn caption(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(theme.caption_size)
            .color(theme.text_secondary),
    );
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
        // The field its pack edits is the one it shows.
        let field = cx.needs.text_field.as_deref().or(props.str("field"));
        let Some(source) = source(slice, field) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let top = ui.cursor().top();
        let said = said(cx.host, &source);
        // A project file says which it is: in a grid of files, nothing
        // else does (live run 10's Code & Data tab).
        let path = file_path(slice);
        if let Some(path) = path {
            caption(ui, cx.theme, path);
        }
        // Any other text says which field it is, beside its tabs when it
        // has them: an editor gives no line of its room to its name.
        let label = said.label.as_deref().filter(|_| path.is_none());
        let hint = props.str("hint").or(said.hint.as_deref());
        let editable = cx.needs.edits && source.permitted && source.target.is_some();
        // The tab chosen is the view's, kept through a save and from one
        // item to the next; a draft is its item's and field's.
        rebase(state, &source.base);
        let chosen = state.get("mode").and_then(Value::as_u64);
        // With no tab chosen, a piece of an item's area that has something
        // is read and an empty one written; one being written here stays
        // so once saved. Code, and a document a panel places by itself,
        // open where they are written.
        let format = Format::of(slice, props);
        let language = language_of(slice, props);
        let piece = props.str(SECTION).is_some() && !format.is_code();
        let writing = state.get(WRITING).is_some() || !piece;
        let mode = chosen.unwrap_or(open_mode(&source.text, writing));
        if editable || label.is_some() {
            ui.horizontal(|ui| {
                if let Some(label) = label {
                    caption(ui, cx.theme, label);
                }
                if editable {
                    let mut at = mode as usize;
                    let labels: Vec<String> = MODES.iter().map(|m| (*m).to_owned()).collect();
                    if controls::tabs(ui, cx.id.with("mode"), &labels, &mut at).changed() {
                        state["mode"] = json!(at);
                    }
                }
            });
        }
        if editable {
            ui.add_space(cx.theme.gap);
        }
        if let (true, 0, Some(target)) = (editable, mode, source.target.clone()) {
            // The editor grows: in its pane it needs what stands over it
            // and its rows at least, for the pane to be sized by it: in an
            // equal share of a stack it showed four lines of code (live
            // run 13's Godot Build & Code).
            let rows = ui.text_style_height(&egui::TextStyle::Monospace) * controls::TEXT_ROWS;
            crate::view::keep_least_height(ui, cx, ui.cursor().top() - top + rows);
            let look = Look {
                mono: format.mono(),
                placeholder: hint.unwrap_or(WRITE_HERE),
                rows: Rows::of(props.value("rows")),
                language: language.as_deref(),
                fill: cx.fill,
            };
            return edit(ui, cx, &source, target, look, state);
        }
        if source.text.trim().is_empty() {
            nothing_written(ui, cx.theme, hint);
            return ViewResponse::default();
        }
        let read = |ui: &mut Ui| match format {
            Format::Code => {
                let language = language.as_deref().unwrap_or(NO_LANGUAGE);
                code_in(ui, cx.theme, &source.text, language);
            }
            Format::Text(format) => (format.draw)(ui, cx, &source.text),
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
/// typed, from which version of a file, what was last sent to be saved
/// and the text last seen. An edit is reported once, when the area loses
/// focus. A draft is dropped once the text is what it says (it was
/// saved); once a field's text became something this view neither holds
/// nor sent (someone else changed it: what the item says is what is
/// shown), while a save of its own landing under a newer draft leaves
/// the draft be; and, for a file, once the file moved under a draft no
/// longer being typed into: that draft was saved and refused, and what
/// was refused is kept by the host to settle. How it looks is `look`'s.
pub(crate) fn edit(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    source: &Source,
    (item, path): (String, String),
    look: Look<'_>,
    state: &mut ComponentState,
) -> ViewResponse {
    let Look {
        mono,
        placeholder,
        rows,
        language,
        fill,
    } = look;
    let mut out = ViewResponse::default();
    let id = cx.id.with("edit");
    let typing = ui.memory(|memory| memory.has_focus(id));
    let now = Some(source.text.as_str());
    let held = |name: &str| state.get(name).and_then(Value::as_str);
    let (draft, from) = (held("draft"), held("from"));
    let saved = draft == now;
    let moved = !typing && source.file.is_some() && from != source.file.as_deref();
    let changed = held("seen").is_some_and(|seen| Some(seen) != now);
    let outside = source.file.is_none() && changed && held("sent") != now;
    if (saved || outside || (draft.is_some() && moved))
        && let Some(kept) = state.as_object_mut()
    {
        for key in ["draft", "from", "sent"] {
            kept.remove(key);
        }
    }
    state["seen"] = json!(source.text);
    let mut text = state
        .get("draft")
        .and_then(Value::as_str)
        .unwrap_or(&source.text)
        .to_owned();
    // Code is edited in the mono it is shown in.
    if mono {
        ui.style_mut().override_font_id = Some(cx.theme.mono());
    }
    // In a slot of its own, the editor is the slot's height. Code is
    // colored as it is typed, as it is where it is read.
    let response = match (language, fill) {
        (Some(language), fill) => {
            let theme = cx.theme;
            let mut painter = |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| {
                let laid = crate::highlight::layout(ui.ctx(), text.as_str(), language, theme);
                let mut job = (*laid).clone();
                job.wrap.max_width = width;
                ui.fonts_mut(|fonts| fonts.layout_job(job))
            };
            controls::code_area(ui, id, placeholder, (rows, fill), &mut text, &mut painter)
        }
        (None, true) => controls::text_area_filling(ui, id, placeholder, &mut text),
        (None, false) => controls::text_area(ui, id, ("", placeholder), rows, &mut text),
    };
    if response.changed() {
        if state.get("draft").is_none() {
            state["from"] = json!(source.file);
        }
        state["draft"] = json!(text);
        // Written here: it stays where it is written once it is saved.
        state[WRITING] = json!(true);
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

/// How the box a document is written in looks.
pub(crate) struct Look<'a> {
    /// Whether it is written in mono.
    pub(crate) mono: bool,
    /// What it says while it is empty.
    pub(crate) placeholder: &'a str,
    /// How tall it is, where it does not fill its pane.
    pub(crate) rows: Rows,
    /// The language it is colored by as it is typed, when it is code.
    pub(crate) language: Option<&'a str>,
    /// Whether it takes the height left in its pane.
    pub(crate) fill: bool,
}

/// Source in mono, on the inset background, wrapped to the room.
pub fn code_block(ui: &mut Ui, theme: &Theme, code: &str) {
    code_in(ui, theme, code, NO_LANGUAGE);
}

/// Source in `language`, in mono on the inset background, each part in
/// the color of what it is ([`crate::highlight`]), wrapped to the room.
pub fn code_in(ui: &mut Ui, theme: &Theme, code: &str, language: &str) {
    egui::Frame::NONE
        .fill(theme.inset)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let laid = crate::highlight::layout(ui.ctx(), code, language, theme);
            ui.add(egui::Label::new(laid).wrap());
        });
}

/// Text as written, wrapped to the room.
pub fn plain(ui: &mut Ui, theme: &Theme, text: &str) {
    let text = egui::RichText::new(text)
        .font(theme.font(theme.body_size))
        .color(theme.text);
    ui.add(egui::Label::new(text).wrap());
}

/// Rendered Markdown, for the view drawing with `cx`: a fenced `mermaid`
/// block is drawn as the chart it is ([`fenced_diagram`]).
pub fn markdown(ui: &mut Ui, cx: &ViewCx<'_>, source: &str) {
    let theme = cx.theme;
    let blocks = parsed(ui.ctx(), source);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        for (index, block) in blocks.iter().enumerate() {
            // A heading after other blocks opens a section: room above it.
            if index > 0 && matches!(block, Block::Heading(..)) {
                ui.add_space(theme.gap);
            }
            ui.push_id(index, |ui| self::block(ui, cx, index, block));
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

/// The tallest a chart is drawn in the flow of a document; a taller one
/// scrolls in that.
pub const FENCE_MOST: f32 = 360.0;

/// A fenced `mermaid` block of a document, drawn as its chart in the flow
/// of the text, no taller than [`FENCE_MOST`]; as its source, like any
/// other fenced block, when it is no chart that can be drawn. `index` is
/// its place among the document's blocks: each chart pans by itself.
fn fenced_diagram(ui: &mut Ui, cx: &ViewCx<'_>, index: usize, code: &str) {
    let Ok(chart) = pipeui_graph::parse(code) else {
        code_block(ui, cx.theme, code);
        return;
    };
    let id = cx.id.with(("fence", index));
    let needs = crate::view::ViewNeeds::default();
    let inner = ViewCx {
        theme: cx.theme,
        host: cx.host,
        id,
        needs: &needs,
        selected: &[],
        empty_hint: cx.empty_hint,
        region: None,
        playback: cx.playback,
        linked: None,
        fill: false,
        alone: false,
        screen: None,
        kind: cx.kind,
    };
    // Where it is panned to is kept while the panel is open, not saved.
    let mut state: Value = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(FENCE_MOST)
        .show(ui, |ui| {
            crate::views::flow::draw(ui, &inner, &chart, &keys, &mut state);
        });
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// One block, the `index`th of its document.
fn block(ui: &mut Ui, cx: &ViewCx<'_>, index: usize, block: &Block) {
    let theme = cx.theme;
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
        Block::Code(code) => code_block(ui, theme, code),
        Block::Diagram(code) => fenced_diagram(ui, cx, index, code),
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

/// Whether a link to `url` opens when clicked: a web page or an email
/// address, never a file or another program's scheme.
pub fn opens(url: &str) -> bool {
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
}

/// Whether `span` is a link that opens ([`opens`]).
fn is_open_link(span: &Span) -> bool {
    matches!(span, Span::Link { url, .. } if opens(url))
}

/// One wrapped block of runs: code in mono on a soft tint, bold in the
/// host's bold face (brighter where it has none), italics slanted, links
/// accented, images as their alt text. A link that opens ([`opens`]) is
/// a link to press, in the flow of the text; it opens in the browser.
fn runs(ui: &mut Ui, theme: &Theme, spans: &[Span], font: &egui::FontId) {
    let bold = theme.strong_font(ui.ctx(), font.size);
    if !spans.iter().any(is_open_link) {
        ui.add(egui::Label::new(job(theme, spans, font, bold.as_ref())).wrap());
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.visuals_mut().hyperlink_color = theme.accent;
        // A row is a line of the text, so a link sits on the line the
        // words around it are on, not in the middle of a control's height.
        let line = ui.fonts_mut(|fonts| fonts.row_height(font));
        ui.set_row_height(line);
        // Each link on its own, the text between them as it was.
        for run in spans.chunk_by(|a, b| !is_open_link(a) && !is_open_link(b)) {
            match &run[0] {
                Span::Link { text, url } if opens(url) => {
                    let text = egui::RichText::new(text).font(font.clone());
                    ui.add(egui::Hyperlink::from_label_and_url(text, url).open_in_new_tab(true));
                }
                _ => {
                    ui.add(egui::Label::new(job(theme, run, font, bold.as_ref())).wrap());
                }
            }
        }
    });
}

/// `spans` as one run of text in `font`, bold in `bold` when there is
/// such a face.
fn job(
    theme: &Theme,
    spans: &[Span],
    font: &egui::FontId,
    bold: Option<&egui::FontId>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    for span in spans {
        let mut format = egui::TextFormat::simple(font.clone(), theme.text);
        let text = match span {
            Span::Code(code) => {
                format.font_id = egui::FontId::monospace(font.size - 1.0);
                format.background = theme.hairline;
                code.clone()
            }
            Span::Strong(text) => {
                format.color = theme.text.gamma_multiply(1.1);
                format.font_id = bold.unwrap_or(font).clone();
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
    job
}

pub mod formats;
mod script;

pub use formats::TextFormat;

#[cfg(test)]
mod tests;
