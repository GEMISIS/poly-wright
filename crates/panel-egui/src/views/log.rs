//! `view.log`: the mutation log, newest first.
//!
//! Each entry: when and who on a quiet line, what changed under it in
//! words, on up to [`WHAT_LINES`] lines; longer is cut with an ellipsis
//! (the whole of it on hover), never wrapped past the room. A click is
//! reported as the key of the item the entry touched.

use egui::text::LayoutJob;
use egui::{Sense, TextFormat, Ui, pos2, vec2};
use panel_spec::slice::{Actor, ModelSlice, Mutation};
use serde_json::Value;

use crate::fit;
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};

/// An entry's height: its when-and-who line and [`WHAT_LINES`] lines of
/// what changed.
pub const ROW: f32 = 56.0;
/// How many lines what an entry changed takes before it is cut (live run
/// 11's Playtest log, 260 points wide, cut every entry after "created
/// co").
pub const WHAT_LINES: usize = 2;
/// The tallest the log gets before it scrolls.
pub const MAX_HEIGHT: f32 = 360.0;
/// What an empty log says.
pub const NO_ENTRIES: &str = "No changes yet";

/// `view.log`.
pub struct Log;

/// How tall the log's list is: alone in a pane with an end (`fill`), the
/// `room` the pane leaves it, so entries that arrive scroll in it and
/// never grow it (a list sized by its count grew a row per entry inside
/// its pane); else as tall as its `entries`, up to [`MAX_HEIGHT`].
pub fn log_height(fill: bool, room: f32, entries: usize) -> f32 {
    let natural = (entries as f32 * ROW).min(MAX_HEIGHT);
    match fill && room.is_finite() {
        true => room.max(ROW),
        false => natural,
    }
}

/// Who made a change, in a word.
pub fn actor_name(actor: &Actor) -> String {
    match actor {
        Actor::User => "You".to_owned(),
        Actor::Agent { id, .. } => id.clone(),
        Actor::External => "Outside edit".to_owned(),
        Actor::System => "PolyWright".to_owned(),
    }
}

/// What a mutation did, in words.
pub fn describe(mutation: &Mutation) -> String {
    match mutation {
        Mutation::CreateItem { kind, id, .. } => match id {
            Some(id) => format!("created {kind}/{id}"),
            None => format!(
                "created {}",
                states::with_article(&crate::fields::humanize(kind).to_lowercase())
            ),
        },
        Mutation::SetField { item, path, value } if path == LAST_RUN => ran(item, value),
        Mutation::SetField { item, path, .. } => format!("set {path} of {item}"),
        Mutation::SetAsset { item, slot, .. } => format!("set the {slot} file of {item}"),
        Mutation::SetPartValue {
            item, slot, path, ..
        } => format!("set {path} in the {slot} file of {item}"),
        Mutation::StartPart { item, slot, .. } => format!("started the {slot} of {item} empty"),
        Mutation::SetFileText { item, .. } => {
            format!("edited {}", item.strip_prefix("file/").unwrap_or(item))
        }
        Mutation::AddLink { from, link, to } => format!("linked {from} {link} {to}"),
        Mutation::RemoveLink { from, link, to } => format!("unlinked {from} {link} {to}"),
        Mutation::DeleteItem { item } => format!("deleted {item}"),
        Mutation::Annotate { item, note, .. } => format!("noted on {item}: {note}"),
        Mutation::RegisterType { kind, .. } => format!("registered the {kind} type"),
        Mutation::MergeItems {
            survivor,
            duplicate,
        } => format!("merged {duplicate} into {survivor}"),
        Mutation::MarkDuplicate { item, of } => format!("marked {item} a duplicate of {of}"),
        Mutation::AddEditLayer { item, slot, .. } => format!("added a layer to {slot} of {item}"),
        Mutation::UpdateLayer { item, slot, .. } => format!("changed a layer of {slot} of {item}"),
        Mutation::RemoveLayer { item, slot, .. } => {
            format!("removed a layer from {slot} of {item}")
        }
        Mutation::SetLayerVisibility { item, slot, .. } => {
            format!("toggled a layer of {slot} of {item}")
        }
        Mutation::CommitAsset { item, slot } => format!("saved {slot} of {item} to its file"),
        Mutation::DiscardWorkingCopy { item, slot } => {
            format!("discarded the edits to {slot} of {item}")
        }
        Mutation::ExternalEdit { item, path, .. } => {
            format!("{path} of {item} changed outside PolyWright")
        }
        Mutation::RebaseWorkingCopy { item, slot } => {
            format!("moved the edits to {slot} of {item} onto its new file")
        }
        Mutation::ForkWorkingCopy { item, slot, .. } => {
            format!("kept the edits to {slot} of {item} as a variant")
        }
        Mutation::Rebind {
            item,
            field,
            name,
            path,
        } => match path {
            Some(path) => format!("made {field} of {item} follow {name} in {path}"),
            None => format!("unbound {field} of {item} from {name}"),
        },
        Mutation::CopyItem { from, onto, .. } => match onto {
            Some(onto) => format!("copied {from} onto {onto}"),
            None => format!("copied {from}"),
        },
    }
}

