//! A project file as PolyWright's editor opens, saves and watches it, on the
//! worker (contract §17.5).
//!
//! Only the project's own files open: a path is relative, made of plain
//! names, never inside `.git`, and stays inside the project once symbolic
//! links are followed. A file of at most [`MAX_EDIT_BYTES`] that is UTF-8
//! text opens to edit. A larger one opens read-only, showing its first
//! [`HEAD_BYTES`]. A file that is not text (or is empty) and whose
//! extension names a picture, sound or video ([`MediaKind::of`]) opens to
//! be seen and heard; any other file that is not text opens as a note. Text is handed to
//! the editor with `\n` line ends; a file that used `\r\n` is written back
//! with them.

use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::files::write_atomic;

/// The largest file the editor changes, in bytes.
pub const MAX_EDIT_BYTES: u64 = 2 * 1024 * 1024;

/// How much of a file too large to edit the editor shows, read-only, in
/// bytes.
pub const HEAD_BYTES: usize = 256 * 1024;

/// How much of a file's start is looked at to tell text from binary.
const SNIFF_BYTES: usize = 8 * 1024;

/// What a project file holds, as the editor shows it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FileContent {
    /// Text the editor can change, with `\n` line ends.
    Text(String),
    /// Text too large to change here: its size in bytes, and its first part,
    /// shown read-only.
    TooLarge {
        /// Its size, in bytes.
        size: u64,
        /// Its first [`HEAD_BYTES`] at most, cut at a line end.
        head: String,
    },
    /// Not text, and not a picture, sound or video PolyWright shows: its
    /// size in bytes.
    Binary {
        /// Its size, in bytes.
        size: u64,
    },
    /// A picture, sound or video, by its name: its size in bytes and what
    /// it is. Its pixels and its length are read apart, off the UI thread
    /// ([`crate::Command::LoadFileMedia`]).
    Media {
        /// Its size, in bytes.
        size: u64,
        /// What it is.
        media: MediaKind,
    },
    /// Not there: removed since it was opened.
    Missing,
}

/// The pictures, sounds and videos the editor shows, by extension: the
/// pictures the worker decodes, the sounds it reads the length and
/// loudness of, and the videos it reads frames of.
pub const MEDIA: [(&str, MediaKind, &str); 16] = [
    ("png", MediaKind::Picture, "image/png"),
    ("jpg", MediaKind::Picture, "image/jpeg"),
    ("jpeg", MediaKind::Picture, "image/jpeg"),
    ("gif", MediaKind::Picture, "image/gif"),
    ("webp", MediaKind::Picture, "image/webp"),
    ("wav", MediaKind::Sound, "audio/wav"),
    ("wave", MediaKind::Sound, "audio/wav"),
    ("mp3", MediaKind::Sound, "audio/mpeg"),
    ("flac", MediaKind::Sound, "audio/flac"),
    ("ogg", MediaKind::Sound, "audio/ogg"),
    ("oga", MediaKind::Sound, "audio/ogg"),
    ("aac", MediaKind::Sound, "audio/aac"),
    ("m4a", MediaKind::Sound, "audio/mp4"),
    ("mp4", MediaKind::Video, "video/mp4"),
    ("m4v", MediaKind::Video, "video/mp4"),
    ("mov", MediaKind::Video, "video/quicktime"),
];

/// What a picture, sound or video file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    /// A picture.
    Picture,
    /// A sound.
    Sound,
    /// A video.
    Video,
}

impl MediaKind {
    /// What the file at `path` is by its extension, in any letter case,
    /// with its media type (`image/png`); `None` for a file the editor
    /// doesn't show as a picture, sound or video.
    pub fn of(path: &str) -> Option<(Self, &'static str)> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let (_, extension) = name.rsplit_once('.')?;
        let extension = extension.to_ascii_lowercase();
        MEDIA
            .iter()
            .find(|(known, _, _)| *known == extension)
            .map(|(_, kind, mime)| (*kind, *mime))
    }

    /// What it is called in a sentence: `picture`, `sound` or `video`.
    pub fn noun(self) -> &'static str {
        match self {
            Self::Picture => "picture",
            Self::Sound => "sound",
            Self::Video => "video",
        }
    }
}

/// A file as it was read: what it holds, and whether its lines ended in
/// `\r\n`, so a save writes them back that way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// What it holds.
    pub content: FileContent,
    /// Whether its lines end in `\r\n`.
    pub crlf: bool,
}

