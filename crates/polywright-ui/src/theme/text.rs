//! The type scale: every piece of text is one of these styles.
//!
//! ```ignore
//! ui.label(Text::Title.rich("Create a project with an agent"));
//! ui.label(Text::Callout.color("Start with intent.", colors(ui).text_secondary));
//! ui.label(Text::Label.rich("Northstar panels")); // NORTHSTAR PANELS
//! ```

use eframe::egui::{Color32, FontId, RichText};

use super::fonts::{Weight, font};

/// A text style from the type scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Text {
    /// 30 Bold, tight: the start page's question, a project's name on its
    /// start page.
    Display,
    /// 22 SemiBold: page and step titles.
    Title,
    /// 16 SemiBold: card titles, the panel header, section titles.
    Headline,
    /// 14 Regular: body text.
    Body,
    /// 14 Medium: emphasis and button labels.
    BodyStrong,
    /// 13 Regular: secondary descriptions.
    Callout,
    /// 12 Regular: hints and timestamps.
    Caption,
    /// 11 SemiBold, spaced, in capitals: section labels.
    Label,
    /// 12 JetBrains Mono: tags, metadata and code.
    Mono,
    /// 11 JetBrains Mono: nav badges and tiny metadata.
    MonoSmall,
}

impl Text {
    /// Every style, largest first.
    pub const ALL: [Self; 10] = [
        Self::Display,
        Self::Title,
        Self::Headline,
        Self::Body,
        Self::BodyStrong,
        Self::Callout,
        Self::Caption,
        Self::Label,
        Self::Mono,
        Self::MonoSmall,
    ];

    /// The size, in points.
    pub fn size(self) -> f32 {
        match self {
            Self::Display => 30.0,
            Self::Title => 22.0,
            Self::Headline => 16.0,
            Self::Body | Self::BodyStrong => 14.0,
            Self::Callout => 13.0,
            Self::Caption | Self::Mono => 12.0,
            Self::Label | Self::MonoSmall => 11.0,
        }
    }

    /// The weight.
    pub fn weight(self) -> Weight {
        match self {
            Self::Display => Weight::Bold,
            Self::Title | Self::Headline | Self::Label => Weight::SemiBold,
            Self::BodyStrong => Weight::Medium,
            Self::Body | Self::Callout | Self::Caption => Weight::Regular,
            Self::Mono | Self::MonoSmall => Weight::Mono,
        }
    }

    /// Extra space between letters, in points: tighter for big type,
    /// looser for small capitals.
    pub fn letter_spacing(self) -> f32 {
        match self {
            Self::Display => -0.4,
            Self::Title => -0.2,
            Self::Label => 0.7,
            _ => 0.0,
        }
    }

    /// The line height, in points.
    pub fn line_height(self) -> f32 {
        match self {
            Self::Display => 36.0,
            Self::Title => 28.0,
            Self::Headline => 22.0,
            Self::Body | Self::BodyStrong => 20.0,
            Self::Callout => 18.0,
            Self::Caption | Self::Mono => 16.0,
            Self::Label | Self::MonoSmall => 14.0,
        }
    }

    /// The font.
    pub fn font(self) -> FontId {
        font(self.size(), self.weight())
    }

    /// `text` in this style, in the surrounding text color. A label is
    /// shown in capitals.
    pub fn rich(self, text: impl Into<String>) -> RichText {
        let text: String = text.into();
        let text = if self == Self::Label {
            text.to_uppercase()
        } else {
            text
        };
        RichText::new(text)
            .font(self.font())
            .extra_letter_spacing(self.letter_spacing())
            .line_height(Some(self.line_height()))
    }

    /// `text` in this style and `color`.
    pub fn color(self, text: impl Into<String>, color: Color32) -> RichText {
        self.rich(text).color(color)
    }
}
