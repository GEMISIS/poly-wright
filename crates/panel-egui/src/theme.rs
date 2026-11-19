//! The look tokens every element draws with, so a host keeps its own
//! palette and type scale. [`Theme::dark`] and [`Theme::light`] are the
//! standalone defaults.

use egui::{Color32, FontFamily, FontId};

/// Colors, sizes and spacing for one appearance.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Body text.
    pub text: Color32,
    /// Quieter text: captions, legends, headings of tables.
    pub text_secondary: Color32,
    /// The quietest text: axis ticks, placeholders.
    pub text_tertiary: Color32,
    /// Raised surfaces: cards, tables.
    pub raised: Color32,
    /// A raised surface under the pointer.
    pub raised_hover: Color32,
    /// Inset surfaces: code, logs, picture wells.
    pub inset: Color32,
    /// Hairlines: gridlines, separators.
    pub hairline: Color32,
    /// Borders.
    pub border: Color32,
    /// The accent: selection, links, primary buttons.
    pub accent: Color32,
    /// Healthy, done.
    pub ok: Color32,
    /// Neutral information.
    pub info: Color32,
    /// Needs attention.
    pub warn: Color32,
    /// Broken.
    pub error: Color32,
    /// In progress.
    pub pending: Color32,
    /// Chart series hues, in order; they repeat past the end.
    pub series: Vec<Color32>,
    /// Corner radius of cards and wells.
    pub radius: u8,
    /// Space between neighbours that belong together (the buttons of one
    /// toolbar group, items of a list), and between stacked elements when
    /// a layout names none.
    pub gap: f32,
    /// Space between a label and the control it names.
    pub label_gap: f32,
    /// Space between the fields of a form, and between a card's title and
    /// its body.
    pub field_gap: f32,
    /// Space between groups that sit side by side (a toolbar's tools, its
    /// palette and its actions), and above a canvas.
    pub group_gap: f32,
    /// Space around a block (a card, a split, a table) and the elements
    /// stacked next to it.
    pub section_gap: f32,
    /// A card's padding.
    pub card_padding: f32,
    /// The narrowest a grid's cell gets before the grid drops a column.
    pub grid_min_cell: f32,
    /// Body text size.
    pub body_size: f32,
    /// Monospace text size.
    pub mono_size: f32,
    /// Caption text size.
    pub caption_size: f32,
    /// Heading text size.
    pub heading_size: f32,
    /// Title text size.
    pub title_size: f32,
    /// The family that draws bold text, when the host has one: bold in a
    /// document is then that weight. With none it is only brighter.
    pub strong: Option<FontFamily>,
}

impl Theme {
    /// The dark default.
    pub fn dark() -> Self {
        Self {
            text: Color32::from_rgb(0xe8, 0xe8, 0xec),
            text_secondary: Color32::from_rgb(0xa8, 0xa8, 0xb2),
            text_tertiary: Color32::from_rgb(0x78, 0x78, 0x84),
            raised: Color32::from_rgb(0x24, 0x24, 0x2a),
            raised_hover: Color32::from_rgb(0x2e, 0x2e, 0x36),
            inset: Color32::from_rgb(0x16, 0x16, 0x1a),
            hairline: Color32::from_rgb(0x34, 0x34, 0x3c),
            border: Color32::from_rgb(0x44, 0x44, 0x4e),
            accent: Color32::from_rgb(0x6e, 0x9c, 0xff),
            ok: Color32::from_rgb(0x4c, 0xc3, 0x8a),
            info: Color32::from_rgb(0x6e, 0x9c, 0xff),
            warn: Color32::from_rgb(0xf0, 0xb4, 0x4c),
            error: Color32::from_rgb(0xf0, 0x6a, 0x6a),
            pending: Color32::from_rgb(0xb0, 0x8c, 0xf0),
            series: vec![
                Color32::from_rgb(0x6e, 0x9c, 0xff),
                Color32::from_rgb(0x4c, 0xc3, 0x8a),
                Color32::from_rgb(0xf0, 0xb4, 0x4c),
                Color32::from_rgb(0xe0, 0x78, 0xc8),
                Color32::from_rgb(0x5c, 0xc8, 0xd8),
                Color32::from_rgb(0xf0, 0x6a, 0x6a),
            ],
            radius: 8,
            gap: 8.0,
            label_gap: 4.0,
            field_gap: 12.0,
            group_gap: 16.0,
            section_gap: 20.0,
            card_padding: 16.0,
            grid_min_cell: 160.0,
            body_size: 13.0,
            mono_size: 12.0,
            caption_size: 11.0,
            heading_size: 15.0,
            title_size: 19.0,
            strong: None,
        }
    }

