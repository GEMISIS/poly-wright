//! The close control of a dialog drawn inside the window, such as About and
//! Settings, in the style of the platform's own window close button, so a
//! dialog drawn by PolyWright closes the way the system's windows do.
//!
//! | Platform | Control |
//! |---|---|
//! | macOS | the traffic lights at the top left: a 12-point red close button that shows its × under the pointer, beside gray, inactive minimize and zoom buttons, as an About panel has |
//! | Windows | a × in the top-right corner that fills with Windows' close red under the pointer, its glyph turning white, as the title bar's does |
//! | Linux and the rest | a round, softly filled × button at the top right, as GNOME's header bars have |
//!
//! ```ignore
//! // Inside the dialog, once its contents are laid out:
//! if dialog_close(ui, dialog_rect, "Close Settings").clicked() { open = None; }
//! ```
//!
//! The control floats over the dialog's corner and takes no room in its
//! layout. Escape and a click outside the dialog close it too; that is the
//! dialog's own business.

use eframe::egui::os::OperatingSystem;
use eframe::egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Response, Role, Sense, Stroke, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};

use super::{Ease, blend, ease, focus_ring, hand};
use crate::theme::{colors, radius};

/// The close button's red on macOS.
pub const MAC_CLOSE: Color32 = Color32::from_rgb(0xFF, 0x5F, 0x57);

/// The macOS close button's red while it is pressed.
pub const MAC_CLOSE_PRESSED: Color32 = Color32::from_rgb(0xBF, 0x47, 0x41);

/// The edge of the macOS close button.
pub const MAC_CLOSE_EDGE: Color32 = Color32::from_rgb(0xE0, 0x44, 0x3E);

/// The × on the macOS close button.
pub const MAC_GLYPH: Color32 = Color32::from_rgb(0x4D, 0x00, 0x00);

/// The fill of the Windows close button under the pointer: Windows' own
/// close red.
pub const WINDOWS_CLOSE: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);

/// The Windows close button's fill while it is pressed.
pub const WINDOWS_CLOSE_PRESSED: Color32 = Color32::from_rgb(0xC8, 0x40, 0x31);

/// The diameter of a macOS traffic light, in points.
pub const MAC_LIGHT: f32 = 12.0;

/// How far the macOS close button's center is from the dialog's top and
/// from its left edge.
const MAC_INSET: f32 = 20.0;

/// The space between two traffic lights' centers.
const MAC_PITCH: f32 = 20.0;

/// The size of the Windows close button, in the corner.
pub const WINDOWS_BUTTON: Vec2 = vec2(46.0, 32.0);

/// The diameter of the GNOME close button.
pub const GNOME_BUTTON: f32 = 24.0;

/// How far the GNOME close button is from the dialog's top and right edges.
const GNOME_INSET: f32 = 12.0;

/// Which platform's close control a dialog shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CloseStyle {
    /// The macOS traffic lights, at the top left.
    Mac,
    /// The Windows title bar's close button, in the top-right corner.
    Windows,
    /// GNOME's round close button, at the top right: Linux and any other
    /// system.
    Gnome,
}

impl CloseStyle {
    /// The style of the operating system egui says it runs on.
    pub fn for_os(os: OperatingSystem) -> Self {
        match os {
            OperatingSystem::Mac | OperatingSystem::IOS => Self::Mac,
            OperatingSystem::Windows => Self::Windows,
            _ => Self::Gnome,
        }
    }

    /// Whether the control sits at the dialog's leading (left) edge, as on
    /// macOS, rather than its right.
    pub fn leading(self) -> bool {
        self == Self::Mac
    }

    /// Where the close button sits in a dialog that covers `dialog`.
    pub fn rect(self, dialog: Rect) -> Rect {
        match self {
            Self::Mac => Rect::from_center_size(
                dialog.left_top() + Vec2::splat(MAC_INSET),
                Vec2::splat(MAC_LIGHT),
            ),
            Self::Windows => Rect::from_min_size(
                pos2(dialog.right() - WINDOWS_BUTTON.x, dialog.top()),
                WINDOWS_BUTTON,
            ),
            Self::Gnome => Rect::from_min_size(
                pos2(
                    dialog.right() - GNOME_INSET - GNOME_BUTTON,
                    dialog.top() + GNOME_INSET,
                ),
                Vec2::splat(GNOME_BUTTON),
            ),
        }
    }

