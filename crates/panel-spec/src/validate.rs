//! Validation: the gate every spec passes before it is saved or shown.
//!
//! [`validate`] checks a spec against the catalog and the model and
//! returns every problem as a [`PanelError`] (empty when the spec is
//! clean):
//!
//! - **The spec:** a valid panel id and a title; inside the session's
//!   write fence ([`ValidateOptions::allowed_panels`], `OutOfScope`); not a
//!   second panel with an existing panel's title (`PossibleDuplicate`).
//! - Two buttons of the panel that do the same thing.
//! - **Layout:** the template exists and its slots are known and filled;
//!   splits, tabs and grids are well formed; every component has a slot the
//!   layout names exactly once, and every layout slot has a component.
//! - **Selections:** a known kind, or `of:` a component slot whose component
//!   has a region selector of the declared shape. An item selection no pack
//!   writes with `into:` gets a note (only [`validate_all`] returns notes):
//!   a person has no way to pick it.
//! - **Components:** each exists, its props fit its schema, its binding
//!   resolves (items, kinds, links, fields, asset slots, transforms) and the
//!   binding's shape fits what it accepts.
//! - **Packs:** each exists, applies to its component (or stands alone),
//!   its params fit, its `requires` shape fits, its `emits` are permitted
//!   by the bound kind's edit policy, and every selection it names
//!   (`into:`, `select:`, `$name`) is declared and of the right sort. An
//!   agent button's `prompt` is a template that parses and names only what
//!   the panel has (the `template` submodule).
//!
//! Unknown ids come with near-match suggestions.

mod names;
mod notes;
mod resolve;
mod template;
mod twins;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::binding::{Binding, Source};
use crate::catalog::{Catalog, ComponentSpec, PackSpec};
use crate::error::{ErrorCode, PanelError, Where};
use crate::model::ModelInfo;
use crate::path;
use crate::presets::PresetLayers;
use crate::schema;
use crate::shape::{self, Shape};
use crate::spec::{ComponentInstance, Layout, PackRef, PanelSpec};
use crate::suggest;

use resolve::Resolved;

/// The kind of the items a run button runs.
pub const COMMAND_KIND: &str = "command";

/// What a validation may additionally be held to.
#[derive(Debug, Clone, Copy, Default)]
pub struct ValidateOptions<'a> {
    /// The presets templates come from; the built-in ones when `None`.
    pub presets: Option<&'a PresetLayers>,
    /// The panel ids this authoring session may write; any when `None`.
    pub allowed_panels: Option<&'a [String]>,
    /// The spec is being written now: a note its writer can still act on
    /// (a pick nothing shows) is an error.
    pub writing: bool,
}

/// Every error with `spec`, against `catalog`, `model` and the built-in
/// presets (notes left out).
pub fn validate(spec: &PanelSpec, catalog: &Catalog, model: &dyn ModelInfo) -> Vec<PanelError> {
    validate_with(spec, catalog, model, &ValidateOptions::default())
}

/// [`validate`] with options.
pub fn validate_with(
    spec: &PanelSpec,
    catalog: &Catalog,
    model: &dyn ModelInfo,
    options: &ValidateOptions,
) -> Vec<PanelError> {
    let mut all = validate_all(spec, catalog, model, options);
    all.retain(PanelError::is_error);
    all
}

/// Every problem with `spec`: the errors [`validate_with`] returns and the
/// notes ([`crate::error::Severity::Note`]) suggesting how a working spec
/// would work better.
pub fn validate_all(
    spec: &PanelSpec,
    catalog: &Catalog,
    model: &dyn ModelInfo,
    options: &ValidateOptions,
) -> Vec<PanelError> {
    let mut check = Check {
        spec,
        catalog,
        model,
        presets: options
            .presets
            .unwrap_or_else(|| PresetLayers::builtin_ref()),
        named: BTreeMap::new(),
        out: Vec::new(),
    };
    check.basics(options.allowed_panels);
    check.layout();
    check.selections();
    check.named_bindings();
    for (label, instance) in spec.instances() {
        check.instance(&label, instance);
    }
    check.header_notes();
    check.twice_shown();
    check.picks(options.writing);
    check.twin_buttons();
    check.out
}

/// One validation in progress.
struct Check<'a> {
    /// The spec.
    spec: &'a PanelSpec,
    /// The catalog.
    catalog: &'a Catalog,
    /// The model.
    model: &'a dyn ModelInfo,
    /// The presets.
    presets: &'a PresetLayers,
    /// Each named binding, resolved once (`None` when it failed).
    named: BTreeMap<String, Option<Resolved>>,
    /// The problems so far.
    out: Vec<PanelError>,
}

