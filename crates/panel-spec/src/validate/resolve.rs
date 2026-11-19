//! Resolving a binding to its shape: items, kinds, links, fields, asset
//! slots and transform steps, each checked against the model and catalog.

use serde_json::Value;

use super::Check;
use crate::binding::{self, Binding, ItemRef, Source};
use crate::catalog::log_entry_shape;
use crate::error::{ErrorCode, PanelError, Where};
use crate::pointer;
use crate::schema;
use crate::shape::{self, Shape};
use crate::spec::Cardinality;
use crate::suggest;

/// What a binding resolved to.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Resolved {
    /// Its shape.
    pub shape: Shape,
    /// The kind of the item(s) it binds, when known; edit policies come
    /// from it.
    pub kind: Option<String>,
}

impl Check<'_> {
    /// `binding`'s shape, reporting every problem at `at`; `None` when it
    /// does not resolve.
    pub(super) fn resolve(&mut self, binding: &Binding, at: &Where) -> Option<Resolved> {
        let mut resolved = self.source(&binding.source, at)?;
        if let Some(slot) = &binding.asset {
            resolved = self.asset(resolved, slot, at)?;
            // One item's file is checked as the type it is now.
            if let (Source::Item(ItemRef::Key(key)), Shape::Asset(_)) =
                (&binding.source, &resolved.shape)
                && let Some(mime) = self.model.item_part_mime(key, slot)
            {
                resolved.shape = Shape::asset(&mime);
            }
        }
        for step in &binding.transform {
            let at = at.clone().pack(step.id.clone());
            let Some(transform) = self.catalog.transform(&step.id) else {
                self.push(
                    PanelError::new(
                        ErrorCode::UnknownTransform,
                        format!("there is no transform {:?}", step.id),
                    )
                    .actual(step.id.clone())
                    .suggest(self.catalog.near_transforms(&step.id)),
                    at,
                );
                return None;
            };
            for problem in schema::validate(&transform.params, &Value::Object(step.params.clone()))
            {
                self.push(
                    PanelError::new(
                        ErrorCode::SchemaViolation,
                        format!("params{}: {}", problem.pointer, problem.message),
                    ),
                    at.clone(),
                );
            }
            self.names(
                &transform.params,
                &step.params,
                Some(&resolved),
                "params",
                &at,
            );
            if let Err(miss) = shape::matches(&transform.input, &resolved.shape) {
                self.push(
                    PanelError::new(
                        ErrorCode::ShapeMismatch,
                        format!("{} can't take this: {miss}", transform.id),
                    )
                    .expected(transform.input.to_string())
                    .actual(resolved.shape.to_string()),
                    at,
                );
                return None;
            }
            resolved = Resolved {
                shape: transform.output.clone(),
                kind: None,
            };
        }
        Some(resolved)
    }

    /// The shape of `source`.
    fn source(&mut self, source: &Source, at: &Where) -> Option<Resolved> {
        match source {
            Source::Named(name) => match self.named.get(name) {
                Some(resolved) => resolved.clone(),
                None => {
                    let names: Vec<&str> = self.spec.bindings.keys().map(String::as_str).collect();
                    self.push(
                        PanelError::new(
                            ErrorCode::BindingUnresolvable,
                            format!("there is no named binding {name:?}"),
                        )
                        .expected(format!("one of bindings: {}", names.join(", ")))
                        .suggest(suggest::near(name, &names)),
                        at.clone(),
                    );
                    None
                }
            },
            Source::Item(item) => {
                let kind = self.item(item, at)?;
                Some(Resolved {
                    shape: self.record(kind.as_deref()),
                    kind,
                })
            }
            Source::Items { kind, filter } => {
                let record = self.kind_record(kind, at)?;
                let names = record.field_names();
                for (field, want) in filter {
                    if let Some(item) = binding::pointed_at(want) {
                        self.pointing(kind, field, &item, at);
                        continue;
                    }
                    if !names.is_empty() && !names.contains(field) {
                        self.push(
                            PanelError::new(
                                ErrorCode::BindingUnresolvable,
                                format!("{kind} has no field {field:?} to filter on"),
                            )
                            .suggest(suggest::near_owned(field, &names)),
                            at.clone(),
                        );
                    }
                }
                Some(Resolved {
                    shape: Shape::collection(record),
                    kind: Some(kind.clone()),
                })
            }
            Source::Linked { from, link } => {
                let kind = self.item(from, at)?;
                let Some(info) = kind.as_deref().and_then(|kind| self.model.kind(kind)) else {
                    return Some(Resolved {
                        shape: Shape::collection(Shape::any_record()),
                        kind: None,
                    });
                };
                let Some(target) = info.links.get(link) else {
                    let names: Vec<String> = info.links.keys().cloned().collect();
                    self.push(
                        PanelError::new(
                            ErrorCode::BindingUnresolvable,
                            format!("{} has no link {link:?}", kind.unwrap_or_default()),
                        )
                        .expected(format!("one of its links: {}", names.join(", ")))
                        .suggest(suggest::near_owned(link, &names)),
                        at.clone(),
                    );
                    return None;
                };
                Some(Resolved {
                    shape: Shape::collection(self.record(target.target.as_deref())),
                    kind: target.target.clone(),
                })
            }
            Source::Field { item, path } => {
                let problem = match path.chars().next() {
                    Some(first) if first != '/' => Err("it doesn't start with \"/\""),
                    _ => pointer::check(path),
                };
                if let Err(why) = problem {
                    self.push(
                        PanelError::new(
                            ErrorCode::SchemaViolation,
                            format!("field path {path:?}: {why}"),
                        )
                        .expected("a JSON Pointer such as /size/width"),
                        at.clone(),
                    );
                    return None;
                }
                let kind = self.item(item, at)?;
                let record = self.record(kind.as_deref());
                let Some(shape) = record.field(path) else {
                    let names = record.field_names();
                    let first = path.split('/').nth(1).unwrap_or_default();
                    self.push(
                        PanelError::new(
                            ErrorCode::BindingUnresolvable,
                            format!("there is no field {path:?}"),
                        )
                        .suggest(
                            suggest::near_owned(first, &names)
                                .into_iter()
                                .map(|n| format!("/{n}")),
                        ),
                        at.clone(),
                    );
                    return None;
                };
                Some(Resolved { shape, kind })
            }
            Source::Log(filter) => {
                if let Some(item) = &filter.item {
                    self.item(item, at)?;
                }
                if let Some(kind) = &filter.kind {
                    self.kind_record(kind, at)?;
                }
                Some(Resolved {
                    shape: Shape::collection(log_entry_shape()),
                    kind: None,
                })
            }
            Source::Selection(name) => {
                let decl = self.declared(name, at)?;
                let record = self.record(decl.kind.as_deref());
                let shape = match decl.cardinality {
                    Cardinality::One => record,
                    Cardinality::Many => Shape::collection(record),
                };
                Some(Resolved {
                    shape,
                    kind: decl.kind,
                })
            }
        }
    }

    /// An `items` filter's `link: $name` on `kind`: `link` is one of the
    /// kind's links, and the item `item` names is one it can point at.
    fn pointing(&mut self, kind: &str, link: &str, item: &ItemRef, at: &Where) {
        let links = self.model.kind(kind).map(|info| info.links);
        let links = links.unwrap_or_default();
        let Some(target) = links.get(link) else {
            let names: Vec<String> = links.keys().cloned().collect();
            self.push(
                PanelError::new(
                    ErrorCode::BindingUnresolvable,
                    format!(
                        "{kind} has no link {link:?}, and only a link is matched against {item} \
                         (a field is matched against a value)"
                    ),
                )
                .expected(format!("one of its links: {}", names.join(", ")))
                .suggest(suggest::near_owned(link, &names)),
                at.clone(),
            );
            return;
        };
        let held = self.item(item, at).flatten();
        if let (Some(wanted), Some(held)) = (&target.target, held)
            && *wanted != held
        {
            self.push(
                PanelError::new(
                    ErrorCode::ShapeMismatch,
                    format!("{kind}'s link {link:?} points at a {wanted}, and {item} is a {held}"),
                )
                .expected(format!("a selection of kind {wanted}"))
                .actual(held),
                at.clone(),
            );
        }
    }

    /// The kind of the item `item` names (`None` inside when unknown, for
    /// a selection of any kind); `None` when it does not resolve.
    fn item(&mut self, item: &ItemRef, at: &Where) -> Option<Option<String>> {
        match item {
            ItemRef::Key(key) => {
                let Some(kind) = self.model.item_kind(key) else {
                    let hint = if key.contains('/') {
                        ""
                    } else {
                        "; an item key is kind/id"
                    };
                    self.push(
                        PanelError::new(
                            ErrorCode::BindingUnresolvable,
                            format!("there is no item {key:?}{hint}"),
                        )
                        .actual(key.clone())
                        .suggest(self.model.near_items(key)),
                        at.clone(),
                    );
                    return None;
                };
                self.kind_record(&kind, at)?;
                Some(Some(kind))
            }
            ItemRef::Selection(name) => {
                let decl = self.declared(name, at)?;
                if decl.cardinality == Cardinality::Many {
                    self.push(
                        PanelError::new(
                            ErrorCode::ShapeMismatch,
                            format!("${name} holds many items; item: needs one"),
                        )
                        .expected("cardinality: one")
                        .actual("cardinality: many")
                        .suggest([format!("selection: {name}")]),
                        at.clone(),
                    );
                    return None;
                }
                Some(decl.kind)
            }
            ItemRef::Linked { selection, link } => {
                let from = ItemRef::Selection(selection.clone());
                let kind = self.item(&from, at).flatten()?;
                let links = self.model.kind(&kind).map(|info| info.links);
                let links = links.unwrap_or_default();
                let Some(target) = links.get(link) else {
                    let names: Vec<String> = links.keys().cloned().collect();
                    self.push(
                        PanelError::new(
                            ErrorCode::BindingUnresolvable,
                            format!(
                                "{kind} has no link {link:?}, so ${selection}.{link} names no item"
                            ),
                        )
                        .expected(format!("one of its links: {}", names.join(", ")))
                        .suggest(suggest::near_owned(link, &names)),
                        at.clone(),
                    );
                    return None;
                };
                Some(target.target.clone())
            }
        }
    }

    /// The item selection `name`; `None` (reported) when undeclared or a
    /// region.
    fn declared(&mut self, name: &str, at: &Where) -> Option<crate::spec::SelectionDecl> {
        let Some(decl) = self.spec.selections.get(name) else {
            let names: Vec<&str> = self.spec.selections.keys().map(String::as_str).collect();
            self.push(
                PanelError::new(
                    ErrorCode::UnknownSelection,
                    format!("${name} is not a declared selection"),
                )
                .expected(format!("one of selections: {}", names.join(", ")))
                .actual(name.to_owned())
                .suggest(suggest::near(name, &names)),
                at.clone(),
            );
            return None;
        };
        if decl.is_region() {
            self.push(
                PanelError::new(
                    ErrorCode::UnknownSelection,
                    format!("${name} is a region selection; bind its item, and pass ${name} to a pack as its slice"),
                ),
                at.clone(),
            );
            return None;
        }
        if decl.kind.is_none() {
            self.kindless(name, at);
            return None;
        }
        Some(decl.clone())
    }

    /// `$name`, an item selection of no kind, refused where it is used:
    /// what it holds can't be checked against what is shown (a picture
    /// asked of an item that has none would pass, then fail on screen).
    /// The fix names the kinds the packs writing it pick from.
    pub(super) fn kindless(&mut self, name: &str, at: &Where) {
        let mut kinds: Vec<String> = Vec::new();
        for (_, instance) in self.spec.instances() {
            let writes = instance
                .controllers
                .iter()
                .any(|pack| pack.param_str("into") == Some(name));
            if let (true, Some(Source::Items { kind, .. })) =
                (writes, instance.bind.as_ref().map(|bind| &bind.source))
                && !kinds.contains(kind)
            {
                kinds.push(kind.clone());
            }
        }
        self.push(
            PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!(
                    "${name} declares no kind, so what it holds can't be checked against what \
                     uses it"
                ),
            )
            .expected(format!(
                "selections.{name}.kind: the kind of the items it holds"
            ))
            .suggest(
                kinds
                    .into_iter()
                    .map(|kind| format!("selections: {{ {name}: {{ kind: {kind} }} }}")),
            ),
            at.clone(),
        );
    }

    /// The record shape of `kind`, any record when unknown.
    fn record(&self, kind: Option<&str>) -> Shape {
        kind.and_then(|kind| self.model.kind(kind))
            .map_or_else(Shape::any_record, |info| info.record)
    }

    /// The record shape of the kind `kind`, reported when it does not
    /// exist.
    fn kind_record(&mut self, kind: &str, at: &Where) -> Option<Shape> {
        match self.model.kind(kind) {
            Some(info) => Some(info.record),
            None => {
                self.push(
                    PanelError::new(
                        ErrorCode::BindingUnresolvable,
                        format!("there is no kind {kind:?}"),
                    )
                    .actual(kind.to_owned())
                    .suggest(self.model.near_kinds(kind)),
                    at.clone(),
                );
                None
            }
        }
    }

    /// `resolved` narrowed to asset slot `slot`.
    fn asset(&mut self, resolved: Resolved, slot: &str, at: &Where) -> Option<Resolved> {
        let info = resolved
            .kind
            .as_deref()
            .and_then(|kind| self.model.kind(kind));
        let asset = match &info {
            // Items of no kind (a link to any kind) have no parts to name:
            // a picture asked of them could be anything, or nothing.
            None => {
                self.push(
                    PanelError::new(
                        ErrorCode::AssetUnavailable,
                        format!(
                            "asset: {slot:?} is a part of the bound items' kind, and they \
                             are of no declared kind"
                        ),
                    )
                    .expected("a binding of items of one kind: a link that names its kind")
                    .actual(slot.to_owned()),
                    at.clone(),
                );
                return None;
            }
            Some(info) => match info.parts.get(slot) {
                Some(mime) => Shape::asset(mime),
                None => {
                    let names: Vec<String> = info.parts.keys().cloned().collect();
                    self.push(
                        PanelError::new(
                            ErrorCode::AssetUnavailable,
                            format!(
                                "{} has no asset slot {slot:?}",
                                resolved.kind.clone().unwrap_or_default()
                            ),
                        )
                        .expected(format!("one of its parts: {}", names.join(", ")))
                        .actual(slot.to_owned())
                        .suggest(suggest::near_owned(slot, &names)),
                        at.clone(),
                    );
                    return None;
                }
            },
        };
        let shape = match resolved.shape {
            Shape::Record(_) => asset,
            Shape::Collection(inner) if matches!(*inner, Shape::Record(_)) => {
                Shape::collection(asset)
            }
            other => {
                self.push(
                    PanelError::new(
                        ErrorCode::ShapeMismatch,
                        format!(
                            "asset: narrows an item to one of its parts; this binding is {other}"
                        ),
                    ),
                    at.clone(),
                );
                return None;
            }
        };
        Some(Resolved {
            shape,
            kind: resolved.kind,
        })
    }
}
