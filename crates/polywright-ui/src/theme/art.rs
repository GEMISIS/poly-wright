//! The colors of PolyWright's painted illustrations, for both themes: the
//! desks and windows first-run setup shows. They sit beside the palette's
//! own accent, mint, sunflower and sky, which the illustrations use for
//! their bright details, so every picture stays in the brand's colors.

use eframe::egui::{Color32, Theme};

/// The colors an illustration is painted with, beyond the palette's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Art {
    /// The wall behind the desk.
    pub wall: Color32,
    /// The floor, and the wall's shaded lower part.
    pub floor: Color32,
    /// The desk's top.
    pub desk: Color32,
    /// The desk's front edge.
    pub desk_edge: Color32,
    /// The desk's legs.
    pub desk_leg: Color32,
    /// A monitor's or laptop's body.
    pub device: Color32,
    /// A device's darker parts: stands and hinges.
    pub device_shade: Color32,
    /// A screen.
    pub screen: Color32,
    /// Quiet lines of text on a screen.
    pub screen_line: Color32,
    /// A keyboard.
    pub keyboard: Color32,
    /// Paper, notes and frames.
    pub paper: Color32,
    /// A plant's darker leaves.
    pub leaf_shade: Color32,
    /// A soft shadow under things.
    pub shadow: Color32,
}

/// The dark theme's illustrations: a dim, warm room.
pub const DARK_ART: Art = Art {
    wall: Color32::from_rgb(0x22, 0x2A, 0x2C),
    floor: Color32::from_rgb(0x1A, 0x20, 0x22),
    desk: Color32::from_rgb(0x5C, 0x47, 0x3A),
    desk_edge: Color32::from_rgb(0x46, 0x36, 0x2C),
    desk_leg: Color32::from_rgb(0x38, 0x2C, 0x25),
    device: Color32::from_rgb(0x3A, 0x44, 0x46),
    device_shade: Color32::from_rgb(0x2C, 0x34, 0x36),
    screen: Color32::from_rgb(0x10, 0x16, 0x18),
    screen_line: Color32::from_rgb(0x3A, 0x48, 0x4A),
    keyboard: Color32::from_rgb(0x48, 0x53, 0x55),
    paper: Color32::from_rgb(0xE6, 0xEC, 0xEA),
    leaf_shade: Color32::from_rgb(0x1E, 0xA8, 0x7A),
    shadow: Color32::from_black_alpha(70),
};

/// The light theme's illustrations: an airy, sunlit room.
pub const LIGHT_ART: Art = Art {
    wall: Color32::from_rgb(0xE6, 0xEE, 0xEC),
    floor: Color32::from_rgb(0xD9, 0xE3, 0xE0),
    desk: Color32::from_rgb(0xE4, 0xC6, 0xA8),
    desk_edge: Color32::from_rgb(0xCF, 0xAD, 0x8C),
    desk_leg: Color32::from_rgb(0xB9, 0x97, 0x78),
    device: Color32::from_rgb(0x34, 0x3D, 0x3F),
    device_shade: Color32::from_rgb(0x56, 0x62, 0x64),
    screen: Color32::from_rgb(0x1A, 0x22, 0x24),
    screen_line: Color32::from_rgb(0x3C, 0x49, 0x4B),
    keyboard: Color32::from_rgb(0xF7, 0xFA, 0xF9),
    paper: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    leaf_shade: Color32::from_rgb(0x0B, 0x84, 0x5F),
    shadow: Color32::from_black_alpha(26),
};

/// The illustrations' colors in `theme`.
pub fn art_of(theme: Theme) -> &'static Art {
    match theme {
        Theme::Dark => &DARK_ART,
        Theme::Light => &LIGHT_ART,
    }
}
