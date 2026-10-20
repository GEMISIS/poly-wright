//! The markdown element: headings in the theme's type scale, lists,
//! quotes, tables, code, links that emit `link` (the host decides where
//! they go), and `![alt](path)` images through the host's picture hook.
//! A ```` ```mermaid ```` block shows as code.

use egui::text::LayoutJob;
use egui::{Color32, CornerRadius, FontId, Margin, Rect, Stroke, TextFormat, Ui, vec2};
use pipeui_core::wellknown::Event;

use crate::decode;
use crate::elements::{Cx, El};
use crate::host::{ImageRequest, ImageSource, Picture, placeholder};
use crate::mdparse::{self, Block, Span};
use crate::media::{LOADING, aspect};
use crate::theme::Theme;

/// The tallest a Markdown image grows.
pub const MAX_IMAGE_HEIGHT: f32 = 320.0;

/// Rendered Markdown.
pub(crate) fn markdown(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let source = match cx.value(el.node, "value") {
        Some(payload) => decode::text_of(payload),
        None => el.str("text").unwrap_or_default().to_owned(),
    };
    ui.push_id(el.id(), |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (index, block) in mdparse::parse(&source).iter().enumerate() {
                ui.push_id(index, |ui| self::block(ui, &theme, block, el, cx));
            }
        });
    });
}

/// One block.
fn block(ui: &mut Ui, theme: &Theme, block: &Block, el: &El<'_>, cx: &mut Cx<'_>) {
    let body = theme.font(theme.body_size);
    match block {
        Block::Paragraph(spans) => runs(ui, theme, spans, body, el, cx),
        Block::Heading(level, spans) => {
            let size = match level {
                1 => theme.title_size,
                2 => theme.heading_size,
                _ => theme.body_size + 1.0,
            };
            runs(ui, theme, spans, theme.font(size), el, cx);
        }
        Block::Bullet(spans) => item(ui, theme, "-", spans, el, cx),
        Block::Numbered(number, spans) => item(ui, theme, number, spans, el, cx),
        Block::Code(code) | Block::Diagram(code) => code_block(ui, theme, code),
        Block::Quote(spans) => {
            let shown = egui::Frame::NONE
                .inner_margin(Margin {
                    left: 12,
                    ..Margin::ZERO
                })
                .show(ui, |ui| runs(ui, theme, spans, body.clone(), el, cx));
            let rect = shown.response.rect;
            let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
            ui.painter()
                .rect_filled(bar, CornerRadius::same(2), theme.border);
        }
        Block::Table { header, rows } => {
            egui::Grid::new("table").striped(true).show(ui, |ui| {
                for cell in header {
                    ui.label(egui::RichText::new(cell).strong().color(theme.text));
                }
                ui.end_row();
                for row in rows {
                    for cell in row {
                        ui.label(egui::RichText::new(cell).color(theme.text));
                    }
                    ui.end_row();
                }
            });
        }
        Block::Rule => {
            ui.separator();
        }
    }
}

/// A list item: its marker in a hanging column, its text beside.
fn item(ui: &mut Ui, theme: &Theme, marker: &str, spans: &[Span], el: &El<'_>, cx: &mut Cx<'_>) {
    ui.horizontal_top(|ui| {
        ui.label(egui::RichText::new(marker).color(theme.text_tertiary));
        ui.vertical(|ui| runs(ui, theme, spans, theme.font(theme.body_size), el, cx));
    });
}

/// A fenced code block: mono, on the inset background.
fn code_block(ui: &mut Ui, theme: &Theme, code: &str) {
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

/// One wrapped block of runs in `font`. Links and images break the runs
/// into a wrapping row so each link can be clicked.
fn runs(ui: &mut Ui, theme: &Theme, spans: &[Span], font: FontId, el: &El<'_>, cx: &mut Cx<'_>) {
    let plain = spans
        .iter()
        .all(|span| !matches!(span, Span::Link { .. } | Span::Image { .. }));
    if plain {
        ui.add(egui::Label::new(job(theme, spans, &font)).wrap());
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut pending: Vec<Span> = Vec::new();
        for span in spans {
            match span {
                Span::Link { text, url } => {
                    flush(ui, theme, &mut pending, &font);
                    let response = cx.host.controls().link(ui, text).on_hover_text(url);
                    if response.clicked() {
                        let event = Event {
                            href: Some(url.clone()),
                            ..Event::new("link")
                        };
                        cx.emit(el.node, "link", decode::event_with(event));
                    }
                }
                Span::Image { alt, url } => {
                    flush(ui, theme, &mut pending, &font);
                    image(ui, theme, alt, url, el, cx);
                }
                other => pending.push(other.clone()),
            }
        }
        flush(ui, theme, &mut pending, &font);
    });
}

/// Draw the runs collected so far, if any.
fn flush(ui: &mut Ui, theme: &Theme, pending: &mut Vec<Span>, font: &FontId) {
    if !pending.is_empty() {
        let spans = std::mem::take(pending);
        ui.add(egui::Label::new(job(theme, &spans, font)).wrap());
    }
}

/// A Markdown image: as wide as the text, as tall as its shape makes it.
fn image(ui: &mut Ui, theme: &Theme, alt: &str, url: &str, el: &El<'_>, cx: &mut Cx<'_>) {
    let request = ImageRequest {
        node: el.node,
        source: ImageSource::Path(url),
    };
    let picture = cx.host.image(ui.ctx(), &request);
    let width = ui.available_width();
    match picture.ready() {
        Some((texture, size)) => {
            let height = (width / aspect(size)).min(MAX_IMAGE_HEIGHT);
            let image = egui::Image::from_texture((texture, vec2(width, height)))
                .alt_text(alt)
                .maintain_aspect_ratio(true)
                .fit_to_exact_size(vec2(width, height));
            ui.add(image);
        }
        None => {
            let note = match picture {
                Picture::Missing => format!("Missing: {url}"),
                Picture::Failed(why) => why,
                _ => format!("{LOADING} {alt}"),
            };
            let (id, rect) = ui.allocate_space(vec2(width, 48.0));
            placeholder(ui, theme, id, rect, &note);
        }
    }
}

/// The runs as one layout job: code in mono on a soft tint, bold brighter,
/// italics slanted, link text plain.
fn job(theme: &Theme, spans: &[Span], font: &FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    for span in spans {
        let mut format = TextFormat::simple(font.clone(), theme.text);
        let text = match span {
            Span::Code(code) => {
                format.font_id = FontId::monospace(font.size - 1.0);
                format.background = theme.hairline;
                code
            }
            Span::Strong(text) => {
                format.color = strong(theme.text);
                text
            }
            Span::Emphasis(text) => {
                format.italics = true;
                text
            }
            // Plain text (links and images never get here).
            other => &mdparse::plain(std::slice::from_ref(other)),
        };
        job.append(text, 0.0, format);
    }
    job
}

/// A brighter version of `color`, for bold text in fonts without a bold
/// face.
fn strong(color: Color32) -> Color32 {
    let [r, g, b, a] = color.to_array();
    let lift = |c: u8| c.saturating_add(24);
    Color32::from_rgba_unmultiplied(lift(r), lift(g), lift(b), a)
}
