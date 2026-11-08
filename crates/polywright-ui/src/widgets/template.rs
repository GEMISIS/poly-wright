//! The prompt template editor: an agent button's Mustache template in a
//! text area with its tags brought forward, what it renders to against the
//! button's context right now under it, and completion of the names the
//! context offers, the way a code editor completes (Ctrl+Space or ⌘Space,
//! or as a tag opens or a `.` is typed; ↑ ↓ to pick, Enter or Tab to take,
//! Esc to put away).
//!
//! ```ignore
//! let out = TemplateEditor::new(&mut draft, id, "Prompt template", &context).show(ui);
//! match out.preview { Ok(text) => .., Err(why) => .. }
//! ```
//!
//! The completions come from the context itself ([`template::completions`]):
//! every name offered is one the press accepts, and nothing else is.

use eframe::egui::text::{CCursor, CCursorRange, LayoutJob};
use eframe::egui::{
    self, Frame, Id, Key, Margin, Modifiers, Popup, PopupAnchor, PopupCloseBehavior, Response,
    Stroke, TextEdit, Ui,
};
use panel_spec::template::{self, Completion};
use serde_json::Value;

use super::{Button, Size, focus_ring};
use crate::theme::{Text, colors, radius};

/// What the preview under the editor is called.
pub const PREVIEW: &str = "Preview";

/// How many completions show at once.
const MOST_SHOWN: usize = 8;

/// A template editor, configured before it is shown.
#[must_use = "a template editor does nothing until it is shown"]
pub struct TemplateEditor<'a> {
    text: &'a mut String,
    id: Id,
    name: &'a str,
    context: &'a Value,
}

/// What happened in a [`TemplateEditor`] this frame.
pub struct TemplateOutput {
    /// The text area.
    pub response: Response,
    /// What the template renders to now, or why it can't.
    pub preview: Result<String, String>,
}

/// The completion popup's state, kept between frames.
#[derive(Debug, Clone, Default, PartialEq)]
struct Completing {
    /// Whether it is open.
    open: bool,
    /// Which completion is picked.
    selected: usize,
    /// Whether the field had the keyboard last frame, so the keys this
    /// frame are its to take.
    focused: bool,
    /// Where the list was last frame, so a click on it (which takes the
    /// keyboard from the field) still lands.
    list: Option<egui::Rect>,
}

impl<'a> TemplateEditor<'a> {
    /// An editor over `text`, its state kept under `id`, named `name` for
    /// screen readers and tests, completing from `context`.
    pub fn new(text: &'a mut String, id: Id, name: &'a str, context: &'a Value) -> Self {
        Self {
            text,
            id,
            name,
            context,
        }
    }

