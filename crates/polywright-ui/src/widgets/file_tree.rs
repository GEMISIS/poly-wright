//! One row of a tree, as the file browser draws it: indent guides, the
//! disclosure chevron of a folder, the icon (a folder, or a file tinted by
//! its kind, [`Glyph`]) and the label, over a tint under the pointer or
//! when selected.
//!
//! ```text
//! │ ▾ ▭ src            │
//! │ │  ▸ ▭ ui          │
//! │ │    ▯ main.rs     │
//! ```

use eframe::egui::{Color32, Rect, Stroke, Ui, Vec2, pos2, vec2};
use panel_egui::Theme;
use panel_egui::fit;

use crate::icons::{self, Icon};

/// How far each level is indented.
pub const INDENT: f32 = 14.0;
/// The space at the row's ends.
const PAD: f32 = 6.0;
/// An icon's square.
const ICON: f32 = 16.0;
/// The space between the parts of a row.
const GAP: f32 = 6.0;

/// What kind of file an icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Anything else.
    Plain,
    /// Source code.
    Code,
    /// Prose: Markdown, plain text.
    Text,
    /// Data: JSON, CSV.
    Data,
    /// Settings: TOML, YAML, dotfiles, lockfiles.
    Config,
    /// A picture.
    Image,
    /// Sound or video.
    Media,
}

/// A row's icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// A folder.
    Folder,
    /// A file of a kind.
    File(Kind),
}

/// Source code extensions.
const CODE: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "java", "kt", "swift", "c", "h",
    "cc", "cpp", "hpp", "cs", "rb", "php", "sh", "bash", "zsh", "fish", "lua", "scala", "dart",
    "vue", "svelte", "html", "css", "scss", "less", "sql", "ex", "exs", "zig", "hs", "ml", "clj",
    "m", "mm", "r", "jl", "wgsl", "glsl",
];
/// Prose extensions.
const TEXT: &[&str] = &["md", "markdown", "mdx", "txt", "rst", "adoc", "org", "tex"];
/// Data extensions.
const DATA: &[&str] = &[
    "json", "jsonl", "ndjson", "csv", "tsv", "xml", "parquet", "sqlite", "db", "mmd",
];
/// Settings extensions.
const CONFIG: &[&str] = &[
    "toml",
    "yaml",
    "yml",
    "ini",
    "cfg",
    "conf",
    "env",
    "lock",
    "editorconfig",
    "gitignore",
    "gitattributes",
    "properties",
    "plist",
];
/// Picture extensions.
const IMAGE: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "bmp", "tif", "tiff", "avif", "heic",
];
/// Sound and video extensions.
const MEDIA: &[&str] = &[
    "mp3", "wav", "flac", "ogg", "aac", "m4a", "mp4", "mov", "webm", "mkv", "avi",
];
/// Settings files without an extension.
const CONFIG_NAMES: &[&str] = &["dockerfile", "makefile", "justfile", "procfile"];

impl Glyph {
    /// A file's icon, by its name's extension (a dotfile's name is its
    /// extension).
    pub fn for_path(name: &str) -> Self {
        let lower = name.to_lowercase();
        let extension = lower
            .rsplit_once('.')
            .map_or("", |(_, extension)| extension);
        let kind = [
            (CODE, Kind::Code),
            (TEXT, Kind::Text),
            (DATA, Kind::Data),
            (CONFIG, Kind::Config),
            (IMAGE, Kind::Image),
            (MEDIA, Kind::Media),
        ]
        .into_iter()
        .find(|(list, _)| list.contains(&extension))
        .map(|(_, kind)| kind);
        let named = CONFIG_NAMES
            .contains(&lower.as_str())
            .then_some(Kind::Config);
        Self::File(kind.or(named).unwrap_or(Kind::Plain))
    }

    /// The shell's icon for it.
    pub fn icon(self) -> Icon {
        match self {
            Self::Folder => Icon::Folder,
            Self::File(_) => Icon::File,
        }
    }

