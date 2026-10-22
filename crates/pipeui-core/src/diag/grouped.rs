//! A report grouped by root cause, for an agent fixing a panel from it.
//!
//! One mistake often surfaces many times: a schema key renamed in one place
//! leaves every reference to the old name unknown, a camelCase id is
//! refused wherever it is named, and a sink given a button's id leaves every
//! pipe meant for the sink naming ports the button lacks. Listed one per
//! line, those read as dozens of problems, and an agent fixes them one at a
//! time. [`Grouped`] says each root cause once, with how many places it
//! shows in and their pointers (the first [`MAX_POINTERS`]), and a fix:
//!
//! ```text
//! error[unknown-schema] there is no schema "checklist" in schemas (8 places) hint: ...
//!   at /transforms/add-item/in/items, /transforms/add-item/out/items, ...
//! ```
//!
//! - Ids that break the id rule, wherever they are named (as an id, or as
//!   the node or port of a `node.port`), are one group, a line per name with
//!   a valid id to rename it to.
//! - Ids used twice are one group, a line per id with both places.
//! - Unknown ports are grouped by the node they are looked for on, saying
//!   once what it accepts and emits; a node whose id is also used twice is
//!   said to be the likely cause.
//! - Any other problems with the same code, message and hint are one group.
//!
//! A problem that shows once reads as [`Report`]'s own line does.

use std::fmt;

use super::{Code, Diagnostic, Report};

/// The most pointers a group lists; the rest are counted.
pub const MAX_POINTERS: usize = 12;

/// What every id must be, as the id rule's messages end.
const ID_RULE: &str = "1-64 lowercase letters, digits, \"-\" and \"_\", starting with a letter";

/// What a pipe meant for a node whose id is used twice is told.
const DUPLICATE_CAUSE: &str = "is used twice (above): these pipes likely mean its other node";

/// [`Report`] displayed grouped by root cause ([`Report::grouped`]).
#[derive(Debug, Clone, Copy)]
pub struct Grouped<'a>(&'a Report);

impl Report {
    /// This report, displayed with each root cause once ([`Grouped`]).
    pub fn grouped(&self) -> Grouped<'_> {
        Grouped(self)
    }
}

impl fmt::Display for Grouped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let report = self.0;
        let mut lines = render("error", &report.errors);
        if report.omitted > 0 {
            lines.push(format!("... and {} more errors", report.omitted));
        }
        lines.extend(render("warning", &report.warnings));
        f.write_str(&lines.join("\n"))
    }
}

/// What groups problems together.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    /// An id that breaks the id rule.
    BadId,
    /// An id used twice.
    Duplicate,
    /// A port the node of this id lacks.
    Port(String),
    /// The same code, message and hint.
    Same(Code, String, Option<String>),
}

/// The problems of one root cause, in the order they were found.
struct Group<'a> {
    key: Key,
    members: Vec<&'a Diagnostic>,
}

/// `diagnostics`, each line led by `level`, grouped.
fn render(level: &str, diagnostics: &[Diagnostic]) -> Vec<String> {
    let mut groups: Vec<Group<'_>> = Vec::new();
    for diagnostic in diagnostics {
        let key = key(diagnostic);
        match groups.iter_mut().find(|group| group.key == key) {
            Some(group) => group.members.push(diagnostic),
            None => groups.push(Group {
                key,
                members: vec![diagnostic],
            }),
        }
    }
    let twice: Vec<String> = diagnostics
        .iter()
        .filter_map(|diagnostic| duplicate(diagnostic).map(|(id, _)| id))
        .collect();
    let mut said: Option<&str> = None;
    let mut lines = Vec::new();
    for group in &groups {
        let line = match &group.key {
            Key::BadId => bad_ids(level, &group.members),
            Key::Duplicate => duplicates(level, &group.members),
            Key::Port(node) => ports(level, node, &group.members, twice.contains(node)),
            Key::Same(..) => same(level, &group.members, said),
        };
        said = group.members[0].hint.as_deref();
        lines.push(line);
    }
    lines
}

/// What `diagnostic` is grouped by.
fn key(diagnostic: &Diagnostic) -> Key {
    if bad_id(diagnostic).is_some() {
        return Key::BadId;
    }
    if duplicate(diagnostic).is_some() {
        return Key::Duplicate;
    }
    match unknown_port(diagnostic) {
        Some(port) => Key::Port(port.node),
        None => Key::Same(
            diagnostic.code,
            diagnostic.message.clone(),
            diagnostic.hint.clone(),
        ),
    }
}

