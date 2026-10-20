//! The `template` builtin's Mustache subset.
//!
//! - `{{name}}`, `{{a.b.0}}`: a value, looked up from the innermost section
//!   outwards; a string as is, a number or boolean as its JSON text, an
//!   array or object as compact JSON, nothing or `null` as nothing.
//! - `{{.}}`: the current item.
//! - `{{#name}}...{{/name}}`: once per item of a non-empty list, once with
//!   the value as the current item when it is any other truthy value,
//!   never when it is missing, `null`, `false`, `""` or `[]`.
//! - `{{^name}}...{{/name}}`: once when `{{#name}}` would not render.
//! - `{{! comment}}`: nothing.
//!
//! Nothing is escaped: the output is text or Markdown, not HTML.

use serde_json::Value;

/// A parsed template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    /// Its pieces, in order.
    nodes: Vec<Node>,
}

/// One piece of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    /// Literal text.
    Text(String),
    /// `{{name}}`.
    Var(String),
    /// `{{#name}}` or `{{^name}}` and its body.
    Section {
        /// The value it tests.
        name: String,
        /// Whether it is `{{^name}}`.
        inverted: bool,
        /// What it renders.
        body: Vec<Node>,
    },
}

/// An open section while parsing.
struct Open {
    /// Its name.
    name: String,
    /// Whether it is inverted.
    inverted: bool,
    /// The nodes before it.
    outer: Vec<Node>,
}

impl Template {
    /// Parse `text`; the message says what is wrong.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut nodes = Vec::new();
        let mut open: Vec<Open> = Vec::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once("{{") {
            if !before.is_empty() {
                nodes.push(Node::Text(before.to_owned()));
            }
            let (tag, after) = after
                .split_once("}}")
                .ok_or("the template has a \"{{\" with no \"}}\"")?;
            rest = after;
            let tag = tag.trim();
            if tag.starts_with('!') {
                continue;
            }
            let (sigil, name) = match tag.chars().next() {
                Some(c @ ('#' | '^' | '/')) => (Some(c), tag.get(1..).unwrap_or_default().trim()),
                _ => (None, tag),
            };
            if name.is_empty() {
                return Err("the template has an empty {{ }} tag".to_owned());
            }
            match sigil {
                Some('/') => {
                    let section = open
                        .pop()
                        .filter(|section| section.name == name)
                        .ok_or_else(|| format!("{{{{/{name}}}}} closes no open {{{{#{name}}}}}"))?;
                    let body = std::mem::replace(&mut nodes, section.outer);
                    nodes.push(Node::Section {
                        name: section.name,
                        inverted: section.inverted,
                        body,
                    });
                }
                Some(sigil) => open.push(Open {
                    name: name.to_owned(),
                    inverted: sigil == '^',
                    outer: std::mem::take(&mut nodes),
                }),
                None => nodes.push(Node::Var(name.to_owned())),
            }
        }
        if let Some(section) = open.pop() {
            return Err(format!(
                "{{{{#{}}}}} is never closed with {{{{/{}}}}}",
                section.name, section.name
            ));
        }
        if !rest.is_empty() {
            nodes.push(Node::Text(rest.to_owned()));
        }
        Ok(Self { nodes })
    }

    /// Render over `root`.
    pub fn render(&self, root: &Value) -> String {
        let mut out = String::new();
        render(&self.nodes, &[root], &mut out);
        out
    }
}

/// Render `nodes` with `stack` (innermost last) into `out`.
fn render(nodes: &[Node], stack: &[&Value], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(text),
            Node::Var(name) => out.push_str(&show(lookup(stack, name))),
            Node::Section {
                name,
                inverted,
                body,
            } => {
                let value = lookup(stack, name).cloned();
                let truthy = value.as_ref().is_some_and(is_truthy);
                if *inverted {
                    if !truthy {
                        render(body, stack, out);
                    }
                } else if let Some(value) = value.filter(|_| truthy) {
                    section(body, stack, &value, out);
                }
            }
        }
    }
}

/// Render a truthy section's `body` over `value`.
fn section(body: &[Node], stack: &[&Value], value: &Value, out: &mut String) {
    let items: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    for item in items {
        let mut inner: Vec<&Value> = stack.to_vec();
        inner.push(item);
        render(body, &inner, out);
    }
}

/// The value `name` names, innermost context first.
fn lookup<'a>(stack: &[&'a Value], name: &str) -> Option<&'a Value> {
    if name == "." {
        return stack.last().copied();
    }
    let mut parts = name.split('.');
    let first = parts.next().unwrap_or_default();
    let start = stack
        .iter()
        .rev()
        .find_map(|context| child(context, first))?;
    parts.try_fold(start, |value, part| child(value, part))
}

/// The member or element `key` of `value`.
fn child<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(members) => members.get(key),
        Value::Array(items) => key.parse::<usize>().ok().and_then(|at| items.get(at)),
        _ => None,
    }
}

/// Whether a section renders for `value`.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => true,
    }
}

/// How a value shows.
fn show(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}
