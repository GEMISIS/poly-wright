//! An agent button's prompt template, checked before the panel is saved:
//! it parses, and every name it uses is one the panel can give it.
//!
//! The context a press renders against has four roots: `item` and `items`
//! (what the button works on), `selection.<name>` (each declared
//! selection) and `slot.<name>` (each component, by slot); a button with a
//! request box (`input:`) has a fifth, `input`, the text the user typed,
//! and its prompt must say `{{input}}`. Under each of the four, an
//! item has `key`, `kind`, `id` and its kind's fields. When a root's kind
//! is known here (the button's `item:` kind, a selection's `kind`, a
//! component's bound kind), a field named under it must be one of the
//! kind's, with the nearest ones suggested; a kind the model declares no
//! fields for says nothing of its items' fields, so nothing is checked
//! under it. A name inside a section over a list of items is checked
//! against that kind too; anything deeper is left to the press, which
//! names an undefined variable the same way.

use super::Check;
use crate::binding::{ItemRef, Source};
use crate::error::{ErrorCode, PanelError, Where};
use crate::shape::Shape;
use crate::spec::PackRef;
use crate::suggest;
use crate::template;

/// The roots a template may name. `input` is only there for a button with
/// a request box (its `input` param): what the user typed, as text.
pub const ROOTS: [&str; 5] = ["item", "items", "selection", "slot", INPUT];

/// The root that holds what the user typed in a button's request box.
pub const INPUT: &str = "input";

/// What every item in the context has besides its kind's fields.
pub const ITEM_KEYS: [&str; 3] = ["key", "kind", "id"];

/// What a name's frame holds, as far as the spec says.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Holds {
    /// An item, or items, of this kind (`None` when the kind isn't known).
    Items(Option<String>),
    /// Something that isn't items (a region, a field's value): nothing to
    /// check under it.
    Other,
}