    /// The light default.
    pub fn light() -> Self {
        Self {
            text: Color32::from_rgb(0x1c, 0x1c, 0x22),
            text_secondary: Color32::from_rgb(0x5a, 0x5a, 0x66),
            text_tertiary: Color32::from_rgb(0x8a, 0x8a, 0x96),
            raised: Color32::from_rgb(0xff, 0xff, 0xff),
            raised_hover: Color32::from_rgb(0xf2, 0xf2, 0xf6),
            inset: Color32::from_rgb(0xf4, 0xf4, 0xf7),
            hairline: Color32::from_rgb(0xe4, 0xe4, 0xea),
            border: Color32::from_rgb(0xd0, 0xd0, 0xd8),
            accent: Color32::from_rgb(0x2f, 0x6b, 0xf0),
            ok: Color32::from_rgb(0x1f, 0x9a, 0x5c),
            info: Color32::from_rgb(0x2f, 0x6b, 0xf0),
            warn: Color32::from_rgb(0xc0, 0x80, 0x10),
            error: Color32::from_rgb(0xd0, 0x3a, 0x3a),
            pending: Color32::from_rgb(0x80, 0x5a, 0xd0),
            ..Self::dark()
        }
    }

    /// The default for egui's current appearance.
    pub fn for_visuals(visuals: &egui::Visuals) -> Self {
        if visuals.dark_mode {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// The color of a status word an item carries (`status`, `state`):
    /// what is done is green, what is under way purple, what needs a look
    /// amber, what broke red, anything else quiet.
    pub fn status(&self, word: &str) -> Color32 {
        match word.to_ascii_lowercase().as_str() {
            "ready" | "ok" | "done" | "passed" | "succeeded" | "made" | "idle" => self.ok,
            "working" | "running" | "pending" | "queued" | "busy" => self.pending,
            "waiting"
            | "waiting_on_you"
            | "stale"
            | "warn"
            | "needs_review"
            | "invalid"
            | "breaks its contract" => self.warn,
            "failed" | "timed_out" | "error" | "broken" | "blocked" | "can't run" => self.error,
            "info" => self.info,
            _ => self.text_tertiary,
        }
    }

    /// Series `index`'s hue.
    pub fn series(&self, index: usize) -> Color32 {
        match self.series.len() {
            0 => self.accent,
            len => self.series[index % len],
        }
    }

    /// Proportional type at `size`.
    pub fn font(&self, size: f32) -> FontId {
        FontId::proportional(size)
    }

    /// Bold type at `size`: the host's bold family ([`Theme::strong`]),
    /// when it has one and `ctx` has its fonts; `None` when bold has no
    /// face of its own here.
    pub fn strong_font(&self, ctx: &egui::Context, size: f32) -> Option<FontId> {
        let family = self.strong.as_ref()?;
        ctx.fonts(|fonts| fonts.families().contains(family))
            .then(|| FontId::new(size, family.clone()))
    }

    /// Monospace type at the theme's mono size.
    pub fn mono(&self) -> FontId {
        FontId::monospace(self.mono_size)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

#[cfg(test)]
mod tests;
