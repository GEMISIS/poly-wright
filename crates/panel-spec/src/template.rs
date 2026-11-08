//! Prompt templates: the Mustache an agent button's `prompt` is written in,
//! and nothing more.
//!
//! Three tags, and only three: a variable `{{name}}`, a section
//! `{{#name}}…{{/name}}` and an inverted section `{{^name}}…{{/name}}`.
//! Names are dotted paths into the context (`item.description`,
//! `selection.character.name`). AND is a section inside a section; OR, or a
//! fallback, is a section followed by its inverted section. There are no
//! helpers, filters, else clauses, lambdas, partials, comments, unescaped
//! tags or custom delimiters: each of those is a parse error, so a template
//! that parses means exactly what it says.
//!
//! The context is a JSON value, and the rules are strict:
//!
//! - A name is **defined** when every segment of its path is a key of an
//!   object on the context stack, whatever its value (`null` included). A
//!   name that is not defined is [`TemplateError::Undefined`], and the
//!   whole render fails: nothing is rendered from a template that names
//!   what the panel hasn't.
//! - A defined name is **available** when its value is not `null`, not
//!   `false`, not an empty string and not an empty list. A variable that is
//!   defined but unavailable renders nothing; a section over it is skipped
//!   and its inverted section renders instead. That is the fallback
//!   working, not an error.
//! - A section over a list renders its body once per element with the
//!   element pushed onto the context; over an object, once with the object
//!   pushed; over any other available value, once. Inside a section, a
//!   name is looked up from the innermost frame outward, as Mustache does.
//! - A variable renders a string as it is and a number or boolean in its
//!   usual form. An object or a list in variable position is
//!   [`TemplateError::NotText`]: iterate it with a section instead.
//! - A section tag or closing tag alone on its line takes the line with it
//!   (Mustache's standalone rule), so a template laid out over several
//!   lines renders without blank lines where its tags were.

use std::fmt;

use serde_json::{Map, Value};

/// The opening of a tag.
const OPEN: &str = "{{";
/// The closing of a tag.
const CLOSE: &str = "}}";

/// A parsed template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    nodes: Vec<Node>,
}

/// One piece of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    /// Literal text.
    Text(String),
    /// A variable, by its dotted name.
    Var(String),
    /// A section (or, inverted, an inverted section) over a dotted name.
    Section {
        name: String,
        inverted: bool,
        body: Vec<Node>,
    },
}

/// Why a template could not be parsed or rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateError {
    /// The text is not a template of the three tags.
    Parse {
        /// The character offset the problem is at.
        at: usize,
        /// What is wrong, in a sentence.
        message: String,
    },
    /// A name the context does not define, as the template wrote it.
    Undefined {
        /// The dotted name.
        name: String,
    },
    /// A variable whose value is an object or a list.
    NotText {
        /// The dotted name.
        name: String,
    },
}

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { at, message } => write!(f, "{message} (at character {at})"),
            Self::Undefined { name } => {
                write!(f, "{{{{{name}}}}} names nothing this panel has")
            }
            Self::NotText { name } => write!(
                f,
                "{{{{{name}}}}} is a list or an object, not text: iterate it with \
                 {{{{#{name}}}}}…{{{{/{name}}}}}"
            ),
        }
    }
}

impl std::error::Error for TemplateError {}

/// Parse `text` as a template.
pub fn parse(text: &str) -> Result<Template, TemplateError> {
    let mut parser = Parser {
        text,
        at: 0,
        line_start: true,
    };
    let nodes = parser.nodes(None)?;
    Ok(Template { nodes })
}

/// Render `text` against `context` in one step.
pub fn render(text: &str, context: &Value) -> Result<String, TemplateError> {
    parse(text)?.render(context)
}

impl Template {
    /// Every dotted name the template refers to, in order of first use,
    /// each once. Names inside a section are given as written: a name
    /// resolved against a section's element is still the name the author
    /// wrote.
    pub fn names(&self) -> Vec<String> {
        let mut names = Vec::new();
        collect_names(&self.nodes, &mut names);
        names
    }

    /// Every dotted name with the sections it is inside, innermost last:
    /// what a name inside `{{#selection.cast}}…{{/selection.cast}}` is
    /// looked up against, so a check can follow the same frames the render
    /// does.
    pub fn scoped_names(&self) -> Vec<(Vec<String>, String)> {
        let mut out = Vec::new();
        collect_scoped(&self.nodes, &mut Vec::new(), &mut out);
        out
    }

