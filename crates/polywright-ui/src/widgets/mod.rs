//! Every interactive control in the shell, and the small display pieces
//! that sit beside them.
//!
//! Controls are built only through this module (the ast-grep rule
//! `ui-controls-via-widgets` bans raw egui controls elsewhere), so each one
//! behaves the same way:
//!
//! - it has a name for screen readers and tests;
//! - it shows hover, press and keyboard focus (an accent ring outside it),
//!   easing between states over [`crate::theme::motion::HOVER`];
//! - the pointer becomes a hand over it;
//! - it draws only from the theme's tokens;
//! - it plays no sound. Routine interactions are silent; only the shell's
//!   background-finish chime makes a sound.
//!
//! | Module | Components |
//! |---|---|
//! | [`button`] | [`Button`], [`icon_button`], [`IconButton`], [`link`], [`text_link`], [`menu_item`], [`menu_item_keys`] |
//! | [`code`] | [`CodeEditor`] |
//! | [`fade`] | [`edge_fade`], [`scroll_with_cue`] |
//! | [`field`] | [`text_field`], [`compact_field`], [`secret_field`], [`search_field`], [`search_field_sized`], [`text_area`], [`TextArea`] |
//! | [`choice`] | [`toggle`], [`switch`], [`checkbox`], [`segmented`], [`segmented_with`], [`chip`], [`slider`] |
//! | [`indicator`] | [`tag`], [`status_dot`], [`status_pill`], [`spinner`], [`skeleton`], [`monogram`], [`progress_ring`], [`progress_row`], [`ProgressRow`], [`step_list`] |
//! | [`layout`] | [`card`], [`section_label`], [`page_header`], [`key_value`], [`empty_state`], [`breadcrumb`], [`disclosure`], [`divider`] |
//! | [`mod@banner`] | [`banner()`], [`Banner`]: a calm notice in a sentence, wrapping under its icon, with Details |
//! | [`nav`] | [`nav_row`] |
//! | [`sidebar`] | [`section_header`], [`splitter`], [`file_row`] |
//! | [`live`] | [`agent_pill`], [`sparkline`], [`add_tile`] |
//! | [`menu`] | [`more_menu`], [`pick_menu`], [`context_menu`], [`confirm_popover`], [`confirm_popover_end`], [`confirm_popover_keep`], [`confirm_popover_keep_start`] |
//! | [`option`] | [`option_row`], [`warned_option_row`] |
//! | [`picture`] | [`picture_choice`] |
//! | [`menu_bar`](mod@menu_bar) | [`menu_bar()`], [`menu_title`], [`menu_entry`], [`submenu`] |
//! | [`close`] | [`dialog_close`], [`CloseStyle`] |
//! | [`split`] | [`SplitButton`], [`warning_link`] |
//! | [`template`] | [`TemplateEditor`]: a prompt template with its tags lit, a live preview and name completion |
//! | [`toast`](mod@toast) | [`toast()`] |
//! | [`progress`] | [`progress_bar`], [`progress_dots`] |
//! | [`file_tree`] | a file browser's row: [`file_tree::paint`], [`file_tree::Glyph`] |
//! | [`tree`](mod@tree) | [`tree_row`], [`TreeRow`]: a row of a tree with its guides and chevron |

pub mod banner;
pub mod button;
pub mod choice;
pub mod close;
pub mod code;
pub mod fade;
pub mod field;
pub mod file_tree;
pub(crate) mod fit;
pub mod indicator;
pub mod layout;
pub mod live;
pub mod menu;
pub mod menu_bar;
pub mod nav;
pub mod option;
pub mod picture;
pub mod progress;
pub mod sidebar;
pub mod split;
pub mod template;
pub mod toast;
pub mod tree;

use eframe::egui::{Color32, CornerRadius, CursorIcon, Rect, Response, Stroke, StrokeKind, Ui};

use crate::theme::{colors, control, motion};

