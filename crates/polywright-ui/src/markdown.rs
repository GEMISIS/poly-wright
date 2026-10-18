//! Just enough Markdown for a conversation: paragraphs, headings, bullet and
//! numbered lists, fenced code blocks, inline code, bold and links.
//!
//! Parsing is separate from drawing, so every rule is unit-tested without a
//! window. Anything not recognised is shown as the text it is, never dropped.

/// A run of text inside a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Span {
    /// Plain text.
    Text(String),
    /// `inline code`.
    Code(String),
    /// **Bold** text.
    Strong(String),
    /// A `[label](url)` link.
    Link {
        /// What it says.
        text: String,
        /// Where it goes, as written.
        url: String,
    },
}

/// One block of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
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
}

/// Parse `text` into blocks.
pub(crate) fn parse(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(lines) = code.as_mut() {
            if trimmed.starts_with("```") {
                blocks.push(Block::Code(lines.join("\n")));
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if trimmed.starts_with("```") {
            flush(&mut paragraph, &mut blocks);
            code = Some(Vec::new());
        } else if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks);
        } else if let Some(block) = line_block(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(block);
        } else {
            paragraph.push(trimmed);
        }
    }
    flush(&mut paragraph, &mut blocks);
    // An unclosed fence still shows what was in it.
    if let Some(lines) = code {
        blocks.push(Block::Code(lines.join("\n")));
    }
    blocks
}

/// The block a single trimmed line makes on its own: a heading or a list item.
fn line_block(line: &str) -> Option<Block> {
    if let Some((level, rest)) = heading_text(line) {
        return Some(Block::Heading(level, spans(rest)));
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

/// End the paragraph being collected, if any.
fn flush(paragraph: &mut Vec<&str>, blocks: &mut Vec<Block>) {
    if !paragraph.is_empty() {
        blocks.push(Block::Paragraph(spans(&paragraph.join(" "))));
        paragraph.clear();
    }
}

/// Split one line of text into plain, code and bold runs. An unmatched
/// backtick or `**` is kept as written.
pub(crate) fn spans(text: &str) -> Vec<Span> {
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
        push_plain(out, found.before);
        out.push(Span::Link {
            text: found.text.to_string(),
            url: found.url.to_string(),
        });
        rest = found.after;
    }
    push_plain(out, rest);
}

/// Append plain text, skipping empty runs.
fn push_plain(out: &mut Vec<Span>, text: &str) {
    if !text.is_empty() {
        out.push(Span::Text(text.to_string()));
    }
}

/// A link found in plain text, and the text around it.
struct Found<'a> {
    before: &'a str,
    text: &'a str,
    url: &'a str,
    after: &'a str,
}

/// The first `[label](url)` in `text`: a label and a url, neither empty, and
/// no space in the url.
fn link(text: &str) -> Option<Found<'_>> {
    let (before, rest) = text.split_once('[')?;
    let (label, rest) = rest.split_once("](")?;
    let (url, after) = rest.split_once(')')?;
    let valid = !label.is_empty() && !url.is_empty() && !url.contains(' ');
    valid.then_some(Found {
        before,
        text: label,
        url,
        after,
    })
}

#[cfg(test)]
mod tests;
