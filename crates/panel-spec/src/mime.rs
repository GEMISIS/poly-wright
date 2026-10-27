//! Media types: what an asset is ([`Mime`]) and what a component, pack or
//! transform accepts ([`MimePattern`]).
//!
//! A [`Mime`] is always concrete and normalized: type, subtype, structured
//! suffix and parameter names are lowercase, parameters are sorted, and the
//! default `charset=utf-8` of a `text/*` type is dropped (so `text/plain`
//! and `text/plain; charset=UTF-8` are equal, and [`Mime::charset`] still
//! answers `utf-8`).
//!
//! A [`MimePattern`] is `*/*`, `type/*` or a concrete type. Matching
//! ignores the `schema` parameter: whether two schemas fit is a separate,
//! structural check. An accepted type with no suffix also matches a
//! producer whose suffix names it, so an accepted `application/json` takes
//! `application/vnd.pipeui.table+json`. [`MimePattern::covers`] says
//! whether one pattern takes everything another does.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// The parameter that names a schema in the panel's `schemas`:
/// `application/json; schema=history`.
pub const SCHEMA_PARAM: &str = "schema";

/// The parameter that names a text encoding.
pub const CHARSET_PARAM: &str = "charset";

/// The charset every `text/*` type has unless it says otherwise.
pub const DEFAULT_CHARSET: &str = "utf-8";

/// Why a string is not a media type or pattern, worded for an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MimeError(pub String);

impl fmt::Display for MimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MimeError {}

/// A concrete, normalized media type such as
/// `application/vnd.pipeui.table+json; schema=failures`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Mime {
    /// `application` in `application/json`; never `*`.
    ty: String,
    /// `vnd.pipeui.table` in `application/vnd.pipeui.table+json`.
    subtype: String,
    /// `json` in `application/vnd.pipeui.table+json`.
    suffix: Option<String>,
    /// Lowercase names; values as written (charset lowercased).
    params: BTreeMap<String, String>,
}

impl Mime {
    /// Parse and normalize `text`.
    pub fn parse(text: &str) -> Result<Self, MimeError> {
        let (essence, params) = split_params(text)?;
        let (ty, subtype) = essence
            .split_once('/')
            .ok_or_else(|| bad(text, "it has no \"/\" between type and subtype"))?;
        if ty == "*" || subtype == "*" {
            return Err(bad(
                text,
                "a port carries a concrete type; \"*\" belongs only in what a port accepts",
            ));
        }
        Self::build(text, ty, subtype, params)
    }

    /// Build from parts already split, checking each.
    fn build(
        text: &str,
        ty: &str,
        subtype: &str,
        params: BTreeMap<String, String>,
    ) -> Result<Self, MimeError> {
        if !is_token(ty) || !is_token(subtype) {
            return Err(bad(
                text,
                "type and subtype must be non-empty runs of letters, digits and !#$&-^_.+",
            ));
        }
        let ty = ty.to_ascii_lowercase();
        let subtype = subtype.to_ascii_lowercase();
        let (subtype, suffix) = match subtype.rsplit_once('+') {
            Some((head, tail)) if !head.is_empty() && !tail.is_empty() => {
                (head.to_owned(), Some(tail.to_owned()))
            }
            Some(_) => return Err(bad(text, "a \"+\" suffix needs a name on both sides")),
            None => (subtype, None),
        };
        let params = drop_default_charset(&ty, params);
        Ok(Self {
            ty,
            subtype,
            suffix,
            params,
        })
    }

    /// A type from parts known to be valid and lowercase (crate constants).
    pub(crate) fn known(ty: &str, subtype: &str, suffix: Option<&str>) -> Self {
        Self {
            ty: ty.to_owned(),
            subtype: subtype.to_owned(),
            suffix: suffix.map(str::to_owned),
            params: BTreeMap::new(),
        }
    }

    /// `text/plain`.
    pub fn text_plain() -> Self {
        Self::known("text", "plain", None)
    }

    /// `application/json`.
    pub fn json() -> Self {
        Self::known("application", "json", None)
    }

    /// `application/octet-stream`.
    pub fn octet_stream() -> Self {
        Self::known("application", "octet-stream", None)
    }

