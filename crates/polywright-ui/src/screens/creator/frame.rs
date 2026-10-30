//! The Project Creator's frame, shared by every step from the New project
//! brief on the start page to the generated workspace, so moving between
//! them feels like one continuous flow:
//!
//! ```text
//! ┌ bar ──────────────────────────────────────────────────────────────┐
//! │ ‹  Projects / New project              ● Project Creator · interview │
//! ├ rail 240 ───────┬ content ─────────────────────────────────────────┤
//! │ PROJECT CREATOR │        tag                                       │
//! │ ① Describe…     │        Title                                     │
//! │ ② Shape…        │        Subtitle                                  │
//! │ ③ Generate…     │        the step, in a centered reading column    │
//! └─────────────────┴──────────────────────────────────────────────────┘
//! ```

use eframe::egui::{self, Align, Layout, Margin, Rect, Response, Ui, UiBuilder, pos2};

use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, shell, space};
use crate::widgets::{
    Button, IconButton, Size, breadcrumb, section_label, status_dot, step_list, tag,
};

/// The rail's width.
pub(crate) const RAIL_WIDTH: f32 = 240.0;

/// What the back button is called.
pub(crate) const BACK: &str = "Back to projects";

/// The bar across the top: back, where the user is, and how the Project
/// Creator is doing.
pub(crate) struct Bar<'a> {
    /// The last crumb, after "Projects".
    pub(crate) here: &'a str,
    /// What the Project Creator is doing, after its name.
    pub(crate) status: &'a str,
    /// The status dot's tone.
    pub(crate) tone: Tone,
    /// Whether the dot pulses, while the Project Creator works.
    pub(crate) working: bool,
    /// A quiet way out on the right, such as "Not now".
    pub(crate) aside: Option<&'a str>,
}

/// What the user did in the bar.
pub(crate) struct BarOut {
    /// The back button, to anchor a confirmation to.
    pub(crate) back: Response,
    /// Whether the back button or the "Projects" crumb was clicked.
    pub(crate) back_clicked: bool,
    /// Whether the way out on the right was clicked.
    pub(crate) aside: bool,
}

/// Draw the bar.
pub(crate) fn bar(ui: &mut Ui, bar: &Bar<'_>) -> BarOut {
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
                let crumb = breadcrumb(ui, &["Projects", bar.here]);
                let mut aside = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(label) = bar.aside {
                        aside = Button::ghost(label).size(Size::Small).show(ui).clicked();
                        ui.add_space(space::S4);
                    }
                    let status = format!("Project Creator · {}", bar.status);
                    ui.label(Text::Mono.color(status, p.text_secondary));
                    status_dot(ui, bar.tone, bar.working);
                });
                BarOut {
                    back_clicked: back.clicked() || crumb == Some(0),
                    back,
                    aside,
                }
            })
            .inner
        })
        .inner
}

/// Draw the rail: the Project Creator's steps, `current` highlighted.
pub(crate) fn rail(ui: &mut Ui, steps: &[&str], current: usize) {
    let p = colors(ui);
    let frame = egui::Frame::NONE.fill(p.sidebar).inner_margin(Margin {
        left: space::S24 as i8,
        right: space::S20 as i8,
        top: space::S32 as i8,
        bottom: space::S24 as i8,
    });
    egui::Panel::left("polywright-creator-rail")
        .frame(frame)
        .resizable(false)
        .exact_size(RAIL_WIDTH)
        .show(ui, |ui| {
            section_label(ui, "Project Creator");
            ui.add_space(space::S16);
            step_list(ui, steps, current);
        });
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

/// Draw the content area, with `add` in a centered reading column. A step
/// that holds its own scrolling list, such as the conversation, asks for
/// no `scroll`, and gets the full height. A step with actions asks for them
/// `pinned`: `add` is then asked for the [`Part::Footer`] first, which sits
/// under the column with a line above it, and for the [`Part::Body`] in
/// what is left.
pub(crate) fn content(ui: &mut Ui, scroll: bool, pinned: bool, add: &mut dyn FnMut(&mut Ui, Part)) {
    let p = colors(ui);
    if pinned {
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
    }
    let frame = egui::Frame::NONE.fill(p.base).inner_margin(Margin {
        left: space::S40 as i8,
        right: space::S40 as i8,
        top: space::S40 as i8,
        bottom: space::S24 as i8,
    });
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        if scroll {
            egui::ScrollArea::vertical()
                .id_salt("polywright-creator-content")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    column(ui, shell::READING_WIDTH, &mut |ui| add(ui, Part::Body));
                    ui.add_space(space::S24);
                });
        } else {
            column(ui, shell::READING_WIDTH, &mut |ui| add(ui, Part::Body));
        }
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
    /// The line under it; none when empty, for a step that needs the room.
    pub(crate) subtitle: &'a str,
}

/// Draw a step's heading.
pub(crate) fn heading(ui: &mut Ui, heading: &Heading<'_>) {
    let p = colors(ui);
    tag(ui, heading.tag, heading.tone);
    ui.add_space(space::S12);
    ui.add(egui::Label::new(Text::Title.color(heading.title, p.text)).wrap());
    // What follows (the Project Creator's byline, most often) gets room to
    // read as its own line, not the heading's.
    if heading.subtitle.is_empty() {
        ui.add_space(space::S24);
        return;
    }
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
