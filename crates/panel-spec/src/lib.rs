//! Declarative panel specs: the view and controller halves of PolyWright's
//! model-view-controller panels, with no PolyWright types and no UI
//! toolkit.
//!
//! A panel is a small YAML [`spec`]: components from the [`catalog`] laid
//! out in slots, each bound ([`binding`]) to a query over the model, with
//! controller packs attached that turn input into typed [`slice::Mutation`]s.
//! Bindings resolve to [`shape`]s that must fit what a component accepts;
//! [`validate()`] checks a spec against the catalog and a [`model::ModelInfo`]
//! the host implements, returning agent-legible [`error::PanelError`]s.
//! [`presets`] hold layout templates and component bundles, layered
//! built-in < team < user < project, and [`yaml`] parses and canonically
//! formats every file. Nobody has to write a spec by hand: an [`arrange`]ment
//! says which kinds a panel shows and how, and compiles to one.
//!
//! The reusable [`schema`] (a JSON Schema subset), [`mime`], [`path`],
//! [`open`], [`hash`], [`contract`] and [`mod@pointer`] modules are shared by the
//! crates built on this one.

pub mod action;
pub mod address;
pub mod arrange;
pub mod binding;
pub mod catalog;
pub mod contract;
pub mod delta;
pub mod error;
pub mod hash;
pub mod length;
pub mod mime;
pub mod model;
pub mod open;
pub mod path;
pub mod piece;
pub mod pointer;
pub mod presets;
pub mod raster;
pub mod schema;
pub mod scope;
pub mod shape;
pub mod slice;
pub mod spec;
pub mod suggest;
pub mod template;
pub mod validate;
pub mod yaml;

#[cfg(test)]
mod fixture_tests;

pub use action::{Action, ActionKey, ActionState, ActionTarget, RunStep};
pub use binding::{Binding, ItemRef, Source, TransformStep};
pub use catalog::{Catalog, ComponentSpec, PackSpec, TransformSpec};
pub use error::{ErrorCode, PanelError, Severity, Where};
pub use model::{AgentKinds, EditPolicy, KindInfo, ModelInfo, Pick};
pub use scope::{HeaderScope, STATUS, TabHome, header_scopes};
pub use shape::Shape;
pub use slice::{Actor, ModelSlice, Mutation, MutationKind, Origin, ViewState};
pub use spec::{ComponentInstance, Layout, PackRef, PanelSpec, SelectionDecl};
pub use template::{Template, TemplateError};
pub use validate::{ValidateOptions, validate, validate_all, validate_with};
pub use yaml::{from_yaml, parse_panel, to_canonical_yaml};