    /// The top-level type: `application`.
    pub fn ty(&self) -> &str {
        &self.ty
    }

    /// The subtype without its suffix: `vnd.pipeui.table`.
    pub fn subtype(&self) -> &str {
        &self.subtype
    }

    /// The structured suffix: `json` in `...+json`.
    pub fn suffix(&self) -> Option<&str> {
        self.suffix.as_deref()
    }

    /// Every parameter, sorted by name.
    pub fn params(&self) -> &BTreeMap<String, String> {
        &self.params
    }

    /// One parameter's value.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.get(name).map(String::as_str)
    }

    /// The `schema` parameter: a name in the panel's `schemas`.
    pub fn schema(&self) -> Option<&str> {
        self.param(SCHEMA_PARAM)
    }

    /// The text encoding: the `charset` parameter, or `utf-8` for `text/*`.
    pub fn charset(&self) -> Option<&str> {
        self.param(CHARSET_PARAM)
            .or_else(|| (self.ty == "text").then_some(DEFAULT_CHARSET))
    }

    /// `type/subtype[+suffix]`, without parameters.
    pub fn essence(&self) -> String {
        match &self.suffix {
            Some(suffix) => format!("{}/{}+{suffix}", self.ty, self.subtype),
            None => format!("{}/{}", self.ty, self.subtype),
        }
    }

    /// This type with `name` set to `value` (normalized as parsing would).
    pub fn with_param(&self, name: &str, value: &str) -> Self {
        let mut params = self.params.clone();
        params.insert(name.to_ascii_lowercase(), value.to_owned());
        Self {
            params: drop_default_charset(&self.ty, normalize_charset(params)),
            ..self.clone()
        }
    }

    /// This type with no parameters.
    pub fn without_params(&self) -> Self {
        Self {
            params: BTreeMap::new(),
            ..self.clone()
        }
    }

    /// Whether the bytes are JSON: `application/json` or any `+json` type.
    pub fn is_json(&self) -> bool {
        (self.ty == "application" && self.subtype == "json") || self.suffix() == Some("json")
    }

    /// Whether the bytes are text a person can read: `text/*` or JSON.
    pub fn is_text(&self) -> bool {
        self.ty == "text" || self.is_json()
    }

    /// Whether the bytes are binary media no text tool reads: images (but
    /// SVG), audio, video, fonts, binary models, and opaque application
    /// data such as `application/octet-stream`.
    pub fn is_binary(&self) -> bool {
        if self.is_text() || self.suffix() == Some("xml") {
            return false;
        }
        match self.ty.as_str() {
            "image" | "audio" | "video" | "font" => true,
            "model" => self.subtype != "obj",
            "application" => matches!(
                self.subtype.as_str(),
                "octet-stream" | "wasm" | "pdf" | "zip" | "gzip"
            ),
            _ => false,
        }
    }

    /// Whether `bytes` start as this type's files do, for the binary types
    /// with a well-known signature (PNG, JPEG, GIF, WebP, WAV, FLAC, Ogg,
    /// glTF binary, PDF, WASM); any bytes fit any other type.
    pub fn signature_fits(&self, bytes: &[u8]) -> bool {
        let riff = |kind: &[u8]| bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(kind);
        match self.essence().as_str() {
            "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
            "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
            "image/webp" => riff(b"WEBP"),
            "audio/wav" => riff(b"WAVE"),
            "audio/flac" => bytes.starts_with(b"fLaC"),
            "audio/ogg" => bytes.starts_with(b"OggS"),
            "model/gltf-binary" => bytes.starts_with(b"glTF"),
            "application/pdf" => bytes.starts_with(b"%PDF-"),
            "application/wasm" => bytes.starts_with(b"\0asm"),
            _ => true,
        }
    }

    /// The type a file's extension implies, `application/octet-stream` for
    /// an unknown one. Lowercases the extension.
    pub fn for_path(path: &str) -> Self {
        let ext = path
            .rsplit_once('/')
            .map_or(path, |(_, name)| name)
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let (ty, subtype, suffix) = match ext.as_str() {
            "json" => ("application", "json", None),
            "md" | "markdown" => ("text", "markdown", None),
            "txt" | "log" => ("text", "plain", None),
            "csv" => ("text", "csv", None),
            "html" | "htm" => ("text", "html", None),
            "css" => ("text", "css", None),
            "js" | "mjs" => ("text", "javascript", None),
            "yaml" | "yml" => ("application", "yaml", None),
            "toml" => ("application", "toml", None),
            "xml" => ("application", "xml", None),
            "wasm" => ("application", "wasm", None),
            "svg" => ("image", "svg", Some("xml")),
            "png" => ("image", "png", None),
            "jpg" | "jpeg" => ("image", "jpeg", None),
            "gif" => ("image", "gif", None),
            "webp" => ("image", "webp", None),
            "mp4" | "m4v" => ("video", "mp4", None),
            "webm" => ("video", "webm", None),
            "mov" => ("video", "quicktime", None),
            "mp3" => ("audio", "mpeg", None),
            "wav" => ("audio", "wav", None),
            "flac" => ("audio", "flac", None),
            "ogg" | "oga" => ("audio", "ogg", None),
            "aac" => ("audio", "aac", None),
            "m4a" => ("audio", "mp4", None),
            "glb" => ("model", "gltf-binary", None),
            "gltf" => ("model", "gltf", Some("json")),
            "obj" => ("model", "obj", None),
            "stl" => ("model", "stl", None),
            _ => ("application", "octet-stream", None),
        };
        Self::known(ty, subtype, suffix)
    }
}

