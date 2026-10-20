//! Parsing a view document into a [`Surface`], with every error worded so an
//! agent can fix its document from the message alone.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::controls::ACTIONS;
use crate::{
    A2uiError, Action, Bound, Children, Component, ComponentKind, LocalAction, MAX_COMPONENTS,
    SUPPORTED, Surface, TextVariant, files, pointer, tree,
};

/// A document's shape, for messages.
const DOCUMENT: &str = r#"{"components": [...], "data": {...}}"#;
/// A container's children, for messages.
const CHILDREN: &str = r#"a list of component ids such as ["title", "items"], or a template {"path": "/array", "componentId": "item"} (with "file" for an array in a project file read as JSON)"#;
/// A component reference, for messages.
pub(crate) const ID: &str = "a component id string";
/// How much of a wrong value a message quotes, in characters.
const EXCERPT: usize = 60;

/// What a bindable property accepts as a literal.
pub(crate) struct Literal {
    /// What the property takes, for messages.
    pub(crate) want: &'static str,
    /// Whether `value` is an acceptable literal.
    pub(crate) accepts: fn(&Value) -> bool,
}

/// Text and labels.
pub(crate) const TEXT: Literal = Literal {
    want: r#"a string, number or boolean, or a binding {"path": "/pointer"}"#,
    accepts: is_scalar,
};
/// A CheckBox's value.
const BOOL: Literal = Literal {
    want: r#"true, false or a binding {"path": "/pointer"}"#,
    accepts: Value::is_boolean,
};
/// A TextField's value.
const STRING: Literal = Literal {
    want: r#"a string or a binding {"path": "/pointer"}"#,
    accepts: Value::is_string,
};
/// An action context value.
const ANY: Literal = Literal {
    want: r#"any JSON value or a binding {"path": "/pointer"}"#,
    accepts: is_anything,
};

/// Whether `value` is a string, number or boolean.
pub(crate) fn is_scalar(value: &Value) -> bool {
    matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_))
}

/// Every value is acceptable.
fn is_anything(_: &Value) -> bool {
    true
}

/// Validates `document` into a [`Surface`]; see [`crate::parse`].
pub(crate) fn parse(document: &Value) -> Result<Surface, A2uiError> {
    let Value::Object(fields) = document else {
        return Err(invalid(format!(
            "the document must be an object {DOCUMENT}; got {}",
            describe(document)
        )));
    };
    let list = match fields.get("components") {
        Some(Value::Array(list)) => list,
        Some(other) => {
            return Err(invalid(format!(
                "\"components\" must be an array of component objects; got {}",
                describe(other)
            )));
        }
        None => {
            return Err(invalid(format!(
                "the document has no \"components\" array; write {DOCUMENT}"
            )));
        }
    };
    if list.len() > MAX_COMPONENTS {
        return Err(A2uiError::Limits(format!(
            "the view has {} components; at most {MAX_COMPONENTS} are allowed, so show less \
             or repeat one template over an array in data",
            list.len()
        )));
    }
    let data = match fields.get("data") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(Value::Object(members)) => Value::Object(members.clone()),
        Some(other) => {
            return Err(invalid(format!(
                "\"data\" must be an object; got {}",
                describe(other)
            )));
        }
    };
    let mut parsed = Vec::with_capacity(list.len());
    let mut first = BTreeMap::new();
    for (index, item) in list.iter().enumerate() {
        let component = component(index, item)?;
        if let Some(earlier) = first.insert(component.id.clone(), index) {
            return Err(invalid(format!(
                "components[{earlier}] and components[{index}] both have the id {:?}; \
                 every component needs its own id",
                component.id
            )));
        }
        parsed.push(component);
    }
    tree::check(&parsed)?;
    let components = parsed
        .into_iter()
        .map(|component| (component.id.clone(), component))
        .collect();
    Ok(Surface { components, data })
}

