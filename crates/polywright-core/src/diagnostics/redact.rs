//! The [`Redactor`]: what every text file passes through before it goes
//! into a bug report.
//!
//! It replaces with [`REDACTED`]:
//!
//! - API keys and tokens by their shape: `sk-…`, `AKIA…`/`ASIA…`,
//!   `ghp_`/`gho_`/`ghs_`/`ghu_`/`ghr_`/`github_pat_…`, `xox[abpr]-…`,
//!   `AIza…`, `Bearer …`, and JWT-shaped strings;
//! - the value of any assignment whose name is a key, a token, a secret or
//!   a password (`OPENAI_API_KEY=…`, `"access_token": "…"`,
//!   `password = "…"`, `--api-key …`, `apiKey: …`), unless the value is
//!   plainly not one (a number, a boolean, `null`, a `$VARIABLE`);
//! - the PolyWright sidecar token's shape: 64 hex digits on their own;
//! - long, high-entropy strings just after a word such as key, token,
//!   secret, password or credential;
//! - any exact string it was told about ([`Redactor::with_secret`]).
//!
//! It also writes the user's home folder as `~`, so a report does not carry
//! their account name in every path, and replaces the account name in any
//! other home folder's path (`/Users/ann/…`, `/home/ann/…`,
//! `C:\Users\ann\…`).
//!
//! It deliberately leaves alone what only looks like a secret to a careless
//! pattern: ordinary words ("monkey", "the key to it"), counts
//! (`max_tokens = 4096`), ids (`task_0192…`, UUIDs), version strings and git
//! commit hashes.
//!
//! Every pattern works on ASCII bytes, so each replaced span starts and ends
//! on a character boundary whatever else the text holds.

use std::ops::Range;
use std::path::Path;

/// What a redacted secret is replaced with.
pub const REDACTED: &str = "[redacted]";

/// Replaces secrets, and the home folder, in text bound for a bug report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Redactor {
    /// The home folder's path as text, and its JSON-escaped form when that
    /// differs (Windows paths).
    homes: Vec<String>,
    /// Exact strings always replaced, longest first.
    secrets: Vec<String>,
}

/// The shortest secret [`Redactor::with_secret`] accepts: anything shorter
/// would replace ordinary text.
pub const MIN_SECRET: usize = 8;

impl Redactor {
    /// A redactor that also writes `home` as `~`.
    pub fn with_home(home: &Path) -> Self {
        Self::default().home(home)
    }

    /// This redactor, also writing `home` as `~`. A root folder (`/`) or an
    /// empty path is ignored: replacing it would mangle every path.
    pub fn home(mut self, home: &Path) -> Self {
        let text = home.to_string_lossy();
        let text = text.trim_end_matches(['/', '\\']);
        if text.is_empty() {
            return self;
        }
        let escaped = text.replace('\\', "\\\\");
        if escaped != text {
            self.homes.push(escaped);
        }
        self.homes.push(text.to_string());
        self
    }

    /// This redactor, also replacing every occurrence of `secret`, such as
    /// a token PolyWright holds. Ignored when shorter than [`MIN_SECRET`].
    pub fn with_secret(mut self, secret: &str) -> Self {
        if secret.len() >= MIN_SECRET {
            self.secrets.push(secret.to_string());
            self.secrets
                .sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        }
        self
    }

    /// `text` with every secret replaced by [`REDACTED`] and the home folder
    /// written as `~`.
    pub fn redact(&self, text: &str) -> String {
        let mut text = text.to_string();
        for secret in &self.secrets {
            text = text.replace(secret.as_str(), REDACTED);
        }
        for home in &self.homes {
            text = replace_home(&text, home);
        }
        let mut spans = Vec::new();
        prefixed(&text, &mut spans);
        bearer(&text, &mut spans);
        jwt(&text, &mut spans);
        hex_token(&text, &mut spans);
        user_folders(&text, &mut spans);
        assignments(&text, &mut spans);
        near_key_words(&text, &mut spans);
        replace(&text, spans)
    }
}

/// `text` with each span replaced by [`REDACTED`], overlapping spans
/// merged.
fn replace(text: &str, mut spans: Vec<Range<usize>>) -> String {
    spans.sort_by_key(|span| (span.start, span.end));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for span in spans {
        if span.end <= at {
            continue;
        }
        let start = span.start.max(at);
        out.push_str(piece(text, at..start));
        if start == span.start {
            out.push_str(REDACTED);
        }
        at = span.end;
    }
    out.push_str(piece(text, at..text.len()));
    out
}

/// The part of `text` in `range`, which starts and ends on ASCII bytes, as
/// every span here does.
fn piece(text: &str, range: Range<usize>) -> &str {
    text.get(range).unwrap_or_default()
}

