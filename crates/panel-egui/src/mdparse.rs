//! Just enough Markdown for a panel's documents: paragraphs, headings,
//! bullet and numbered lists, quotes, tables, rules, fenced code blocks (a
//! `mermaid` one is a diagram), inline code, bold, italics, links and
//! `![alt](path)` images. Ported from PolyWright's own parser.
//!
//! Parsing is separate from drawing, so every rule is unit-tested without a
//! window. Anything not recognised is shown as the text it is, never dropped.

/// A run of text inside a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    /// Plain text.
    Text(String),
    /// `inline code`.
    Code(String),
    /// **Bold** text.
    Strong(String),
    /// *Italic* text.
    Emphasis(String),
    /// A `[label](url)` link.
    Link {
        /// What it says.
        text: String,
        /// Where it goes, as written.
        url: String,
    },
    /// An `![alt](path)` image.
    Image {
        /// What it shows.
        alt: String,
        /// Where the picture is, as written.
        url: String,
    },
}

/// One block of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A paragraph; its lines are joined with spaces.
    Paragraph(Vec<Span>),
    /// A heading, with its level from 1 (`#`) to 6 (`######`).
    Heading(u8, Vec<Span>),
    /// A bullet-list item.
    Bullet(Vec<Span>),
    /// A numbered-list item, with its number as written, such as `2.`.
    Numbered(String, Vec<Span>),
    /// A fenced code block, verbatim.
    Code(String),
    /// A fenced `mermaid` block: a diagram's source, verbatim.
    Diagram(String),
    /// A `>` quote; its lines are joined with spaces.
    Quote(Vec<Span>),
    /// A table: its header cells and its rows, as plain text. Every row has
    /// as many cells as the header.
    Table {
        /// The header cells.
        header: Vec<String>,
        /// The rows.
        rows: Vec<Vec<String>>,
    },
    /// A horizontal rule: `---`, `***` or `___`.
    Rule,
}

/// A fenced block being collected: its info string and lines.
struct Fence<'a> {
    /// The word after the opening backticks, such as `rust`.
    info: &'a str,
    /// Its lines, verbatim.
    lines: Vec<&'a str>,
}

impl Fence<'_> {
    /// The block it makes.
    fn block(&self) -> Block {
        let text = self.lines.join("\n");
        if self.info.eq_ignore_ascii_case("mermaid") {
            Block::Diagram(text)
        } else {
            Block::Code(text)
        }
    }
}

/// Parse `text` into blocks.
pub fn parse(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut quote: Vec<&str> = Vec::new();
    let mut fence: Option<Fence<'_>> = None;
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
        index += 1;
        if let Some(open) = fence.as_mut() {
            if trimmed.starts_with("```") {
                blocks.push(open.block());
                fence = None;
            } else {
                open.lines.push(line);
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            flush(&mut paragraph, &mut blocks, Block::Paragraph);
            let rest = rest.trim();
            if rest.is_empty() {
                flush(&mut quote, &mut blocks, Block::Quote);
            } else {
                quote.push(rest);
            }
            continue;
        }
        flush(&mut quote, &mut blocks, Block::Quote);
        if let Some(info) = trimmed.strip_prefix("```") {
            flush(&mut paragraph, &mut blocks, Block::Paragraph);
            fence = Some(Fence {
                info: info.trim(),
                lines: Vec::new(),
            });
        } else if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks, Block::Paragraph);
        } else if let Some(table) = table(trimmed, &lines[index..]) {
            flush(&mut paragraph, &mut blocks, Block::Paragraph);
            index += table.lines;
            blocks.push(table.block);
        } else if let Some(block) = line_block(trimmed) {
            flush(&mut paragraph, &mut blocks, Block::Paragraph);
            blocks.push(block);
        } else {
            paragraph.push(trimmed);
        }
    }
    flush(&mut paragraph, &mut blocks, Block::Paragraph);
    flush(&mut quote, &mut blocks, Block::Quote);
    // An unclosed fence still shows what was in it.
    if let Some(open) = fence {
        blocks.push(open.block());
    }
    blocks
}