    /// Render against `context`.
    pub fn render(&self, context: &Value) -> Result<String, TemplateError> {
        let mut out = String::new();
        render_nodes(&self.nodes, &mut vec![context], &mut out)?;
        Ok(out)
    }
}

/// Push each name in `nodes` onto `names`, once.
fn collect_names(nodes: &[Node], names: &mut Vec<String>) {
    for node in nodes {
        match node {
            Node::Text(_) => {}
            Node::Var(name) => push_once(names, name),
            Node::Section { name, body, .. } => {
                push_once(names, name);
                collect_names(body, names);
            }
        }
    }
}

/// Push each name in `nodes` with the section names around it.
fn collect_scoped(nodes: &[Node], around: &mut Vec<String>, out: &mut Vec<(Vec<String>, String)>) {
    for node in nodes {
        match node {
            Node::Text(_) => {}
            Node::Var(name) => out.push((around.clone(), name.clone())),
            Node::Section { name, body, .. } => {
                out.push((around.clone(), name.clone()));
                around.push(name.clone());
                collect_scoped(body, around, out);
                around.pop();
            }
        }
    }
}

/// Push `name` onto `names` unless it is there.
fn push_once(names: &mut Vec<String>, name: &str) {
    if !names.iter().any(|known| known == name) {
        names.push(name.to_owned());
    }
}

// ── Parsing ─────────────────────────────────────────────────────────────────

/// A parse in progress.
struct Parser<'a> {
    text: &'a str,
    /// The byte offset parsed up to.
    at: usize,
    /// Whether `at` is at the start of a line (so a tag there may be
    /// standalone).
    line_start: bool,
}

/// What a tag is.
enum Tag {
    Var(String),
    Open { name: String, inverted: bool },
    Close(String),
}

