//! Agent-legible errors: [`PanelError`], one structured value per problem.
//!
//! Every failure a spec, a binding or a mutation can meet is one of the
//! [`ErrorCode`]s, located by a [`Where`], with what was expected, what was
//! found, and suggestions an agent can act on. It serializes as stable JSON
//! for agents (`{"code":"ShapeMismatch","where":{..},..}`) and displays as
//! one human line.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The error taxonomy. The names are the owner spec's, serialized as
/// written (`"ShapeMismatch"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ErrorCode {
    /// A binding's shape does not fit what a component, pack or transform
    /// accepts.
    ShapeMismatch,
    /// No component has this id.
    UnknownComponent,
    /// No controller pack has this id.
    UnknownPack,
    /// No transform has this id.
    UnknownTransform,
    /// The pack exists but does not apply to this component.
    PackNotApplicable,
    /// The pack's mutations are not permitted for the bound kind's edit
    /// policy, or a mutation is refused by it.
    MutationNotPermitted,
    /// What is being created looks like something that already exists.
    PossibleDuplicate,
    /// A binding names an item, kind, link or field that does not exist.
    BindingUnresolvable,
    /// The bound item's kind has no such asset slot, or its file is gone.
    AssetUnavailable,
    /// A working copy's base changed under it.
    StaleWorkingCopy,
    /// A value breaks a schema: props, pack params, fields or the spec's
    /// own rules.
    SchemaViolation,
    /// A write outside what the run (or authoring session) may touch.
    OutOfScope,
    /// A `$name` (or `into:`) names no declared selection, or the wrong
    /// sort of one; as a note, a declared item selection nothing on the
    /// panel lets a person pick.
    UnknownSelection,
    /// The layout and the components' slots disagree.
    LayoutSlotMismatch,
    /// The YAML or JSON does not parse into a spec.
    ParseError,
    /// An agent button's prompt template does not parse, or names
    /// something the panel hasn't (at check time, or when it is pressed).
    TemplateError,
}

impl ErrorCode {
    /// Every code, in declaration order.
    pub const ALL: [ErrorCode; 16] = [
        ErrorCode::ShapeMismatch,
        ErrorCode::UnknownComponent,
        ErrorCode::UnknownPack,
        ErrorCode::UnknownTransform,
        ErrorCode::PackNotApplicable,
        ErrorCode::MutationNotPermitted,
        ErrorCode::PossibleDuplicate,
        ErrorCode::BindingUnresolvable,
        ErrorCode::AssetUnavailable,
        ErrorCode::StaleWorkingCopy,
        ErrorCode::SchemaViolation,
        ErrorCode::OutOfScope,
        ErrorCode::UnknownSelection,
        ErrorCode::LayoutSlotMismatch,
        ErrorCode::ParseError,
        ErrorCode::TemplateError,
    ];

    /// The code's name, as serialized.
    pub fn name(self) -> &'static str {
        match self {
            ErrorCode::ShapeMismatch => "ShapeMismatch",
            ErrorCode::UnknownComponent => "UnknownComponent",
            ErrorCode::UnknownPack => "UnknownPack",
            ErrorCode::UnknownTransform => "UnknownTransform",
            ErrorCode::PackNotApplicable => "PackNotApplicable",
            ErrorCode::MutationNotPermitted => "MutationNotPermitted",
            ErrorCode::PossibleDuplicate => "PossibleDuplicate",
            ErrorCode::BindingUnresolvable => "BindingUnresolvable",
            ErrorCode::AssetUnavailable => "AssetUnavailable",
            ErrorCode::StaleWorkingCopy => "StaleWorkingCopy",
            ErrorCode::SchemaViolation => "SchemaViolation",
            ErrorCode::OutOfScope => "OutOfScope",
            ErrorCode::UnknownSelection => "UnknownSelection",
            ErrorCode::LayoutSlotMismatch => "LayoutSlotMismatch",
            ErrorCode::ParseError => "ParseError",
            ErrorCode::TemplateError => "TemplateError",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Where a problem is. Every part is optional; the more that is known, the
/// more an agent can aim its fix.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Where {
    /// The panel id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    /// The component instance: its slot, or `header[0]` / `components[2]`
    /// when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// The binding: a named binding, `bind`, or a selection
    /// (`selections.asset`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding: Option<String>,
    /// The controller pack (or transform) id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
    /// The 1-based line in the source, for parse errors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// The 1-based column in the source, for parse errors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
}

impl Where {
    /// Nowhere in particular.
    pub fn new() -> Self {
        Self::default()
    }