impl Check<'_> {
    /// Somewhere in this panel.
    fn here(&self) -> Where {
        Where::new().panel(&self.spec.panel_id)
    }

    /// Record `error` at `at`.
    fn push(&mut self, error: PanelError, at: Where) {
        self.out.push(error.at(at));
    }

    /// The panel id, title, write fence and duplicate panels.
    fn basics(&mut self, allowed: Option<&[String]>) {
        let spec = self.spec;
        if !path::is_panel_id(&spec.panel_id) {
            self.push(
                PanelError::new(
                    ErrorCode::SchemaViolation,
                    "panel_id is not a valid panel id",
                )
                .expected("1-64 lowercase letters, digits and dashes")
                .actual(spec.panel_id.clone()),
                self.here(),
            );
        }
        if spec.title.trim().is_empty() {
            self.push(
                PanelError::new(ErrorCode::SchemaViolation, "the panel needs a title"),
                self.here(),
            );
        }
        if let Some(allowed) = allowed
            && !allowed.contains(&spec.panel_id)
        {
            self.push(
                PanelError::new(
                    ErrorCode::OutOfScope,
                    format!("this session may not write panel {}", spec.panel_id),
                )
                .expected(format!("one of {}", allowed.join(", ")))
                .actual(spec.panel_id.clone())
                .suggest(allowed.iter().cloned()),
                self.here(),
            );
        }
        let title = normalize(&spec.title);
        for (id, other) in self.model.panels() {
            if id != spec.panel_id && normalize(&other) == title {
                self.push(
                    PanelError::new(
                        ErrorCode::PossibleDuplicate,
                        format!("panel {id} already has the title {other:?}; edit it instead, or give this one another title"),
                    )
                    .suggest([id]),
                    self.here(),
                );
            }
        }
    }

    /// The layout's shape and its slots against the components'.
    fn layout(&mut self) {
        let tree = match self.presets.expand_layout(&self.spec.layout) {
            Ok(tree) => tree,
            Err(error) => {
                self.push(error, self.here());
                return;
            }
        };
        self.tree(&tree);
        let layout_slots = tree.slots();
        let mut seen = BTreeSet::new();
        for slot in &layout_slots {
            if slot.is_empty() || slot.chars().any(char::is_control) {
                self.push(
                    PanelError::new(
                        ErrorCode::SchemaViolation,
                        format!("slot {slot:?} is not a name"),
                    )
                    .expected("a slot name of printable characters")
                    .actual((*slot).to_owned()),
                    self.here(),
                );
            }
            if !seen.insert(*slot) {
                self.push(
                    PanelError::new(
                        ErrorCode::LayoutSlotMismatch,
                        format!("the layout names slot {slot:?} twice"),
                    ),
                    self.here(),
                );
            }
        }
        let mut component_slots: Vec<&str> = Vec::new();
        for (index, component) in self.spec.components.iter().enumerate() {
            let Some(slot) = component.slot.as_deref() else {
                self.push(
                    PanelError::new(ErrorCode::LayoutSlotMismatch, "this component has no slot")
                        .expected("slot: one of the layout's slots")
                        .suggest(
                            layout_slots
                                .iter()
                                .map(|s| (*s).to_owned())
                                .filter(|s| self.spec.component_in(s).is_none())
                                .take(3),
                        ),
                    self.here().component(format!("components[{index}]")),
                );
                continue;
            };
            if component_slots.contains(&slot) {
                self.push(
                    PanelError::new(
                        ErrorCode::LayoutSlotMismatch,
                        format!("two components fill slot {slot:?}"),
                    ),
                    self.here().component(slot),
                );
            }
            component_slots.push(slot);
            if !layout_slots.contains(&slot) {
                self.push(
                    PanelError::new(
                        ErrorCode::LayoutSlotMismatch,
                        format!("the layout has no slot {slot:?}"),
                    )
                    .expected(format!("one of {}", layout_slots.join(", ")))
                    .actual(slot.to_owned())
                    .suggest(suggest::near(slot, &layout_slots)),
                    self.here().component(slot),
                );
            }
        }
        for slot in &layout_slots {
            if !component_slots.contains(slot) {
                self.push(
                    PanelError::new(
                        ErrorCode::LayoutSlotMismatch,
                        format!("no component fills the layout's slot {slot:?}"),
                    )
                    .suggest(suggest::near(slot, &component_slots)),
                    self.here(),
                );
            }
        }
    }

    /// Well-formed splits, tabs and grids.
    fn tree(&mut self, tree: &Layout) {
        let bad = |message: String| PanelError::new(ErrorCode::SchemaViolation, message);
        match tree {
            Layout::Split(split) => {
                if !(split.ratio > 0.0 && split.ratio < 1.0) {
                    self.push(
                        bad(format!(
                            "a split's ratio is between 0 and 1, not {}",
                            split.ratio
                        )),
                        self.here(),
                    );
                }
                self.tree(&split.a);
                self.tree(&split.b);
            }
            Layout::Tabs(tabs) => {
                if tabs.is_empty() {
                    self.push(bad("tabs needs at least one tab".to_owned()), self.here());
                }
                tabs.iter().for_each(|tab| self.tree(&tab.content));
            }
            Layout::Grid(grid) => {
                let room = u64::from(grid.rows) * u64::from(grid.cols);
                if grid.cells.is_empty() || grid.cells.len() as u64 > room {
                    self.push(
                        bad(format!(
                            "a {}x{} grid holds 1 to {room} cells, not {}",
                            grid.rows,
                            grid.cols,
                            grid.cells.len()
                        )),
                        self.here(),
                    );
                }
                grid.cells.iter().for_each(|cell| self.tree(cell));
            }
            Layout::Single(_) | Layout::Template { .. } => {}
        }
    }

    /// Each declared selection.
    fn selections(&mut self) {
        for (name, decl) in &self.spec.selections {
            let at = self.here().binding(format!("selections.{name}"));
            if decl.kind.is_some() && decl.of.is_some() {
                self.push(
                    PanelError::new(
                        ErrorCode::SchemaViolation,
                        "a selection has a kind (items) or of (a region), not both",
                    ),
                    at.clone(),
                );
            }
            if let Some(kind) = &decl.kind
                && self.model.kind(kind).is_none()
            {
                self.push(
                    PanelError::new(
                        ErrorCode::BindingUnresolvable,
                        format!("there is no kind {kind:?}"),
                    )
                    .actual(kind.clone())
                    .suggest(self.model.near_kinds(kind)),
                    at.clone(),
                );
            }
            if let (Some(kind), None) = (&decl.kind, &decl.of)
                && !self.picked(name)
            {
                self.push(
                    PanelError::new(
                        ErrorCode::UnknownSelection,
                        format!(
                            "nothing on this panel lets a person pick which {kind} the {name} \
                             selection is: it stays what it starts as (its default, or what \
                             another panel opens this one on)"
                        ),
                    )
                    .note()
                    .expected(format!("a list of {kind} items whose ctl.select writes into: {name}"))
                    .suggest([format!(
                        "add a component {{ slot: <new slot in the layout>, component: view.table, \
                         bind: {{ items: [{kind}] }}, controllers: [{{ pack: ctl.select, into: {name} }}] }}"
                    )]),
                    at.clone(),
                );
            }
            if let Some(of) = &decl.of {
                self.region_of(of, decl.shape, at);
            }
        }
    }

    /// Whether some pack on the panel lets a person pick the selection
    /// `name` (writes it with `into:`).
    fn picked(&self, name: &str) -> bool {
        self.spec.instances().iter().any(|(_, instance)| {
            instance
                .controllers
                .iter()
                .any(|pack| pack.param_str("into") == Some(name))
        })
    }

    /// A region selection `of:` the component in slot `of`.
    fn region_of(&mut self, of: &str, shape: Option<crate::spec::RegionShape>, at: Where) {
        let instance = self
            .spec
            .components
            .iter()
            .chain(&self.spec.header)
            .find(|c| c.slot.as_deref() == Some(of));
        let Some(instance) = instance else {
            let slots: Vec<&str> = self
                .spec
                .components
                .iter()
                .filter_map(|c| c.slot.as_deref())
                .collect();
            self.push(
                PanelError::new(
                    ErrorCode::LayoutSlotMismatch,
                    format!("no component is in slot {of:?}"),
                )
                .suggest(suggest::near(of, &slots)),
                at,
            );
            return;
        };
        let Some(component) = instance
            .component
            .as_deref()
            .and_then(|id| self.catalog.component(id))
        else {
            return;
        };
        let names: Vec<&str> = component.selectors.iter().map(|s| s.name()).collect();
        if component.selectors.is_empty() {
            self.push(
                PanelError::new(
                    ErrorCode::ShapeMismatch,
                    format!("{} has no region selector", component.id),
                ),
                at,
            );
        } else if let Some(shape) = shape
            && !component.selectors.contains(&shape)
        {
            self.push(
                PanelError::new(
                    ErrorCode::ShapeMismatch,
                    format!(
                        "{} selects {}, not {}",
                        component.id,
                        names.join(" or "),
                        shape.name()
                    ),
                )
                .expected(names.join(" or "))
                .actual(shape.name())
                .suggest(names.iter().map(|n| (*n).to_owned())),
                at,
            );
        }
    }

    /// Each named binding, resolved once.
    fn named_bindings(&mut self) {
        for (name, binding) in &self.spec.bindings {
            let at = self.here().binding(name.clone());
            let resolved = if let crate::binding::Source::Named(other) = &binding.source {
                self.push(
                    PanelError::new(
                        ErrorCode::BindingUnresolvable,
                        format!(
                            "a named binding can't name another ({other:?}); use a YAML anchor"
                        ),
                    ),
                    at,
                );
                None
            } else {
                self.resolve(binding, &at)
            };
            self.named.insert(name.clone(), resolved);
        }
    }

    /// One component instance (or controller-only entry) labelled `label`.
    fn instance(&mut self, label: &str, instance: &ComponentInstance) {
        let at = self.here().component(label);
        let component = match instance.component.as_deref() {
            Some(id) => match self.catalog.component(id) {
                Some(found) => Some(found),
                None => {
                    self.push(
                        PanelError::new(
                            ErrorCode::UnknownComponent,
                            format!("there is no component {id:?}"),
                        )
                        .actual(id.to_owned())
                        .suggest(self.catalog.near_components(id)),
                        at.clone(),
                    );
                    None
                }
            },
            None => {
                if instance.controllers.is_empty() {
                    self.push(
                        PanelError::new(
                            ErrorCode::SchemaViolation,
                            "an entry needs a component, controllers, or both",
                        ),
                        at.clone(),
                    );
                }
                None
            }
        };
        if let Some(component) = component {
            self.props(component, instance, &at);
        } else if instance.component.is_none() && !instance.props.is_empty() {
            self.push(
                PanelError::new(
                    ErrorCode::SchemaViolation,
                    "props belong to a component; this entry has none",
                ),
                at.clone(),
            );
        }
        let resolved = match &instance.bind {
            Some(binding) => self.resolve(binding, &at.clone().binding("bind")),
            None => {
                if let Some(component) = component
                    && component.accepts != Shape::Any
                {
                    self.push(
                        PanelError::new(
                            ErrorCode::BindingUnresolvable,
                            format!("{} needs a bind", component.id),
                        )
                        .expected(component.accepts.to_string()),
                        at.clone(),
                    );
                }
                None
            }
        };
        if let (Some(component), Some(binding)) = (component, &instance.bind) {
            self.extras(component, binding, &at.clone().binding("bind"));
        }
        if let (Some(component), Some(resolved)) = (component, &resolved) {
            self.fits(component, resolved, &at.clone().binding("bind"));
        }
        if let Some(component) = component {
            let given = self.given_props(instance);
            self.names(&component.props, &given, resolved.as_ref(), "props", &at);
        }
        for pack in &instance.controllers {
            self.pack(pack, instance, component, resolved.as_ref(), &at);
        }
        self.bare_frames(instance, &at);
        let kind = resolved
            .as_ref()
            .and_then(|resolved| resolved.kind.as_deref());
        self.read_only_form(instance, kind, &at);
    }

    /// The component's props against its schema.
    fn props(&mut self, component: &ComponentSpec, instance: &ComponentInstance, at: &Where) {
        let props = Value::Object(instance.props.clone());
        let declared = component.props.get("properties").and_then(Value::as_object);
        for problem in schema::validate(&component.props, &props) {
            let prop = problem.pointer.strip_prefix('/').unwrap_or_default();
            // A note says why a component takes no such prop: never of one
            // it declares.
            let undeclared = !declared.is_some_and(|names| names.contains_key(prop));
            let note = undeclared
                .then(|| crate::catalog::prop_note(&component.id, prop))
                .flatten();
            let error = match note {
                Some(note) => PanelError::new(
                    ErrorCode::SchemaViolation,
                    format!("props{}: {}; {note}", problem.pointer, problem.message),
                )
                .suggest([format!("delete props.{prop}")]),
                None => PanelError::new(
                    ErrorCode::SchemaViolation,
                    format!("props{}: {}", problem.pointer, problem.message),
                ),
            };
            self.push(error, at.clone());
        }
    }

    /// The binding's extras (`cells_from: grid`, `part: layout`), which
    /// reach `component` as props: each must be a prop it declares, and fit
    /// that prop's schema. A named binding's extras are its own.
    fn extras(&mut self, component: &ComponentSpec, binding: &Binding, at: &Where) {
        let named = match &binding.source {
            Source::Named(name) => self.spec.bindings.get(name),
            _ => None,
        };
        let declared = component.props.get("properties").and_then(Value::as_object);
        let names: Vec<&str> = declared
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        for (key, value) in binding
            .props
            .iter()
            .chain(named.iter().flat_map(|b| &b.props))
        {
            let Some(schema) = declared.and_then(|map| map.get(key)) else {
                let takes = match names.is_empty() {
                    true => "no props".to_owned(),
                    false => names.join(", "),
                };
                let note = crate::catalog::prop_note(&component.id, key)
                    .map(|note| format!("; {note}"))
                    .unwrap_or_default();
                self.push(
                    PanelError::new(
                        ErrorCode::SchemaViolation,
                        format!(
                            "{} has no prop {key:?} for a binding to set; it takes {takes}{note}",
                            component.id
                        ),
                    )
                    .actual(key.clone())
                    .suggest(suggest::near(key, &names)),
                    at.clone(),
                );
                continue;
            };
            for problem in schema::validate(schema, value) {
                self.push(
                    PanelError::new(
                        ErrorCode::SchemaViolation,
                        format!("{key}{}: {}", problem.pointer, problem.message),
                    ),
                    at.clone(),
                );
            }
        }
    }

    /// What `instance`'s component is told: its binding's extras (a named
    /// binding's too) under its props.
    fn given_props(&self, instance: &ComponentInstance) -> serde_json::Map<String, Value> {
        let binding = instance.bind.as_ref();
        let named = binding.and_then(|binding| match &binding.source {
            Source::Named(name) => self.spec.bindings.get(name),
            _ => None,
        });
        let mut given: serde_json::Map<String, Value> = named
            .into_iter()
            .chain(binding)
            .flat_map(|binding| binding.props.clone())
            .collect();
        given.extend(instance.props.clone());
        given
    }

    /// Whether the binding's shape fits what `component` accepts.
    fn fits(&mut self, component: &ComponentSpec, resolved: &Resolved, at: &Where) {
        if let Err(miss) = shape::matches(&component.accepts, &resolved.shape) {
            let suggestions = self.asset_hints(&component.accepts, resolved);
            self.push(
                PanelError::new(
                    ErrorCode::ShapeMismatch,
                    format!("{} can't show this binding: {miss}", component.id),
                )
                .expected(component.accepts.to_string())
                .actual(resolved.shape.to_string())
                .suggest(suggestions),
                at.clone(),
            );
        }
    }

    /// `asset: <slot>` suggestions when `accepts` wants an asset the bound
    /// kind has a part for.
    fn asset_hints(&self, accepts: &Shape, resolved: &Resolved) -> Vec<String> {
        let Some(info) = resolved
            .kind
            .as_deref()
            .and_then(|kind| self.model.kind(kind))
        else {
            return Vec::new();
        };
        let wanted: Vec<&Shape> = match accepts {
            Shape::OneOf(options) => options.iter().collect(),
            other => vec![other],
        };
        info.parts
            .iter()
            .filter(|(_, mime)| {
                let have = Shape::asset(mime);
                wanted.iter().any(|want| {
                    matches!(want, Shape::Asset(_)) && shape::matches(want, &have).is_ok()
                })
            })
            .map(|(slot, _)| format!("asset: {slot}"))
            .collect()
    }

    /// One attached pack.
    fn pack(
        &mut self,
        attached: &PackRef,
        instance: &ComponentInstance,
        component: Option<&ComponentSpec>,
        resolved: Option<&Resolved>,
        at: &Where,
    ) {
        let at = at.clone().pack(attached.id.clone());
        let Some(pack) = self.catalog.pack(&attached.id) else {
            self.push(
                PanelError::new(
                    ErrorCode::UnknownPack,
                    format!("there is no controller pack {:?}", attached.id),
                )
                .actual(attached.id.clone())
                .suggest(self.catalog.near_packs(&attached.id)),
                at,
            );
            return;
        };
        self.applies(pack, instance, component, &at);
        let params = Value::Object(attached.params.clone());
        for problem in schema::validate(&pack.params, &params) {
            self.push(
                PanelError::new(
                    ErrorCode::SchemaViolation,
                    format!("params{}: {}", problem.pointer, problem.message),
                ),
                at.clone(),
            );
        }
        self.names(&pack.params, &attached.params, resolved, "params", &at);
        if let (Some(requires), Some(resolved)) = (&pack.requires, resolved)
            && let Err(miss) = shape::matches(requires, &resolved.shape)
        {
            self.push(
                PanelError::new(
                    ErrorCode::ShapeMismatch,
                    format!("{} needs a different binding: {miss}", pack.id),
                )
                .expected(requires.to_string())
                .actual(resolved.shape.to_string()),
                at.clone(),
            );
        }
        self.emits(pack, attached, resolved, &at);
        self.pack_selections(pack, attached, instance, resolved, &at);
        if pack.may_invoke {
            self.invoke(attached, resolved, &at);
        }
        if pack.may_run {
            self.run_command(attached, &at);
        }
        if pack.emits == [crate::slice::MutationKind::CopyItem] {
            self.copy(attached, &at);
        }
    }

    /// A copy button's params: its `item` and `onto` are each an item
    /// there is or a declared item selection, `kind` is a new item's (not
    /// with `onto`), and the kind copied into exists and takes it.
    fn copy(&mut self, attached: &PackRef, at: &Where) {
        let source = attached
            .param_str("item")
            .and_then(|item| self.named_item("item", item, at));
        match (attached.param_str("onto"), attached.param_str("kind")) {
            (Some(_), Some(_)) => self.push(
                PanelError::new(
                    ErrorCode::SchemaViolation,
                    "kind: is a new item's, and onto names the item copied onto: give one",
                ),
                at.clone(),
            ),
            (Some(onto), None) => {
                if let Some(kind) = self.named_item("onto", onto, at) {
                    let op = crate::slice::MutationKind::CopyItem;
                    self.takes(&kind, op, ("copy onto", "copied onto"), at);
                }
            }
            (None, kind) => {
                if let Some(kind) = kind.map(str::to_owned).or(source) {
                    let op = crate::slice::MutationKind::CreateItem;
                    self.takes(&kind, op, ("create", "created"), at);
                }
            }
        }
    }

    /// That `kind` exists and its edit policy takes `op`, which is to
    /// `verb` an item of it (it is `done` then).
    fn takes(
        &mut self,
        kind: &str,
        op: crate::slice::MutationKind,
        (verb, done): (&str, &str),
        at: &Where,
    ) {
        match self.model.kind(kind) {
            None => self.push(
                PanelError::new(
                    ErrorCode::BindingUnresolvable,
                    format!("there is no kind {kind:?} to {verb}"),
                )
                .actual(kind.to_owned())
                .suggest(self.model.near_kinds(kind)),
                at.clone(),
            ),
            Some(info) if !info.policy.permits(op) => self.push(
                PanelError::new(
                    ErrorCode::MutationNotPermitted,
                    format!(
                        "{kind} is {}; its items can't be {done} here",
                        info.policy.name()
                    ),
                ),
                at.clone(),
            ),
            Some(_) => {}
        }
    }

    /// The kind of what a copy button's `onto`, else its `item`, names,
    /// when that is known: the kind its copy is of with no `kind` given.
    fn copied_kind(&self, attached: &PackRef) -> Option<String> {
        let item = attached.param_str("onto").or(attached.param_str("item"))?;
        match item.strip_prefix('$') {
            Some(name) => self.spec.selections.get(name)?.kind.clone(),
            None => self.model.item_kind(item),
        }
    }

    /// An agent button's params: its agent is one the model knows, its
    /// `item` an item there is or a declared item selection, and its
    /// `slot` a part of that item's kind (or of the bound item's).
    fn invoke(&mut self, attached: &PackRef, resolved: Option<&Resolved>, at: &Where) {
        if let (Some(agent), Some(agents)) = (attached.param_str("agent"), self.model.agents())
            && !agents.iter().any(|known| known == agent)
        {
            let names: Vec<&str> = agents.iter().map(String::as_str).collect();
            self.push(
                PanelError::new(
                    ErrorCode::BindingUnresolvable,
                    format!("agent: there is no agent {agent:?}"),
                )
                .expected(format!("one of {}", names.join(", ")))
                .actual(agent.to_owned())
                .suggest(suggest::near(agent, &names)),
                at.clone(),
            );
        }
        let kind = match attached.param_str("item") {
            Some(item) => self.named_item("item", item, at),
            None => resolved.and_then(|r| r.kind.clone()),
        };
        if let Some(copy) = attached.param_str("copy") {
            self.named_item("copy", copy, at);
        }
        let subjectless = attached.param_str("item").is_none()
            && attached.param_str("slice").is_none()
            && resolved.is_none();
        self.agent_fit(attached, kind.as_deref(), subjectless, at);
        self.fenced_prompt(attached, at);
        self.prompt_template(attached, kind.as_deref(), at);
        let Some(slot) = attached.param_str("slot") else {
            return;
        };
        let Some((kind, info)) = kind.and_then(|kind| self.model.kind(&kind).map(|i| (kind, i)))
        else {
            // An `item:` that names no item of a kind was reported already.
            let why = match (attached.param_str("item"), resolved) {
                (Some(_), _) => return,
                (None, None) => "slot: names a part, but the button has no item to fill it",
                (None, Some(_)) => {
                    "slot: names a part, but the bound items are of no declared kind, so it \
                     can't be checked"
                }
            };
            self.push(
                PanelError::new(ErrorCode::BindingUnresolvable, why)
                    .expected("item: a key (kind/id) or a $selection of a kind"),
                at.clone(),
            );
            return;
        };
        if !info.parts.contains_key(slot) {
            let parts: Vec<&str> = info.parts.keys().map(String::as_str).collect();
            let expected = match parts.is_empty() {
                true => format!("a {kind} has no parts"),
                false => format!("one of {}", parts.join(", ")),
            };
            self.push(
                PanelError::new(
                    ErrorCode::BindingUnresolvable,
                    format!("slot: a {kind} has no part {slot:?}"),
                )
                .expected(expected)
                .actual(slot.to_owned())
                .suggest(suggest::near(slot, &parts)),
                at.clone(),
            );
        }
    }

    /// A button's param `param` that names an item (an agent button's
    /// `item`, a copy's `item` and `onto`): a key of an item there is, or
    /// a declared item selection. The kind it is of, when known.
    fn named_item(&mut self, param: &str, item: &str, at: &Where) -> Option<String> {
        if let Some(name) = item.strip_prefix('$') {
            let Some(decl) = self.spec.selections.get(name) else {
                let names: Vec<&str> = self.spec.selections.keys().map(String::as_str).collect();
                self.push(
                    PanelError::new(
                        ErrorCode::UnknownSelection,
                        format!("{param}: names no declared selection {name:?}"),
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
                        format!("{param}: {name} holds a region, not an item"),
                    )
                    .expected(format!("slice: ${name} for a region, {param}: for an item")),
                    at.clone(),
                );
                return None;
            }
            if decl.kind.is_none() {
                self.kindless(name, at);
            }
            return decl.kind.clone();
        }
        let kind = self.model.item_kind(item);
        if kind.is_none() {
            self.push(
                PanelError::new(
                    ErrorCode::BindingUnresolvable,
                    format!("{param}: there is no item {item:?}"),
                )
                .expected("a key (kind/id) of an item there is, or a $selection")
                .actual(item.to_owned())
                .suggest(self.model.near_items(item)),
                at.clone(),
            );
        }
        kind
    }

    /// A run button's `command`: a `command` item there is.
    fn run_command(&mut self, attached: &PackRef, at: &Where) {
        let Some(command) = attached.param_str("command") else {
            return;
        };
        match self.model.item_kind(command) {
            Some(kind) if kind == COMMAND_KIND => {}
            Some(kind) => self.push(
                PanelError::new(
                    ErrorCode::ShapeMismatch,
                    format!("command: {command} is a {kind}, not a command"),
                )
                .expected("a command item (command/<id>)")
                .actual(kind),
                at.clone(),
            ),
            None => {
                let commands: Vec<String> = self
                    .model
                    .item_keys()
                    .into_iter()
                    .filter(|key| key.starts_with("command/"))
                    .collect();
                self.push(
                    PanelError::new(
                        ErrorCode::BindingUnresolvable,
                        format!("command: there is no command item {command:?}"),
                    )
                    .expected("a command item (command/<id>): make one first")
                    .actual(command.to_owned())
                    .suggest(suggest::near_owned(command, &commands)),
                    at.clone(),
                );
            }
        }
    }

    /// Whether `pack` applies where it is attached.
    fn applies(
        &mut self,
        pack: &PackSpec,
        instance: &ComponentInstance,
        component: Option<&ComponentSpec>,
        at: &Where,
    ) {
        match (instance.component.as_deref(), component) {
            (Some(_), Some(component)) if !pack.applies_to.includes(&component.id) => {
                let fitting: Vec<&str> = self
                    .catalog
                    .packs_for(&component.id)
                    .iter()
                    .map(|p| p.id.as_str())
                    .collect();
                let mut suggestions = suggest::near(&pack.id, &fitting);
                if suggestions.is_empty() {
                    suggestions = fitting
                        .iter()
                        .copied()
                        .take(suggest::MAX_SUGGESTIONS)
                        .collect();
                }
                self.push(
                    PanelError::new(
                        ErrorCode::PackNotApplicable,
                        format!("{} does not apply to {}", pack.id, component.id),
                    )
                    .expected(format!("a pack for {}", component.id))
                    .suggest(suggestions),
                    at.clone(),
                );
            }
            (None, _) if !pack.standalone => {
                let standalone: Vec<String> = self
                    .catalog
                    .packs
                    .values()
                    .filter(|p| p.standalone)
                    .map(|p| p.id.clone())
                    .collect();
                self.push(
                    PanelError::new(
                        ErrorCode::PackNotApplicable,
                        format!(
                            "{} needs a component; on its own an entry takes {}",
                            pack.id,
                            standalone.join(", ")
                        ),
                    )
                    .suggest(standalone),
                    at.clone(),
                );
            }
            _ => {}
        }
    }

    /// Whether the bound kind's edit policy permits any of what `pack`
    /// emits, and whether a created kind exists and may be created.
    fn emits(
        &mut self,
        pack: &PackSpec,
        attached: &PackRef,
        resolved: Option<&Resolved>,
        at: &Where,
    ) {
        let emits = pack.effective_emits(attached);
        let create_kind = attached.param_str("kind");
        if let Some(kind) =
            create_kind.filter(|_| emits.contains(&crate::slice::MutationKind::CreateItem))
        {
            self.takes(
                kind,
                crate::slice::MutationKind::CreateItem,
                ("create", "created"),
                at,
            );
            return;
        }
        let Some(info) = resolved
            .and_then(|r| r.kind.as_deref())
            .and_then(|kind| self.model.kind(kind).map(|info| (kind.to_owned(), info)))
        else {
            return;
        };
        let (kind, info) = info;
        if !emits.is_empty() && !emits.iter().any(|m| info.policy.permits(*m)) {
            let names: Vec<String> = emits.iter().map(|m| format!("{m:?}")).collect();
            self.push(
                PanelError::new(
                    ErrorCode::MutationNotPermitted,
                    format!(
                        "{} emits {}, which {} {kind} items refuse",
                        pack.id,
                        names.join(", "),
                        info.policy.name()
                    ),
                )
                .expected("a view-only attachment, or an authored kind"),
                at.clone(),
            );
        }
    }

    /// The selections a pack names: `into`/`select` it writes, and every
    /// `$name` param it reads.
    fn pack_selections(
        &mut self,
        pack: &PackSpec,
        attached: &PackRef,
        instance: &ComponentInstance,
        resolved: Option<&Resolved>,
        at: &Where,
    ) {
        for (key, value) in &attached.params {
            let Some(text) = value.as_str().filter(|_| pack.names_selection(key)) else {
                continue;
            };
            let writes = pack.writes_selection && (key == "into" || key == "select");
            let name = match text.strip_prefix('$') {
                Some(name) => name,
                None if writes => text,
                None => {
                    self.push(
                        PanelError::new(
                            ErrorCode::UnknownSelection,
                            format!("{key}: names a selection as ${text}, with its $"),
                        )
                        .actual(text.to_owned()),
                        at.clone(),
                    );
                    continue;
                }
            };
            let Some(decl) = self.spec.selections.get(name) else {
                let names: Vec<&str> = self.spec.selections.keys().map(String::as_str).collect();
                self.push(
                    PanelError::new(
                        ErrorCode::UnknownSelection,
                        format!("{key}: names no declared selection {name:?}"),
                    )
                    .expected(format!("one of selections: {}", names.join(", ")))
                    .actual(name.to_owned())
                    .suggest(suggest::near(name, &names)),
                    at.clone(),
                );
                continue;
            };
            if !writes {
                continue;
            }
            if pack.selects_region != decl.is_region() {
                let (want, have) = if pack.selects_region {
                    ("a region", "items")
                } else {
                    ("items", "a region")
                };
                self.push(
                    PanelError::new(
                        ErrorCode::UnknownSelection,
                        format!("{} writes {want}, but {name} holds {have}", pack.id),
                    ),
                    at.clone(),
                );
            } else if decl.is_region() && decl.of != instance.slot {
                self.push(
                    PanelError::new(
                        ErrorCode::UnknownSelection,
                        format!(
                            "{name} selects in {}, not here",
                            decl.of.clone().unwrap_or_default()
                        ),
                    )
                    .expected(format!("of: {}", instance.slot.clone().unwrap_or_default())),
                    at.clone(),
                );
            } else {
                let written = if key == "select" {
                    let kind = attached.param_str("kind").map(str::to_owned);
                    kind.or_else(|| self.copied_kind(attached))
                } else {
                    resolved.and_then(|r| r.kind.clone())
                };
                if let (Some(want), Some(have)) = (&decl.kind, written)
                    && *want != have
                {
                    self.push(
                        PanelError::new(
                            ErrorCode::ShapeMismatch,
                            format!("{name} holds {want} items, but this writes {have} items"),
                        )
                        .expected(want.clone())
                        .actual(have),
                        at.clone(),
                    );
                }
            }
        }
    }
}

/// `title` lowercased with runs of whitespace collapsed, for comparing.
fn normalize(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests;
