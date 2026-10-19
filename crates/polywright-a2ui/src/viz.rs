//! Parsing the components that show content rather than lay it out:
//! Markdown, Diagram, Table, Chart, Progress, Badge and Tabs. Every error is
//! worded so an agent can fix its document from the message alone.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::document::{ID, Literal, Props, TEXT, got, invalid, is_scalar};
use crate::{
    A2uiError, BadgeTone, ChartKind, ChartSeries, ComponentKind, MAX_SERIES, NodeDetail, Tab,
    TableColumn, files,
};

/// Markdown's text and a Diagram's source.
const PROSE: Literal = Literal {
    want: r#"a string, a binding {"path": "/pointer"}, or a file {"file": "docs/architecture.md"}"#,
    accepts: Value::is_string,
};
/// A Table's rows.
const ROWS: Literal = Literal {
    want: r#"an array of row objects such as [{"name": "Ada", "role": "Lead"}], a binding {"path": "/rows"}, or a file {"file": "data/team.json", "path": "/rows"}"#,
    accepts: is_rows,
};
/// A Chart's labels.
const LABELS: Literal = Literal {
    want: r#"an array of labels such as ["Mon", "Tue"], a binding {"path": "/days"}, or a file {"file": "data/stats.json", "path": "/days"}"#,
    accepts: is_labels,
};
/// A Chart series' values.
const NUMBERS: Literal = Literal {
    want: r#"an array of numbers such as [12, 15.5, null], a binding {"path": "/passed"}, or a file {"file": "data/stats.json", "path": "/passed"}"#,
    accepts: is_numbers,
};
/// A Progress's value.
const FRACTION: Literal = Literal {
    want: r#"a number from 0 to 1 such as 0.4, or a binding {"path": "/progress"}"#,
    accepts: Value::is_number,
};

/// A Table's columns, for messages.
const COLUMNS: &str = r#"a list of columns such as [{"key": "name", "label": "Name"}]"#;
/// A Chart's series, for messages.
const SERIES: &str = r#"a list of series such as [{"name": "Passed", "values": [12, 15]}]"#;
/// A Tabs' tabs, for messages.
const TABS: &str = r#"a list of tabs such as [{"label": "Overview", "child": "overview"}]"#;
/// A Diagram's details, for messages.
const DETAILS: &str = r#"an object keyed by Mermaid node id, such as {"api": {"text": "The REST API", "file": "src/api.ts"}}"#;
/// One node's details, for messages.
const DETAIL: &str = r#"an object with any of the strings "text", "file" and "panel""#;

/// Whether `value` is an array of objects.
fn is_rows(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|rows| rows.iter().all(Value::is_object))
}

/// Whether `value` is an array of strings, numbers or booleans.
fn is_labels(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|labels| labels.iter().all(is_scalar))
}

/// Whether `value` is an array of numbers and nulls.
fn is_numbers(value: &Value) -> bool {
    value.as_array().is_some_and(|values| {
        values
            .iter()
            .all(|value| value.is_number() || value.is_null())
    })
}

/// The objects of an array property, each with what messages call it.
type Objects<'a> = Vec<(String, &'a Map<String, Value>)>;

impl<'a> Props<'a> {
    /// A Markdown.
    pub(crate) fn markdown(&self) -> Result<ComponentKind, A2uiError> {
        Ok(ComponentKind::Markdown {
            text: self.bound("text", &PROSE)?,
        })
    }

    /// A Diagram.
    pub(crate) fn diagram(&self) -> Result<ComponentKind, A2uiError> {
        Ok(ComponentKind::Diagram {
            source: self.bound("source", &PROSE)?,
            details: self.details()?,
        })
    }

