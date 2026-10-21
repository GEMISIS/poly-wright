//! A tree row's icons: a folder, or a file by what kind it is (from its
//! extension, or the icon an item names), each tinted by kind. The host's
//! [`crate::Controls::icon`] paints them.

use egui::Color32;

use crate::theme::Theme;

/// What kind of file an icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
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
pub(crate) enum Glyph {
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
    /// The icon a tree item names, one of `TREE_ICONS`.
    pub fn named(name: &str) -> Option<Self> {
        let kind = match name {
            "folder" => return Some(Self::Folder),
            "file" => Kind::Plain,
            "file-code" => Kind::Code,
            "file-text" => Kind::Text,
            "file-data" => Kind::Data,
            "file-config" => Kind::Config,
            "file-image" => Kind::Image,
            "file-media" => Kind::Media,
            _ => return None,
        };
        Some(Self::File(kind))
    }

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

    /// Its name for [`Controls::icon`]: `folder-open` for an open folder.
    pub fn name(self, open: bool) -> &'static str {
        match self {
            Self::Folder if open => "folder-open",
            Self::Folder => "folder",
            Self::File(Kind::Plain) => "file",
            Self::File(Kind::Code) => "file-code",
            Self::File(Kind::Text) => "file-text",
            Self::File(Kind::Data) => "file-data",
            Self::File(Kind::Config) => "file-config",
            Self::File(Kind::Image) => "file-image",
            Self::File(Kind::Media) => "file-media",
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