impl fmt::Display for Mime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format!("{}{}", self.essence(), params_text(&self.params)))
    }
}

impl FromStr for Mime {
    type Err = MimeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl TryFrom<String> for Mime {
    type Error = MimeError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<Mime> for String {
    fn from(mime: Mime) -> Self {
        mime.to_string()
    }
}

/// What a port accepts: `*/*`, `type/*`, or a concrete type.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum MimePattern {
    /// `*/*`: anything.
    Any,
    /// `text/*`: any subtype of this lowercase type.
    Type(String),
    /// A concrete type; see [`MimePattern::matches`].
    Exact(Mime),
}

impl MimePattern {
    /// Parse `text`: `*/*`, `type/*` or a media type.
    pub fn parse(text: &str) -> Result<Self, MimeError> {
        let (essence, params) = split_params(text)?;
        match essence.split_once('/') {
            Some(("*", "*")) if params.is_empty() => Ok(Self::Any),
            Some((ty, "*")) if is_token(ty) && params.is_empty() => {
                Ok(Self::Type(ty.to_ascii_lowercase()))
            }
            Some(("*", _)) | Some((_, "*")) => Err(bad(
                text,
                "a wildcard is \"*/*\" or \"type/*\", with no parameters",
            )),
            _ => Mime::parse(text).map(Self::Exact),
        }
    }

    /// Whether a port that accepts this takes `mime`.
    ///
    /// An exact pattern matches when the types are equal and either the
    /// subtypes and suffixes are equal, or the pattern has no suffix and the
    /// producer's suffix is the pattern's subtype (`application/json` takes
    /// `...+json`). Every pattern parameter except `schema` must be equal on
    /// `mime`, `charset` compared with its `text/*` default.
    pub fn matches(&self, mime: &Mime) -> bool {
        match self {
            Self::Any => true,
            Self::Type(ty) => *ty == mime.ty,
            Self::Exact(want) => {
                let same = want.subtype == mime.subtype && want.suffix == mime.suffix;
                let by_suffix = want.suffix.is_none() && mime.suffix() == Some(&want.subtype);
                want.ty == mime.ty && (same || by_suffix) && params_fit(want, mime)
            }
        }
    }