/// A file's modification time (where the system keeps one) and size, or
/// `None` when it is not there. Two looks with the same stamp read the same
/// file, so a watcher reads only what changed.
pub type Stamp = Option<(Option<SystemTime>, u64)>;

/// Why `path` is not a project file the editor opens, or `None` when it is:
/// relative, `/`-separated plain names, and none of them `.git` in any
/// letter case.
pub fn refusal(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return Some("No file was named.".to_owned());
    }
    let relative = Path::new(path);
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
        || path.contains('\\')
    {
        return Some(format!("{path} isn't a file inside the project."));
    }
    if in_git(relative) {
        return Some(in_git_refusal(path));
    }
    None
}

/// Whether one of `relative`'s parts is `.git`, in any letter case, since
/// macOS and Windows ignore it: `.GIT/hooks` is `.git/hooks` there.
pub(crate) fn in_git(relative: &Path) -> bool {
    relative
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
}

/// Why `path`, inside `.git`, is refused.
pub(crate) fn in_git_refusal(path: &str) -> String {
    format!("{path} is inside .git, which belongs to version control.")
}

/// Read `path` in the project at `root` for the editor.
///
/// # Errors
///
/// Why it can't be opened, in words the user can act on: a path the editor
/// refuses ([`refusal`]), one that leads outside the project, a folder, or
/// a file that can't be read. A file that is not there is not an error: it
/// reads as [`FileContent::Missing`].
pub fn read(root: &Path, path: &str) -> Result<Opened, String> {
    let full = located(root, path)?;
    let size = match std::fs::metadata(&full) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Opened {
                content: FileContent::Missing,
                crlf: false,
            });
        }
        Err(error) => return Err(cannot_read(path, &error)),
    };
    let limit = match size > MAX_EDIT_BYTES {
        true => HEAD_BYTES as u64,
        false => MAX_EDIT_BYTES,
    };
    let mut bytes = Vec::new();
    std::fs::File::open(&full)
        .and_then(|file| file.take(limit).read_to_end(&mut bytes))
        .map_err(|error| cannot_read(path, &error))?;
    Ok(media_or(path, content(bytes, size), size))
}

/// `opened`, the file `path` of `size` bytes as its bytes read: the
/// picture, sound or video its name says when it is not text, or when it
/// is empty (one not made yet). Text opens as text whatever its name, such
/// as a large-file pointer named `hero.png`.
fn media_or(path: &str, opened: Opened, size: u64) -> Opened {
    let Some((media, _)) = MediaKind::of(path) else {
        return opened;
    };
    match (&opened.content, size) {
        (FileContent::Binary { .. }, _) | (_, 0) => Opened {
            content: FileContent::Media { size, media },
            crlf: false,
        },
        _ => opened,
    }
}

/// What `bytes`, the start of a file `size` bytes long (all of it when it
/// is at most [`MAX_EDIT_BYTES`]), hold.
fn content(mut bytes: Vec<u8>, size: u64) -> Opened {
    let sniffed = bytes.get(..SNIFF_BYTES.min(bytes.len())).unwrap_or(&[]);
    if sniffed.contains(&0) {
        return binary(size);
    }
    if size > MAX_EDIT_BYTES {
        bytes.truncate(HEAD_BYTES);
        let end = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(bytes.len(), |at| at + 1);
        bytes.truncate(end);
        let head = String::from_utf8_lossy(&bytes);
        let crlf = head.contains("\r\n");
        return Opened {
            content: FileContent::TooLarge {
                size,
                head: head.replace("\r\n", "\n"),
            },
            crlf,
        };
    }
    match String::from_utf8(bytes) {
        Ok(text) => Opened {
            crlf: text.contains("\r\n"),
            content: FileContent::Text(text.replace("\r\n", "\n")),
        },
        Err(_) => binary(size),
    }
}

/// A file that is not text.
fn binary(size: u64) -> Opened {
    Opened {
        content: FileContent::Binary { size },
        crlf: false,
    }
}