    /// Draw it.
    pub fn show(self, ui: &mut Ui) -> TemplateOutput {
        let p = colors(ui);
        let Self {
            text,
            id,
            name,
            context,
        } = self;
        let popup_id = id.with("complete");
        let mut completing: Completing = ui.data(|data| data.get_temp(id)).unwrap_or_default();
        let before = TextEdit::load_state(ui.ctx(), id)
            .and_then(|state| state.cursor.char_range())
            .map(|range| usize::from(range.primary.index));
        let had_focus = completing.focused;
        // Keys for the open list go to it, not into the text: taken before
        // the field sees them.
        let mut partial = before.and_then(|at| tag_prefix(text, at));
        let mut candidates = partial
            .as_deref()
            .map_or_else(Vec::new, |partial| template::completions(context, partial));
        // Escape puts the list away and keeps the keyboard: egui lets go of
        // the focused widget on Escape before any widget runs, so the field
        // asks for it back.
        let mut keep_focus = false;
        if completing.open && had_focus && !candidates.is_empty() {
            let (down, up, take, away) = ui.input_mut(|input| {
                (
                    input.consume_key(Modifiers::NONE, Key::ArrowDown),
                    input.consume_key(Modifiers::NONE, Key::ArrowUp),
                    input.consume_key(Modifiers::NONE, Key::Enter)
                        || input.consume_key(Modifiers::NONE, Key::Tab),
                    input.consume_key(Modifiers::NONE, Key::Escape),
                )
            });
            let last = candidates.len() - 1;
            if down {
                completing.selected = (completing.selected + 1).min(last);
            }
            if up {
                completing.selected = completing.selected.saturating_sub(1);
            }
            if away {
                completing.open = false;
                keep_focus = true;
            }
            if take && let (Some(at), Some(partial)) = (before, partial.as_deref()) {
                let picked = &candidates[completing.selected.min(last)];
                let moved = accept(text, at, partial, picked);
                place_cursor(ui, id, moved);
                // A name that goes on keeps the list open at its fields; a
                // leaf is the end of it.
                completing.open = picked.nested;
                completing.selected = 0;
            }
        }
        let asked = had_focus
            && ui.input_mut(|input| {
                input.consume_key(Modifiers::CTRL, Key::Space)
                    || input.consume_key(Modifiers::COMMAND, Key::Space)
            });
        if asked {
            completing.open = true;
            completing.selected = 0;
        }
        let accent = p.accent_text;
        let plain = p.text;
        let mut layouter = |ui: &Ui, buffer: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = highlight(buffer.as_str(), plain, accent);
            job.wrap.max_width = wrap;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let corner = egui::CornerRadius::same(radius::CONTROL);
        let mut prepared = Frame::NONE
            .fill(p.inset)
            .corner_radius(corner)
            .inner_margin(Margin::symmetric(12, 8))
            .begin(ui);
        let output = TextEdit::multiline(text)
            .id(id)
            .frame(Frame::NONE)
            .desired_rows(3)
            .desired_width(f32::INFINITY)
            .font(Text::Mono.font())
            .text_color(p.text)
            .lock_focus(true)
            .layouter(&mut layouter)
            .show(&mut prepared.content_ui);
        let response = output.response.response.accessible_name(name);
        if keep_focus {
            response.request_focus();
        }
        prepared.frame.stroke = Stroke::new(
            1.0,
            if response.has_focus() {
                p.accent
            } else {
                p.border
            },
        );
        let outer = prepared.end(ui);
        focus_ring(ui, &response, outer.rect, corner);
        // What the tag at the cursor is now, after the frame's typing and
        // any name taken; opening a tag, or a `.` after a name, opens the
        // list on its own, and typing out of every tag closes it.
        let at = output
            .state
            .cursor
            .char_range()
            .map(|range| usize::from(range.primary.index));
        partial = at.and_then(|at| tag_prefix(text, at));
        candidates = partial
            .as_deref()
            .map_or_else(Vec::new, |partial| template::completions(context, partial));
        let opens = partial
            .as_deref()
            .is_some_and(|partial| partial.is_empty() || partial.ends_with('.'));
        if response.changed() && opens {
            completing.open = true;
            completing.selected = 0;
        }
        let over_list = completing.list.is_some_and(|list| {
            ui.ctx()
                .input(|input| input.pointer.interact_pos())
                .is_some_and(|pointer| list.contains(pointer))
        });
        if partial.is_none() || candidates.is_empty() || (!response.has_focus() && !over_list) {
            completing.open = false;
        }
        completing.list = None;
        if completing.open
            && let (Some(at), Some(partial)) = (at, partial.as_deref())
        {
            completing.selected = completing.selected.min(candidates.len() - 1);
            let cursor = output
                .galley
                .pos_from_cursor(CCursor::new(at))
                .translate(output.galley_pos.to_vec2());
            let shown = Popup::new(
                popup_id,
                ui.ctx().clone(),
                PopupAnchor::Position(cursor.left_bottom()),
                ui.layer_id(),
            )
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .width(280.0)
            .show(|ui| {
                let mut taken = None;
                let first = completing.selected.saturating_sub(MOST_SHOWN - 1);
                let shown = candidates.iter().enumerate().skip(first).take(MOST_SHOWN);
                for (index, candidate) in shown {
                    let label = format!("{}  {}", candidate.name, candidate.holds);
                    let row = if index == completing.selected {
                        Button::secondary(label)
                    } else {
                        Button::ghost(label)
                    };
                    let row = row
                        .size(Size::Small)
                        .fill_width()
                        .name(candidate.path.clone())
                        .show(ui);
                    if row.clicked() {
                        taken = Some(index);
                    }
                }
                taken
            });
            completing.list = shown.as_ref().map(|inner| inner.response.rect);
            if let Some(Some(index)) = shown.map(|inner| inner.inner) {
                let picked = &candidates[index];
                let moved = accept(text, at, partial, picked);
                place_cursor(ui, id, moved);
                completing.open = picked.nested;
                completing.selected = 0;
                response.request_focus();
            }
        }
        completing.focused = response.has_focus();
        ui.data_mut(|data| data.insert_temp(id, completing));
        let preview = template::render(text, context).map_err(|error| error.to_string());
        TemplateOutput { response, preview }
    }
}

/// The text of the tag the cursor at character `at` is inside, from its
/// `{{` up to the cursor: `None` when the cursor is in plain text.
pub(crate) fn tag_prefix(text: &str, at: usize) -> Option<String> {
    let before: String = text.chars().take(at).collect();
    let open = before.rfind("{{")?;
    // `{{` is ASCII, so the split lands on a character boundary.
    let (_, inside) = before.split_at(open + 2);
    if inside.contains("}}") || inside.contains('\n') {
        return None;
    }
    Some(inside.to_owned())
}

/// Put `picked` in for the last segment of `partial` (the tag's text up to
/// the cursor at character `at`) in `text`, with a `.` after a name that
/// goes on; the cursor's new place.
pub(crate) fn accept(text: &mut String, at: usize, partial: &str, picked: &Completion) -> usize {
    let segment = partial
        .trim_start_matches(['#', '^', '/'])
        .trim_start()
        .rsplit('.')
        .next()
        .unwrap_or_default();
    let segment_chars = segment.chars().count();
    let start = at.saturating_sub(segment_chars);
    let mut insert = picked.name.clone();
    if picked.nested {
        insert.push('.');
    }
    let head: String = text.chars().take(start).collect();
    let tail: String = text.chars().skip(at).collect();
    *text = format!("{head}{insert}{tail}");
    start + insert.chars().count()
}

/// Move the field `id`'s cursor to character `at`.
fn place_cursor(ui: &Ui, id: Id, at: usize) {
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(at))));
    state.store(ui.ctx(), id);
}

/// `text` laid out in the editor's font, its `{{tags}}` in `accent` and
/// the rest in `plain`.
pub fn highlight(text: &str, plain: egui::Color32, accent: egui::Color32) -> LayoutJob {
    let font = Text::Mono.font();
    let mut job = LayoutJob::default();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let (before, from_tag) = rest.split_at(open);
        job.append(before, 0.0, egui::TextFormat::simple(font.clone(), plain));
        match from_tag.find("}}") {
            Some(close) => {
                let (tag, after) = from_tag.split_at(close + 2);
                job.append(tag, 0.0, egui::TextFormat::simple(font.clone(), accent));
                rest = after;
            }
            None => {
                job.append(
                    from_tag,
                    0.0,
                    egui::TextFormat::simple(font.clone(), accent),
                );
                rest = "";
            }
        }
    }
    job.append(rest, 0.0, egui::TextFormat::simple(font, plain));
    job
}
