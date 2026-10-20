//! Controls that can be hooked up (contract §17.8.1): a `Slider`, buttons
//! that write the panel's data themselves, and a `Video`'s two-way `bind`.
//! Everything connects through the panel's data model, or through its own
//! state file, which the shell writes back to disk.
//!
//! ```json
//! {"id": "scrub", "component": "Slider", "label": "Time",
//!  "value": {"file": ".polywright/panels/cut/state.json", "path": "/time"},
//!  "min": 0, "max": {"path": "/duration"}, "step": 0.1}
//! {"id": "set-in", "component": "Button", "label": "Set in",
//!  "action": {"set": {"path": "/in", "from": "/time"}}}
//! {"id": "play", "component": "Button", "label": "Play / Pause",
//!  "action": {"toggle": "/playing"}}
//! ```
//!
//! A place a control writes (a Slider's `value`, a `set` or `toggle`
//! path, a Video's `bind`) is a data path (`"/time"`, or relative inside a
//! template), or a file binding with a pointer (`{"file": ...,
//! "path": "/time"}`).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::document::{Literal, Props, TEXT, describe, invalid};
use crate::{A2uiError, Bound, ComponentKind, LocalAction, MEDIA_BINDS};

/// A place a control writes, for messages.
pub(crate) const TARGET: &str = r#"a data path such as "/time", or a file binding with a pointer such as {"file": ".polywright/panels/<panel-id>/state.json", "path": "/time"}"#;

/// What a button's `action` takes, for messages.
pub(crate) const ACTIONS: &str = r#"{"event": {"name": "...", "context": {...}}}, {"set": {"path": "/x", "value": 1}}, {"set": {"path": "/in", "from": "/time"}} or {"toggle": "/playing"}"#;

/// A Slider's ends.
const NUMBER: Literal = Literal {
    want: r#"a number, or a binding {"path": "/pointer"}"#,
    accepts: Value::is_number,
};

/// A Slider's value.
const SLIDER_VALUE: &str = r#"a number, a data path binding {"path": "/time"}, or a file binding {"file": ".polywright/panels/<panel-id>/state.json", "path": "/time"}"#;

impl Props<'_> {
    /// The place `value`, found in `prop`, says a control writes.
    pub(crate) fn target(&self, prop: &str, value: &Value) -> Result<Bound, A2uiError> {
        match value {
            Value::String(path) => {
                self.path(prop, path)?;
                Ok(Bound::Path(path.clone()))
            }
            Value::Object(binding) if binding.contains_key("path") => {
                self.binding(prop, value, &TEXT)
            }
            other => Err(self.wrong(prop, TARGET, other)),
        }
    }

    /// A Slider.
    pub(crate) fn slider(&self) -> Result<ComponentKind, A2uiError> {
        let value = self.required("value", SLIDER_VALUE)?;
        let value = self.binding("value", value, &NUMBER)?;
        let step = match self.fields.get("step") {
            None | Some(Value::Null) => None,
            Some(step) => match step {
                Value::Number(number) if number.as_f64().is_some_and(|step| step > 0.0) => {
                    Some(number.clone())
                }
                _ => return Err(self.wrong("step", "a number above 0", step)),
            },
        };
        let label = match self.fields.get("label") {
            None | Some(Value::Null) => None,
            Some(label) => Some(self.binding("label", label, &TEXT)?),
        };
        Ok(ComponentKind::Slider {
            value,
            min: self.bound("min", &NUMBER)?,
            max: self.bound("max", &NUMBER)?,
            step,
            label,
        })
    }

    /// A button's `set` or `toggle`, from its `action` object `fields`;
    /// `None` when it is neither.
    pub(crate) fn local(
        &self,
        fields: &Map<String, Value>,
    ) -> Result<Option<LocalAction>, A2uiError> {
        if let Some(toggle) = fields.get("toggle") {
            return Ok(Some(LocalAction::Toggle(
                self.target("action.toggle", toggle)?,
            )));
        }
        let Some(set) = fields.get("set") else {
            return Ok(None);
        };
        let want = r#"{"path": "/x", "value": 1} or {"path": "/in", "from": "/time"}"#;
        let Value::Object(set) = set else {
            return Err(self.wrong("action.set", want, set));
        };
        let target = match set.get("path") {
            Some(path) => self.target("action.set.path", path)?,
            None => return Err(self.wrong("action.set", want, &Value::Object(set.clone()))),
        };
        let value = match (set.get("value"), set.get("from")) {
            (Some(value), None) => Bound::Literal(value.clone()),
            (None, Some(from)) => self.target("action.set.from", from)?,
            _ => {
                return Err(invalid(format!(
                    "component {:?} ({}): \"action.set\" needs one of \"value\" (what to write) \
                     or \"from\" (where to copy it from); got {}",
                    self.id,
                    self.type_name,
                    describe(&Value::Object(set.clone()))
                )));
            }
        };
        Ok(Some(LocalAction::Set { target, value }))
    }

    /// A Video's `bind`: each of [`MEDIA_BINDS`] it names, a place it
    /// reads and writes.
    pub(crate) fn media_bind(&self) -> Result<BTreeMap<String, Bound>, A2uiError> {
        let mut bind = BTreeMap::new();
        let fields = match self.fields.get("bind") {
            None | Some(Value::Null) => return Ok(bind),
            Some(Value::Object(fields)) => fields,
            Some(other) => {
                let want = r#"an object such as {"time": "/time", "playing": "/playing"}"#;
                return Err(self.wrong("bind", want, other));
            }
        };
        for (name, value) in fields {
            if !MEDIA_BINDS.contains(&name.as_str()) {
                return Err(invalid(format!(
                    "component {:?} (Video): \"bind\" has {name:?}; it takes {}",
                    self.id,
                    MEDIA_BINDS.join(", ")
                )));
            }
            bind.insert(name.clone(), self.target(&format!("bind.{name}"), value)?);
        }
        Ok(bind)
    }
}
