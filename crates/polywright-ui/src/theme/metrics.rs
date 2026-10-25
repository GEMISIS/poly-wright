//! Spacing, radii, control heights and the shell's measurements, in points.
//!
//! Everything sits on a 4-point grid. Use these constants rather than
//! numbers, so every row lines up and every gap has the same rhythm.

/// The spacing scale.
pub mod space {
    /// 2 points: a hairline gap, such as between a label and its caption.
    pub const S2: f32 = 2.0;
    /// 4 points.
    pub const S4: f32 = 4.0;
    /// 8 points: between related items.
    pub const S8: f32 = 8.0;
    /// 12 points.
    pub const S12: f32 = 12.0;
    /// 16 points: card padding, between rows of cards.
    pub const S16: f32 = 16.0;
    /// 20 points.
    pub const S20: f32 = 20.0;
    /// 24 points: page padding, between sections.
    pub const S24: f32 = 24.0;
    /// 32 points.
    pub const S32: f32 = 32.0;
    /// 40 points.
    pub const S40: f32 = 40.0;
    /// 48 points.
    pub const S48: f32 = 48.0;
}

/// Corner radii.
pub mod radius {
    /// Tags and chips.
    pub const TAG: u8 = 5;
    /// Buttons and inputs.
    pub const CONTROL: u8 = 8;
    /// Cards and panels.
    pub const CARD: u8 = 12;
    /// Modals and popovers.
    pub const DIALOG: u8 = 16;
    /// Fully round, whatever the height.
    pub const PILL: u8 = u8::MAX;
}

/// Control heights. Everything in a row lines up on one of these.
pub mod control {
    /// Compact controls: tags rows, toolbar buttons, chips.
    pub const SMALL: f32 = 28.0;
    /// Buttons and one-line inputs.
    pub const REGULAR: f32 = 34.0;
    /// The main action of a page.
    pub const LARGE: f32 = 40.0;
    /// A nav row.
    pub const NAV_ROW: f32 = 34.0;
}

/// The project window's measurements.
pub mod shell {
    /// The toolbar's height.
    pub const TOOLBAR: f32 = 52.0;
    /// The status bar's height.
    pub const STATUS_BAR: f32 = 30.0;
    /// The nav's width on first open.
    pub const NAV_WIDTH: f32 = 236.0;
    /// The narrowest the nav can be dragged.
    pub const NAV_MIN: f32 = 200.0;
    /// The widest the nav can be dragged.
    pub const NAV_MAX: f32 = 320.0;
    /// How much of the nav's height its file browser takes on first open.
    pub const FILES_SHARE: f32 = 0.42;
    /// The least of the nav's height the file browser can be dragged to.
    pub const FILES_SHARE_MIN: f32 = 0.15;
    /// The most of the nav's height the file browser can be dragged to.
    pub const FILES_SHARE_MAX: f32 = 0.85;
    /// The drawer's width on first open.
    pub const DRAWER_WIDTH: f32 = 420.0;
    /// The narrowest the drawer can be dragged.
    pub const DRAWER_MIN: f32 = 360.0;
    /// The widest the drawer can be dragged.
    pub const DRAWER_MAX: f32 = 600.0;
    /// The narrowest window that docks the drawer beside the content; below
    /// it, the drawer floats over the content.
    pub const DOCK_DRAWER_FROM: f32 = 1100.0;
    /// How wide text-heavy pages read.
    pub const READING_WIDTH: f32 = 760.0;
    /// How wide grids of cards grow.
    pub const GRID_WIDTH: f32 = 1560.0;
    /// The smallest window, in points.
    pub const WINDOW_MIN: [f32; 2] = [900.0, 580.0];
    /// The window's size on first launch, in points.
    pub const WINDOW_DEFAULT: [f32; 2] = [1280.0, 800.0];
}

/// How long things move, in seconds.
pub mod motion {
    /// Hover and press color transitions.
    pub const HOVER: f32 = 0.12;
    /// The drawer opening or closing.
    pub const DRAWER: f32 = 0.18;
    /// One full pulse of a working status dot.
    pub const PULSE: f32 = 1.2;
    /// One sweep of a skeleton's shimmer.
    pub const SHIMMER: f32 = 1.6;
    /// One turn of a spinner.
    pub const SPIN: f32 = 0.9;
}