/// Problems with the same code, message and hint: once, with where. A hint
/// the problem before gave too is not said again.
fn same(level: &str, members: &[&Diagnostic], said: Option<&str>) -> String {
    let first = members[0];
    let hint = match first.hint.as_deref() {
        Some(hint) if Some(hint) == said => " hint: as above".to_owned(),
        Some(hint) => format!(" hint: {hint}"),
        None => String::new(),
    };
    let code = first.code;
    let message = &first.message;
    match members {
        [one] => format!("{level}[{code}] {}: {message}{hint}", at(&one.pointer)),
        many => format!(
            "{level}[{code}] {message} ({} places){hint}\n  at {}",
            many.len(),
            pointers(many)
        ),
    }
}

/// Ids that break the id rule: a line per id, with a valid one to rename
/// it to and where it is named.
fn bad_ids(level: &str, members: &[&Diagnostic]) -> String {
    if let [one] = members {
        return format!("{level}{one}");
    }
    let mut names: Vec<(String, Vec<&Diagnostic>)> = Vec::new();
    for member in members {
        let name = bad_id(member).expect("grouped as a bad id");
        match names.iter_mut().find(|(known, _)| *known == name) {
            Some((_, found)) => found.push(member),
            None => names.push((name, vec![member])),
        }
    }
    let mut text = format!(
        "{level}[{}] {} names are not ids ({ID_RULE}): rename each everywhere it is used, \
         in the code and tests of a transform whose port it names too",
        Code::BadId,
        names.len()
    );
    for (name, found) in &names {
        let to = valid_id(name).map_or_else(String::new, |id| format!(" -> {id:?}"));
        let places = places(found.len());
        text.push_str(&format!("\n  {name:?}{to}{places}: {}", pointers(found)));
    }
    text
}

/// Ids used twice: a line per id, with both places it is used.
fn duplicates(level: &str, members: &[&Diagnostic]) -> String {
    let lines: Vec<String> = members
        .iter()
        .map(|member| {
            let (id, first) = duplicate(member).expect("grouped as a duplicate");
            format!("\n  {id:?}: {first} and {}", at(&member.pointer))
        })
        .collect();
    format!(
        "{level}[{}] {} used twice, and every node needs its own: rename one of each, and \
         point the pipes meant for it at the new id{}",
        Code::DuplicateId,
        match members.len() {
            1 => "1 id is".to_owned(),
            many => format!("{many} ids are"),
        },
        lines.concat()
    )
}

/// Ports the node `node` lacks: what it has, once for each side, and which
/// pipes name what. `twice` when its id is used twice, the likely cause.
fn ports(level: &str, node: &str, members: &[&Diagnostic], twice: bool) -> String {
    let cause = twice.then(|| format!(" hint: {node:?} {DUPLICATE_CAUSE}"));
    if let ([one], None) = (members, &cause) {
        return format!("{level}{one}");
    }
    let mut sides: Vec<(String, Vec<String>)> = Vec::new();
    for member in members {
        let port = unknown_port(member).expect("grouped as an unknown port");
        let hint = member
            .hint
            .as_ref()
            .map_or_else(String::new, |hint| format!("; {hint}"));
        let named = format!("{:?} ({}{hint})", port.port, at(&member.pointer));
        match sides.iter_mut().find(|(has, _)| *has == port.has) {
            Some((_, named_here)) => named_here.push(named),
            None => sides.push((port.has, vec![named])),
        }
    }
    let lines: Vec<String> = sides
        .iter()
        .map(|(has, named)| format!("\n  {has}, not {}", named.join(", ")))
        .collect();
    let pipes = match members.len() {
        1 => "1 pipe names".to_owned(),
        many => format!("{many} pipes name"),
    };
    format!(
        "{level}[{}] {node} has none of the ports {pipes}{}{}",
        Code::UnknownPort,
        cause.unwrap_or_default(),
        lines.concat()
    )
}

/// `count` places, after a name: nothing for one.
fn places(count: usize) -> String {
    match count {
        1 => String::new(),
        many => format!(" ({many} places)"),
    }
}