/// Where a command keeps how its newest run went (its `last_run` field):
/// setting it is a run, as a command's log lists it.
pub const LAST_RUN: &str = "/last_run";

/// A run of the command `item` that ended as `last` says: "ran
/// command/check: failed, exit 1, 2 errors".
fn ran(item: &str, last: &Value) -> String {
    let mut said = vec![
        last.get("status")
            .and_then(Value::as_str)
            .unwrap_or("ended")
            .to_owned(),
    ];
    if let Some(code) = last.get("exit").and_then(Value::as_i64) {
        said.push(format!("exit {code}"));
    }
    match last
        .get("errors")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
    {
        0 => {}
        1 => said.push("1 error".to_owned()),
        n => said.push(format!("{n} errors")),
    }
    format!("ran {item}: {}", said.join(", "))
}

/// When an entry was applied, short: "Oct 28 05:21" from its RFC 3339
/// time; a time that doesn't read as one is shown as it is.
pub fn when(at: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let parts = (at.get(5..7), at.get(8..10), at.get(10..11), at.get(11..16));
    let (Some(month), Some(day), Some("T"), Some(clock)) = parts else {
        return at.to_owned();
    };
    let month = month
        .parse::<usize>()
        .ok()
        .and_then(|m| MONTHS.get(m.wrapping_sub(1)));
    match (month, day.parse::<u32>()) {
        (Some(month), Ok(day)) => format!("{month} {day} {clock}"),
        _ => at.to_owned(),
    }
}

impl ViewComponent for Log {
    fn id(&self) -> &'static str {
        "view.log"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let ModelSlice::Log { entries } = slice else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        if entries.is_empty() {
            states::empty(ui, theme, NO_ENTRIES);
            return ViewResponse::default();
        }
        let mut newest: Vec<_> = entries.iter().collect();
        newest.sort_by_key(|entry| std::cmp::Reverse(entry.seq));
        let mut out = ViewResponse::default();
        // It grows: in its pane it needs a few entries.
        let few = newest.len().min(super::table::LEAST_ROWS) as f32 * ROW;
        crate::view::keep_least_height(ui, cx, few);
        let height = log_height(cx.fill, ui.available_height(), newest.len());
        egui::ScrollArea::vertical()
            .id_salt(cx.id.with("entries"))
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, ROW, newest.len(), |ui, shown| {
                for at in shown {
                    let entry = newest[at];
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    if response.hovered() {
                        ui.painter().rect_filled(rect, 6.0, theme.raised_hover);
                    }
                    let said = format!("{}  {}", when(&entry.at), actor_name(&entry.actor));
                    let what = describe(&entry.mutation);
                    let width = rect.width() - 16.0;
                    let (head, _) = fit::line(ui, &said, theme.font(theme.caption_size), width);
                    let mut job = LayoutJob::single_section(
                        fit::one_line(&what),
                        TextFormat::simple(theme.font(theme.body_size), theme.text),
                    );
                    job.wrap.max_width = width.max(0.0);
                    job.wrap.max_rows = WHAT_LINES;
                    let body = ui.fonts_mut(|fonts| fonts.layout_job(job));
                    let top = rect.top() + 6.0;
                    let below = top + head.size().y + 2.0;
                    ui.painter()
                        .galley(pos2(rect.left() + 8.0, top), head, theme.text_secondary);
                    let cut = body.elided;
                    ui.painter()
                        .galley(pos2(rect.left() + 8.0, below), body, theme.text);
                    let text = format!("{said}  {what}");
                    let response = match cut {
                        true => response.on_hover_text(&text),
                        false => response,
                    };
                    let name = text.clone();
                    response.widget_info(move || {
                        egui::WidgetInfo::labeled(egui::Role::ListItem, true, name.clone())
                    });
                    let subject = entry.mutation.subject();
                    if response.clicked() && subject.contains('/') {
                        out.clicked = Some(subject.to_owned());
                    }
                }
            });
        out
    }
}

#[cfg(test)]
mod tests;
