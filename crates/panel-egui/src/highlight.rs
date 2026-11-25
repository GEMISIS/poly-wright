//! Code colored by what each part of it is: a comment, text in quotes, a
//! keyword, a number, a name, a mark.
//!
//! The language's grammar says what each part is (`syntect`'s bundled
//! grammars, read with its pure-Rust regex engine), and the panel's own
//! theme says what color each kind of part is ([`color`]), so code follows
//! the app's look in light and dark instead of bringing a color scheme of
//! its own. A language no grammar is bundled for is read by a small
//! scanner when it is listed here ([`SCANNED`]); any other, and
//! [`panel_spec::arrange::NO_LANGUAGE`], is shown plain, in the one color.
//!
//! Laying a text out is done once while it is shown unchanged ([`layout`]),
//! not every frame.

use std::ops::Range;
use std::sync::{Arc, OnceLock};

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

use crate::theme::Theme;

/// What a part of a text of code is, as far as its color goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Token {
    /// Anything else: a variable, white space.
    Plain,
    /// A comment.
    Comment,
    /// Text in quotes.
    Quoted,
    /// A word of the language: `fn`, `if`, `return`.
    Keyword,
    /// A number, or a value the language names: `true`, `null`.
    Number,
    /// What a function or a type is called.
    Name,
    /// An operator, a bracket, a comma.
    Mark,
}

/// The color `token` is drawn in, from the panel's `theme`.
pub fn color(theme: &Theme, token: Token) -> Color32 {
    match token {
        Token::Plain => theme.text,
        Token::Comment => theme.text_tertiary,
        Token::Quoted => theme.ok,
        Token::Keyword => theme.accent,
        Token::Number => theme.warn,
        Token::Name => theme.pending,
        Token::Mark => theme.text_secondary,
    }
}

/// Which grammar a language a piece names is read by, where the grammar
/// goes by another word: the name or extension `syntect` knows it by.
const GRAMMARS: [(&str, &str); 2] = [("bash", "sh"), ("csharp", "cs")];

/// A language read by the scanner here, for want of a bundled grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scanned {
    /// What a piece calls it, and the extension of its files.
    pub names: &'static [&'static str],
    /// Its words.
    pub keywords: &'static [&'static str],
    /// The values it names.
    pub constants: &'static [&'static str],
    /// What starts a comment that runs to the end of its line.
    pub comment: &'static str,
}

/// The languages the scanner reads.
pub const SCANNED: [Scanned; 1] = [Scanned {
    names: &["gdscript", "gd"],
    keywords: &[
        "and",
        "as",
        "await",
        "break",
        "class",
        "class_name",
        "const",
        "continue",
        "elif",
        "else",
        "enum",
        "export",
        "extends",
        "for",
        "func",
        "if",
        "in",
        "is",
        "match",
        "not",
        "onready",
        "or",
        "pass",
        "return",
        "self",
        "signal",
        "static",
        "super",
        "var",
        "void",
        "while",
    ],
    constants: &["true", "false", "null", "PI", "TAU", "INF", "NAN"],
    comment: "#",
}];

/// The bundled grammars, read once.
fn grammars() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// What each scope of a grammar is, the first that fits winning.
fn rules() -> &'static [(Option<Scope>, Token)] {
    static RULES: OnceLock<Vec<(Option<Scope>, Token)>> = OnceLock::new();
    RULES.get_or_init(|| {
        [
            ("comment", Token::Comment),
            ("string", Token::Quoted),
            ("constant", Token::Number),
            ("keyword.operator", Token::Mark),
            ("punctuation", Token::Mark),
            ("keyword", Token::Keyword),
            ("storage", Token::Keyword),
            ("entity.name", Token::Name),
            ("support.function", Token::Name),
            ("support.type", Token::Name),
            ("variable.function", Token::Name),
        ]
        .into_iter()
        .map(|(scope, token)| (Scope::new(scope).ok(), token))
        .collect()
    })
}