    /// In panel `id`.
    pub fn panel(mut self, id: impl Into<String>) -> Self {
        self.panel = Some(id.into());
        self
    }

    /// In component instance `name`.
    pub fn component(mut self, name: impl Into<String>) -> Self {
        self.component = Some(name.into());
        self
    }

    /// In binding `name`.
    pub fn binding(mut self, name: impl Into<String>) -> Self {
        self.binding = Some(name.into());
        self
    }

    /// In pack (or transform) `id`.
    pub fn pack(mut self, id: impl Into<String>) -> Self {
        self.pack = Some(id.into());
        self
    }

    /// At `line` and `column` of the source (1-based).
    pub fn at(mut self, line: usize, column: usize) -> Self {
        self.line = Some(line);
        self.column = Some(column);
        self
    }

    /// Whether nothing is known.
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

impl fmt::Display for Where {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        let named = [
            ("panel", &self.panel),
            ("component", &self.component),
            ("binding", &self.binding),
            ("pack", &self.pack),
        ];
        for (label, value) in named {
            if let Some(value) = value {
                parts.push(format!("{label} {value}"));
            }
        }
        match (self.line, self.column) {
            (Some(line), Some(column)) => parts.push(format!("line {line} column {column}")),
            (Some(line), None) => parts.push(format!("line {line}")),
            _ => {}
        }
        f.write_str(&parts.join(", "))
    }
}

/// How much a problem matters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The spec is wrong: it is not saved or shown as it is.
    #[default]
    Error,
    /// The spec works, but would work better changed as suggested.
    Note,
}

impl Severity {
    /// Whether this is an error (the default, left out of the JSON).
    pub fn is_error(&self) -> bool {
        *self == Severity::Error
    }
}

/// One problem, structured for an agent and readable by a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelError {
    /// What sort of problem.
    pub code: ErrorCode,
    /// An error, or only a note suggesting a change.
    #[serde(default, skip_serializing_if = "Severity::is_error")]
    pub severity: Severity,
    /// Where it is (boxed to keep `Result<_, PanelError>` small).
    #[serde(rename = "where", default, skip_serializing_if = "Where::is_empty")]
    pub at: Box<Where>,
    /// What was expected there, when there is one answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    /// What was found instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    /// Ids or edits that would fix it, nearest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
    /// One sentence saying what is wrong.
    pub message: String,
}

impl PanelError {
    /// A `code` problem saying `message`, located nowhere yet.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            at: Box::default(),
            expected: None,
            actual: None,
            suggestions: Vec::new(),
            message: message.into(),
        }
    }

    /// Only a note: the spec works, a change is suggested.
    pub fn note(mut self) -> Self {
        self.severity = Severity::Note;
        self
    }

    /// Whether it is an error rather than a note.
    pub fn is_error(&self) -> bool {
        self.severity.is_error()
    }

    /// Located at `at`.
    pub fn at(mut self, at: Where) -> Self {
        self.at = Box::new(at);
        self
    }

    /// Expecting `expected`.
    pub fn expected(mut self, expected: impl Into<String>) -> Self {
        self.expected = Some(expected.into());
        self
    }

    /// Having found `actual`.
    pub fn actual(mut self, actual: impl Into<String>) -> Self {
        self.actual = Some(actual.into());
        self
    }

    /// With these suggestions (appended).
    pub fn suggest<I, S>(mut self, suggestions: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.suggestions
            .extend(suggestions.into_iter().map(Into::into));
        self
    }

    /// The error as the JSON value agents read.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }
}