/// Where `members` are, the first [`MAX_POINTERS`] of them, the rest
/// counted.
fn pointers(members: &[&Diagnostic]) -> String {
    let shown: Vec<&str> = members
        .iter()
        .take(MAX_POINTERS)
        .map(|member| at(&member.pointer))
        .collect();
    let mut text = shown.join(", ");
    if members.len() > MAX_POINTERS {
        text.push_str(&format!(", and {} more", members.len() - MAX_POINTERS));
    }
    text
}

/// A pointer as a report shows it.
fn at(pointer: &str) -> &str {
    match pointer {
        "" => "(document)",
        pointer => pointer,
    }
}

/// The id `diagnostic` says breaks the id rule, when it says that: as an
/// id (`"x" is not an id: ...`), or as the node or port of a `node.port`
/// (`"a.b" has the node "x", which is not an id: ...`).
fn bad_id(diagnostic: &Diagnostic) -> Option<String> {
    if !diagnostic.message.ends_with(ID_RULE) {
        return None;
    }
    match diagnostic.code {
        Code::BadId => {
            let (name, rest) = quoted(&diagnostic.message)?;
            rest.starts_with(" is not an id:").then_some(name)
        }
        Code::BadPortRef => {
            let (_, rest) = quoted(&diagnostic.message)?;
            let rest = rest
                .strip_prefix(" has the node ")
                .or_else(|| rest.strip_prefix(" has the port "))?;
            let (name, rest) = quoted(rest)?;
            rest.starts_with(", which is not an id:").then_some(name)
        }
        _ => None,
    }
}

/// The id `diagnostic` says is used twice, and where it was used first,
/// when it says that: `the id "x" is already used at /p`.
fn duplicate(diagnostic: &Diagnostic) -> Option<(String, String)> {
    if diagnostic.code != Code::DuplicateId {
        return None;
    }
    let rest = diagnostic.message.strip_prefix("the id ")?;
    let (id, rest) = quoted(rest)?;
    let first = rest.strip_prefix(" is already used at ")?;
    Some((id, first.to_owned()))
}

/// A port a node lacks, as an unknown-port problem says it.
struct Missing {
    /// The node.
    node: String,
    /// The port, as named.
    port: String,
    /// What the node has on that side: `it accepts a, b`.
    has: String,
}

/// The port `diagnostic` says its node lacks, when it says that: `n has no
/// port "p" it accepts; it accepts a, b`.
fn unknown_port(diagnostic: &Diagnostic) -> Option<Missing> {
    if diagnostic.code != Code::UnknownPort {
        return None;
    }
    let (node, rest) = diagnostic.message.split_once(" has no port ")?;
    let (port, rest) = quoted(rest)?;
    let (_, has) = rest.split_once("; ")?;
    Some(Missing {
        node: node.to_owned(),
        port,
        has: has.to_owned(),
    })
}

/// The quoted string `text` starts with, unquoted, and what follows it;
/// `None` when it starts otherwise or the string doesn't end.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut strings = serde_json::Deserializer::from_str(text).into_iter::<String>();
    let value = strings.next()?.ok()?;
    let (_, rest) = text.split_at(strings.byte_offset());
    Some((value, rest))
}

/// A valid id close to `name`: camelCase split with dashes, lowercased,
/// anything else an id can't hold made a dash; `None` when nothing valid
/// is left of it.
pub fn valid_id(name: &str) -> Option<String> {
    let mut id = String::new();
    let mut previous: Option<char> = None;
    for c in name.chars() {
        let upper = c.is_ascii_uppercase();
        if upper && previous.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit()) {
            id.push('-');
        }
        let kept = c.is_ascii_alphanumeric() || c == '_';
        id.push(if kept { c.to_ascii_lowercase() } else { '-' });
        previous = Some(c);
    }
    let mut collapsed = String::new();
    for c in id.chars() {
        if !(c == '-' && collapsed.ends_with('-')) {
            collapsed.push(c);
        }
    }
    let trimmed = collapsed.trim_start_matches(|c: char| !c.is_ascii_lowercase());
    let trimmed: String = trimmed.trim_end_matches('-').chars().take(64).collect();
    let trimmed = trimmed.trim_end_matches('-').to_owned();
    crate::path::is_node_id(&trimmed).then_some(trimmed)
}

#[cfg(test)]
mod tests;