/// The block a single trimmed line makes on its own: a heading, a rule or
/// a list item.
fn line_block(line: &str) -> Option<Block> {
    if let Some((level, rest)) = heading_text(line) {
        return Some(Block::Heading(level, spans(rest)));
    }
    if is_rule(line) {
        return Some(Block::Rule);
    }
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(marker) {
            return Some(Block::Bullet(spans(rest.trim())));
        }
    }
    let (number, rest) = line.split_once(". ")?;
    let numeric = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    numeric.then(|| Block::Numbered(format!("{number}."), spans(rest.trim())))
}

/// Whether `line` is a rule: three or more of one of `-`, `*` or `_`.
fn is_rule(line: &str) -> bool {
    ['-', '*', '_']
        .iter()
        .any(|mark| line.len() >= 3 && line.chars().all(|c| c == *mark))
}

/// The level and text of a heading line (`#` to `######` and a space), if
/// it is one.
fn heading_text(line: &str) -> Option<(u8, &str)> {
    let rest = line.trim_start_matches('#');
    let level = line.len() - rest.len();
    let text = rest.strip_prefix(' ')?;
    (1..=6)
        .contains(&level)
        .then_some((level as u8, text.trim()))
}

/// A table found at a line, and how many lines after it belong to it.
struct Found {
    /// The table.
    block: Block,
    /// The lines it took after its header: the separator and the rows.
    lines: usize,
}

/// The table whose header is `line` and whose separator and rows start
/// `after` it: a header row of `|` cells, a separator of dashes
/// (`|---|:--:|`), then every following row that starts with `|`.
fn table(line: &str, after: &[&str]) -> Option<Found> {
    if !line.starts_with('|') {
        return None;
    }
    let separator = after.first()?.trim();
    let dashes = separator.starts_with('|')
        && cells(separator).iter().all(|cell| {
            let cell = cell.trim_matches(':');
            !cell.is_empty() && cell.chars().all(|c| c == '-')
        });
    if !dashes {
        return None;
    }
    let header = cells(line);
    let width = header.len();
    let rows: Vec<Vec<String>> = after[1..]
        .iter()
        .map(|row| row.trim())
        .take_while(|row| row.starts_with('|'))
        .map(|row| {
            let mut cells = cells(row);
            cells.resize(width, String::new());
            cells
        })
        .collect();
    Some(Found {
        lines: rows.len() + 1,
        block: Block::Table { header, rows },
    })
}

/// The cells of a `| a | b |` row, trimmed, as plain text.
fn cells(row: &str) -> Vec<String> {
    let inner = row.strip_prefix('|').unwrap_or(row);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner
        .split('|')
        .map(|cell| plain(&spans(cell.trim())))
        .collect()
}

/// What `spans` say, without their marks.
pub fn plain(spans: &[Span]) -> String {
    spans
        .iter()
        .map(|span| match span {
            Span::Text(text)
            | Span::Code(text)
            | Span::Strong(text)
            | Span::Emphasis(text)
            | Span::Link { text, .. }
            | Span::Image { alt: text, .. } => text.as_str(),
        })
        .collect()
}

/// End the run of `lines` being collected, if any, as the block `make`
/// builds from their spans.
fn flush(lines: &mut Vec<&str>, blocks: &mut Vec<Block>, make: fn(Vec<Span>) -> Block) {
    if !lines.is_empty() {
        blocks.push(make(spans(&lines.join(" "))));
        lines.clear();
    }
}

/// Split one line of text into plain, code and bold runs. An unmatched
/// backtick or `**` is kept as written.
pub fn spans(text: &str) -> Vec<Span> {
    let parts: Vec<&str> = text.split('`').collect();
    let last = parts.len() - 1;
    // Code runs sit between pairs of backticks; with an odd count, the last
    // one has no partner.
    let paired = parts.len() % 2 == 1;
    let mut out = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let is_code = index % 2 == 1;
        if is_code && (paired || index < last) {
            out.push(Span::Code((*part).to_string()));
        } else if is_code {
            strong_spans(&format!("`{part}"), &mut out);
        } else {
            strong_spans(part, &mut out);
        }
    }
    out
}

