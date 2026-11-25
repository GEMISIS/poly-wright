//! `view.document`: a paged document (a PDF), a page at a time, to read.
//!
//! The host reads the document as a timeline of its pages, each
//! [`PAGE_MS`] long: how long it runs ([`crate::ViewHost::duration_ms`])
//! says how many pages it has, and its frame at a page's time
//! ([`crate::ViewHost::frame`], asked as a video's still frame is) is
//! that page, drawn. So a host that shows a video's frames shows a
//! document's pages with no more to implement.
//!
//! Over the page: what the file is and how many pages it has, its Open
//! button, and a row to turn the pages by. The page is as wide as the
//! room, up to [`MAX_WIDTH`], and scrolls when it is taller than the room
//! it has. It is read here and nothing else.
//!
//! A host that can't draw the document (no reader on this system, a file
//! that is no PDF after all, a locked one) says so by a length of no
//! pages or by its frames failing; the view is then the plain file
//! ([`crate::views::file`]): its name, type and size, and its Open button.

use egui::{Stroke, Ui, vec2};
use panel_spec::address::PAGE_MS;
use panel_spec::catalog::SECTION;
use panel_spec::schema::humanize;
use panel_spec::slice::{ModelSlice, split_slot};
use serde_json::Value;

use crate::controls::{self, ButtonStyle};
use crate::media::{NOT_MADE, aspect, file_name, is_made, slot_file};
use crate::states;
use crate::view::{
    ComponentState, FrameRequest, Props, SurfaceKind, ViewComponent, ViewCx, ViewResponse,
};
use crate::views::file::{about, facts, open_button};

/// The widest a page is drawn.
pub const MAX_WIDTH: f32 = 900.0;
/// The tallest a page gets before it scrolls, in a document that doesn't
/// fill its pane.
pub const MAX_HEIGHT: f32 = 640.0;
/// The least height a document needs: its pager over the top of a page.
pub const MIN_HEIGHT: f32 = 240.0;
/// The shape (width over height) a page is taken to have until it is
/// drawn: a sheet of paper, upright.
pub const PAPER: f32 = 0.75;

/// The button to the page before.
pub const PREVIOUS: &str = "Previous page";
/// The button to the page after.
pub const NEXT: &str = "Next page";
/// What is said while the host has not said how many pages there are.
pub const READING: &str = "Reading its pages...";

/// What a page says on its paper until the host has drawn it.
pub const LOADING: &str = "Loading...";

/// `view.document`.
pub struct Document;

/// The shape (width over height) of the page drawn in `texture`, when
/// there is one and its size is known.
fn shape_of(ui: &Ui, texture: Option<egui::TextureId>) -> Option<f32> {
    let manager = ui.ctx().tex_manager();
    let size = manager.read().meta(texture?)?.size;
    Some(aspect(vec2(size[0] as f32, size[1] as f32)))
}

/// How many pages a document that runs `duration_ms` as a timeline has.
pub fn pages_in(duration_ms: u64) -> u64 {
    duration_ms / PAGE_MS
}

/// What a pager on page `page` (from 0) of `pages` says.
pub fn page_of(page: u64, pages: u64) -> String {
    format!("Page {} of {pages}", page + 1)
}

/// How many pages a document has, in words.
pub fn counted(pages: u64) -> String {
    match pages {
        1 => "1 page".to_owned(),
        pages => format!("{pages} pages"),
    }
}

impl ViewComponent for Document {
    fn id(&self) -> &'static str {
        "view.document"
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
        let Some((item, part)) = slot_file(slice, "") else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        let quiet = |text: String| {
            egui::RichText::new(text)
                .size(theme.caption_size)
                .color(theme.text_tertiary)
        };
        let label = props
            .str("label")
            .map_or_else(|| humanize(split_slot(&part.slot).0), str::to_owned);
        crate::view::keep_least_height(ui, cx, MIN_HEIGHT);
        let top = ui.cursor().top();
        let room = ui.available_height();
        let mut out = ViewResponse::default();
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            // As a part of an item's area it is called so over it, as
            // every part is.
            if props.str(SECTION).is_none() {
                ui.label(egui::RichText::new(label).color(theme.text).strong());
            }
            if !is_made(&part) {
                ui.label(quiet(NOT_MADE.to_owned()));
                return;
            }
            // The exact file the view resolved, not what the bare slot
            // means.
            let address = item.address_of_part(&part);
            let length = cx.host.duration_ms(&item.key, &address).map(pages_in);
            let unread = cx.host.frames_failed(&item.key, &address);
            let pages = match (length, unread) {
                // No pages to draw: the plain file.
                (Some(0), _) | (_, true) => {
                    about(ui, theme, &part, &mut out);
                    return;
                }
                (None, false) => {
                    ui.add(egui::Label::new(quiet(facts(&part))).wrap());
                    open_button(ui, &part, &mut out);
                    ui.label(quiet(READING.to_owned()));
                    return;
                }
                (Some(pages), false) => pages,
            };
            let said = format!("{} · {}", facts(&part), counted(pages));
            ui.add(egui::Label::new(quiet(said)).wrap());
            let held = state.get("page").and_then(Value::as_u64).unwrap_or(0);
            let mut page = held.min(pages - 1);
            ui.horizontal(|ui| {
                open_button(ui, &part, &mut out);
                if controls::button(ui, PREVIOUS, ButtonStyle::Secondary, page > 0).clicked() {
                    page -= 1;
                }
                if controls::button(ui, NEXT, ButtonStyle::Secondary, page + 1 < pages).clicked() {
                    page += 1;
                }
                ui.label(egui::RichText::new(page_of(page, pages)).color(theme.text_secondary));
            });
            if page != held {
                *state = serde_json::json!({ "page": page });
            }
            let width = ui.available_width().min(MAX_WIDTH);
            let texture = cx.host.frame(&FrameRequest {
                kind: SurfaceKind::Video,
                source: &item.key,
                slot: Some(&address),
                position_ms: page * PAGE_MS,
                playing: false,
                max_side: (width * 2.0) as u32,
            });
            let shape = shape_of(ui, texture).unwrap_or(PAPER);
            let size = vec2(width, (width / shape).round());
            let most = match cx.fill && room.is_finite() {
                true => (room - (ui.cursor().top() - top)).max(MIN_HEIGHT / 2.0),
                false => MAX_HEIGHT,
            };
            let name = format!("{} of {}", page_of(page, pages), file_name(&part));
            egui::ScrollArea::vertical()
                .id_salt(cx.id.with("page"))
                .max_height(most)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                    response.widget_info(move || {
                        egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone())
                    });
                    // Paper, until the page is drawn on it.
                    ui.painter().rect_filled(rect, 2, theme.inset);
                    match texture {
                        Some(texture) => {
                            let sized = egui::load::SizedTexture::new(texture, rect.size());
                            egui::Image::new(sized).paint_at(ui, rect);
                        }
                        None => {
                            ui.painter().text(
                                rect.center_top() + vec2(0.0, 24.0),
                                egui::Align2::CENTER_TOP,
                                LOADING,
                                theme.font(theme.body_size),
                                theme.text_tertiary,
                            );
                        }
                    }
                    ui.painter().rect_stroke(
                        rect,
                        2,
                        Stroke::new(1.0, theme.hairline),
                        egui::StrokeKind::Inside,
                    );
                });
        });
        out
    }
}

#[cfg(test)]
mod tests;
