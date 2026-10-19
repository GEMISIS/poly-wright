//! The content a generated panel shows besides text and controls: a
//! document, a diagram, a progress bar, a badge, tabs, and the quiet card
//! of a file the panel is waiting for.

use std::collections::BTreeMap;

use eframe::egui::{
    self, Align2, CornerRadius, Id, Margin, Rect, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};
use polywright_a2ui::{BadgeTone, Node, NodeDetail};

use super::{TreeCtx, node};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, radius, space};
use crate::views::diagram::{self, DiagramState};
use crate::views::messages::{self, Prose};
use crate::widgets::{fit, segmented, tag};

/// A progress bar's thickness.
const BAR: f32 = 6.0;

/// A Markdown node: the document, its headings in the type scale and its
/// ```` ```mermaid ```` blocks drawn as diagrams.
pub(crate) fn markdown(ui: &mut Ui, id: &str, text: &str, ctx: &mut TreeCtx<'_, '_>) {
    let none = BTreeMap::new();
    let mut draw = |ui: &mut Ui, index: usize, source: &str| {
        diagram(ui, &format!("{id}#mermaid-{index}"), source, &none, ctx);
    };
    ui.push_id(id, |ui| {
        messages::markdown_with(
            ui,
            text,
            Prose {
                heading: messages::document_heading,
                diagram: &mut draw,
            },
        );
    });
}

/// A diagram, `id`, from its Mermaid `source`, with `details` about its
/// nodes. The one place a Diagram node or a document's mermaid block is
/// drawn. Its pan, zoom and selection live in `ui`'s memory, per panel and
/// diagram; what the user asks of it goes to the panel container through
/// `ctx`.
pub(crate) fn diagram(
    ui: &mut Ui,
    id: &str,
    source: &str,
    details: &BTreeMap<String, NodeDetail>,
    ctx: &mut TreeCtx<'_, '_>,
) {
    let key = Id::unique(("polywright-diagram-state", ctx.view, id));
    let mut state: DiagramState = ui.data_mut(|data| data.get_temp(key)).unwrap_or_default();
    let action = diagram::show(ui, id, source, details, &mut state);
    ui.data_mut(|data| data.insert_temp(key, state));
    ctx.requests.extend(action);
}

/// A progress bar: its label and percentage over a thin, rounded bar, in
/// the second color, which means done.
pub(crate) fn progress(ui: &mut Ui, value: f64, label: Option<&str>) {
    let p = colors(ui);
    let percent = format!("{}%", (value * 100.0).round());
    let height = if label.is_some() { 30.0 } else { 18.0 };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let name = label.map_or_else(|| percent.clone(), |label| format!("{label} {percent}"));
    response.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &name));
    let percent_font = Text::Mono.font();
    let percent_width = fit::natural(ui, &percent, percent_font.clone());
    let track = match label {
        Some(label) => {
            let room = rect.width() - percent_width - space::S12;
            let (galley, _) = fit::line(ui, label, Text::Callout.font(), room);
            ui.painter().galley(rect.min, galley, p.text);
            ui.painter().text(
                pos2(rect.right(), rect.top() + 9.0),
                Align2::RIGHT_CENTER,
                &percent,
                percent_font,
                p.text_secondary,
            );
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - BAR), rect.max)
        }
        None => {
            ui.painter().text(
                pos2(rect.right(), rect.center().y),
                Align2::RIGHT_CENTER,
                &percent,
                percent_font,
                p.text_secondary,
            );
            Rect::from_center_size(
                pos2(
                    rect.left() + (rect.width() - percent_width - space::S12) / 2.0,
                    rect.center().y,
                ),
                vec2(rect.width() - percent_width - space::S12, BAR),
            )
        }
    };
    let corner = CornerRadius::same(radius::PILL);
    ui.painter().rect_filled(track, corner, p.hairline);
    if value > 0.0 {
        let filled = Rect::from_min_size(
            track.min,
            vec2((track.width() * value as f32).max(BAR), BAR),
        );
        ui.painter().rect_filled(filled, corner, p.secondary);
    }
}

/// A badge: the shell's tag, in the tone the view asked for.
pub(crate) fn badge(ui: &mut Ui, text: &str, tone: BadgeTone) {
    let tone = match tone {
        BadgeTone::Neutral => Tone::Neutral,
        BadgeTone::Accent => Tone::Accent,
        BadgeTone::Success => Tone::Success,
        BadgeTone::Warning => Tone::Warning,
        BadgeTone::Danger => Tone::Danger,
    };
    tag(ui, text, tone);
}

/// Tabs: a segmented control over the selected tab's content. Which tab is
/// selected is kept per panel for the session.
pub(crate) fn tabs(ui: &mut Ui, id: &str, tabs: &[(String, Node)], ctx: &mut TreeCtx<'_, '_>) {
    let key = Id::unique(("polywright-tabs", ctx.view, id));
    let last = tabs.len().saturating_sub(1);
    let mut selected = ui
        .data(|data| data.get_temp::<usize>(key))
        .unwrap_or(0)
        .min(last);
    let labels: Vec<&str> = tabs.iter().map(|(label, _)| label.as_str()).collect();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S16;
        let picked = ui.push_id(id, |ui| segmented(ui, &mut selected, &labels, "Tabs"));
        if picked.inner.changed() {
            ui.data_mut(|data| data.insert_temp(key, selected));
        }
        if let Some((_, child)) = tabs.get(selected) {
            node(ui, child, ctx);
        }
    });
}

/// What a panel waiting for `file` says.
pub(crate) fn waiting_title(file: &str, problem: Option<&str>) -> String {
    match problem {
        None => format!("Waiting for {file}"),
        Some(_) => format!("{file} can’t be shown"),
    }
}

/// The quiet card of content whose `file` is missing or cannot be read:
/// what it waits for, and why.
pub(crate) fn waiting(ui: &mut Ui, file: &str, problem: Option<&str>) {
    let p = colors(ui);
    let detail = match problem {
        None => "This fills in once the file is there.".to_owned(),
        Some(why) => capitalized(why),
    };
    egui::Frame::NONE
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                let (icon, tint) = match problem {
                    None => (Icon::Info, p.text_tertiary),
                    Some(_) => (Icon::Warning, p.warning),
                };
                let (rect, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(rect.center(), vec2(16.0, 16.0)),
                    icon,
                    tint,
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    let title = waiting_title(file, problem);
                    ui.add(egui::Label::new(Text::BodyStrong.color(title, p.text)).wrap());
                    ui.add(egui::Label::new(Text::Callout.color(detail, p.text_secondary)).wrap());
                });
            });
        });
}

/// `text` with its first letter in capitals.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}