    /// Its tint.
    pub fn tint(self, theme: &Theme) -> Color32 {
        match self {
            Self::Folder | Self::File(Kind::Plain | Kind::Text) => theme.text_secondary,
            Self::File(Kind::Code) => theme.series(4),
            Self::File(Kind::Data) => theme.warn,
            Self::File(Kind::Config) => theme.text_tertiary,
            Self::File(Kind::Image) => theme.pending,
            Self::File(Kind::Media) => theme.series(3),
        }
    }
}

/// What a row shows: its label, how deep it is, whether it is a folder,
/// and its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row<'a> {
    /// What it says.
    pub label: &'a str,
    /// How deep it is: 0 at the top.
    pub depth: usize,
    /// Whether it is a folder, with a disclosure chevron.
    pub folder: bool,
    /// Its icon.
    pub glyph: Glyph,
}

/// How a row looks this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    /// Whether it is an open folder.
    pub open: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether the pointer is over it.
    pub hovered: bool,
}

/// Paint `item` in `rect`. Whether its label was cut to fit. Its parts sit
/// on `rect`'s middle.
pub fn paint(ui: &Ui, theme: &Theme, rect: Rect, item: &Row<'_>, look: Look) -> bool {
    let painter = ui.painter();
    let band = rect.shrink2(vec2(2.0, 1.0));
    let tint = match (look.selected, look.hovered) {
        (true, _) => theme.accent.gamma_multiply(0.22),
        (false, true) => theme.raised_hover,
        (false, false) => Color32::TRANSPARENT,
    };
    painter.rect_filled(band, 4.0, tint);
    let left = rect.left() + PAD;
    let guide = Stroke::new(1.0, theme.hairline);
    for level in 0..item.depth {
        let x = (left + level as f32 * INDENT + ICON / 2.0).round() + 0.5;
        painter.vline(x, rect.y_range(), guide);
    }
    let mid = rect.center().y;
    let square = |x: f32| Rect::from_min_size(pos2(x, mid - ICON / 2.0), Vec2::splat(ICON));
    let mut x = left + item.depth as f32 * INDENT;
    if item.folder {
        let chevron = match look.open {
            true => Icon::ChevronDown,
            false => Icon::ChevronRight,
        };
        icons::paint(painter, square(x).shrink(2.0), chevron, theme.text_tertiary);
    }
    x += ICON + 2.0;
    let glyph = item.glyph;
    icons::paint(painter, square(x), glyph.icon(), glyph.tint(theme));
    x += ICON + GAP;
    let right = rect.right() - PAD;
    let (label, cut) = fit::line(ui, item.label, theme.font(theme.body_size), right - x);
    painter.galley(pos2(x, mid - label.size().y / 2.0), label, theme.text);
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_by_extension_tinted_by_kind() {
        let cases = [
            ("main.rs", Kind::Code),
            ("README.md", Kind::Text),
            ("data.JSON", Kind::Data),
            ("Cargo.toml", Kind::Config),
            (".gitignore", Kind::Config),
            ("Dockerfile", Kind::Config),
            ("logo.png", Kind::Image),
            ("take.flac", Kind::Media),
            ("notes", Kind::Plain),
            ("archive.zip", Kind::Plain),
        ];
        for (path, kind) in cases {
            assert_eq!(Glyph::for_path(path), Glyph::File(kind), "{path}");
        }
        assert_eq!(Glyph::Folder.icon(), Icon::Folder);
        assert_eq!(Glyph::File(Kind::Code).icon(), Icon::File);
        let theme = Theme::dark();
        let mut tints: Vec<Color32> = [
            Glyph::Folder,
            Glyph::File(Kind::Code),
            Glyph::File(Kind::Data),
            Glyph::File(Kind::Config),
            Glyph::File(Kind::Image),
            Glyph::File(Kind::Media),
        ]
        .iter()
        .map(|glyph| glyph.tint(&theme))
        .collect();
        tints.dedup();
        assert!(tints.len() >= 6, "{tints:?}");
    }
}
