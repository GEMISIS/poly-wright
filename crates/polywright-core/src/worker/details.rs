//! A notice's plain sentence and its technical details, kept apart so the
//! UI shows raw output only behind a Details toggle.

/// What comes between a notice's plain sentence and its technical details
/// (what git or a tool said, an OS error), which the UI keeps behind a
/// Details toggle. Raw output never leads a notice.
pub const DETAILS: &str = "\n\nDetails:\n";

/// A notice or refusal that says `plain` and keeps `details` behind
/// Details; just `plain` when there are none.
pub fn with_details(plain: &str, details: &str) -> String {
    match details.trim() {
        "" => plain.to_string(),
        details => format!("{plain}{DETAILS}{details}"),
    }
}

/// A notice's plain sentence, and its details when it has any.
pub fn split_details(text: &str) -> (&str, Option<&str>) {
    match text.split_once(DETAILS) {
        Some((plain, details)) => (plain, Some(details)),
        None => (text, None),
    }
}
