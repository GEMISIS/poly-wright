//! Text shortened to fit: labels lose their end, paths their middle.

/// The ellipsis shortened text ends or breaks with.
pub(crate) const ELLIPSIS: char = '…';

/// `text` cut to at most `max_chars` characters by dropping its end, which
/// for a label keeps the words it starts with.
pub(crate) fn truncate_end(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let head: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}{ELLIPSIS}", head.trim_end())
}

/// `text` cut to at most `max_chars` characters by dropping its middle,
/// which for a path keeps both its head and its informative tail.
pub(crate) fn truncate_middle(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let head = keep / 3;
    let tail = keep - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}{ELLIPSIS}{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_kept_whole() {
        assert_eq!(truncate_end("Roadmap", 10), "Roadmap");
        assert_eq!(truncate_middle("/a/b", 10), "/a/b");
    }

    #[test]
    fn labels_lose_their_end() {
        assert_eq!(truncate_end("Scanning Northstar", 9), "Scanning…");
        assert_eq!(truncate_end("abcdef", 4), "abc…");
    }

    #[test]
    fn paths_lose_their_middle() {
        let path = "/Users/sam/Projects/clients/acme/northstar";
        let short = truncate_middle(path, 24);
        assert_eq!(short.chars().count(), 24);
        assert!(short.starts_with("/Users/"), "{short}");
        assert!(short.ends_with("acme/northstar"), "{short}");
        assert!(short.contains(ELLIPSIS));
    }
}
