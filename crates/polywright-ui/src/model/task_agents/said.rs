//! An agent's answer made ready to draw, once, when it arrives: the prose
//! it says (a report's Markdown, a coder's outcome and files, or its text)
//! and any other JSON's fields, each whole and cut short for Show more.

use polywright_core::report::TaskReport;
use polywright_core::report::answer::{Answer, Field, Shown};

/// How much of an answer's prose shows before Show more, in characters.
pub(crate) const SHORT_ANSWER: usize = 600;

/// How much of one field's value shows before Show more, in characters.
pub(crate) const SHORT_FIELD: usize = 200;

/// Something shown whole, and cut short when it is long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cut<T> {
    /// It whole.
    pub(crate) whole: T,
    /// It cut short, when it is long.
    pub(crate) short: Option<T>,
}

impl<T> Cut<T> {
    /// It whole when `whole`, otherwise as short as it is cut.
    pub(crate) fn shown(&self, whole: bool) -> &T {
        match (whole, &self.short) {
            (false, Some(short)) => short,
            _ => &self.whole,
        }
    }
}

/// `text` cut to `max` characters, and whether it was.
pub(crate) fn shorten(text: &str, max: usize) -> (&str, bool) {
    match text.char_indices().nth(max) {
        Some((end, _)) => (text.get(..end).unwrap_or(text), true),
        None => (text, false),
    }
}

/// `text` cut to about `max` characters, and whether it was cut: at the
/// end of a line when one ends past half of it, so Markdown is not cut
/// inside a line, and otherwise at the end of a word, with "…".
pub(crate) fn cut_markdown(text: &str, max: usize) -> (String, bool) {
    let (short, cut) = shorten(text, max);
    if !cut {
        return (text.to_string(), false);
    }
    match short.rfind('\n') {
        Some(end) if end > short.len() / 2 => {
            let kept = short.get(..end).unwrap_or(short).trim_end();
            (kept.to_string(), true)
        }
        _ => cut_words(text, max),
    }
}

/// `text` cut to about `max` characters at the end of a word, with "…",
/// and whether it was cut.
pub(crate) fn cut_words(text: &str, max: usize) -> (String, bool) {
    let (short, cut) = shorten(text, max);
    if !cut {
        return (text.to_string(), false);
    }
    let word = short.rfind(char::is_whitespace).unwrap_or(short.len());
    let kept = short.get(..word).unwrap_or(short).trim_end();
    (format!("{kept}…"), true)
}

/// An object whose fields are all text, on one line: "Line: 12 · Found:
/// 2.3.9". `None` when one of them holds more.
pub(crate) fn one_line(fields: &[Field]) -> Option<String> {
    let said: Option<Vec<String>> = fields
        .iter()
        .map(|field| match &field.value {
            Shown::Text(text) => Some(format!("{}: {text}", field.label)),
            _ => None,
        })
        .collect();
    said.map(|said| said.join(" · "))
}

/// The prose `answer` says, whole and cut: a checked report's Markdown, a
/// coder's outcome then its files, or text. `None` for fields or an
/// answer that does not read.
pub(crate) fn prose(answer: &Answer) -> Option<Cut<String>> {
    let whole = match answer {
        Answer::Report(TaskReport::Checked(checked)) => checked.report.clone(),
        Answer::Report(TaskReport::Code(code)) => {
            let mut lines = vec![code.outcome.trim().to_string()];
            lines.extend(
                code.files
                    .iter()
                    .map(|file| format!("- `{}`: {}", file.path, file.what.trim())),
            );
            lines.join("\n\n")
        }
        Answer::Text(text) => text.clone(),
        Answer::Fields(_) | Answer::Unread => return None,
    };
    let (short, cut) = cut_markdown(&whole, SHORT_ANSWER);
    Some(Cut {
        whole,
        short: cut.then_some(short),
    })
}

/// The fields `answer` holds, whole and with each long value cut, a list's
/// entries of plain fields each on one line. `None` for any other answer.
pub(crate) fn fields(answer: &Answer) -> Option<Cut<Shown>> {
    let Answer::Fields(shown) = answer else {
        return None;
    };
    let whole = flat(shown);
    let mut cut = false;
    let short = cut_shown(&whole, &mut cut);
    Some(Cut {
        whole,
        short: cut.then_some(short),
    })
}

/// `shown` with each list entry that is plain fields on one line.
fn flat(shown: &Shown) -> Shown {
    match shown {
        Shown::Text(text) => Shown::Text(text.clone()),
        Shown::List(items) => Shown::List(
            items
                .iter()
                .map(|item| match item {
                    Shown::Fields(fields) => {
                        one_line(fields).map_or_else(|| flat(item), Shown::Text)
                    }
                    _ => flat(item),
                })
                .collect(),
        ),
        Shown::Fields(fields) => Shown::Fields(
            fields
                .iter()
                .map(|field| Field {
                    label: field.label.clone(),
                    value: flat(&field.value),
                })
                .collect(),
        ),
    }
}

/// `shown` with each long text cut at a word; `cut` says whether any was.
fn cut_shown(shown: &Shown, cut: &mut bool) -> Shown {
    match shown {
        Shown::Text(text) => {
            let (text, short) = cut_words(text, SHORT_FIELD);
            *cut |= short;
            Shown::Text(text)
        }
        Shown::List(items) => Shown::List(items.iter().map(|item| cut_shown(item, cut)).collect()),
        Shown::Fields(fields) => Shown::Fields(
            fields
                .iter()
                .map(|field| Field {
                    label: field.label.clone(),
                    value: cut_shown(&field.value, cut),
                })
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests;
