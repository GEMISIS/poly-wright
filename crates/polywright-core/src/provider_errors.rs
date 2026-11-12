//! A Leviath provider error's text, as a person reads it.
//!
//! Since Leviath #1108 a provider error says whether its request went out
//! with a bracketed tag (`[sent]`, `[not-sent]` or `[sent-unknown]`) written
//! where the error's kind label is, at the head of its message: `Request
//! failed: [timeout] [sent] ...`. The tag is for a program to read, and
//! PolyWright has read it into its spend ledger before any text is shown, so
//! every message PolyWright shows or keeps for the user goes through
//! [`without_sent_tags`]: the Project Agent's own turn errors, and a
//! specialist's failure as the user's `lev` reports it, whose run error is
//! the same error's text.

/// The tags Leviath writes to say whether a request went out.
const SENT_TAGS: [&str; 3] = ["[sent]", "[not-sent]", "[sent-unknown]"];

/// `text` without the tags that say whether a request went out, everything
/// else as it was, the kind's own label included.
///
/// A tag is taken out only where Leviath writes one: at the head of a
/// message, which is the start of the text, after a `: ` or a `(` (the
/// error's own prefix, or an unusable provider's detail in brackets), after
/// any other tags in that place (`[timeout] [sent]`). The same word in
/// brackets further into a message is the provider's own text and is kept.
pub fn without_sent_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, tag, after)) = next_tag(rest) {
        out.push_str(before);
        match at_head(&out) {
            true => rest = after.strip_prefix(' ').unwrap_or(after),
            false => {
                out.push_str(tag);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The first of [`SENT_TAGS`] in `text`, with the text before and after it.
fn next_tag(text: &str) -> Option<(&str, &'static str, &str)> {
    SENT_TAGS
        .iter()
        .filter_map(|tag| {
            text.split_once(tag)
                .map(|(before, after)| (before, *tag, after))
        })
        .min_by_key(|(before, _, _)| before.len())
}

/// Whether text continuing from `before` is at the head of a message, past
/// any tags already there.
fn at_head(before: &str) -> bool {
    let mut before = before;
    while let Some(tagged) = before.strip_suffix("] ") {
        let Some((head, word)) = tagged.rsplit_once('[') else {
            break;
        };
        let is_tag = !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
        if !is_tag {
            break;
        }
        before = head;
    }
    before.is_empty() || before.ends_with(": ") || before.ends_with('(')
}

#[cfg(test)]
mod tests;
