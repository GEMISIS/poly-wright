//! A banner: one calm, tinted notice in a sentence, with the technical
//! detail behind a Details toggle.
//!
//! The sentence reads left to right from the icon: its first line sits
//! beside the icon and the lines it wraps onto continue under it, flush
//! with the banner's left edge, the way a paragraph wraps around an inline
//! symbol. Raw tool output never leads: it goes in the details.

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, Layout, Margin, Rect, Role, Sense, Ui, WidgetInfo, vec2};

use super::{IconButton, Size, disclosure};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, radius, space};

/// The icon's side, in points.
const ICON: f32 = 16.0;

/// The space between the icon and the first line's text.
const GAP: f32 = 8.0;

/// What a banner says, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Banner<'a> {
    /// Its tone: [`Tone::Danger`] for a failure, [`Tone::Warning`] for
    /// something to know, [`Tone::Info`] for information.
    pub tone: Tone,
    /// The plain sentence it leads with.
    pub text: &'a str,
    /// The technical detail, shown behind Details; none when `None` or
    /// blank.
    pub details: Option<&'a str>,
    /// The name of its dismiss control, such as "Dismiss notice 3"; it has
    /// none when `None`.
    pub dismiss: Option<&'a str>,
}

impl<'a> Banner<'a> {
    /// A banner in `tone` saying `text`, with no details and no way to
    /// dismiss it.
    pub fn new(tone: Tone, text: &'a str) -> Self {
        Self {
            tone,
            text,
            details: None,
            dismiss: None,
        }
    }

    /// With `details` behind Details.
    pub fn details(self, details: Option<&'a str>) -> Self {
        Self { details, ..self }
    }

    /// With a dismiss control called `name`.
    pub fn dismiss(self, name: &'a str) -> Self {
        Self {
            dismiss: Some(name),
            ..self
        }
    }
}

/// The icon a banner in `tone` leads with.
pub(crate) fn banner_icon(tone: Tone) -> Icon {
    match tone {
        Tone::Info | Tone::Accent | Tone::Secondary => Icon::Info,
        Tone::Success => Icon::Check,
        Tone::Neutral | Tone::Warning | Tone::Danger => Icon::Warning,
    }
}

/// Draw `banner` across the available width. Returns whether it was
/// dismissed.
pub fn banner(ui: &mut Ui, banner: Banner<'_>) -> bool {
    let p = colors(ui);
    let mut dismissed = false;
    egui::Frame::NONE
        .fill(p.tone_subtle(banner.tone))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let control = match banner.dismiss {
                    Some(_) => Size::Small.height() + space::S8,
                    None => 0.0,
                };
                let width = (ui.available_width() - control).max(ICON + GAP);
                sentence(ui, &banner, width);
                if let Some(name) = banner.dismiss {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        dismissed = IconButton::new(Icon::Close, name).show(ui).clicked();
                    });
                }
            });
            let details = banner.details.map(str::trim).filter(|d| !d.is_empty());
            if let Some(details) = details {
                disclosure(ui, "Details", |ui| {
                    let text = Text::Mono.color(details, p.text_secondary);
                    ui.add(egui::Label::new(text).wrap());
                });
            }
        });
    dismissed
}

/// The icon and the sentence, wrapped to `width`: the first line beside the
/// icon, the rest under it.
fn sentence(ui: &mut Ui, banner: &Banner<'_>, width: f32) {
    let p = colors(ui);
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.append(
        banner.text,
        ICON + GAP,
        TextFormat {
            font_id: Text::Callout.font(),
            color: p.text,
            line_height: Some(Text::Callout.line_height()),
            ..TextFormat::default()
        },
    );
    let galley = ui.painter().layout_job(job);
    let size = vec2(width, galley.size().y.max(ICON));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, banner.text));
    let first_line = Text::Callout.line_height();
    let icon = Rect::from_min_size(
        rect.min + vec2(0.0, (first_line - ICON) / 2.0),
        vec2(ICON, ICON),
    );
    icons::paint(
        ui.painter(),
        icon,
        banner_icon(banner.tone),
        p.tone(banner.tone),
    );
    ui.painter().galley(rect.min, galley, p.text);
}