/// `text` with `home` written as `~` wherever it is a whole folder: followed
/// by a separator, a quote, a space or the end, so `/Users/ann` never turns
/// `/Users/anna` into `~a`.
fn replace_home(text: &str, home: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(home) {
        let whole = after
            .bytes()
            .next()
            .is_none_or(|next| !is_path_byte(next) || next == b'/' || next == b'\\');
        out.push_str(before);
        out.push_str(if whole { "~" } else { home });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Whether `byte` can continue a folder's name.
fn is_path_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/' | b'\\' | b'@' | b'+')
}

/// Whether `byte` can be part of a token: letters, digits, `-` and `_`.
fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// Whether a match at `at` starts a token: nothing word-like before it.
fn starts_token(bytes: &[u8], at: usize) -> bool {
    at == 0 || !is_word(bytes[at - 1])
}

/// The end of the run of bytes from `from` that `accept` takes.
fn run_end(bytes: &[u8], from: usize, accept: impl Fn(u8) -> bool) -> usize {
    bytes[from..]
        .iter()
        .position(|&byte| !accept(byte))
        .map_or(bytes.len(), |len| from + len)
}

/// A token shape known by its prefix.
struct Prefix {
    /// What it starts with.
    prefix: &'static str,
    /// The fewest characters after the prefix.
    min: usize,
    /// Whether the body may hold `-` (and `_`) as well as letters and digits.
    dashes: bool,
}

/// The token shapes known by their prefix.
const PREFIXES: &[Prefix] = &[
    // OpenAI, Anthropic (`sk-ant-…`) and the many services that copied them.
    Prefix {
        prefix: "sk-",
        min: 20,
        dashes: true,
    },
    // AWS access key ids, long-lived and temporary.
    Prefix {
        prefix: "AKIA",
        min: 16,
        dashes: false,
    },
    Prefix {
        prefix: "ASIA",
        min: 16,
        dashes: false,
    },
    // GitHub tokens.
    Prefix {
        prefix: "ghp_",
        min: 20,
        dashes: false,
    },
    Prefix {
        prefix: "gho_",
        min: 20,
        dashes: false,
    },
    Prefix {
        prefix: "ghs_",
        min: 20,
        dashes: false,
    },
    Prefix {
        prefix: "ghu_",
        min: 20,
        dashes: false,
    },
    Prefix {
        prefix: "ghr_",
        min: 20,
        dashes: false,
    },
    Prefix {
        prefix: "github_pat_",
        min: 20,
        dashes: true,
    },
    // Slack tokens.
    Prefix {
        prefix: "xoxa-",
        min: 10,
        dashes: true,
    },
    Prefix {
        prefix: "xoxb-",
        min: 10,
        dashes: true,
    },
    Prefix {
        prefix: "xoxp-",
        min: 10,
        dashes: true,
    },
    Prefix {
        prefix: "xoxr-",
        min: 10,
        dashes: true,
    },
    // Google API keys.
    Prefix {
        prefix: "AIza",
        min: 30,
        dashes: true,
    },
];

/// Tokens known by their prefix, each with at least its shape's length.
fn prefixed(text: &str, spans: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    for shape in PREFIXES {
        for (at, _) in text.match_indices(shape.prefix) {
            if !starts_token(bytes, at) {
                continue;
            }
            let body = at + shape.prefix.len();
            let end = if shape.dashes {
                run_end(bytes, body, is_word)
            } else {
                run_end(bytes, body, |byte| byte.is_ascii_alphanumeric())
            };
            if end - body >= shape.min {
                spans.push(at..end);
            }
        }
    }
}

/// Whether `byte` can be part of a bearer token or a base64 value.
fn is_token_byte(byte: u8) -> bool {
    is_word(byte) || matches!(byte, b'.' | b'~' | b'+' | b'/' | b'=')
}

/// The fewest characters a bearer token has.
const MIN_BEARER: usize = 8;

/// The token after `Bearer ` (any case), keeping the word itself.
fn bearer(text: &str, spans: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let lower = text.to_ascii_lowercase();
    for (at, word) in lower.match_indices("bearer") {
        let after = at + word.len();
        if !starts_token(bytes, at) || bytes.get(after) != Some(&b' ') {
            continue;
        }
        let token = run_end(bytes, after, |byte| byte == b' ');
        let end = run_end(bytes, token, is_token_byte);
        if end - token >= MIN_BEARER {
            spans.push(token..end);
        }
    }
}

/// The fewest characters each part of a JWT has.
const MIN_JWT_PART: usize = 8;

/// JWT-shaped strings: `eyJ…` and two more base64url parts, dot-separated.
fn jwt(text: &str, spans: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    for (at, _) in text.match_indices("eyJ") {
        if !starts_token(bytes, at) {
            continue;
        }
        let mut end = at;
        let mut parts = 0;
        loop {
            let part_end = run_end(bytes, end, is_word);
            if part_end - end < MIN_JWT_PART {
                break;
            }
            parts += 1;
            end = part_end;
            if parts == 3 || bytes.get(end) != Some(&b'.') {
                break;
            }
            end += 1;
        }
        if parts == 3 {
            spans.push(at..end);
        }
    }
}

/// How many hex digits the sidecar's bearer token has.
const HEX_TOKEN: usize = 64;

/// Runs of exactly [`HEX_TOKEN`] hex digits on their own: the sidecar
/// token's shape. A git commit hash has 40 and is left alone.
fn hex_token(text: &str, spans: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let end = run_end(bytes, at, |byte| byte.is_ascii_hexdigit());
        if end == at {
            at += 1;
            continue;
        }
        let alone = starts_token(bytes, at) && bytes.get(end).is_none_or(|&next| !is_word(next));
        if alone && end - at == HEX_TOKEN {
            spans.push(at..end);
        }
        at = end;
    }
}

