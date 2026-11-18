//! The names one file format goes by.
//!
//! A provider may answer `audio/mp3` for what Leviath's table calls
//! `audio/mpeg`, a file name may say `.m4a` where a model said
//! `audio/x-m4a`: one format, spelled two ways. Work that keeps a file in
//! its own format (the media editor's) compares formats with
//! [`same_format`], never the spellings, so an answer is not refused for
//! its name. The spellings are data, in `formats.toml`.

use std::sync::LazyLock;

use serde::Deserialize;

/// The bundled table.
const TABLE: &str = include_str!("formats.toml");

/// One format and the names it goes by.
#[derive(Debug, Deserialize)]
struct Format {
    spellings: Vec<String>,
}

/// The table's file.
#[derive(Debug, Deserialize)]
struct Table {
    format: Vec<Format>,
}

/// The table, parsed once. It is bundled and tested, so it always parses.
static FORMATS: LazyLock<Table> =
    LazyLock::new(|| toml::from_str(TABLE).expect("formats.toml parses"));

/// The name the format of `mime` is known by: the first spelling of its
/// list, or `mime` itself in lowercase without parameters when no list
/// names it.
pub fn known_as(mime: &str) -> String {
    let essence = super::essence(mime);
    let listed = FORMATS
        .format
        .iter()
        .find(|format| format.spellings.contains(&essence));
    listed.map_or(essence, |format| format.spellings[0].clone())
}

/// Whether `a` and `b` are one file format, however each is spelled.
pub fn same_format(a: &str, b: &str) -> bool {
    known_as(a) == known_as(b)
}

#[cfg(test)]
mod tests;
