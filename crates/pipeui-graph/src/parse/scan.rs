//! Reading one line of a diagram: ids, shapes, labels and arrows, each
//! failure placed at its column and worded so an agent can fix it.

use crate::{Arrows, DiagramError, Shape, Stroke};

/// The longest an edge can span, in rows; more dashes change nothing.
const MAX_LENGTH: usize = 6;

/// What the shapes look like in the source, for errors that list them.
pub(super) const SHAPES: &str = "A[text], A(text), A([text]), A((text)), A{text}, A[[text]], \
    A[(text)] or A>text]";

/// The edges, for errors that list them.
pub(super) const ARROWS: &str = "-->, ---, -.->, -.-, ==> or ===";

/// A cursor over one line.
pub(super) struct Line {
    chars: Vec<char>,
    pos: usize,
    number: usize,
}

/// An arrow between two groups of nodes, with its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Arrow {
    pub(super) stroke: Stroke,
    pub(super) arrows: Arrows,
    pub(super) length: usize,
    pub(super) label: Option<String>,
}

impl Line {
    /// A cursor at the start of `text`, line `number` from 1.
    pub(super) fn new(text: &str, number: usize) -> Self {
        Self {
            chars: text.chars().collect(),
            pos: 0,
            number,
        }
    }

    /// The character at the cursor.
    pub(super) fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    /// The character `ahead` places past the cursor.
    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.pos + ahead).copied()
    }

    /// Step past `c` if it is at the cursor.
    pub(super) fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        self.pos += usize::from(found);
        found
    }

    /// Whether `text` is at the cursor.
    pub(super) fn starts_with(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(i, c)| self.peek_at(i) == Some(c))
    }

    /// Step past `text` if it is at the cursor.
    pub(super) fn eat_str(&mut self, text: &str) -> bool {
        let found = self.starts_with(text);
        if found {
            self.pos += text.chars().count();
        }
        found
    }

    /// Step past spaces and tabs.
    pub(super) fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    /// Whether the line has nothing left.
    pub(super) fn at_end(&self) -> bool {
        self.pos >= self.chars.len()
    }

    /// Whether the statement ends here: at `;` or the end of the line.
    pub(super) fn at_statement_end(&self) -> bool {
        matches!(self.peek(), None | Some(';'))
    }

    /// The cursor's column, from 1.
    pub(super) fn column(&self) -> usize {
        self.pos + 1
    }

    /// The line's number, from 1.
    pub(super) fn number(&self) -> usize {
        self.number
    }

    /// An error at `column` of this line.
    pub(super) fn error_at(&self, column: usize, message: impl Into<String>) -> DiagramError {
        DiagramError {
            line: self.number,
            column,
            message: message.into(),
        }
    }

    /// An error at the cursor.
    pub(super) fn error(&self, message: impl Into<String>) -> DiagramError {
        self.error_at(self.column(), message)
    }

    /// What is at the cursor, for an error: the next word or character in
    /// backticks, or "the end of the line".
    pub(super) fn found(&self) -> String {
        let rest: String = self.chars[self.pos..]
            .iter()
            .skip_while(|c| c.is_whitespace())
            .take_while(|c| !c.is_whitespace())
            .take(12)
            .collect();
        if rest.is_empty() {
            "the end of the line".to_string()
        } else {
            format!("`{rest}`")
        }
    }

    /// The word at the cursor, if one ends there at a space, `;` or the end
    /// of the line, without stepping past it.
    pub(super) fn keyword(&self) -> Option<String> {
        let word: String = self.chars[self.pos..]
            .iter()
            .take_while(|c| c.is_alphanumeric())
            .collect();
        let after = self.peek_at(word.chars().count());
        let ends = matches!(after, None | Some(';')) || after.is_some_and(char::is_whitespace);
        (ends && !word.is_empty()).then_some(word)
    }

    /// Step past `count` characters.
    pub(super) fn advance(&mut self, count: usize) {
        self.pos += count;
    }

    /// The node id at the cursor: letters, digits and `_`, with single `-`
    /// inside. Empty when there is none.
    pub(super) fn id(&mut self) -> String {
        let mut id = String::new();
        while let Some(c) = self.peek() {
            let inner_dash = c == '-' && !id.is_empty() && self.peek_at(1).is_some_and(is_id_char);
            if !is_id_char(c) && !inner_dash {
                break;
            }
            id.push(c);
            self.pos += 1;
        }
        id
    }

    /// Everything up to the end of the statement, trimmed.
    pub(super) fn rest(&mut self) -> String {
        self.until(';')
    }

    /// Everything up to `stop` or the end of the line, trimmed, leaving
    /// `stop` at the cursor.
    pub(super) fn until(&mut self, stop: char) -> String {
        let mut text = String::new();
        while let Some(c) = self.peek().filter(|&c| c != stop) {
            text.push(c);
            self.pos += 1;
        }
        text.trim().to_string()
    }

    /// A double-quoted string at the cursor, without its quotes, or `None`
    /// when the cursor isn't at a quote.
    pub(super) fn quoted(&mut self) -> Result<Option<String>, DiagramError> {
        let start = self.column();
        if !self.eat('"') {
            return Ok(None);
        }
        let mut text = String::new();
        loop {
            match self.peek() {
                None => {
                    return Err(self.error_at(
                        start,
                        "This quote isn't closed: add the closing `\"` (write a quote inside \
                         a label as `#quot;`).",
                    ));
                }
                Some('"') => {
                    self.pos += 1;
                    return Ok(Some(text));
                }
                Some(c) => {
                    text.push(c);
                    self.pos += 1;
                }
            }
        }
    }

    /// The shape and raw label written right after node `id`, if any.
    pub(super) fn shape(&mut self, id: &str) -> Result<Option<(Shape, String)>, DiagramError> {
        let start = self.column();
        for unsupported in ["[/", "[\\", "(((", "{{"] {
            if self.starts_with(unsupported) {
                return Err(self.error(format!(
                    "The shape `{id}{unsupported}…` isn't supported. Use one of {SHAPES}."
                )));
            }
        }
        let shapes = [
            ("[[", "]]", Shape::Subroutine),
            ("[(", ")]", Shape::Cylinder),
            ("[", "]", Shape::Box),
            ("((", "))", Shape::Circle),
            ("([", "])", Shape::Stadium),
            ("(", ")", Shape::Rounded),
            ("{", "}", Shape::Diamond),
            (">", "]", Shape::Flag),
        ];
        let Some(&(open, close, shape)) = shapes.iter().find(|(open, ..)| self.starts_with(open))
        else {
            return Ok(None);
        };
        self.advance(open.chars().count());
        self.skip_space();
        let label = match self.quoted()? {
            Some(text) => {
                self.skip_space();
                text
            }
            None => self.unquoted(id, close)?,
        };
        if !self.eat_str(close) {
            return Err(self.error(format!(
                "Expected `{close}` to close the label of `{id}` (opened at column {start}), \
                 found {}.",
                self.found()
            )));
        }
        Ok(Some((shape, label)))
    }

    /// An unquoted label, up to `close`.
    fn unquoted(&mut self, id: &str, close: &str) -> Result<String, DiagramError> {
        let mut text = String::new();
        while let Some(c) = self.peek().filter(|_| !self.starts_with(close)) {
            if "[](){}\"".contains(c) {
                return Err(self.error(format!(
                    "`{c}` in a label must be quoted: write `{id}[\"{}{c}…\"]`, putting the \
                     whole label in double quotes.",
                    text.trim_start()
                )));
            }
            text.push(c);
            self.pos += 1;
        }
        Ok(text)
    }

    /// The arrow at the cursor, with its label, or `None` when the cursor
    /// isn't at one.
    pub(super) fn arrow(&mut self) -> Result<Option<Arrow>, DiagramError> {
        let start = self.column();
        let both = self.eat('<');
        let parsed = match self.peek() {
            Some('=') => self.run('=', "=="),
            Some('-') if self.peek_at(1) == Some('.') => self.dotted(),
            Some('-') => self.run('-', "--"),
            _ if both => {
                return Err(self.error_at(
                    start,
                    format!(
                        "`<` starts an arrow with heads at both ends, such as `<-->`. Use one \
                         of {ARROWS}, or `<-->`."
                    ),
                ));
            }
            _ => return Ok(None),
        };
        let both_ends = "An arrow that starts with `<` must end with `>`, such as `<-->`.";
        let mut arrow = match parsed {
            Ok(arrow) if both && arrow.arrows == Arrows::None => {
                return Err(self.error_at(start, both_ends));
            }
            Err(_) if both => return Err(self.error_at(start, both_ends)),
            Ok(arrow) => arrow,
            Err(error) => return Err(error),
        };
        if both {
            arrow.arrows = Arrows::Both;
        }
        self.skip_space();
        let pipe = self.column();
        if self.eat('|') {
            self.skip_space();
            let text = match self.quoted()? {
                Some(text) => {
                    self.skip_space();
                    text
                }
                None => self.until('|'),
            };
            if !self.eat('|') {
                return Err(self.error_at(
                    pipe,
                    "This edge label isn't closed: write it as `A -->|text| B`.",
                ));
            }
            if arrow.label.is_some() {
                return Err(self.error_at(
                    pipe,
                    "This edge already has a label: use `A -- text --> B` or `A -->|text| B`, \
                     not both.",
                ));
            }
            arrow.label = Some(text);
        }
        Ok(Some(arrow))
    }

    /// A solid (`-`) or thick (`=`) arrow, which may hold a label between
    /// its two halves (`-- text -->`).
    fn run(&mut self, c: char, opener: &str) -> Result<Arrow, DiagramError> {
        let start = self.column();
        let stroke = if c == '=' {
            Stroke::Thick
        } else {
            Stroke::Solid
        };
        let count = self.count(c);
        let end = self.peek_at(1);
        if count >= 2
            && matches!(self.peek(), Some('o' | 'x'))
            && end.is_none_or(char::is_whitespace)
        {
            return Err(self.error_at(
                start,
                format!("Circle and cross edge ends (`--o`, `--x`) aren't supported. Use one of {ARROWS}."),
            ));
        }
        if count == 2 && !self.starts_with(">") {
            let label = self.inline_label(start, opener)?;
            let mut arrow = self.closing(c, start)?;
            arrow.label = Some(label);
            return Ok(arrow);
        }
        self.end_of_run(c, count, stroke, start)
    }

    /// The end of a run of `count` `c`s: `>` for an arrow, or nothing for a
    /// line of three or more.
    fn end_of_run(
        &mut self,
        c: char,
        count: usize,
        stroke: Stroke,
        start: usize,
    ) -> Result<Arrow, DiagramError> {
        let (arrows, length) = match (self.eat('>'), count) {
            (true, 2..) => (Arrows::End, count - 1),
            (false, 3..) => (Arrows::None, count - 2),
            _ => {
                return Err(self.error_at(
                    start,
                    format!(
                        "`{}` isn't an edge. Use one of {ARROWS}.",
                        c.to_string().repeat(count)
                    ),
                ));
            }
        };
        Ok(Arrow {
            stroke,
            arrows,
            length: length.min(MAX_LENGTH),
            label: None,
        })
    }

    /// The second half of a labeled solid or thick arrow: `-->` or `---`.
    fn closing(&mut self, c: char, start: usize) -> Result<Arrow, DiagramError> {
        let stroke = if c == '=' {
            Stroke::Thick
        } else {
            Stroke::Solid
        };
        let count = self.count(c);
        self.end_of_run(c, count, stroke, start)
    }

    /// A dotted arrow: `-.->`, `-.-`, or `-. text .->`.
    fn dotted(&mut self) -> Result<Arrow, DiagramError> {
        let start = self.column();
        self.advance(1);
        let dots = self.count('.');
        let label = if self.starts_with("-") {
            None
        } else {
            let label = self.inline_label(start, ".-")?;
            self.count('.');
            Some(label)
        };
        // Both ways end at the `-` that closes the dots.
        self.advance(1);
        let arrows = if self.eat('>') {
            Arrows::End
        } else {
            Arrows::None
        };
        Ok(Arrow {
            stroke: Stroke::Dotted,
            arrows,
            length: dots.min(MAX_LENGTH),
            label,
        })
    }

    /// The label inside an arrow, up to `closer`, which is left at the
    /// cursor.
    fn inline_label(&mut self, start: usize, closer: &str) -> Result<String, DiagramError> {
        let mut text = String::new();
        while !self.starts_with(closer) {
            let Some(c) = self.peek() else {
                return Err(self.error_at(
                    start,
                    "This edge label isn't closed: write it as `A -- text --> B`, or as \
                     `A -->|text| B`.",
                ));
            };
            text.push(c);
            self.pos += 1;
        }
        Ok(unquote(&text))
    }

    /// Step past a run of `c`, returning how long it was.
    fn count(&mut self, c: char) -> usize {
        let start = self.pos;
        while self.eat(c) {}
        self.pos - start
    }
}

