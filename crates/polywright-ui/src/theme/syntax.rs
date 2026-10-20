//! The colors of highlighted code in the editor, for each theme.
//!
//! They come from the theme's own tokens: the monogram hues' text colors,
//! which were stepped to read on each theme's surfaces, and the text
//! colors. Watermelon is not among them, since it marks the primary
//! action and the agent at work, and neither is amber, which means "needs
//! you". Keywords take grape, types teal, calls and keys sky, strings mint,
//! numbers peach and tags rose; comments are tertiary text and operators
//! secondary.

use eframe::egui::{Color32, Ui};

use super::palette::{DARK, LIGHT, MONOGRAM_HUES};

/// The colors code is highlighted in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Syntax {
    /// Plain code.
    pub plain: Color32,
    /// Keywords.
    pub keyword: Color32,
    /// Types and lifetimes.
    pub type_name: Color32,
    /// Calls and definitions.
    pub function: Color32,
    /// Strings.
    pub string: Color32,
    /// Numbers and constants.
    pub number: Color32,
    /// Comments.
    pub comment: Color32,
    /// Operators and brackets.
    pub punctuation: Color32,
    /// Tags and selectors.
    pub tag: Color32,
    /// Attributes, keys and properties.
    pub attribute: Color32,
    /// Markdown headings.
    pub heading: Color32,
    /// Behind a find match.
    pub found: Color32,
    /// Behind the find match being shown.
    pub found_current: Color32,
    /// Behind a selection while the keyboard is elsewhere.
    pub idle_selection: Color32,
}

/// Code on dark surfaces.
pub const DARK_SYNTAX: Syntax = Syntax {
    plain: DARK.text,
    keyword: MONOGRAM_HUES[3][0].1,
    type_name: MONOGRAM_HUES[4][0].1,
    function: MONOGRAM_HUES[2][0].1,
    string: MONOGRAM_HUES[1][0].1,
    number: MONOGRAM_HUES[0][0].1,
    comment: DARK.text_tertiary,
    punctuation: DARK.text_secondary,
    tag: MONOGRAM_HUES[5][0].1,
    attribute: MONOGRAM_HUES[2][0].1,
    heading: MONOGRAM_HUES[3][0].1,
    found: DARK.warning_subtle,
    found_current: Color32::from_rgb(0x6A, 0x52, 0x1C),
    idle_selection: DARK.border,
};

/// Code on light surfaces.
pub const LIGHT_SYNTAX: Syntax = Syntax {
    plain: LIGHT.text,
    keyword: MONOGRAM_HUES[3][1].1,
    type_name: MONOGRAM_HUES[4][1].1,
    function: MONOGRAM_HUES[2][1].1,
    string: MONOGRAM_HUES[1][1].1,
    number: MONOGRAM_HUES[0][1].1,
    comment: LIGHT.text_tertiary,
    punctuation: LIGHT.text_secondary,
    tag: MONOGRAM_HUES[5][1].1,
    attribute: MONOGRAM_HUES[2][1].1,
    heading: MONOGRAM_HUES[3][1].1,
    found: LIGHT.warning_subtle,
    found_current: Color32::from_rgb(0xF6, 0xD3, 0x7E),
    idle_selection: LIGHT.hairline,
};

/// The code colors of the theme `ui` paints with.
pub fn syntax(ui: &Ui) -> &'static Syntax {
    match ui.visuals().dark_mode {
        true => &DARK_SYNTAX,
        false => &LIGHT_SYNTAX,
    }
}
