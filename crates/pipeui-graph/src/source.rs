//! Where a text's Mermaid source is, as a diagram view reads it: its first
//! fenced `mermaid` block when it is Markdown with one, else all of it.
//!
//! The view that draws a text and a tool that checks one before it is
//! written both read it here, so what is checked is what is drawn. A fence
//! opens on a line that starts (after spaces) with three backticks, its
//! info string the word after them, and closes on the next such line; a
//! fence left open runs to the end. A fence in a `>` quote is quoted text,
//! not a block.

/// One Mermaid source in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// How many of the text's lines come before it: a line `n` of the
    /// source is line `before + n` of the text.
    pub before: usize,
    /// The source.
    pub text: String,
}

/// Every fenced `mermaid` block of `text`, in order.
pub fn mermaid_blocks(text: &str) -> Vec<Source> {
    let mut blocks = Vec::new();
    let mut open: Option<(usize, bool, Vec<&str>)> = None;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if let Some((before, mermaid, lines)) = open.as_mut() {
            if trimmed.starts_with("```") {
                if *mermaid {
                    blocks.push(Source {
                        before: *before,
                        text: lines.join("\n"),
                    });
                }
                open = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if trimmed.starts_with('>') {
            continue;
        }
        if let Some(info) = trimmed.strip_prefix("```") {
            let mermaid = info.trim().eq_ignore_ascii_case("mermaid");
            open = Some((index + 1, mermaid, Vec::new()));
        }
    }
    if let Some((before, true, lines)) = open {
        blocks.push(Source {
            before,
            text: lines.join("\n"),
        });
    }
    blocks
}

/// The Mermaid source a diagram view draws from `text`: its first fenced
/// `mermaid` block, else all of it.
pub fn source_of(text: &str) -> Source {
    mermaid_blocks(text)
        .into_iter()
        .next()
        .unwrap_or_else(|| Source {
            before: 0,
            text: text.to_owned(),
        })
}

#[cfg(test)]
mod tests;