/// Whether `c` can be in a node id.
pub(super) fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `text` trimmed, without one pair of surrounding double quotes.
fn unquote(text: &str) -> String {
    let text = text.trim();
    text.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(text)
        .to_string()
}

/// The entities a label may hold, and what each writes.
const ENTITIES: [(&str, &str); 7] = [
    ("#quot;", "\""),
    ("&quot;", "\""),
    ("&amp;", "&"),
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&#39;", "'"),
    ("&nbsp;", " "),
];

/// A label as it reads: `<br/>` as a line break, entities written out,
/// other HTML tags dropped, and each line trimmed.
pub(super) fn decode(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find(['<', '&', '#']) {
        let (before, tail) = rest.split_at(start);
        out.push_str(before);
        let (written, used) = token(tail);
        out.push_str(written);
        rest = tail.split_at(used).1;
    }
    out.push_str(rest);
    out.split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the `<`, `&` or `#` starting `tail` writes, and how many bytes of
/// `tail` it uses.
fn token(tail: &str) -> (&str, usize) {
    if let Some((entity, written)) = ENTITIES.iter().find(|(entity, _)| tail.starts_with(entity)) {
        return (written, entity.len());
    }
    let tag = tail
        .strip_prefix('<')
        .and_then(|inner| inner.split_once('>'))
        .map(|(body, _)| body)
        .filter(|body| !body.starts_with(char::is_whitespace));
    match tag.map(|body| (body, tag_name(body))) {
        Some((body, name)) if name.eq_ignore_ascii_case("br") => ("\n", body.len() + 2),
        Some((body, name)) if !name.is_empty() => ("", body.len() + 2),
        // `<`, `&` and `#` are one byte each.
        _ => (tail.split_at(1).0, 1),
    }
}

/// The name of the HTML tag whose body is `body`, such as `br` for `br /`,
/// or `""` when it isn't a tag.
fn tag_name(body: &str) -> &str {
    let name = body
        .trim_start_matches('/')
        .split(|c: char| c.is_whitespace() || c == '/')
        .next()
        .unwrap_or_default();
    if name.chars().all(|c| c.is_ascii_alphanumeric())
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        name
    } else {
        ""
    }
}

#[cfg(test)]
mod tests;