/// Split plain text into plain and bold runs, appending them to `out`.
fn strong_spans(text: &str, out: &mut Vec<Span>) {
    let parts: Vec<&str> = text.split("**").collect();
    let last = parts.len() - 1;
    let paired = parts.len() % 2 == 1;
    for (index, part) in parts.iter().enumerate() {
        let is_strong = index % 2 == 1;
        if is_strong && (paired || index < last) {
            out.push(Span::Strong((*part).to_string()));
        } else if is_strong {
            push_text(out, &format!("**{part}"));
        } else {
            push_text(out, part);
        }
    }
}

/// Append plain text, with any `[label](url)` links in it as link runs.
fn push_text(out: &mut Vec<Span>, text: &str) {
    let mut rest = text;
    while let Some(found) = link(rest) {
        match found.before.strip_suffix('!') {
            Some(before) => {
                push_plain(out, before);
                out.push(Span::Image {
                    alt: found.text.to_string(),
                    url: found.url.to_string(),
                });
            }
            None => {
                push_plain(out, found.before);
                out.push(Span::Link {
                    text: found.text.to_string(),
                    url: found.url.to_string(),
                });
            }
        }
        rest = found.after;
    }
    push_plain(out, rest);
}

/// Append plain text, with any `*italic*` or `_italic_` runs in it as
/// emphasis, skipping empty runs.
fn push_plain(out: &mut Vec<Span>, text: &str) {
    let mut rest = text;
    while let Some((before, emphasis, after)) = emphasis(rest) {
        push_run(out, before);
        out.push(Span::Emphasis(emphasis.to_string()));
        rest = after;
    }
    push_run(out, rest);
}

/// Append a run of plain text, unless it is empty.
fn push_run(out: &mut Vec<Span>, text: &str) {
    if !text.is_empty() {
        out.push(Span::Text(text.to_string()));
    }
}

/// The first `*italic*` or `_italic_` in `text`, and the text around it.
///
/// The mark opens before a character that is not a space and closes after
/// one, so `2 * 3 * 4` stays as it is. An underscore also needs no letter
/// or digit outside it, so `snake_case_names` stay whole.
///
/// It is linear in the text: where each mark could close is worked out
/// once, from the end, so an opener never scans the rest of the line for
/// its closer (`*a *a *a …` with no closer would be quadratic).
fn emphasis(text: &str) -> Option<(&str, &str, &str)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let word = |at: Option<&(usize, char)>| at.is_some_and(|(_, c)| c.is_alphanumeric());
    // The first place at or after each index where a `*` (and an `_`)
    // could close.
    let n = chars.len();
    let mut closes = vec![[None::<usize>; 2]; n + 2];
    for at in (1..n).rev() {
        closes[at] = closes[at + 1];
        let (_, c) = chars[at];
        if chars[at - 1].1.is_whitespace() {
            continue;
        }
        match c {
            '*' => closes[at][0] = Some(at),
            '_' if !word(chars.get(at + 1)) => closes[at][1] = Some(at),
            _ => {}
        }
    }
    for (open, (start, mark)) in chars.iter().enumerate() {
        if !matches!(mark, '*' | '_') {
            continue;
        }
        let next = chars.get(open + 1);
        let opens = next.is_some_and(|(_, c)| !c.is_whitespace() && c != mark)
            && (*mark == '*' || !word(open.checked_sub(1).and_then(|at| chars.get(at))));
        if !opens {
            continue;
        }
        let which = usize::from(*mark == '_');
        if let Some(close) = closes[open + 2][which] {
            // Both marks are one byte long.
            let (before, rest) = text.split_at(*start);
            let (inner, after) = rest.split_at(chars[close].0 - start);
            return Some((before, inner.split_at(1).1, after.split_at(1).1));
        }
    }
    None
}

/// A link found in plain text, and the text around it.
struct Link<'a> {
    before: &'a str,
    text: &'a str,
    url: &'a str,
    after: &'a str,
}

/// The first `[label](url)` in `text`: a label and a url, neither empty, and
/// no space in the url.
fn link(text: &str) -> Option<Link<'_>> {
    let (before, rest) = text.split_once('[')?;
    let (label, rest) = rest.split_once("](")?;
    let (url, after) = rest.split_once(')')?;
    let valid = !label.is_empty() && !url.is_empty() && !url.contains(' ');
    valid.then_some(Link {
        before,
        text: label,
        url,
        after,
    })
}

#[cfg(test)]
mod tests;
