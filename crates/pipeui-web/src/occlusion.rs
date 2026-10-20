//! What covers a web view, as a pure function the UI calls each frame.
//!
//! A native webview draws above everything the UI draws, so anything the
//! user must be able to use over it has to move it away. Only interactive
//! layers do that: popups (menus, context menus, popovers, combo boxes)
//! and windows (dialogs, sheets, floating windows). Tooltips never do,
//! nor do toasts or decorations: they place themselves off web views
//! instead, so a tooltip passing over a preview never makes it jump.
//!
//! A view that is covered, partly clipped (by a scroll area) or scrolled
//! away is parked ([`Placement::Park`]): moved off-window at its size, so
//! its page keeps running and comes back without a flash or a relayout.
//! Hiding ([`Placement::Hide`]) is for a view whose page is no longer
//! shown at all, which the UI decides, not this policy.

use crate::PixelRect;
use crate::views::Placement;

/// What a layer drawn by the UI is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    /// A menu, context menu, popover or combo box: interactive, above.
    Popup,
    /// A window, dialog or sheet: interactive, above.
    Window,
    /// A tooltip: never covers a web view.
    Tooltip,
    /// A toast or notification: places itself off web views.
    Toast,
    /// Anything else (backgrounds, debug overlays).
    Other,
}

impl LayerKind {
    /// Whether a layer of this kind moves a web view it overlaps away.
    pub fn occludes(self) -> bool {
        matches!(self, Self::Popup | Self::Window)
    }
}

/// One layer the UI drew above the panels this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layer {
    /// What it is.
    pub kind: LayerKind,
    /// Where it is, in the window's physical pixels.
    pub rect: PixelRect,
}

/// Where a web view drawn at `rect`, inside the visible area `clip`, goes
/// this frame, with `layers` drawn above the panels: shown at `rect` when
/// all of it is visible and nothing interactive covers it, else parked.
pub fn place(rect: PixelRect, clip: PixelRect, layers: &[Layer]) -> Placement {
    let whole = !rect.is_empty() && rect.intersect(clip) == rect;
    let covered = layers
        .iter()
        .any(|layer| layer.kind.occludes() && layer.rect.intersects(rect));
    match whole && !covered {
        true => Placement::Show(rect),
        false => Placement::Park,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> PixelRect {
        PixelRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn only_interactive_layers_cover_a_view() {
        let view = rect(100, 100, 400, 300);
        let window = rect(0, 0, 1000, 800);
        assert_eq!(place(view, window, &[]), Placement::Show(view));
        let over = rect(150, 150, 50, 20);
        for kind in [LayerKind::Tooltip, LayerKind::Toast, LayerKind::Other] {
            let layers = [Layer { kind, rect: over }];
            assert_eq!(
                place(view, window, &layers),
                Placement::Show(view),
                "{kind:?}"
            );
        }
        for kind in [LayerKind::Popup, LayerKind::Window] {
            let layers = [Layer { kind, rect: over }];
            assert_eq!(place(view, window, &layers), Placement::Park, "{kind:?}");
        }
        // A popup beside the view leaves it alone, even touching its edge.
        let beside = [Layer {
            kind: LayerKind::Popup,
            rect: rect(500, 100, 100, 100),
        }];
        assert_eq!(place(view, window, &beside), Placement::Show(view));
    }

    #[test]
    fn a_clipped_or_scrolled_away_view_is_parked_not_resized() {
        let view = rect(100, 100, 400, 300);
        assert_eq!(place(view, rect(0, 0, 1000, 250), &[]), Placement::Park);
        assert_eq!(place(view, rect(0, 600, 1000, 200), &[]), Placement::Park);
        assert_eq!(
            place(rect(0, 0, 0, 10), rect(0, 0, 9, 9), &[]),
            Placement::Park
        );
    }
}