impl Check<'_> {
    /// The agent button `attached`'s prompt template: it parses, and names
    /// what the panel has. `kind` is the kind of the item the button works
    /// on, when known.
    pub(super) fn prompt_template(&mut self, attached: &PackRef, kind: Option<&str>, at: &Where) {
        let Some(prompt) = attached.param_str("prompt") else {
            // Its absence is the schema's to report.
            return;
        };
        let template = match template::parse(prompt) {
            Ok(template) => template,
            Err(error) => {
                let message = error.to_string();
                self.push(
                    PanelError::new(
                        ErrorCode::TemplateError,
                        format!("prompt: the template doesn't parse: {message}"),
                    )
                    .expected(
                        "Mustache with only {{name}}, {{#name}}…{{/name}} and {{^name}}…{{/name}}",
                    )
                    .actual(prompt.to_owned()),
                    at.clone(),
                );
                return;
            }
        };
        let names = template.scoped_names();
        self.request_box(attached, names.iter().any(|(_, name)| name == INPUT), at);
        for (frames, name) in names {
            let problem = match self.frame(&frames, kind) {
                Some(Holds::Items(frame_kind)) if !is_absolute(&name) => {
                    self.field_of(&name, frame_kind.as_deref(), &name)
                }
                Some(Holds::Other) if !is_absolute(&name) => None,
                _ => self.absolute(&name, kind),
            };
            if let Some(error) = problem {
                self.push(error, at.clone());
            }
        }
    }

    /// The agent button `attached`'s request box and its prompt agree: a
    /// prompt that says `{{input}}` (`named`) needs the box that fills it,
    /// and a box whose text the prompt never uses would be typed into for
    /// nothing.
    fn request_box(&mut self, attached: &PackRef, named: bool, at: &Where) {
        let boxed = attached.params.contains_key(INPUT);
        let error = match (boxed, named) {
            (true, true) | (false, false) => return,
            (false, true) => PanelError::new(
                ErrorCode::TemplateError,
                "prompt: {{input}} is what the user types in the button's request box, and \
                 this button has none",
            )
            .expected("input: {} on the button, or a prompt without {{input}}"),
            (true, false) => PanelError::new(
                ErrorCode::TemplateError,
                "input: the button has a request box, but its prompt never says {{input}}, so \
                 what the user types would go nowhere",
            )
            .expected("{{input}} in the prompt, where the user's request belongs"),
        };
        self.push(error, at.clone());
    }

    /// What the innermost of `frames` (section names, outermost first)
    /// holds, when it is one of the context's items; `None` outside any
    /// section.
    fn frame(&self, frames: &[String], kind: Option<&str>) -> Option<Holds> {
        let innermost = frames.last()?;
        let mut segments = innermost.split('.');
        let root = segments.next().unwrap_or_default();
        let second = segments.next();
        let third = segments.next();
        Some(match (root, second, third) {
            ("item" | "items", None, _) => Holds::Items(kind.map(str::to_owned)),
            ("selection", Some(name), None) => match self.spec.selections.get(name) {
                Some(decl) if !decl.is_region() => Holds::Items(decl.kind.clone()),
                _ => Holds::Other,
            },
            ("slot", Some(slot), None) => Holds::Items(self.slot_kind(slot)),
            _ => Holds::Other,
        })
    }

    /// What is wrong with the absolute name `name`, if anything: its root
    /// is one of the four, the selection or slot it names is declared, and
    /// a field under a known kind is one of its.
    fn absolute(&self, name: &str, kind: Option<&str>) -> Option<PanelError> {
        let mut segments = name.split('.');
        let root = segments.next().unwrap_or_default();
        let second = segments.next();
        let third = segments.next();
        match root {
            // Text, with nothing under it; whether the button has the box
            // that fills it is checked once, for the whole prompt.
            INPUT => second.map(|_| {
                PanelError::new(
                    ErrorCode::TemplateError,
                    format!("prompt: {{{{{name}}}}}: input is the text the user typed, with no fields"),
                )
                .expected("{{input}}")
                .actual(name.to_owned())
            }),
            "item" | "items" => second.and_then(|field| self.field_of(field, kind, name)),
            "selection" => {
                let selection = second?;
                let Some(decl) = self.spec.selections.get(selection) else {
                    let names: Vec<&str> = self.spec.selections.keys().map(String::as_str).collect();
                    return Some(
                        PanelError::new(
                            ErrorCode::TemplateError,
                            format!(
                                "prompt: {{{{{name}}}}} names no declared selection {selection:?}"
                            ),
                        )
                        .expected(match names.is_empty() {
                            true => "a selection declared under selections:".to_owned(),
                            false => format!("one of selection.{}", names.join(", selection.")),
                        })
                        .actual(name.to_owned())
                        .suggest(prefixed("selection.", suggest::near(selection, &names))),
                    );
                };
                if decl.is_region() {
                    return None;
                }
                third.and_then(|field| self.field_of(field, decl.kind.as_deref(), name))
            }
            "slot" => {
                let slot = second?;
                if self.spec.component_in(slot).is_none() {
                    let slots: Vec<&str> = self
                        .spec
                        .components
                        .iter()
                        .filter_map(|component| component.slot.as_deref())
                        .collect();
                    return Some(
                        PanelError::new(
                            ErrorCode::TemplateError,
                            format!("prompt: {{{{{name}}}}} names no component slot {slot:?}"),
                        )
                        .expected(format!("one of slot.{}", slots.join(", slot.")))
                        .actual(name.to_owned())
                        .suggest(prefixed("slot.", suggest::near(slot, &slots))),
                    );
                }
                third.and_then(|field| self.field_of(field, self.slot_kind(slot).as_deref(), name))
            }
            _ => Some(
                PanelError::new(
                    ErrorCode::TemplateError,
                    format!("prompt: {{{{{name}}}}} names nothing the button has"),
                )
                .expected(format!(
                    "a name under one of {}: the button's item (item.title), its items, a \
                     declared selection (selection.<name>.title) or a component (slot.<name>.title)",
                    ROOTS.join(", ")
                ))
                .actual(name.to_owned())
                .suggest(suggest::near(root, &ROOTS)),
            ),
        }
    }

    /// What is wrong with `field` as a field of an item of `kind` named by
    /// `name`: nothing when the kind isn't known or declares no fields.
    fn field_of(&self, field: &str, kind: Option<&str>, name: &str) -> Option<PanelError> {
        if ITEM_KEYS.contains(&field) {
            return None;
        }
        let kind = kind?;
        let info = self.model.kind(kind)?;
        let Shape::Record(fields) = &info.record else {
            return None;
        };
        if fields.is_empty() || fields.contains_key(field) {
            return None;
        }
        let mut known: Vec<&str> = ITEM_KEYS.to_vec();
        known.extend(fields.keys().map(String::as_str));
        Some(
            PanelError::new(
                ErrorCode::TemplateError,
                format!("prompt: {{{{{name}}}}}: a {kind} has no field {field:?}"),
            )
            .expected(format!("one of {}", known.join(", ")))
            .actual(name.to_owned())
            .suggest(suggest::near(field, &known)),
        )
    }

    /// The kind of the items the component in `slot` is bound to, when its
    /// binding says.
    fn slot_kind(&self, slot: &str) -> Option<String> {
        let binding = self.spec.component_in(slot)?.bind.as_ref()?;
        match &binding.source {
            Source::Item(ItemRef::Key(key)) => self.model.item_kind(key),
            Source::Item(ItemRef::Selection(name)) => self.spec.selections.get(name)?.kind.clone(),
            Source::Items { kind, .. } => Some(kind.clone()),
            _ => None,
        }
    }
}

/// Whether `name` starts at one of the context's roots.
fn is_absolute(name: &str) -> bool {
    let root = name.split('.').next().unwrap_or_default();
    ROOTS.contains(&root)
}

/// Each of `names` with `prefix` before it.
fn prefixed(prefix: &str, names: Vec<&str>) -> Vec<String> {
    names
        .into_iter()
        .map(|name| format!("{prefix}{name}"))
        .collect()
}