/// Write `text` to `path` in the project at `root`, all at once, with
/// `\r\n` line ends when `crlf`. A file that is a link inside the project is
/// written where it leads.
///
/// # Errors
///
/// Why it couldn't be saved: a path the editor refuses, one that leads
/// outside the project, or a write that failed.
pub fn write(root: &Path, path: &str, text: &str, crlf: bool) -> Result<(), String> {
    let full = located(root, path)?;
    let contents = match crlf {
        true => text.replace('\n', "\r\n"),
        false => text.to_owned(),
    };
    write_atomic(&full, contents.as_bytes())
        .map_err(|error| format!("Couldn't save {path}: {error}."))
}

/// The stamp of `path` in the project at `root`.
pub fn stamp(root: &Path, path: &str) -> Stamp {
    let metadata = std::fs::metadata(root.join(path)).ok()?;
    Some((metadata.modified().ok(), metadata.len()))
}

/// Where `path` is in the project at `root`, following links, when it is a
/// file the editor opens there: its real path, or, for a file that isn't
/// there, the path it would have under the real folder that would hold it.
fn located(root: &Path, path: &str) -> Result<PathBuf, String> {
    if let Some(why) = refusal(path) {
        return Err(why);
    }
    let root = dunce::canonicalize(root).map_err(|e| format!("The project can't be read: {e}."))?;
    let joined = root.join(path);
    // The deepest part of the path that is there, followed through links,
    // then the rest of it as named.
    let mut existing = joined.as_path();
    let mut rest = Vec::new();
    let real = loop {
        match dunce::canonicalize(existing) {
            Ok(real) => break real,
            Err(_) => {
                rest.push(existing.file_name().unwrap_or_default().to_owned());
                existing = existing.parent().unwrap_or(&root);
            }
        }
    };
    if !real.starts_with(&root) {
        return Err(format!("{path} leads outside the project."));
    }
    // A link may lead into .git, which the path itself does not name.
    if real.strip_prefix(&root).is_ok_and(in_git) {
        return Err(in_git_refusal(path));
    }
    if rest.is_empty() && real.is_dir() {
        return Err(format!("{path} is a folder."));
    }
    Ok(rest.iter().rev().fold(real, |path, part| path.join(part)))
}

/// The bytes of `path` in the project at `root`, for a panel's picture: the
/// same paths the editor opens, at most `max` bytes. `None` when the file
/// is not there.
///
/// # Errors
///
/// Why it can't be read: a path refused, one leading outside the project,
/// a folder, a file larger than `max`, or a read that failed.
pub fn read_bytes(root: &Path, path: &str, max: u64) -> Result<Option<Vec<u8>>, String> {
    let full = located(root, path)?;
    let size = match std::fs::metadata(&full) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(cannot_read(path, &error)),
    };
    if size > max {
        return Err(format!(
            "{path} is {} MB, more than the {} MB a picture may be.",
            size.div_ceil(1024 * 1024),
            max / (1024 * 1024)
        ));
    }
    std::fs::read(&full)
        .map(Some)
        .map_err(|error| cannot_read(path, &error))
}

/// A picture decoded for a panel: its size in pixels and its pixels, four
/// bytes each (red, green, blue, alpha), row by row.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// Its width, in pixels.
    pub width: u32,
    /// Its height, in pixels.
    pub height: u32,
    /// Its pixels, shared so the picture is cheap to hand on.
    pub rgba: Arc<[u8]>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

/// What came of loading a panel's picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PictureLoad {
    /// It was decoded.
    Ready(Picture),
    /// There is no such file.
    Missing,
    /// It could not be read or decoded: why, in words for the user.
    Failed(String),
}

/// Why `path` couldn't be read.
fn cannot_read(path: &str, error: &io::Error) -> String {
    format!("Couldn't read {path}: {error}.")
}

/// `path` inside the project at `root`, following links, or why not: one
/// that leads outside the project, or into `.git` in any letter case, is
/// refused.
///
/// # Errors
///
/// Why `path` is not a place in the project: the project or the path can't
/// be read, or it leads outside the project or into `.git`.
pub fn contained(root: &Path, path: &str) -> Result<PathBuf, String> {
    let root = dunce::canonicalize(root).map_err(|e| format!("the project can't be read: {e}"))?;
    let full = dunce::canonicalize(root.join(path)).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => format!("{path} doesn't exist"),
        _ => format!("{path} can't be read: {e}"),
    })?;
    match full.strip_prefix(&root).ok().map(in_git) {
        Some(false) => Ok(full),
        Some(true) => Err(in_git_refusal(path)),
        None => Err(format!("{path} leads outside the project")),
    }
}

#[cfg(test)]
mod tests;