/// The name a grammar or the scanner knows `language` by: lower case, and
/// the word its grammar goes by where that is another ([`GRAMMARS`]).
fn word(language: &str) -> String {
    let lower = language.trim().to_ascii_lowercase();
    let known = GRAMMARS.iter().find(|(name, _)| *name == lower);
    known.map_or(lower, |(_, grammar)| (*grammar).to_owned())
}

/// The bundled grammar for `language` (a name or a file's extension).
fn grammar(language: &str) -> Option<&'static SyntaxReference> {
    grammars().find_syntax_by_token(&word(language))
}

/// The scanner's language `language` names.
fn scanned(language: &str) -> Option<&'static Scanned> {
    let lower = language.trim().to_ascii_lowercase();
    SCANNED
        .iter()
        .find(|scanned| scanned.names.contains(&lower.as_str()))
}

/// Whether code in `language` (a name, or a file's extension) is colored:
/// it has a grammar or is scanned. Anything else is shown plain.
pub fn known(language: &str) -> bool {
    scanned(language).is_some() || grammar(language).is_some()
}

/// What the part of a text under the scopes `stack` is: a comment or
/// quoted text whatever is inside it, else by its innermost scope that
/// says.
fn token_of(stack: &ScopeStack) -> Token {
    let by = |scope: &Scope| {
        rules()
            .iter()
            .find(|(prefix, _)| prefix.is_some_and(|prefix| prefix.is_prefix_of(*scope)))
            .map(|(_, token)| *token)
    };
    let scopes = stack.as_slice();
    let outer = scopes
        .iter()
        .filter_map(by)
        .find(|token| matches!(token, Token::Comment | Token::Quoted));
    let inner = scopes.iter().rev().find_map(by);
    outer.or(inner).unwrap_or(Token::Plain)
}

/// `parts` with `token` over `range` added: joined to the part before it
/// when that is the same token, left out when it is empty.
fn push(parts: &mut Vec<(Token, Range<usize>)>, token: Token, range: Range<usize>) {
    if range.is_empty() {
        return;
    }
    match parts.last_mut() {
        Some((last, before)) if *last == token => before.end = range.end,
        _ => parts.push((token, range)),
    }
}

/// `code` read by `grammar`: what each stretch of it is, in order, the
/// stretches covering all of it.
fn parsed(code: &str, grammar: &SyntaxReference) -> Vec<(Token, Range<usize>)> {
    let set = grammars();
    let mut state = ParseState::new(grammar);
    let mut stack = ScopeStack::new();
    let mut parts = Vec::new();
    let mut start = 0;
    for line in LinesWithEndings::from(code) {
        // A line the grammar can't read is plain: never a failure.
        let ops = state.parse_line(line, set).unwrap_or_default();
        let mut at = 0;
        for (next, op) in ops {
            push(&mut parts, token_of(&stack), start + at..start + next);
            stack.apply(&op).ok();
            at = next;
        }
        push(&mut parts, token_of(&stack), start + at..start + line.len());
        start += line.len();
    }
    parts
}

/// How far the quoted text starting `rest` runs, its quotes included: to
/// the same quote again, a backslash keeping what follows it, or to the end
/// of the line.
fn quoted(rest: &str, quote: char) -> usize {
    let mut kept = false;
    for (at, c) in rest.char_indices().skip(1) {
        match c {
            _ if kept => kept = false,
            '\\' => kept = true,
            '\n' => return at,
            c if c == quote => return at + c.len_utf8(),
            _ => {}
        }
    }
    rest.len()
}

/// How far a run of characters that all `fit` goes from the start of
/// `rest`.
fn run(rest: &str, fit: impl Fn(char) -> bool) -> usize {
    rest.find(|c: char| !fit(c)).unwrap_or(rest.len())
}