    /// How much of the dialog's top the control covers, measured from the
    /// dialog's top edge, so the dialog can keep its own contents clear of it
    /// on the control's side.
    pub fn reach(self) -> f32 {
        match self {
            Self::Mac => MAC_INSET + MAC_LIGHT / 2.0,
            Self::Windows => WINDOWS_BUTTON.y,
            Self::Gnome => GNOME_INSET + GNOME_BUTTON,
        }
    }
}

/// The close control for a dialog that covers `dialog`, in the style of
/// the platform `ui`'s context says it runs on ([`CloseStyle::for_os`]),
/// named `name` for screen readers. Call it after the dialog's contents, on
/// the dialog's own `Ui`; it is drawn over the corner and takes no room. A
/// click returns a clicked response; the caller closes the dialog.
pub fn dialog_close(ui: &mut Ui, dialog: Rect, name: &str) -> Response {
    let style = CloseStyle::for_os(ui.ctx().os());
    let rect = style.rect(dialog);
    let response = ui.interact(
        rect,
        ui.make_persistent_id(("dialog-close", name)),
        Sense::click(),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let ease = ease(ui, &response);
    match style {
        CloseStyle::Mac => mac(ui, rect, ease),
        CloseStyle::Windows => windows(ui, dialog, rect, ease),
        CloseStyle::Gnome => gnome(ui, rect, ease),
    }
    let corner = match style {
        CloseStyle::Windows => CornerRadius::ZERO,
        CloseStyle::Mac | CloseStyle::Gnome => CornerRadius::same(radius::PILL),
    };
    focus_ring(ui, &response, rect, corner);
    hand(ui, response)
}

/// The traffic lights: the red close button, its × while the pointer is over
/// any of the three, and gray, inactive minimize and zoom buttons.
fn mac(ui: &Ui, close: Rect, ease: Ease) {
    let p = colors(ui);
    let painter = ui.painter();
    let lights = Rect::from_min_max(close.min, close.max + vec2(2.0 * MAC_PITCH, 0.0));
    let radius = MAC_LIGHT / 2.0;
    let fill = blend(ease, MAC_CLOSE, MAC_CLOSE, MAC_CLOSE_PRESSED);
    painter.circle(
        close.center(),
        radius,
        fill,
        Stroke::new(0.5, MAC_CLOSE_EDGE),
    );
    for n in 1..=2 {
        let center = close.center() + vec2(n as f32 * MAC_PITCH, 0.0);
        painter.circle(center, radius, p.border, Stroke::new(0.5, p.border_strong));
    }
    if ui.rect_contains_pointer(lights) {
        cross(painter, close.center(), 2.4, Stroke::new(1.0, MAC_GLYPH));
    }
}

/// The Windows title bar's close button: flush with the dialog's top-right
/// corner, which it follows, filled red with a white × under the pointer.
fn windows(ui: &Ui, dialog: Rect, button: Rect, ease: Ease) {
    let p = colors(ui);
    let corner = CornerRadius {
        ne: radius::DIALOG,
        ..CornerRadius::ZERO
    };
    let fill = blend(
        ease,
        Color32::TRANSPARENT,
        WINDOWS_CLOSE,
        WINDOWS_CLOSE_PRESSED,
    );
    // The corner follows the dialog's own rounding, so the fill never pokes
    // out past it.
    let shown = button.intersect(dialog);
    ui.painter().rect_filled(shown, corner, fill);
    let glyph = p
        .text
        .lerp_to_gamma(Color32::WHITE, ease.hover.max(ease.press));
    cross(ui.painter(), button.center(), 5.0, Stroke::new(1.0, glyph));
}

/// GNOME's close button: a round, softly filled button with a ×.
fn gnome(ui: &Ui, button: Rect, ease: Ease) {
    let p = colors(ui);
    let fill = blend(
        ease,
        p.text.gamma_multiply(0.10),
        p.text.gamma_multiply(0.16),
        p.text.gamma_multiply(0.28),
    );
    ui.painter()
        .circle_filled(button.center(), GNOME_BUTTON / 2.0, fill);
    cross(ui.painter(), button.center(), 4.0, Stroke::new(1.5, p.text));
}

/// A × centered on `center`, each stroke reaching `half` along both axes.
fn cross(painter: &Painter, center: Pos2, half: f32, stroke: Stroke) {
    let d = Vec2::splat(half);
    painter.line_segment([center - d, center + d], stroke);
    let e = vec2(half, -half);
    painter.line_segment([center - e, center + e], stroke);
}
