//! A screenplay written as plain text, read into the parts of a script
//! page: the core of Fountain, with no markup to learn. Pure and
//! unit-tested without a window.
//!
//! - A scene heading starts `INT.`, `EXT.`, `EST.`, `INT./EXT.`, `INT/EXT`
//!   or `I/E` (in either case), or with a `.` that is then left out.
//! - A character cue is a line in capitals after a blank line, with text
//!   under it; what follows until the next blank line is what they say,
//!   a line in brackets among it a parenthetical.
//! - A transition is a line in capitals ending `TO:`, blank lines around it.
//! - Everything else is action, its lines kept as written.

/// One part of a script page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Element {
    /// Where and when a scene is: `INT. KITCHEN - NIGHT`.
    Scene(String),
    /// What happens, its lines as written.
    Action(String),
    /// Who speaks next: `MARA`, `MARA (V.O.)`.
    Character(String),
    /// How a line is said: `(quietly)`.
    Parenthetical(String),
    /// What is said, its lines as written.
    Dialogue(String),
    /// How one scene gives way to the next: `CUT TO:`.
    Transition(String),
}

/// What a scene heading starts with, before a `.` or a space.
const SCENE_STARTS: [&str; 6] = ["INT./EXT", "INT/EXT", "INT", "EXT", "EST", "I/E"];

/// Whether `line` has letters and none of them small.
fn capitals(line: &str) -> bool {
    line.chars().any(char::is_alphabetic) && !line.chars().any(char::is_lowercase)
}

/// The scene heading `line` is, if it is one.
fn scene(line: &str) -> Option<String> {
    if let Some(forced) = line.strip_prefix('.') {
        let named = forced.starts_with(|c: char| c.is_alphanumeric());
        return named.then(|| forced.trim().to_owned());
    }
    let upper = line.to_uppercase();
    SCENE_STARTS
        .iter()
        .filter_map(|start| upper.strip_prefix(start))
        .any(|rest| rest.starts_with(['.', ' ']))
        .then(|| line.to_owned())
}

/// Whether `line` is a character cue: capitals before any bracketed
/// extension (`(V.O.)`, `(cont'd)`).
fn cue(line: &str) -> bool {
    capitals(line.split('(').next().unwrap_or_default())
}

/// `text` (a screenplay as plain text) as the parts of a script page, in
/// order.
pub fn parse(text: &str) -> Vec<Element> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut out: Vec<Element> = Vec::new();
    let mut at = 0;
    // Whether the line before was blank (the start counts).
    let mut opened = true;
    while let Some(line) = lines.get(at).copied() {
        at += 1;
        if line.is_empty() {
            opened = true;
            continue;
        }
        let next = lines.get(at).copied().unwrap_or_default();
        let (first, opens) = (opened, next.is_empty());
        opened = false;
        if let Some(heading) = scene(line).filter(|_| first) {
            out.push(Element::Scene(heading));
        } else if first && opens && capitals(line) && line.ends_with("TO:") {
            out.push(Element::Transition(line.to_owned()));
        } else if first && !opens && cue(line) {
            out.push(Element::Character(line.to_owned()));
            at = speech(&lines, at, &mut out);
        } else if let (false, Some(Element::Action(action))) = (first, out.last_mut()) {
            // More of the same paragraph.
            action.push('\n');
            action.push_str(line);
        } else {
            out.push(Element::Action(line.to_owned()));
        }
    }
    out
}

/// Read what a character says from `lines[at]` until a blank line, into
/// `out`; the place of the line after it.
fn speech(lines: &[&str], mut at: usize, out: &mut Vec<Element>) -> usize {
    while let Some(line) = lines.get(at).copied().filter(|line| !line.is_empty()) {
        at += 1;
        if line.starts_with('(') && line.ends_with(')') {
            out.push(Element::Parenthetical(line.to_owned()));
        } else if let Some(Element::Dialogue(said)) = out.last_mut() {
            said.push('\n');
            said.push_str(line);
        } else {
            out.push(Element::Dialogue(line.to_owned()));
        }
    }
    at
}

#[cfg(test)]
mod tests;