/// Whether `name` (an assignment's name) names a secret: it ends in `key`,
/// `token` or `secret` as a word of its own (`OPENAI_API_KEY`, `apiKey`,
/// `access-token`), or is or ends in `password`, `passwd` or `passphrase`.
pub(super) fn is_secret_name(name: &str) -> bool {
    let words = words(name);
    let Some(last) = words.last() else {
        return false;
    };
    let last = last.as_str();
    let secret_word = matches!(last, "token" | "secret")
        || (last == "key" && words.len() > 1)
        || ["password", "passwd", "passphrase"]
            .iter()
            .any(|word| last.ends_with(word));
    secret_word || matches!(last, "apikey" | "accesstoken" | "authtoken")
}

/// `name`'s words, lowercased: split at `_`, `-`, `.` and where a lowercase
/// letter or digit meets an uppercase one (`apiKey` is `api`, `key`).
fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for ch in name.chars() {
        if matches!(ch, '_' | '-' | '.') {
            words.push(std::mem::take(&mut current));
            previous_lower = false;
            continue;
        }
        if ch.is_ascii_uppercase() && previous_lower {
            words.push(std::mem::take(&mut current));
        }
        previous_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        current.push(ch.to_ascii_lowercase());
    }
    words.push(current);
    words.retain(|word| !word.is_empty());
    words
}

/// Whether `value`, an assignment's value, is plainly not a secret: empty,
/// already redacted, a boolean, a null, a small number, or a reference to a
/// variable.
pub(super) fn is_harmless_value(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    value.is_empty()
        || value == REDACTED
        || matches!(lower.as_str(), "true" | "false" | "null" | "none" | "nil")
        || (value.len() <= 6 && value.bytes().all(|byte| byte.is_ascii_digit()))
        || value.starts_with('$')
        || value.bytes().all(|byte| matches!(byte, b'*' | b'x' | b'.'))
}

/// Whether `byte` can be part of an assignment's name.
fn is_name_byte(byte: u8) -> bool {
    is_word(byte) || byte == b'.'
}

/// The folders that hold users' homes, whose next folder is an account
/// name.
const USER_FOLDERS: &[&str] = &["/Users/", "/home/", "\\Users\\", "\\\\Users\\\\"];

/// The folder in `/Users/` every account shares on macOS, which names no one.
const SHARED: &str = "Shared";

/// The account name in a path to someone's home folder (`/Users/ann/…`,
/// `/home/ann/…`, `C:\Users\ann\…`) that is not the home folder written
/// as `~`, such as the home of another account, or the real one when
/// `HOME` points elsewhere.
fn user_folders(text: &str, spans: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    for folder in USER_FOLDERS {
        for (at, _) in text.match_indices(folder) {
            // A path starts here, not in the middle of a word or a URL; a
            // drive letter's colon (`C:\Users\`) counts as a start.
            let before = at.checked_sub(1).map(|at| bytes[at]);
            let starts = before.is_none_or(|byte| !byte.is_ascii_alphanumeric() && byte != b'.');
            let name = at + folder.len();
            let end = run_end(bytes, name, |byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
            });
            if starts && end > name && piece(text, name..end) != SHARED {
                spans.push(name..end);
            }
        }
    }
}

/// The values of assignments whose name names a secret: `NAME=value`,
/// `name: value`, `"name": "value"`, `name = 'value'`, `--name value` and
/// `--name=value`, with the value quoted or bare, or as `Some("…")`.
fn assignments(text: &str, spans: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if !is_name_byte(bytes[at]) || !starts_token(bytes, at) {
            at += 1;
            continue;
        }
        let end = run_end(bytes, at, is_name_byte);
        let word = piece(text, at..end);
        let flag = word.starts_with("--");
        if is_secret_name(word.trim_start_matches('-'))
            && let Some(value) = assigned_value(bytes, end, flag)
            && !is_harmless_value(piece(text, value.clone()))
        {
            spans.push(value);
        }
        at = end;
    }
}