impl Parser<'_> {
    /// The nodes up to the end of the text, or up to the closing tag of the
    /// section `inside`.
    fn nodes(&mut self, inside: Option<&str>) -> Result<Vec<Node>, TemplateError> {
        let mut nodes = Vec::new();
        loop {
            let rest = self.text.get(self.at..).unwrap_or_default();
            let Some(open) = rest.find(OPEN) else {
                if let Some(name) = inside {
                    return Err(self.error(
                        self.text.len(),
                        format!("the section {{{{#{name}}}}} is never closed"),
                    ));
                }
                if !rest.is_empty() {
                    nodes.push(Node::Text(rest.to_owned()));
                }
                self.at = self.text.len();
                return Ok(nodes);
            };
            let tag_at = self.at + open;
            let after_open = tag_at + OPEN.len();
            let tail = self.text.get(after_open..).unwrap_or_default();
            let Some(close) = tail.find(CLOSE) else {
                return Err(self.error(tag_at, "a tag opens with {{ but never closes with }}"));
            };
            let inner = tail.get(..close).unwrap_or_default();
            let tag_end = after_open + close + CLOSE.len();
            let tag = self.tag(inner, tag_at)?;
            // Text before the tag, and whether the tag stands alone on its
            // line: only whitespace before it since the line began, and only
            // whitespace after it to the line's end.
            let before = rest.get(..open).unwrap_or_default();
            let (text_before, standalone_end) = match &tag {
                Tag::Var(_) => (before.to_owned(), None),
                Tag::Open { .. } | Tag::Close(_) => self.standalone(before, tag_end),
            };
            if !text_before.is_empty() {
                nodes.push(Node::Text(text_before));
            }
            let next = standalone_end.unwrap_or(tag_end);
            self.line_start = standalone_end.is_some()
                || self
                    .text
                    .get(..next)
                    .is_some_and(|parsed| parsed.ends_with('\n'));
            self.at = next;
            match tag {
                Tag::Var(name) => nodes.push(Node::Var(name)),
                Tag::Open { name, inverted } => {
                    let body = self.nodes(Some(&name))?;
                    nodes.push(Node::Section {
                        name,
                        inverted,
                        body,
                    });
                }
                Tag::Close(name) => {
                    return match inside {
                        Some(open) if open == name => Ok(nodes),
                        Some(open) => Err(self.error(
                            tag_at,
                            format!(
                                "{{{{/{name}}}}} closes a section that isn't open: \
                                 {{{{#{open}}}}} is"
                            ),
                        )),
                        None => Err(self.error(
                            tag_at,
                            format!("{{{{/{name}}}}} closes a section that isn't open"),
                        )),
                    };
                }
            }
        }
    }

    /// The text before a section tag to keep, and where to resume after the
    /// tag when it stands alone on its line (its line is dropped).
    fn standalone(&self, before: &str, tag_end: usize) -> (String, Option<usize>) {
        let line_before = match before.rfind('\n') {
            Some(newline) => before.get(newline + 1..).unwrap_or_default(),
            None if self.line_start => before,
            None => return (before.to_owned(), None),
        };
        if !line_before.trim().is_empty() {
            return (before.to_owned(), None);
        }
        let after = self.text.get(tag_end..).unwrap_or_default();
        let line_after = after.split_once('\n').map_or(after, |(line, _)| line);
        if !line_after.trim().is_empty() {
            return (before.to_owned(), None);
        }
        let keep = before.len() - line_before.len();
        let kept = before.get(..keep).unwrap_or_default().to_owned();
        let resume = tag_end + line_after.len() + usize::from(after.len() > line_after.len());
        (kept, Some(resume))
    }

    /// What the tag `inner` (the text between the braces, at `at`) is.
    fn tag(&self, inner: &str, at: usize) -> Result<Tag, TemplateError> {
        let trimmed = inner.trim();
        let (sigil, rest) = match trimmed.chars().next() {
            Some(sigil @ ('#' | '^' | '/')) => (Some(sigil), trimmed.get(1..).unwrap_or_default()),
            Some('{') | Some('&') => {
                return Err(self.error(
                    at,
                    "unescaped tags ({{{…}}}, {{&…}}) aren't supported: a prompt is plain text, \
                     so {{…}} is never escaped",
                ));
            }
            Some('!') => return Err(self.error(at, "comments ({{!…}}) aren't supported")),
            Some('>') => return Err(self.error(at, "partials ({{>…}}) aren't supported")),
            Some('=') => return Err(self.error(at, "custom delimiters aren't supported")),
            _ => (None, trimmed),
        };
        let name = rest.trim();
        if name.is_empty() {
            return Err(self.error(at, "a tag needs a name: {{item.title}}"));
        }
        if name == "else" {
            return Err(self.error(
                at,
                "there is no {{else}}: follow a section with its inverted section, \
                 {{#x}}…{{/x}}{{^x}}…{{/x}}",
            ));
        }
        let plain = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '-';
        let well_formed = name
            .split('.')
            .all(|segment| !segment.is_empty() && segment.chars().all(plain));
        if !well_formed {
            return Err(self.error(
                at,
                format!(
                    "{{{{{name}}}}} isn't a name: a name is dotted words, as in item.title, with \
                     no helpers, filters or operators"
                ),
            ));
        }
        Ok(match sigil {
            Some('#') => Tag::Open {
                name: name.to_owned(),
                inverted: false,
            },
            Some('^') => Tag::Open {
                name: name.to_owned(),
                inverted: true,
            },
            Some(_) => Tag::Close(name.to_owned()),
            None => Tag::Var(name.to_owned()),
        })
    }

    /// A parse error at byte offset `at`, reported in characters.
    fn error(&self, at: usize, message: impl Into<String>) -> TemplateError {
        TemplateError::Parse {
            at: self.text.get(..at).unwrap_or_default().chars().count(),
            message: message.into(),
        }
    }
}

// ── Rendering ───────────────────────────────────────────────────────────────

/// Whether `value` counts as available (truthy).
fn available(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Bool(true) | Value::Number(_) | Value::Object(_) => true,
    }
}

/// The value `name` resolves to on `stack` (innermost frame last), or
/// `None` when no frame defines it.
fn lookup<'a>(stack: &[&'a Value], name: &str) -> Option<&'a Value> {
    // The parser admits no empty name, so there is always a first segment.
    let (first, rest) = name.split_once('.').unwrap_or((name, ""));
    for frame in stack.iter().rev() {
        let Some(mut value) = frame.get(first) else {
            continue;
        };
        for segment in rest.split('.').filter(|segment| !segment.is_empty()) {
            value = value.get(segment)?;
        }
        return Some(value);
    }
    None
}