/// The component at `components[index]`.
fn component(index: usize, item: &Value) -> Result<Component, A2uiError> {
    let Value::Object(fields) = item else {
        return Err(invalid(format!(
            r#"components[{index}] must be an object such as {{"id": "title", "component": "Text", "text": "Hello"}}; got {}"#,
            describe(item)
        )));
    };
    let id = match fields.get("id") {
        Some(Value::String(id)) => id,
        other => {
            return Err(invalid(format!(
                "components[{index}] needs an \"id\" string; got {}",
                got(other)
            )));
        }
    };
    if id.is_empty() || id.contains('#') {
        return Err(invalid(format!(
            "components[{index}] has the id {id:?}; an id must be non-empty and must not \
             contain \"#\", which numbers repeated template items"
        )));
    }
    let type_name = match fields.get("component") {
        Some(Value::String(type_name)) => type_name,
        other => {
            return Err(invalid(format!(
                "component {id:?} needs a \"component\" type string, one of {SUPPORTED}; got {}",
                got(other)
            )));
        }
    };
    let props = Props {
        id,
        type_name,
        fields,
    };
    let kind = match type_name.as_str() {
        "Text" => ComponentKind::Text {
            text: props.bound("text", &TEXT)?,
            variant: props.variant()?,
        },
        "Button" => {
            let (action, local) = props.action()?;
            ComponentKind::Button {
                label: props.bound("label", &TEXT)?,
                primary: props.primary()?,
                action,
                local,
            }
        }
        "Slider" => props.slider()?,
        "Row" => ComponentKind::Row {
            children: props.children()?,
        },
        "Column" => ComponentKind::Column {
            children: props.children()?,
        },
        "List" => ComponentKind::List {
            children: props.children()?,
        },
        "Card" => ComponentKind::Card {
            child: props.child()?,
        },
        "Divider" => ComponentKind::Divider,
        "CheckBox" => ComponentKind::CheckBox {
            label: props.bound("label", &TEXT)?,
            value: props.bound("value", &BOOL)?,
        },
        "TextField" => ComponentKind::TextField {
            label: props.bound("label", &TEXT)?,
            value: props.bound("value", &STRING)?,
        },
        "Markdown" => props.markdown()?,
        "Diagram" => props.diagram()?,
        "Table" => props.table()?,
        "Chart" => props.chart()?,
        "Progress" => props.progress()?,
        "Badge" => props.badge()?,
        "Tabs" => props.tabs()?,
        "Image" => props.image()?,
        "Video" => props.video()?,
        "WebView" => props.web_view()?,
        "Model3D" => props.model_3d()?,
        _ => {
            return Err(A2uiError::Unsupported {
                id: id.clone(),
                kind: type_name.clone(),
            });
        }
    };
    Ok(Component {
        id: id.clone(),
        kind,
    })
}

/// One component's fields, and what messages call it.
pub(crate) struct Props<'a> {
    /// Its id.
    pub(crate) id: &'a str,
    /// Its `component` type.
    pub(crate) type_name: &'a str,
    /// All of its fields.
    pub(crate) fields: &'a Map<String, Value>,
}

impl<'a> Props<'a> {
    /// `prop` holds `got` where it should hold `want`.
    pub(crate) fn wrong(&self, prop: &str, want: &str, got: &Value) -> A2uiError {
        invalid(format!(
            "component {:?} ({}): {prop:?} must be {want}; got {}",
            self.id,
            self.type_name,
            describe(got)
        ))
    }