    /// Whether some concrete type matches both patterns: whether a producer
    /// that may emit `other` can ever feed a port accepting `self`.
    pub fn overlaps(&self, other: &MimePattern) -> bool {
        match (self, other) {
            (Self::Any, _) | (_, Self::Any) => true,
            (Self::Type(a), Self::Type(b)) => a == b,
            (Self::Type(ty), Self::Exact(mime)) | (Self::Exact(mime), Self::Type(ty)) => {
                *ty == mime.ty
            }
            (Self::Exact(a), Self::Exact(b)) => {
                Self::Exact(a.clone()).matches(b) || Self::Exact(b.clone()).matches(a)
            }
        }
    }
}

impl MimePattern {
    /// Whether every type `other` takes, this takes too: `image/*` covers
    /// `image/png` and itself, `*/*` covers everything, and nothing but
    /// `*/*` covers `*/*`.
    pub fn covers(&self, other: &MimePattern) -> bool {
        match (self, other) {
            (Self::Any, _) => true,
            (_, Self::Any) => false,
            (Self::Type(a), Self::Type(b)) => a == b,
            (Self::Type(ty), Self::Exact(mime)) => *ty == mime.ty,
            (Self::Exact(_), Self::Type(_)) => false,
            (Self::Exact(_), Self::Exact(mime)) => self.matches(mime),
        }
    }
}

impl fmt::Display for MimePattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Any => f.write_str("*/*"),
            Self::Type(ty) => write!(f, "{ty}/*"),
            Self::Exact(mime) => mime.fmt(f),
        }
    }
}

impl FromStr for MimePattern {
    type Err = MimeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl TryFrom<String> for MimePattern {
    type Error = MimeError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<MimePattern> for String {
    fn from(pattern: MimePattern) -> Self {
        pattern.to_string()
    }
}

/// Whether any of `patterns` takes `mime`.
pub fn matches(patterns: &[MimePattern], mime: &Mime) -> bool {
    patterns.iter().any(|pattern| pattern.matches(mime))
}

/// Whether every parameter `want` names (but `schema`) is equal on `mime`.
fn params_fit(want: &Mime, mime: &Mime) -> bool {
    want.params
        .iter()
        .filter(|(name, _)| *name != SCHEMA_PARAM)
        .all(|(name, value)| match name.as_str() {
            CHARSET_PARAM => mime.charset() == Some(value.as_str()),
            _ => mime.param(name) == Some(value.as_str()),
        })
}

/// `message` about `text`, for a [`MimeError`].
fn bad(text: &str, why: &str) -> MimeError {
    MimeError(format!(
        "{text:?} is not a media type: {why}; write one such as \"application/json\" or \
         \"text/plain\""
    ))
}

/// The essence (trimmed) and the parameters of `text`, names lowercased
/// and quoted values unquoted.
fn split_params(text: &str) -> Result<(&str, BTreeMap<String, String>), MimeError> {
    let mut parts = text.split(';');
    let essence = parts.next().unwrap_or_default().trim();
    let mut params = BTreeMap::new();
    for part in parts.map(str::trim).filter(|part| !part.is_empty()) {
        let (name, value) = part
            .split_once('=')
            .ok_or_else(|| bad(text, "each parameter is name=value"))?;
        let name = name.trim().to_ascii_lowercase();
        let value = unquote(value.trim());
        if !is_token(&name) || value.is_empty() {
            return Err(bad(text, "each parameter is name=value"));
        }
        if params.insert(name, value).is_some() {
            return Err(bad(text, "a parameter is given twice"));
        }
    }
    Ok((essence, normalize_charset(params)))
}

/// `params` with a charset value lowercased.
fn normalize_charset(mut params: BTreeMap<String, String>) -> BTreeMap<String, String> {
    if let Some(charset) = params.get_mut(CHARSET_PARAM) {
        *charset = charset.to_ascii_lowercase();
    }
    params
}

/// `params` without `charset=utf-8` when `ty` is `text`, where it is the
/// default.
fn drop_default_charset(
    ty: &str,
    mut params: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    if ty == "text" && params.get(CHARSET_PARAM).map(String::as_str) == Some(DEFAULT_CHARSET) {
        params.remove(CHARSET_PARAM);
    }
    params
}

/// `value` without surrounding double quotes and with `\x` escapes undone.
fn unquote(value: &str) -> String {
    let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
        return value.to_owned();
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        out.extend(match c {
            '\\' => chars.next(),
            other => Some(other),
        });
    }
    out
}

/// Whether `text` is a non-empty RFC 6838 restricted name.
fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
}

/// `; name=value` for each parameter, quoting values that need it.
fn params_text(params: &BTreeMap<String, String>) -> String {
    params
        .iter()
        .map(|(name, value)| {
            if is_token(value) {
                format!("; {name}={value}")
            } else {
                let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
                format!("; {name}=\"{escaped}\"")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