/// Render `nodes` onto `out` against `stack`.
fn render_nodes(
    nodes: &[Node],
    stack: &mut Vec<&Value>,
    out: &mut String,
) -> Result<(), TemplateError> {
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(text),
            Node::Var(name) => {
                let value = lookup(stack, name)
                    .ok_or_else(|| TemplateError::Undefined { name: name.clone() })?;
                if !available(value) {
                    continue;
                }
                match value {
                    Value::String(text) => out.push_str(text),
                    Value::Array(_) | Value::Object(_) => {
                        return Err(TemplateError::NotText { name: name.clone() });
                    }
                    _ => out.push_str(&value.to_string()),
                }
            }
            Node::Section {
                name,
                inverted,
                body,
            } => {
                let value = lookup(stack, name)
                    .ok_or_else(|| TemplateError::Undefined { name: name.clone() })?;
                let is_available = available(value);
                if *inverted {
                    if !is_available {
                        render_nodes(body, stack, out)?;
                    }
                    continue;
                }
                if !is_available {
                    continue;
                }
                match value {
                    Value::Array(items) => {
                        for item in items {
                            stack.push(item);
                            let rendered = render_nodes(body, stack, out);
                            stack.pop();
                            rendered?;
                        }
                    }
                    Value::Object(_) => {
                        stack.push(value);
                        let rendered = render_nodes(body, stack, out);
                        stack.pop();
                        rendered?;
                    }
                    _ => render_nodes(body, stack, out)?,
                }
            }
        }
    }
    Ok(())
}

// ── Completion ──────────────────────────────────────────────────────────────

/// A name an editor may offer at a dotted prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// The segment to insert (`title`).
    pub name: String,
    /// The whole dotted name (`item.title`).
    pub path: String,
    /// Whether more names follow it (an object, or a list of objects): the
    /// editor puts a `.` after it.
    pub nested: bool,
    /// What it holds now, in a few words: `text`, `list of 3`, `empty`.
    pub holds: String,
}

/// The names `context` offers at `partial`, the dotted text typed so far
/// inside a tag (`item.ti`, `selection.`, or nothing): every key of the
/// object its parent path names that starts with its last segment, in
/// order. A list offers its first element's keys. Nothing at a leaf.
pub fn completions(context: &Value, partial: &str) -> Vec<Completion> {
    let partial = partial.trim().trim_start_matches(['#', '^', '/']).trim();
    let (parent, prefix) = match partial.rsplit_once('.') {
        Some((parent, prefix)) => (Some(parent), prefix),
        None => (None, partial),
    };
    let mut value = context;
    for segment in parent.into_iter().flat_map(|parent| parent.split('.')) {
        value = match value {
            Value::Array(items) => items.first().and_then(|item| item.get(segment)),
            other => other.get(segment),
        }
        .unwrap_or(&Value::Null);
    }
    let object = match value {
        Value::Array(items) => items.first().and_then(Value::as_object),
        other => other.as_object(),
    };
    let lower = prefix.to_lowercase();
    object
        .into_iter()
        .flat_map(Map::iter)
        .filter(|(name, _)| name.to_lowercase().starts_with(&lower))
        .map(|(name, held)| Completion {
            name: name.clone(),
            path: match parent {
                Some(parent) => format!("{parent}.{name}"),
                None => name.clone(),
            },
            nested: match held {
                Value::Object(fields) => !fields.is_empty(),
                Value::Array(items) => items.first().is_some_and(Value::is_object),
                _ => false,
            },
            holds: holds(held),
        })
        .collect()
}

/// What `value` holds, in a few words.
fn holds(value: &Value) -> String {
    match value {
        Value::Null => "empty".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) if text.is_empty() => "empty".to_owned(),
        Value::String(text) => {
            let mut short: String = text.chars().take(40).collect();
            if short.len() < text.len() {
                short.push('…');
            }
            short
        }
        Value::Array(items) if items.is_empty() => "empty".to_owned(),
        Value::Array(items) => format!("list of {}", items.len()),
        Value::Object(fields) => format!("{} fields", fields.len()),
    }
}

#[cfg(test)]
mod tests;