pub use banner::{Banner, banner};
pub use button::{
    Button, IconButton, Variant, icon_button, link, menu_item, menu_item_keys, text_link,
};
pub use choice::{
    Segment, SegmentNote, checkbox, chip, radio, segmented, segmented_with, slider, switch, toggle,
};
pub use close::{CloseStyle, dialog_close};
pub use code::{CodeEditor, CodeOutput};
pub use fade::{edge_fade, scroll_with_cue};
pub use field::{
    TextArea, TextAreaOutput, compact_field, search_field, search_field_sized, secret_field,
    text_area, text_field,
};
pub use indicator::{
    AgentStatus, ProgressOutput, ProgressRow, ProgressState, monogram, progress_ring, progress_row,
    skeleton, spinner, status_dot, status_pill, step_list, tag, tag_width,
};
pub use layout::{
    CardOpts, Header, breadcrumb, card, disclosure, divider, empty_state, key_value, page_header,
    section_label,
};
pub use live::{AgentPill, add_tile, agent_pill, sparkline};
pub use menu::{
    Confirm, confirm_popover, confirm_popover_end, confirm_popover_keep,
    confirm_popover_keep_start, context_menu, more_menu, pick_menu,
};
pub use menu_bar::{MenuEntry, menu_bar, menu_entry, menu_title, submenu};
pub use nav::{NavItem, NavState, nav_row};
pub use option::{option_row, warned_option_row};
pub use picture::{Picture, picture_choice};
pub use progress::{progress_bar, progress_dots};
pub use sidebar::{FILE_ROW, FileRow, SECTION_HEADER, file_row, section_header, splitter};
pub use split::{SplitButton, SplitOutput, warning_link};
pub use template::{PREVIEW, TemplateEditor, TemplateOutput};
pub use toast::toast;
pub use tree::{TreeRow, tree_row};

/// How big a control is. Everything in a row lines up on one of these
/// heights.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Size {
    /// 28 points: toolbars, chips, dense rows.
    Small,
    /// 34 points: the default.
    #[default]
    Regular,
    /// 40 points: a page's main action.
    Large,
}

impl Size {
    /// The control's height.
    pub fn height(self) -> f32 {
        match self {
            Self::Small => control::SMALL,
            Self::Regular => control::REGULAR,
            Self::Large => control::LARGE,
        }
    }

    /// The space between a label and the control's sides.
    pub fn padding(self) -> f32 {
        match self {
            Self::Small => 10.0,
            Self::Regular => 14.0,
            Self::Large => 18.0,
        }
    }

    /// An icon's side inside the control.
    pub fn icon(self) -> f32 {
        match self {
            Self::Small => 14.0,
            Self::Regular | Self::Large => 16.0,
        }
    }
}

/// How far a control has eased into its hover and press states, each from
/// 0 to 1, for blending colors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ease {
    /// Under the pointer.
    pub(crate) hover: f32,
    /// Being pressed.
    pub(crate) press: f32,
}

/// How far `response`'s control has eased into hover and press.
pub(crate) fn ease(ui: &Ui, response: &Response) -> Ease {
    let ctx = ui.ctx();
    let hovered = response.hovered() && ui.is_enabled();
    Ease {
        hover: ctx.animate_bool_with_time(response.id.with("hover"), hovered, motion::HOVER),
        press: ctx.animate_bool_with_time(
            response.id.with("press"),
            response.is_pointer_button_down_on(),
            motion::HOVER,
        ),
    }
}

/// Blend from `rest` through `hover` to `press`.
pub(crate) fn blend(ease: Ease, rest: Color32, hover: Color32, press: Color32) -> Color32 {
    rest.lerp_to_gamma(hover, ease.hover)
        .lerp_to_gamma(press, ease.press)
}

/// The keyboard focus ring: the accent at 55%, 2 points wide, 2 points
/// outside `rect`. Drawn only while the control has keyboard focus.
pub(crate) fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: CornerRadius) {
    if response.has_focus() {
        let color = colors(ui).accent.gamma_multiply(0.55);
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius + 2,
            Stroke::new(2.0, color),
            StrokeKind::Outside,
        );
    }
}

/// The pointing hand over an enabled control.
pub(crate) fn hand(ui: &Ui, response: Response) -> Response {
    if ui.is_enabled() {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

#[cfg(test)]
pub(crate) mod tests;