    /// The required property `prop`, which takes `want`.
    pub(crate) fn required(&self, prop: &str, want: &str) -> Result<&'a Value, A2uiError> {
        self.fields.get(prop).ok_or_else(|| {
            invalid(format!(
                "component {:?} ({}) needs {prop:?}: {want}",
                self.id, self.type_name
            ))
        })
    }

    /// The required bindable property `prop`.
    pub(crate) fn bound(&self, prop: &str, literal: &Literal) -> Result<Bound, A2uiError> {
        let value = self.required(prop, literal.want)?;
        self.binding(prop, value, literal)
    }

    /// `value` as a `{"file"}` or `{"path"}` binding, or else as a literal of
    /// its kind.
    pub(crate) fn binding(
        &self,
        prop: &str,
        value: &Value,
        literal: &Literal,
    ) -> Result<Bound, A2uiError> {
        if let Some(file) = value.get("file") {
            return self.file(prop, file, value.get("path"));
        }
        match value.get("path") {
            Some(Value::String(path)) => {
                self.path(prop, path)?;
                Ok(Bound::Path(path.clone()))
            }
            Some(other) => Err(invalid(format!(
                "component {:?} ({}): {prop:?} is a binding, so its \"path\" must be a JSON \
                 Pointer string such as \"/todos/0/title\"; got {}",
                self.id,
                self.type_name,
                describe(other)
            ))),
            None if (literal.accepts)(value) => Ok(Bound::Literal(value.clone())),
            None => Err(self.wrong(prop, literal.want, value)),
        }
    }

    /// A `{"file", "path"?}` binding in `prop`: `file` a project path, and
    /// `pointer` an absolute JSON Pointer into the file, or `""`.
    fn file(&self, prop: &str, file: &Value, pointer: Option<&Value>) -> Result<Bound, A2uiError> {
        let path = self.file_path(prop, file)?;
        let pointer = match pointer {
            None => None,
            Some(Value::String(pointer)) if pointer.is_empty() || pointer.starts_with('/') => {
                self.path(prop, pointer)?;
                Some(pointer.clone())
            }
            Some(other) => {
                return Err(invalid(format!(
                    "component {:?} ({}): {prop:?} binds the file {path:?}, so its \"path\" \
                     must be a JSON Pointer into the file read as JSON, such as \"/items\" (or \
                     \"\" for the whole file); got {}",
                    self.id,
                    self.type_name,
                    describe(other)
                )));
            }
        };
        Ok(Bound::File { path, pointer })
    }

    /// The project file a binding's `"file"` in `prop` names.
    fn file_path(&self, prop: &str, file: &Value) -> Result<String, A2uiError> {
        let Value::String(path) = file else {
            return Err(invalid(format!(
                "component {:?} ({}): {prop:?} binds a file, so its \"file\" must be a path \
                 string such as \"docs/architecture.md\"; got {}",
                self.id,
                self.type_name,
                describe(file)
            )));
        };
        files::check(path).map_err(|why| {
            invalid(format!(
                "component {:?} ({}): {prop:?} binds the file {path:?}, but {why}; {}",
                self.id,
                self.type_name,
                files::RULE
            ))
        })?;
        Ok(path.clone())
    }

    /// Checks the escapes of `path`, found in `prop`.
    pub(crate) fn path(&self, prop: &str, path: &str) -> Result<(), A2uiError> {
        pointer::check(path).map_err(|why| {
            A2uiError::Path(format!(
                "{path:?} in component {:?} property {prop:?}: {why}",
                self.id
            ))
        })
    }

    /// Text's `variant`, `body` when absent.
    fn variant(&self) -> Result<TextVariant, A2uiError> {
        let Some(value) = self.fields.get("variant") else {
            return Ok(TextVariant::Body);
        };
        match value.as_str() {
            Some("h1") => Ok(TextVariant::H1),
            Some("h2") => Ok(TextVariant::H2),
            Some("body") => Ok(TextVariant::Body),
            Some("caption") => Ok(TextVariant::Caption),
            _ => Err(self.wrong(
                "variant",
                r#"one of "h1", "h2", "body" or "caption""#,
                value,
            )),
        }
    }

    /// Button's `primary`, false when absent.
    fn primary(&self) -> Result<bool, A2uiError> {
        match self.fields.get("primary") {
            None => Ok(false),
            Some(Value::Bool(primary)) => Ok(*primary),
            Some(other) => Err(self.wrong("primary", "true or false", other)),
        }
    }

    /// Button's optional `action`: an event for the Project Agent, or a
    /// write of its own.
    fn action(&self) -> Result<(Option<Action>, Option<LocalAction>), A2uiError> {
        let Some(action) = self.fields.get("action") else {
            return Ok((None, None));
        };
        if let Value::Object(fields) = action
            && let Some(local) = self.local(fields)?
        {
            return Ok((None, Some(local)));
        }
        let Some(Value::Object(event)) = action.get("event") else {
            return Err(self.wrong("action", ACTIONS, action));
        };
        let name = match event.get("name") {
            Some(Value::String(name)) if !name.is_empty() => name.clone(),
            other => {
                return Err(invalid(format!(
                    "component {:?} ({}): \"action\".\"event\" needs a non-empty \"name\" \
                     string such as \"save\"; got {}",
                    self.id,
                    self.type_name,
                    got(other)
                )));
            }
        };
        let mut context = BTreeMap::new();
        match event.get("context") {
            None => {}
            Some(Value::Object(members)) => {
                for (key, value) in members {
                    let prop = format!("action.event.context.{key}");
                    context.insert(key.clone(), self.binding(&prop, value, &ANY)?);
                }
            }
            Some(other) => {
                return Err(self.wrong("action.event.context", "an object of named values", other));
            }
        }
        Ok((Some(Action { name, context }), None))
    }

    /// A container's `children`.
    fn children(&self) -> Result<Children, A2uiError> {
        match self.required("children", CHILDREN)? {
            Value::Array(items) => {
                let mut ids = Vec::with_capacity(items.len());
                for (index, item) in items.iter().enumerate() {
                    let Value::String(id) = item else {
                        return Err(self.wrong(&format!("children[{index}]"), ID, item));
                    };
                    ids.push(id.clone());
                }
                Ok(Children::Explicit(ids))
            }
            Value::Object(template) => {
                let path = self.template(
                    template,
                    "path",
                    r#"a JSON Pointer string to an array, such as "/todos""#,
                )?;
                self.path("children.path", path)?;
                let component = self.template(
                    template,
                    "componentId",
                    "the id of the component to repeat for each item",
                )?;
                let file = match template.get("file") {
                    None | Some(Value::Null) => None,
                    Some(file) => Some(self.file_path("children", file)?),
                };
                Ok(Children::Template {
                    file,
                    path: path.to_owned(),
                    component: component.to_owned(),
                })
            }
            other => Err(self.wrong("children", CHILDREN, other)),
        }
    }

    /// The string `field` of a `children` template.
    fn template(
        &self,
        template: &'a Map<String, Value>,
        field: &str,
        want: &str,
    ) -> Result<&'a str, A2uiError> {
        match template.get(field) {
            Some(Value::String(value)) => Ok(value),
            other => Err(invalid(format!(
                "component {:?} ({}): the \"children\" template needs {field:?}: {want}; got {}",
                self.id,
                self.type_name,
                got(other)
            ))),
        }
    }

    /// Card's `child`.
    fn child(&self) -> Result<String, A2uiError> {
        match self.required("child", ID)? {
            Value::String(id) => Ok(id.clone()),
            other => Err(self.wrong("child", ID, other)),
        }
    }
}

/// An [`A2uiError::Invalid`] saying `why`.
pub(crate) fn invalid(why: String) -> A2uiError {
    A2uiError::Invalid(why)
}

/// [`describe`]s a value that may be absent.
pub(crate) fn got(value: Option<&Value>) -> String {
    value.map_or_else(|| "nothing".to_owned(), describe)
}

/// `value`'s kind and a short excerpt of it, for messages: `a string "h3"`.
pub(crate) fn describe(value: &Value) -> String {
    let kind = match value {
        Value::Null => return "null".to_owned(),
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    };
    let json = value.to_string();
    if json.chars().count() > EXCERPT {
        let head: String = json.chars().take(EXCERPT).collect();
        format!("{kind} {head}...")
    } else {
        format!("{kind} {json}")
    }
}
