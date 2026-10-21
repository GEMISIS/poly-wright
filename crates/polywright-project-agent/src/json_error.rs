//! Where a JSON text goes wrong, in words a model can fix it from: the line
//! and column, a short excerpt of that line with a caret under the spot,
//! and the likely cause when it can be told (an extra closing brace or
//! bracket at the end, a missing comma, an unclosed string, a trailing
//! comma, a raw line break in a string).
//!
//! A panel is a large JSON text, often on one line, so serde's own "at line
//! 1 column 20138" alone leaves a model guessing which brace slipped.

/// How many characters of the line an excerpt shows on each side of the
/// spot.
pub(crate) const AROUND: usize = 40;

/// What marks an excerpt cut short.
const CUT: char = '…';

/// Why `text` is not JSON, as `error` (from parsing it) says: where, a
/// short excerpt with a caret under the spot, and the likely cause.
pub(crate) fn explain(text: &str, error: &serde_json::Error) -> String {
    let (line, column) = (error.line(), error.column());
    let message = error.to_string();
    let suffix = format!(" at line {line} column {column}");
    let message = message.strip_suffix(&suffix).unwrap_or(&message);
    let mut out = format!("line {line}, column {column}: {message}");
    let shown = excerpt(text, line, column);
    out.extend(shown.map(|(shown, caret)| format!("\n    {shown}\n    {caret}^")));
    let cause = cause(text, message, line, column);
    out.extend(cause.map(|cause| format!("\n{cause}")));
    out
}

/// The text of `text`'s line `line` (from 1) around `column` (from 1, in
/// bytes, as serde counts it), at most [`AROUND`] characters each side,
/// with the spaces that put a caret under that column; `None` when there
/// is no such line.
pub(crate) fn excerpt(text: &str, line: usize, column: usize) -> Option<(String, String)> {
    let row = text.split('\n').nth(line.checked_sub(1)?)?;
    let row = row.strip_suffix('\r').unwrap_or(row);
    let (head, tail) = row.split_at(row.floor_char_boundary(column.saturating_sub(1)));
    let before: Vec<char> = head.chars().collect();
    let after: Vec<char> = tail.chars().collect();
    let start = before.len().saturating_sub(AROUND);
    let end = after.len().min(AROUND);
    let mut shown = String::new();
    if start > 0 {
        shown.push(CUT);
    }
    shown.extend(&before[start..]);
    let caret = " ".repeat(shown.chars().count());
    shown.extend(&after[..end]);
    if end < after.len() {
        shown.push(CUT);
    }
    // A tab would put the caret out of line.
    Some((shown.replace('\t', " "), caret))
}

/// The likely cause of `message`, serde's words for what went wrong in
/// `text` at `line` and `column`, in plain English, when it can be told.
fn cause(text: &str, message: &str, line: usize, column: usize) -> Option<String> {
    if message.starts_with("trailing characters") {
        let rest = rest_from(text, line, column);
        let extra = rest.trim();
        let closers = !extra.is_empty() && extra.chars().all(|c| "}] \t\r\n".contains(c));
        return Some(match closers {
            true => {
                let count = extra.chars().filter(|c| "}]".contains(*c)).count();
                match count {
                    1 => format!(
                        "There is an extra closing `{extra}` at the end: the JSON was already \
                         closed before it. Remove it."
                    ),
                    many => format!(
                        "There are {many} extra closing brackets (`{extra}`) at the end: the \
                         JSON was already closed before them. Remove them."
                    ),
                }
            }
            false => "Something follows the end of the JSON: everything must sit inside one \
                      object. Check the brackets before this point closed only what they \
                      should."
                .to_string(),
        });
    }
    let known = [
        (
            "trailing comma",
            "There is a trailing comma before this closing bracket: remove it.",
        ),
        (
            "expected `,` or `}`",
            "A comma is missing between two members of an object here (or a `}` to close it).",
        ),
        (
            "expected `,` or `]`",
            "A comma is missing between two items of an array here (or a `]` to close it).",
        ),
        (
            "EOF while parsing a string",
            "A string is never closed: a closing `\"` is missing.",
        ),
        (
            "control character",
            "A string holds a raw line break or tab: write it as \\n or \\t, or close the string \
             with `\"` before the line ends.",
        ),
        (
            "EOF while parsing an object",
            "The text ends inside an object: a closing `}` is missing.",
        ),
        (
            "EOF while parsing a list",
            "The text ends inside an array: a closing `]` is missing.",
        ),
        (
            "EOF while parsing a value",
            "The text ends where a value should be: it is cut short.",
        ),
        (
            "key must be a string",
            "An object's key must be a string in double quotes here.",
        ),
        ("expected `:`", "A `:` is missing after an object's key."),
        (
            "invalid escape",
            "A backslash starts no valid escape: write a backslash itself as \\\\.",
        ),
        (
            "expected value",
            "A value is missing here, or isn't JSON (a stray character, a single-quoted string \
             or a comment).",
        ),
    ];
    known
        .into_iter()
        .find(|(start, _)| message.starts_with(start))
        .map(|(_, cause)| cause.to_string())
}

/// The rest of `text` from `line` (from 1) and `column` (from 1, in bytes).
fn rest_from(text: &str, line: usize, column: usize) -> &str {
    let start: usize = text
        .split_inclusive('\n')
        .take(line.saturating_sub(1))
        .map(str::len)
        .sum();
    let at = text.floor_char_boundary(start + column.saturating_sub(1));
    text.split_at(at).1
}

/// `text` parsed as `T`, or why not, [`explain`]ed.
pub(crate) fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|error| explain(text, &error))
}

#[cfg(test)]
mod tests;