/// `code` read by the scanner as `language`: comments to the end of their
/// line, text in quotes, numbers, the language's words and values, a name
/// before `(` as a function's, and marks.
fn scan(code: &str, language: &Scanned) -> Vec<(Token, Range<usize>)> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut parts = Vec::new();
    let mut at = 0;
    while let Some(rest) = code.get(at..).filter(|rest| !rest.is_empty()) {
        let first = rest.chars().next().unwrap_or(' ');
        let (token, length) = if rest.starts_with(language.comment) {
            (Token::Comment, run(rest, |c| c != '\n'))
        } else if first == '"' || first == '\'' {
            (Token::Quoted, quoted(rest, first))
        } else if first.is_ascii_digit() {
            (Token::Number, run(rest, |c| word(c) || c == '.'))
        } else if word(first) {
            let length = run(rest, word);
            let name = rest.get(..length).unwrap_or_default();
            let called = rest
                .get(length..)
                .is_some_and(|after| after.starts_with('('));
            let token = if language.keywords.contains(&name) {
                Token::Keyword
            } else if language.constants.contains(&name) {
                Token::Number
            } else if called {
                Token::Name
            } else {
                Token::Plain
            };
            (token, length)
        } else if first.is_whitespace() {
            (Token::Plain, run(rest, char::is_whitespace))
        } else {
            (Token::Mark, first.len_utf8())
        };
        push(&mut parts, token, at..at + length);
        at += length;
    }
    parts
}

/// What each stretch of `code` is, read as `language`: by the scanner
/// when it is one of its languages, by its bundled grammar when it has
/// one, else all of it plain. The stretches cover all of `code`, in order.
pub fn tokens(code: &str, language: &str) -> Vec<(Token, Range<usize>)> {
    if let Some(language) = scanned(language) {
        return scan(code, language);
    }
    match grammar(language) {
        Some(grammar) => parsed(code, grammar),
        None if code.is_empty() => Vec::new(),
        None => vec![(Token::Plain, 0..code.len())],
    }
}

/// The colors code is drawn in, by token.
type Colors = [Color32; 7];

/// Every token, in the order of [`Colors`].
const TOKENS: [Token; 7] = [
    Token::Plain,
    Token::Comment,
    Token::Quoted,
    Token::Keyword,
    Token::Number,
    Token::Name,
    Token::Mark,
];

/// `code` in `language` as text to lay out, each stretch in its color of
/// `colors`, in a fixed-width face `size` points high.
fn job(code: &str, language: &str, colors: Colors, size: f32) -> LayoutJob {
    let mut job = LayoutJob {
        text: code.to_owned(),
        ..LayoutJob::default()
    };
    for (token, range) in tokens(code, language) {
        let color = TOKENS
            .iter()
            .position(|known| *known == token)
            .map_or(colors[0], |at| colors[at]);
        job.sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: egui::text::ByteIndex(range.start)..egui::text::ByteIndex(range.end),
            format: TextFormat::simple(FontId::monospace(size), color),
        });
    }
    job
}

/// Lays code out for [`layout`]'s cache.
#[derive(Default)]
struct Painter;

impl egui::cache::ComputerMut<(&str, &str, Colors, u32), Arc<LayoutJob>> for Painter {
    fn compute(
        &mut self,
        (code, language, colors, size): (&str, &str, Colors, u32),
    ) -> Arc<LayoutJob> {
        Arc::new(job(code, language, colors, f32::from_bits(size)))
    }
}

/// `code` in `language`, colored by `theme` in its fixed-width face, as
/// text to lay out: read once while it is shown unchanged in the same
/// colors, not every frame (egui keeps it while some frame asks for it).
pub fn layout(ctx: &egui::Context, code: &str, language: &str, theme: &Theme) -> Arc<LayoutJob> {
    let colors = TOKENS.map(|token| color(theme, token));
    let size = theme.mono().size.to_bits();
    ctx.memory_mut(|memory| {
        memory
            .caches
            .cache::<egui::cache::FrameCache<Arc<LayoutJob>, Painter>>()
            .get((code, language, colors, size))
            .clone()
    })
}

#[cfg(test)]
mod tests;
