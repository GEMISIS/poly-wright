//! The ways a document's text is laid out where it is read: its `format`.
//!
//! A format is a name and what draws a text in it ([`TextFormat`]).
//! Markdown, plain text and a screenplay are built in ([`BUILTIN`], the
//! ids the catalog takes: [`panel_spec::catalog::TEXT_FORMATS`]). A format
//! is a property of long text, not of what a project is about: subtitles,
//! lyrics or citations are each one more row here, or one a host adds
//! while it starts ([`register`]), and every document can then be read in
//! it.

use std::sync::OnceLock;

use egui::Ui;
use egui::mutex::RwLock;

use crate::view::ViewCx;

/// One way a document's text is laid out.
#[derive(Debug, Clone, Copy)]
pub struct TextFormat {
    /// What a document's `format` names it by.
    pub id: &'static str,
    /// What it is called where a person chooses one.
    pub said: &'static str,
    /// Whether it is written in a fixed-width face: one whose lines are
    /// told apart by where they stand.
    pub mono: bool,
    /// Draws a text in it, where the text is read, for the view whose
    /// context it is given (its look, its host, an id of its own).
    pub draw: fn(&mut Ui, &ViewCx<'_>, &str),
}

/// The formats every document can be read in, the default first.
pub const BUILTIN: [TextFormat; 3] = [
    TextFormat {
        id: "markdown",
        said: "Markdown",
        mono: false,
        draw: markdown,
    },
    TextFormat {
        id: "plain",
        said: "Plain text",
        mono: false,
        draw: plain,
    },
    TextFormat {
        id: "screenplay",
        said: "Screenplay",
        mono: true,
        draw: screenplay,
    },
];

/// Markdown, drawn.
fn markdown(ui: &mut Ui, cx: &ViewCx<'_>, text: &str) {
    super::markdown(ui, cx.theme, text);
}

/// Text as written, wrapped.
fn plain(ui: &mut Ui, cx: &ViewCx<'_>, text: &str) {
    super::plain(ui, cx.theme, text);
}

/// Plain screenplay text, laid out as a script page
/// ([`crate::screenplay`]).
fn screenplay(ui: &mut Ui, cx: &ViewCx<'_>, text: &str) {
    super::script::screenplay(ui, cx.theme, text);
}

/// The formats a host added ([`register`]).
static ADDED: OnceLock<RwLock<Vec<TextFormat>>> = OnceLock::new();

/// The formats a host added, to read or to add to.
fn added() -> &'static RwLock<Vec<TextFormat>> {
    ADDED.get_or_init(RwLock::default)
}

/// Add `format` to the ones a document can be read in, in place of one of
/// the same id (a built-in one too). For a host to call while it starts,
/// before a panel is drawn.
pub fn register(format: TextFormat) {
    let mut formats = added().write();
    formats.retain(|known| known.id != format.id);
    formats.push(format);
}

/// The format `id` names: one a host added, else a built-in one.
pub fn named(id: &str) -> Option<TextFormat> {
    let own = added().read().iter().find(|known| known.id == id).copied();
    own.or_else(|| BUILTIN.iter().find(|known| known.id == id).copied())
}

/// The format a document is read in when its `format` is `id`: the one it
/// names, else the default (Markdown), for none and for one nobody added.
pub fn of(id: Option<&str>) -> TextFormat {
    id.and_then(named).unwrap_or(BUILTIN[0])
}

/// Every format's id: the built-in ones, then what a host added.
pub fn ids() -> Vec<&'static str> {
    let mut ids: Vec<&str> = BUILTIN.iter().map(|format| format.id).collect();
    for format in added().read().iter() {
        if !ids.contains(&format.id) {
            ids.push(format.id);
        }
    }
    ids
}

#[cfg(test)]
mod tests;
