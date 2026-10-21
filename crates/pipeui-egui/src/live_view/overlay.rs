//! What an app view draws around and over the app: the strip above with
//! its title and status badge, the letterbox, the 1px "live app" outline,
//! the note before the first frame, the dimmed last frame once ended, and
//! the error strip.

use egui::{
    Align2, Color32, CornerRadius, Id, Margin, Rect, Role, Sense, Stroke, StrokeKind, TextureId,
    Ui, WidgetInfo, pos2, vec2,
};

use crate::fit::line;
use crate::theme::Theme;

/// The dot in the status badge, across.
const DOT: f32 = 7.0;

/// How the last frame is drawn once the app has ended.
pub(crate) const DIMMED: Color32 = Color32::from_gray(96);

/// One line of a note: its text and colour.
pub(crate) type Line = (String, Color32);

/// The strip above the box: `title` on the left; on the right the status
/// `word` after a dot of `colour`, and `rate` (frames a second) before it.
pub(crate) fn header(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    title: &str,
    badge: (&str, Color32, Option<f64>),
) {
    let (word, colour, rate) = badge;
    let painter = ui.painter_at(rect);
    let font = theme.font(theme.caption_size);
    let badge = painter.layout_no_wrap(word.to_owned(), font.clone(), colour);
    let right = rect.right() - badge.size().x;
    painter.galley(
        pos2(right, rect.center().y - badge.size().y / 2.0),
        badge,
        colour,
    );
    let dot = pos2(right - DOT, rect.center().y);
    painter.circle_filled(dot, DOT / 2.0, colour);
    let mut left_of = dot.x - DOT;
    if let Some(rate) = rate {
        let text = format!("{rate:.0} fps");
        let rate = painter.layout_no_wrap(text, font.clone(), theme.text_tertiary);
        left_of -= rate.size().x;
        painter.galley(
            pos2(left_of, rect.center().y - rate.size().y / 2.0),
            rate,
            theme.text_tertiary,
        );
        left_of -= DOT;
    }
    let (title, _) = line(ui, title, font, (left_of - rect.left()).max(0.0));
    let at = pos2(rect.left(), rect.center().y - title.size().y / 2.0);
    painter.galley(at, title, theme.text_secondary);
}

/// The box's well: the letterbox colour behind the frame.
pub(crate) fn well(ui: &Ui, theme: &Theme, content: Rect) {
    ui.painter()
        .rect_filled(content, CornerRadius::ZERO, theme.inset);
}

/// The frame `texture` at `dest`, clipped to `content`, tinted `tint`.
pub(crate) fn frame(ui: &Ui, content: Rect, texture: TextureId, dest: Rect, tint: Color32) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter_at(content).image(texture, dest, uv, tint);
}

/// The 1px "live app" outline just outside the box, in the accent when
/// the view has focus, so the app's pixels never draw over it.
pub(crate) fn outline(ui: &Ui, theme: &Theme, content: Rect, focused: bool) {
    let colour = if focused { theme.accent } else { theme.border };
    ui.painter().rect_stroke(
        content,
        CornerRadius::ZERO,
        Stroke::new(1.0, colour),
        StrokeKind::Outside,
    );
}

/// `lines` centred in `content`, each one a label for screen readers.
pub(crate) fn note(ui: &mut Ui, theme: &Theme, id: Id, content: Rect, lines: &[Line]) {
    let font = theme.font(theme.caption_size);
    let gap = 4.0;
    let galleys: Vec<_> = lines
        .iter()
        .map(|(text, colour)| {
            (
                line(ui, text, font.clone(), content.width() - 16.0).0,
                *colour,
                text,
            )
        })
        .collect();
    let tall: f32 = galleys
        .iter()
        .map(|(galley, ..)| galley.size().y + gap)
        .sum::<f32>()
        - gap;
    let mut top = content.center().y - tall / 2.0;
    for (index, (galley, colour, text)) in galleys.into_iter().enumerate() {
        let rect = Align2::CENTER_TOP.align_size_within_rect(
            galley.size(),
            Rect::from_min_max(
                pos2(content.left(), top),
                pos2(content.right(), top + galley.size().y),
            ),
        );
        top += galley.size().y + gap;
        let response = ui.interact(rect, id.with(index), Sense::hover());
        let text = text.clone();
        response.widget_info(move || WidgetInfo::labeled(Role::Label, true, text.clone()));
        ui.painter().galley(rect.min, galley, colour);
    }
}

/// A red strip saying `message` across `rect`, for a value of the wrong
/// shape or a frame that can't be shown.
pub(crate) fn strip(ui: &mut Ui, theme: &Theme, rect: Rect, message: &str) {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    egui::Frame::NONE
        .fill(theme.error.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, theme.error))
        .corner_radius(theme.radius)
        .inner_margin(Margin::symmetric(8, 3))
        .show(&mut child, |ui| {
            ui.set_width(ui.available_width());
            let (galley, _) = line(
                ui,
                message,
                theme.font(theme.caption_size),
                ui.available_width(),
            );
            let (at, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
            let message = message.to_owned();
            response.widget_info(move || WidgetInfo::labeled(Role::Label, true, message.clone()));
            ui.painter().galley(at.min, galley, theme.error);
        });
}