    /// A Table.
    pub(crate) fn table(&self) -> Result<ComponentKind, A2uiError> {
        let mut columns = Vec::new();
        for (prop, column) in self.objects("columns", COLUMNS)? {
            columns.push(TableColumn {
                key: self.member(
                    &prop,
                    column,
                    "key",
                    r#"the row member it shows, such as "name""#,
                )?,
                label: self.member(&prop, column, "label", r#"its heading, such as "Name""#)?,
            });
        }
        Ok(ComponentKind::Table {
            columns,
            rows: self.bound("rows", &ROWS)?,
        })
    }

    /// A Chart.
    pub(crate) fn chart(&self) -> Result<ComponentKind, A2uiError> {
        let want = r#""bar" (amounts across categories) or "line" (a trend over time)"#;
        let kind = match self.required("kind", want)? {
            Value::String(kind) if kind == "bar" => ChartKind::Bar,
            Value::String(kind) if kind == "line" => ChartKind::Line,
            other => return Err(self.wrong("kind", want, other)),
        };
        let labels = self.bound("labels", &LABELS)?;
        let items = self.objects("series", SERIES)?;
        if items.len() > MAX_SERIES {
            return Err(invalid(format!(
                "component {:?} ({}): \"series\" has {} series; at most {MAX_SERIES} are \
                 allowed, so fold the smallest into one \"Other\" series or split the chart",
                self.id,
                self.type_name,
                items.len()
            )));
        }
        let mut series = Vec::with_capacity(items.len());
        for (prop, item) in items {
            let name = self.member(
                &prop,
                item,
                "name",
                r#"what the legend calls it, such as "Passed""#,
            )?;
            let values_prop = format!("{prop}.values");
            let values = match item.get("values") {
                Some(values) => self.binding(&values_prop, values, &NUMBERS)?,
                None => {
                    return Err(invalid(format!(
                        "component {:?} ({}): {prop:?} needs \"values\": {}",
                        self.id, self.type_name, NUMBERS.want
                    )));
                }
            };
            series.push(ChartSeries { name, values });
        }
        Ok(ComponentKind::Chart {
            kind,
            labels,
            series,
        })
    }

    /// A Progress.
    pub(crate) fn progress(&self) -> Result<ComponentKind, A2uiError> {
        let label = match self.fields.get("label") {
            None => None,
            Some(label) => Some(self.binding("label", label, &TEXT)?),
        };
        Ok(ComponentKind::Progress {
            value: self.bound("value", &FRACTION)?,
            label,
        })
    }

    /// A Badge.
    pub(crate) fn badge(&self) -> Result<ComponentKind, A2uiError> {
        let tone = match self.fields.get("tone") {
            None => BadgeTone::Neutral,
            Some(tone) => match tone.as_str() {
                Some("neutral") => BadgeTone::Neutral,
                Some("accent") => BadgeTone::Accent,
                Some("success") => BadgeTone::Success,
                Some("warning") => BadgeTone::Warning,
                Some("danger") => BadgeTone::Danger,
                _ => {
                    return Err(self.wrong(
                        "tone",
                        r#"one of "neutral", "accent", "success", "warning" or "danger""#,
                        tone,
                    ));
                }
            },
        };
        Ok(ComponentKind::Badge {
            text: self.bound("text", &TEXT)?,
            tone,
        })
    }

    /// A Tabs.
    pub(crate) fn tabs(&self) -> Result<ComponentKind, A2uiError> {
        let mut tabs = Vec::new();
        for (prop, tab) in self.objects("tabs", TABS)? {
            tabs.push(Tab {
                label: self.member(
                    &prop,
                    tab,
                    "label",
                    r#"what the tab says, such as "Overview""#,
                )?,
                child: self.member(&prop, tab, "child", ID)?,
            });
        }
        Ok(ComponentKind::Tabs { tabs })
    }

    /// The required property `prop`: a non-empty array of objects, each
    /// with what messages call it (`prop[index]`).
    fn objects(&self, prop: &str, want: &str) -> Result<Objects<'a>, A2uiError> {
        let value = self.required(prop, want)?;
        let Value::Array(items) = value else {
            return Err(self.wrong(prop, want, value));
        };
        if items.is_empty() {
            return Err(invalid(format!(
                "component {:?} ({}): {prop:?} is empty; it needs at least one: {want}",
                self.id, self.type_name
            )));
        }
        let mut objects = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            let at = format!("{prop}[{index}]");
            let Value::Object(object) = item else {
                return Err(self.wrong(&at, want, item));
            };
            objects.push((at, object));
        }
        Ok(objects)
    }

    /// The string `field` of the object `item`, found at `prop`.
    fn member(
        &self,
        prop: &str,
        item: &Map<String, Value>,
        field: &str,
        want: &str,
    ) -> Result<String, A2uiError> {
        match item.get(field) {
            Some(Value::String(value)) => Ok(value.clone()),
            other => Err(invalid(format!(
                "component {:?} ({}): {prop:?} needs {field:?}: {want}; got {}",
                self.id,
                self.type_name,
                got(other)
            ))),
        }
    }

    /// A Diagram's optional `details`.
    fn details(&self) -> Result<BTreeMap<String, NodeDetail>, A2uiError> {
        let Some(details) = self.fields.get("details") else {
            return Ok(BTreeMap::new());
        };
        let Value::Object(nodes) = details else {
            return Err(self.wrong("details", DETAILS, details));
        };
        let mut parsed = BTreeMap::new();
        for (node, detail) in nodes {
            parsed.insert(node.clone(), self.detail(node, detail)?);
        }
        Ok(parsed)
    }

    /// The details of the Mermaid node `node`.
    pub(crate) fn detail(&self, node: &str, detail: &Value) -> Result<NodeDetail, A2uiError> {
        let prop = format!("details.{node}");
        let Value::Object(fields) = detail else {
            return Err(self.wrong(&prop, DETAIL, detail));
        };
        let text = |field: &str| match fields.get(field) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.clone())),
            Some(other) => Err(self.wrong(&format!("{prop}.{field}"), "a string", other)),
        };
        let detail = NodeDetail {
            text: text("text")?,
            file: text("file")?,
            panel: text("panel")?,
        };
        if let Some(file) = &detail.file {
            files::check(file).map_err(|why| {
                invalid(format!(
                    "component {:?} ({}): \"{prop}.file\" names {file:?}, but {why}; {}",
                    self.id,
                    self.type_name,
                    files::RULE
                ))
            })?;
        }
        Ok(detail)
    }
}