impl fmt::Display for PanelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut line = self.code.name().to_owned();
        if !self.is_error() {
            line.insert_str(0, "Note: ");
        }
        if !self.at.is_empty() {
            line.push_str(&format!(" at {}", self.at));
        }
        line.push_str(&format!(": {}", self.message));
        let mut tail = Vec::new();
        if let Some(expected) = &self.expected {
            tail.push(format!("expected {expected}"));
        }
        if let Some(actual) = &self.actual {
            tail.push(format!("got {actual}"));
        }
        if !self.suggestions.is_empty() {
            let quoted: Vec<String> = self.suggestions.iter().map(|s| format!("{s:?}")).collect();
            tail.push(format!("did you mean {}?", quoted.join(" or ")));
        }
        if !tail.is_empty() {
            line.push_str(&format!(" ({})", tail.join("; ")));
        }
        f.write_str(&line)
    }
}

impl std::error::Error for PanelError {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn errors_serialize_stably_and_display_on_one_line() {
        let error = PanelError::new(ErrorCode::UnknownComponent, "there is no view.tabel")
            .at(Where::new()
                .panel("p")
                .component("main")
                .binding("bind")
                .pack("ctl.x"))
            .expected("a component id")
            .actual("view.tabel")
            .suggest(["view.table"]);
        assert_eq!(
            error.to_json(),
            json!({
                "code": "UnknownComponent",
                "where": {"panel": "p", "component": "main", "binding": "bind", "pack": "ctl.x"},
                "expected": "a component id",
                "actual": "view.tabel",
                "suggestions": ["view.table"],
                "message": "there is no view.tabel"
            })
        );
        assert_eq!(
            error.to_string(),
            "UnknownComponent at panel p, component main, binding bind, pack ctl.x: there is no \
             view.tabel (expected a component id; got view.tabel; did you mean \"view.table\"?)"
        );
        let back: PanelError = serde_json::from_value(error.to_json()).unwrap();
        assert_eq!(back, error);
    }

    #[test]
    fn bare_errors_stay_bare() {
        let error = PanelError::new(ErrorCode::ParseError, "bad");
        assert_eq!(error.to_string(), "ParseError: bad");
        assert_eq!(
            error.to_json(),
            json!({"code": "ParseError", "message": "bad"})
        );
        let located = error.clone().at(Where::new().at(3, 4));
        assert_eq!(located.to_string(), "ParseError at line 3 column 4: bad");
        let line_only = Where {
            line: Some(2),
            ..Where::default()
        };
        assert_eq!(line_only.to_string(), "line 2");
        assert!(Where::new().is_empty());
    }

    #[test]
    fn a_note_says_so_in_json_and_text_and_round_trips() {
        let note = PanelError::new(ErrorCode::UnknownSelection, "nothing picks it")
            .note()
            .at(Where::new().panel("p"));
        assert!(!note.is_error());
        assert_eq!(
            note.to_json(),
            json!({"code": "UnknownSelection", "severity": "note", "where": {"panel": "p"}, "message": "nothing picks it"})
        );
        assert_eq!(
            note.to_string(),
            "Note: UnknownSelection at panel p: nothing picks it"
        );
        let back: PanelError = serde_json::from_value(note.to_json()).unwrap();
        assert_eq!(back, note);
        assert!(PanelError::new(ErrorCode::ParseError, "bad").is_error());
    }

    #[test]
    fn every_code_has_its_serialized_name() {
        for code in ErrorCode::ALL {
            assert_eq!(json!(code), json!(code.name()));
            assert_eq!(code.to_string(), code.name());
        }
    }
}
