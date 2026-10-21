//! Text shortened to fit: labels lose their end, paths their middle; and
//! sizes in words.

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

/// A file's size as people read it: `512 bytes`, `12 KB`, `2.3 MB`.
pub(crate) fn bytes(size: u64) -> String {
    const KB: f64 = 1024.0;
    let size_f = size as f64;
    match size {
        0..1024 => format!("{size} bytes"),
        1024..1_048_576 => format!("{:.0} KB", size_f / KB),
        _ => format!("{:.1} MB", size_f / (KB * KB)),
    }
}

/// A cost in millionths of a dollar, to the cent: `$0.29`; less than a
/// cent but more than nothing reads `<$0.01`.
pub(crate) fn dollars(micros: u64) -> String {
    match micros {
        1..10_000 => "<$0.01".to_string(),
        _ => format!("${:.2}", micros as f64 / 1_000_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cost_reads_in_dollars_and_cents() {
        assert_eq!(dollars(0), "$0.00");
        assert_eq!(dollars(9_999), "<$0.01");
        assert_eq!(dollars(290_654), "$0.29");
        assert_eq!(dollars(12_345_678), "$12.35");
    }

    #[test]
    fn sizes_read_in_the_largest_unit_that_fits() {
        assert_eq!(bytes(512), "512 bytes");
        assert_eq!(bytes(12 * 1024), "12 KB");
        assert_eq!(bytes(2 * 1024 * 1024), "2.0 MB");
        assert_eq!(bytes(3_500_000), "3.3 MB");
    }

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
