//! The frame of a page that asks for something before the workspace: the
//! New project page, and the pieces onboarding borrows.
//!
//! ```text
//! ┌ bar ──────────────────────────────────────────────────────────────┐
//! │ ‹  Projects / New project                                          │
//! ├ content ───────────────────────────────────────────────────────────┤
//! │        tag                                                         │
//! │        Title                                                       │
//! │        Subtitle                                                    │
//! │        the page, in a centered reading column                      │
//! └────────────────────────────────────────────────────────────────────┘
//! ```

use eframe::egui::{self, Align, Layout, Margin, Rect, Ui, UiBuilder, pos2};

use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, shell, space};
use crate::widgets::{IconButton, breadcrumb, tag};

/// What the back button is called.
pub(crate) const BACK: &str = "Back to projects";

/// Draw the bar across the top: back, and where the user is (`here`, the
/// last crumb after "Projects"). Returns whether the back button or the
/// "Projects" crumb was clicked.
pub(crate) fn bar(ui: &mut Ui, here: &str) -> bool {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.toolbar)
        .inner_margin(Margin::symmetric(space::S12 as i8, 0));
    egui::Panel::top("polywright-creator-bar")
        .frame(frame)
        .exact_size(shell::TOOLBAR)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                let back = IconButton::new(Icon::ArrowLeft, BACK).show(ui);
                let crumb = breadcrumb(ui, &["Projects", here]);
                back.clicked() || crumb == Some(0)
            })
            .inner
        })
        .inner
}

/// Which part of a step `add` is asked to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// The step itself, in the scrolling column.
    Body,
    /// The step's actions, pinned under the column so they stay in reach
    /// however tall the step is.
    Footer,
}

/// Draw the content area, with `add` in a centered reading column that
/// scrolls. `add` is asked for the [`Part::Footer`] first, which sits
/// pinned under the column, and for the [`Part::Body`] in what is left.
pub(crate) fn content(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui, Part)) {
    let p = colors(ui);
    let frame = egui::Frame::NONE.fill(p.base).inner_margin(Margin {
        left: space::S40 as i8,
        right: space::S40 as i8,
        top: space::S16 as i8,
        bottom: space::S16 as i8,
    });
    egui::Panel::bottom("polywright-creator-footer")
        .frame(frame)
        .resizable(false)
        .show(ui, |ui| {
            column(ui, shell::READING_WIDTH, &mut |ui| add(ui, Part::Footer));
        });
    let frame = egui::Frame::NONE.fill(p.base).inner_margin(Margin {
        left: space::S40 as i8,
        right: space::S40 as i8,
        top: space::S40 as i8,
        bottom: space::S24 as i8,
    });
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("polywright-creator-content")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                column(ui, shell::READING_WIDTH, &mut |ui| add(ui, Part::Body));
                ui.add_space(space::S24);
            });
    });
}

/// Lay `add` out in a column at most `width` wide, centered in what is
/// left of `ui`.
pub(crate) fn column(ui: &mut Ui, width: f32, add: &mut dyn FnMut(&mut Ui)) {
    let free = ui.available_rect_before_wrap();
    let width = free.width().min(width);
    let left = free.left() + ((free.width() - width) / 2.0).floor();
    let rect = Rect::from_min_max(pos2(left, free.top()), pos2(left + width, free.bottom()));
    let builder = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::top_down(Align::Min));
    ui.scope_builder(builder, |ui| add(ui));
}

/// A step's heading: a tag, the title and a line under it.
pub(crate) struct Heading<'a> {
    /// The mono tag above the title.
    pub(crate) tag: &'a str,
    /// The tag's tone.
    pub(crate) tone: Tone,
    /// The title.
    pub(crate) title: &'a str,
    /// The line under it.
    pub(crate) subtitle: &'a str,
}

/// Draw a step's heading.
pub(crate) fn heading(ui: &mut Ui, heading: &Heading<'_>) {
    let p = colors(ui);
    tag(ui, heading.tag, heading.tone);
    ui.add_space(space::S12);
    ui.add(egui::Label::new(Text::Title.color(heading.title, p.text)).wrap());
    ui.add_space(space::S8);
    ui.add(egui::Label::new(Text::Body.color(heading.subtitle, p.text_secondary)).wrap());
    ui.add_space(space::S32);
}

/// A field's label above it.
pub(crate) fn field_label(ui: &mut Ui, text: &str) {
    ui.label(Text::BodyStrong.color(text, colors(ui).text));
    ui.add_space(space::S8);
}

/// Something wrong, in words beside the x icon, never by color alone.
pub(crate) fn problem(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.add_space(space::S2);
        icons::show(ui, Icon::Close, 12.0, p.danger);
        ui.add(egui::Label::new(Text::Callout.color(text, p.danger)).wrap());
    });
}
