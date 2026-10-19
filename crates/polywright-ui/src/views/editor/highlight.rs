//! The editor's text laid out for the code field: each run in its token's
//! color from the theme, comments slanted, headings heavier, the find
//! bar's matches tinted (the one shown more strongly), and, while the
//! keyboard is elsewhere, the selection the menus and the ask bar act on,
//! in a quiet tint as macOS shows an inactive selection.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use eframe::egui::text::LayoutJob;

use super::syntax::{self, Language, Token};
use crate::theme::{Syntax, Weight, font};
use crate::widgets::code::{CODE_SIZE, format};

/// What is marked in the text besides its tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Marks {
    /// The find bar's matches, in byte ranges, in order.
    pub(crate) found: Vec<Range<usize>>,
    /// The match shown, by its place among them.
    pub(crate) current: Option<usize>,
    /// The selection kept while the keyboard is elsewhere, in bytes.
    pub(crate) kept: Option<Range<usize>>,
}

/// What, besides the text, decides how it is laid out: the theme, the
/// language and the marks.
pub(crate) fn salt(dark: bool, language: Language, marks: &Marks) -> u64 {
    let mut hasher = DefaultHasher::new();
    (dark, language, marks).hash(&mut hasher);
    hasher.finish()
}

/// The color a run of `token` takes, or plain.
pub(crate) fn color(token: Option<Token>, colors: &Syntax) -> eframe::egui::Color32 {
    match token {
        None => colors.plain,
        Some(Token::Keyword) => colors.keyword,
        Some(Token::Type) => colors.type_name,
        Some(Token::Function) => colors.function,
        Some(Token::String) => colors.string,
        Some(Token::Number) => colors.number,
        Some(Token::Comment) => colors.comment,
        Some(Token::Punctuation) => colors.punctuation,
        Some(Token::Tag) => colors.tag,
        Some(Token::Attribute) => colors.attribute,
        Some(Token::Heading) => colors.heading,
    }
}

/// `text` in `language` as runs for the field, with `marks` tinted.
pub(crate) fn job(text: &str, language: Language, colors: &Syntax, marks: &Marks) -> LayoutJob {
    let tokens = syntax::tokens(language, text);
    let found = &marks.found;
    let mut cuts: Vec<usize> = vec![0, text.len()];
    let kept = marks.kept.iter();
    for range in tokens
        .iter()
        .map(|(range, _)| range)
        .chain(found)
        .chain(kept)
    {
        cuts.push(range.start);
        cuts.push(range.end);
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut job = LayoutJob::default();
    if text.is_empty() {
        job.append("", 0.0, format(colors.plain));
    }
    let (mut token, mut match_at) = (0, 0);
    for pair in cuts.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        while tokens
            .get(token)
            .is_some_and(|(range, _)| range.end <= from)
        {
            token += 1;
        }
        while found.get(match_at).is_some_and(|range| range.end <= from) {
            match_at += 1;
        }
        let kind = tokens
            .get(token)
            .filter(|(range, _)| range.start <= from)
            .map(|(_, kind)| *kind);
        let mut run = format(color(kind, colors));
        match kind {
            Some(Token::Comment) => run.italics = true,
            Some(Token::Heading) => run.font_id = font(CODE_SIZE, Weight::MonoMedium),
            _ => {}
        }
        if found.get(match_at).is_some_and(|range| range.start <= from) {
            run.background = match marks.current == Some(match_at) {
                true => colors.found_current,
                false => colors.found,
            };
        } else if marks.kept.as_ref().is_some_and(|kept| kept.contains(&from)) {
            run.background = colors.idle_selection;
        }
        job.append(text.get(from..to).unwrap_or_default(), 0.0, run);
    }
    job
}

#[cfg(test)]
mod tests;
