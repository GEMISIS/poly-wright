//! The colors of a chart's series: eight hues in a fixed order, stepped
//! separately for each theme.
//!
//! The order is what keeps neighbouring series apart for colour-blind
//! readers, so a chart always assigns them from the first, never cycles,
//! and a series keeps its color when others come and go. Both sets were
//! checked against the theme's card fill (light `#FFFFFF`, dark `#1F2425`):
//! every hue sits in the readable lightness band with enough chroma,
//! adjacent pairs stay distinct under protanopia and deuteranopia, and every
//! dark hue clears 3:1 against the card. Three light hues (aqua, yellow and
//! magenta) sit below 3:1, so a chart always carries a legend or labels and
//! a tooltip with the numbers.
//!
//! Watermelon is not among them: it marks the primary action and the agent
//! at work, and red-adjacent bars would read as failures.

use eframe::egui::{Color32, Ui};

/// The series hues on light surfaces: blue, orange, aqua, yellow, magenta,
/// green, violet and red.
pub const LIGHT_SERIES: [Color32; 8] = [
    Color32::from_rgb(0x2A, 0x78, 0xD6),
    Color32::from_rgb(0xEB, 0x68, 0x34),
    Color32::from_rgb(0x1B, 0xAF, 0x7A),
    Color32::from_rgb(0xED, 0xA1, 0x00),
    Color32::from_rgb(0xE8, 0x7B, 0xA4),
    Color32::from_rgb(0x00, 0x83, 0x00),
    Color32::from_rgb(0x62, 0x50, 0xD6),
    Color32::from_rgb(0xE3, 0x49, 0x48),
];

/// The same hues stepped for dark surfaces.
pub const DARK_SERIES: [Color32; 8] = [
    Color32::from_rgb(0x39, 0x87, 0xE5),
    Color32::from_rgb(0xD9, 0x59, 0x26),
    Color32::from_rgb(0x19, 0x9E, 0x70),
    Color32::from_rgb(0xC9, 0x85, 0x00),
    Color32::from_rgb(0xD5, 0x51, 0x81),
    Color32::from_rgb(0x00, 0x83, 0x00),
    Color32::from_rgb(0x90, 0x85, 0xE9),
    Color32::from_rgb(0xE6, 0x67, 0x67),
];

/// The color of series `index` (from 0) in the theme `ui` paints with. A
/// chart has at most eight series; any past that repeat the last hue.
pub fn series(ui: &Ui, index: usize) -> Color32 {
    let hues = if ui.visuals().dark_mode {
        &DARK_SERIES
    } else {
        &LIGHT_SERIES
    };
    hues[index.min(hues.len() - 1)]
}