/// Skip `bytes` from `at` while `accept` takes them.
fn skip(bytes: &[u8], at: usize, accept: impl Fn(u8) -> bool) -> usize {
    run_end(bytes, at, accept)
}

/// The value assigned after a name that ends at `at`, if a separator
/// follows: the span of its text, without quotes. A `flag` (`--name`) may
/// take its value after a space.
fn assigned_value(bytes: &[u8], at: usize, flag: bool) -> Option<Range<usize>> {
    // A quoted name: `"api_key": …`.
    let mut at = at;
    if matches!(bytes.get(at), Some(b'"' | b'\'')) {
        at += 1;
    }
    let spaced = skip(bytes, at, |byte| byte == b' ' || byte == b'\t');
    at = match bytes.get(spaced) {
        Some(b'=' | b':') if bytes.get(spaced + 1) != bytes.get(spaced) => spaced + 1,
        _ if flag && spaced > at => spaced,
        _ => return None,
    };
    at = skip(bytes, at, |byte| byte == b' ' || byte == b'\t');
    if bytes[at..].starts_with(b"Some(") {
        at += "Some(".len();
    }
    match bytes.get(at) {
        Some(&quote @ (b'"' | b'\'')) => {
            let start = at + 1;
            let end = run_end(bytes, start, |byte| byte != quote && byte != b'\n');
            Some(start..end)
        }
        Some(b'{' | b'[') | None => None,
        Some(_) => {
            let end = run_end(bytes, at, |byte| {
                !byte.is_ascii_whitespace()
                    && !matches!(byte, b',' | b';' | b'&' | b')' | b'}' | b']')
            });
            Some(at..end)
        }
    }
}

/// The words a high-entropy string must follow closely to be redacted.
const KEY_WORDS: &[&str] = &[
    "key",
    "token",
    "secret",
    "password",
    "passwd",
    "credential",
    "auth",
];

/// How far after a key word, in bytes, a high-entropy string may start.
const NEAR: usize = 24;

/// The fewest characters a high-entropy string has.
const MIN_ENTROPIC: usize = 24;

/// The fewest bits of entropy per character a high-entropy string has.
const MIN_BITS: f64 = 3.5;

/// Long, high-entropy strings shortly after a key word on the same line.
fn near_key_words(text: &str, spans: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let lower = text.to_ascii_lowercase();
    for word in KEY_WORDS {
        for (at, _) in lower.match_indices(word) {
            let from = at + word.len();
            let limit = (from + NEAR).min(bytes.len());
            let mut scan = from;
            while scan < limit && bytes[scan] != b'\n' {
                // A candidate starts with a letter or a digit, not with the
                // `=` or `"` before it.
                if !bytes[scan].is_ascii_alphanumeric() {
                    scan += 1;
                    continue;
                }
                let end = run_end(bytes, scan, is_token_byte);
                let candidate = piece(text, scan..end).trim_end_matches(['.', ',']);
                if is_entropic(candidate) {
                    spans.push(scan..scan + candidate.len());
                }
                scan = end;
            }
        }
    }
}

/// Whether `candidate` looks like a generated secret: long, mixing letter
/// cases and digits, not a path, a hex hash or a UUID, and with high
/// entropy.
pub(super) fn is_entropic(candidate: &str) -> bool {
    let bytes = candidate.as_bytes();
    let hexish = bytes
        .iter()
        .all(|byte| byte.is_ascii_hexdigit() || *byte == b'-');
    let classes = [
        bytes.iter().any(u8::is_ascii_lowercase),
        bytes.iter().any(u8::is_ascii_uppercase),
        bytes.iter().any(u8::is_ascii_digit),
    ]
    .into_iter()
    .filter(|has| *has)
    .count();
    candidate.len() >= MIN_ENTROPIC
        && !hexish
        && !candidate.contains('/')
        && classes == 3
        && entropy(bytes) >= MIN_BITS
}

/// The Shannon entropy of `bytes`, in bits per byte.
fn entropy(bytes: &[u8]) -> f64 {
    let mut counts = [0u32; 256];
    for &byte in bytes {
        counts[usize::from(byte)] += 1;
    }
    let total = bytes.len() as f64;
    counts
        .iter()
        .filter(|&&count| count > 0)
        .map(|&count| {
            let share = f64::from(count) / total;
            -share * share.log2()
        })
        .sum()
}

#[cfg(test)]
#[path = "redact_tests.rs"]
mod tests;
