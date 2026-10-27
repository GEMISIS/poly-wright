//! Diagnostics: what is wrong with a panel document, worded so an agent can
//! fix it from the message alone.
//!
//! Each [`Diagnostic`] has a stable [`Code`], a JSON Pointer into the
//! submitted document (`""` is the whole document), a message and an
//! optional hint. A [`Report`] collects errors (capped at [`MAX_ERRORS`])
//! and warnings, and displays one line per diagnostic:
//!
//! ```text
//! error[unknown-kind] /ui/children/2/kind: there is no element "buton". hint: did you mean "button"?
//! ```
//!
//! [`Report::grouped`] displays it with each root cause once, for an agent
//! fixing many places that one mistake broke.

use std::fmt;

use serde::{Deserialize, Serialize};

mod grouped;

pub use grouped::{Grouped, MAX_POINTERS, valid_id};

/// The most errors a report keeps; later ones are counted, not kept.
pub const MAX_ERRORS: usize = 40;

/// What kind of problem a diagnostic is. The kebab-case name is stable and
/// is what agents and tests match on; add codes, never rename one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    /// The text is not JSON.
    Json,
    /// The document has no `"pipeui": 1` marker, or another version.
    Version,
    /// A key this place doesn't take.
    UnknownKey,
    /// A required key is absent.
    MissingKey,
    /// A value of the wrong JSON type.
    WrongType,
    /// A value of the right type that isn't allowed (out of range, empty).
    BadValue,
    /// An id that isn't a valid panel, node or port id.
    BadId,
    /// Two nodes share an id.
    DuplicateId,
    /// An element `kind` the catalog doesn't have.
    UnknownKind,
    /// A prop the element doesn't take.
    UnknownProp,
    /// A prop value the element doesn't take.
    BadProp,
    /// A container with the wrong number of children, or a leaf with some.
    BadChildren,
    /// A pipe names a node that doesn't exist.
    UnknownNode,
    /// A pipe names a port the node doesn't have.
    UnknownPort,
    /// A `node.port` reference that doesn't parse.
    BadPortRef,
    /// A media type or pattern that doesn't parse.
    BadMime,
    /// A producer's type can never satisfy what the consumer accepts.
    MimeMismatch,
    /// A stream feeds a value port without `collect` or a lines transform,
    /// or another mode mismatch.
    ModeMismatch,
    /// A `schema=` names no schema in `schemas`.
    UnknownSchema,
    /// A schema in `schemas` isn't a valid JSON Schema.
    BadSchema,
    /// Both sides declare schemas and the producer's isn't a subset.
    SchemaMismatch,
    /// A path that breaks the project path rules.
    BadPath,
    /// A glob that doesn't parse or can match nothing.
    BadGlob,
    /// A cycle that doesn't pass through a state or file boundary.
    Cycle,
    /// A `via` transform that doesn't have exactly one input and output.
    BadVia,
    /// `argv` is empty, or `argv[0]` has a placeholder.
    BadArgv,
    /// A placeholder names no param, or doesn't parse.
    BadPlaceholder,
    /// A command param has neither `pattern` nor `enum`.
    UnguardedParam,
    /// A `pattern` that isn't a valid regular expression.
    BadPattern,
    /// A transform or web asset the panel folder doesn't have.
    MissingAsset,
    /// An asset over its size cap, or of a type not allowed.
    BadAsset,
    /// A transform's JS has a syntax error.
    TransformSyntax,
    /// A precompiled component doesn't implement the WIT world.
    TransformInterface,
    /// A transform's inline test failed.
    TransformTest,
    /// A limit over its hard cap.
    Limit,
    /// A web-surface element inside `scroll`, or with neither `height` nor
    /// `fill`.
    WebLayout,
    /// A webview with no `note` saying why no catalog element fits.
    WebNote,
    /// A node whose outputs go nowhere, or an element nothing feeds.
    Unused,
    /// A `secret` field that would be written to a project file.
    Secret,
    /// A runtime failure on a node (shown on its element).
    Runtime,
    /// Code in a webview's page its content security policy never runs:
    /// an inline event handler (`onclick=`) or a `javascript:` URL.
    WebBlocked,
    /// A live view descriptor (`vnd.pipeui.surface+json`) that comes from
    /// anything but a command's `surface` port or a transform passing one
    /// on.
    SurfaceOrigin,
    /// More than one `live_view` sends input to the same command.
    SurfaceInput,
    /// A command's declared `ports` without `surface`, or one that reuses a
    /// command port's name.
    CommandPorts,
    /// Something that sends on its own (a source, a refresh, a timer, a
    /// command's output) reaches a port only the user may send to, so the
    /// panel would start work or change things by itself
    /// ([`crate::catalog::PortSpec::user_only`]); or, at run time, the
    /// engine stopped such a signal.
    NotByUser,
}

impl Code {
    /// The stable kebab-case name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Version => "version",
            Self::UnknownKey => "unknown-key",
            Self::MissingKey => "missing-key",
            Self::WrongType => "wrong-type",
            Self::BadValue => "bad-value",
            Self::BadId => "bad-id",
            Self::DuplicateId => "duplicate-id",
            Self::UnknownKind => "unknown-kind",
            Self::UnknownProp => "unknown-prop",
            Self::BadProp => "bad-prop",
            Self::BadChildren => "bad-children",
            Self::UnknownNode => "unknown-node",
            Self::UnknownPort => "unknown-port",
            Self::BadPortRef => "bad-port-ref",
            Self::BadMime => "bad-mime",
            Self::MimeMismatch => "mime-mismatch",
            Self::ModeMismatch => "mode-mismatch",
            Self::UnknownSchema => "unknown-schema",
            Self::BadSchema => "bad-schema",
            Self::SchemaMismatch => "schema-mismatch",
            Self::BadPath => "bad-path",
            Self::BadGlob => "bad-glob",
            Self::Cycle => "cycle",
            Self::BadVia => "bad-via",
            Self::BadArgv => "bad-argv",
            Self::BadPlaceholder => "bad-placeholder",
            Self::UnguardedParam => "unguarded-param",
            Self::BadPattern => "bad-pattern",
            Self::MissingAsset => "missing-asset",
            Self::BadAsset => "bad-asset",
            Self::TransformSyntax => "transform-syntax",
            Self::TransformInterface => "transform-interface",
            Self::TransformTest => "transform-test",
            Self::Limit => "limit",
            Self::WebLayout => "web-layout",
            Self::WebNote => "web-note",
            Self::Unused => "unused",
            Self::Secret => "secret",
            Self::Runtime => "runtime",
            Self::WebBlocked => "web-blocked",
            Self::SurfaceOrigin => "surface-origin",
            Self::SurfaceInput => "surface-input",
            Self::CommandPorts => "command-ports",
            Self::NotByUser => "not-by-user",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One problem, at one place in the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// What kind of problem.
    pub code: Code,
    /// A JSON Pointer into the submitted document; `""` is all of it.
    pub pointer: String,
    /// What is wrong, as one sentence.
    pub message: String,
    /// How to fix it, when there is something more to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl Diagnostic {
    /// A diagnostic with no hint.
    pub fn new(code: Code, pointer: &str, message: impl Into<String>) -> Self {
        Self {
            code,
            pointer: pointer.to_owned(),
            message: message.into(),
            hint: None,
        }
    }

    /// This diagnostic with `hint`.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = if self.pointer.is_empty() {
            "(document)"
        } else {
            &self.pointer
        };
        let hint = self
            .hint
            .as_ref()
            .map(|hint| format!(" hint: {hint}"))
            .unwrap_or_default();
        write!(f, "[{}] {at}: {}{hint}", self.code, self.message)
    }
}

/// Every problem found in one document.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Report {
    /// Problems that stop the panel from running, at most [`MAX_ERRORS`].
    pub errors: Vec<Diagnostic>,
    /// Problems worth fixing that don't stop it.
    pub warnings: Vec<Diagnostic>,
    /// How many errors past [`MAX_ERRORS`] were dropped.
    #[serde(default)]
    pub omitted: usize,
}

impl Report {
    /// An empty report.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record an error, or count it once the cap is reached.
    pub fn error(&mut self, diagnostic: Diagnostic) {
        if self.errors.len() < MAX_ERRORS {
            self.errors.push(diagnostic);
        } else {
            self.omitted += 1;
        }
    }

    /// Record a warning.
    pub fn warning(&mut self, diagnostic: Diagnostic) {
        self.warnings.push(diagnostic);
    }

    /// Whether there are no errors (warnings allowed).
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty() && self.omitted == 0
    }

    /// Whether the error cap has been reached, so a checker may stop.
    pub fn is_full(&self) -> bool {
        self.errors.len() >= MAX_ERRORS
    }

    /// Add everything in `other`.
    pub fn merge(&mut self, other: Report) {
        for diagnostic in other.errors {
            self.error(diagnostic);
        }
        self.omitted += other.omitted;
        self.warnings.extend(other.warnings);
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut lines: Vec<String> = self.errors.iter().map(|e| format!("error{e}")).collect();
        if self.omitted > 0 {
            lines.push(format!("... and {} more errors", self.omitted));
        }
        lines.extend(self.warnings.iter().map(|w| format!("warning{w}")));
        f.write_str(&lines.join("\n"))
    }
}

/// The candidate closest to `word` by edit distance, when it is close
/// enough to be a likely typo (at most a third of `word`'s length, and at
/// least 1).
pub fn closest<'a>(word: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let limit = (word.chars().count() / 3).max(1);
    candidates
        .iter()
        .map(|candidate| (distance(word, candidate), *candidate))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, candidate)| candidate)
}

/// `did you mean "x"?` for the [`closest`] candidate, if any.
pub fn did_you_mean(word: &str, candidates: &[&str]) -> Option<String> {
    closest(word, candidates).map(|c| format!("did you mean {c:?}?"))
}

/// The edit distance between `a` and `b`, by chars, counting a swap of
/// two neighbours as one edit (optimal string alignment), so `titel` is one
/// edit from `title`.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut rows: Vec<Vec<usize>> = (0..=a.len())
        .map(|i| (0..=b.len()).map(|j| if i == 0 { j } else { i }).collect())
        .collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag(code: Code) -> Diagnostic {
        Diagnostic::new(code, "/ui/kind", "there is no element \"buton\"")
    }

    #[test]
    fn diagnostics_display_on_one_line() {
        let plain = diag(Code::UnknownKind);
        assert_eq!(
            plain.to_string(),
            "[unknown-kind] /ui/kind: there is no element \"buton\""
        );
        let hinted = plain.with_hint("did you mean \"button\"?");
        assert_eq!(
            hinted.to_string(),
            "[unknown-kind] /ui/kind: there is no element \"buton\" hint: did you mean \"button\"?"
        );
        let whole = Diagnostic::new(Code::Version, "", "no \"pipeui\": 1 marker");
        assert_eq!(
            whole.to_string(),
            "[version] (document): no \"pipeui\": 1 marker"
        );
    }

    #[test]
    fn reports_cap_errors_and_list_warnings() {
        let mut report = Report::new();
        assert!(report.is_ok() && !report.is_full());
        assert_eq!(report.to_string(), "");
        for _ in 0..MAX_ERRORS + 2 {
            report.error(diag(Code::BadId));
        }
        report.warning(diag(Code::Unused));
        assert!(report.is_full() && !report.is_ok());
        assert_eq!(report.errors.len(), MAX_ERRORS);
        assert_eq!(report.omitted, 2);
        let text = report.to_string();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), MAX_ERRORS + 2);
        assert!(lines[0].starts_with("error[bad-id] /ui/kind"));
        assert_eq!(lines[MAX_ERRORS], "... and 2 more errors");
        assert!(lines[MAX_ERRORS + 1].starts_with("warning[unused]"));

        let mut merged = Report::new();
        merged.merge(report);
        assert_eq!(
            (merged.errors.len(), merged.omitted, merged.warnings.len()),
            (40, 2, 1)
        );
        let mut warned = Report::new();
        warned.warning(diag(Code::Secret));
        assert!(warned.is_ok());
    }

    #[test]
    fn codes_have_stable_names() {
        let all = [
            Code::Json,
            Code::Version,
            Code::UnknownKey,
            Code::MissingKey,
            Code::WrongType,
            Code::BadValue,
            Code::BadId,
            Code::DuplicateId,
            Code::UnknownKind,
            Code::UnknownProp,
            Code::BadProp,
            Code::BadChildren,
            Code::UnknownNode,
            Code::UnknownPort,
            Code::BadPortRef,
            Code::BadMime,
            Code::MimeMismatch,
            Code::ModeMismatch,
            Code::UnknownSchema,
            Code::BadSchema,
            Code::SchemaMismatch,
            Code::BadPath,
            Code::BadGlob,
            Code::Cycle,
            Code::BadVia,
            Code::BadArgv,
            Code::BadPlaceholder,
            Code::UnguardedParam,
            Code::BadPattern,
            Code::MissingAsset,
            Code::BadAsset,
            Code::TransformSyntax,
            Code::TransformInterface,
            Code::TransformTest,
            Code::Limit,
            Code::WebLayout,
            Code::WebNote,
            Code::Unused,
            Code::Secret,
            Code::Runtime,
            Code::WebBlocked,
            Code::SurfaceOrigin,
            Code::SurfaceInput,
            Code::CommandPorts,
        ];
        for code in all {
            let json = serde_json::to_value(code).unwrap();
            assert_eq!(json, code.as_str(), "serde and as_str agree");
            assert_eq!(code.to_string(), code.as_str());
        }
    }

    #[test]
    fn suggestions_catch_typos_only() {
        let kinds = ["button", "badge", "table", "text"];
        assert_eq!(closest("buton", &kinds), Some("button"));
        assert_eq!(closest("txt", &kinds), Some("text"));
        assert_eq!(closest("chart", &kinds), None);
        assert_eq!(closest("x", &[]), None);
        assert_eq!(
            did_you_mean("tablee", &kinds),
            Some("did you mean \"table\"?".to_owned())
        );
        assert_eq!(did_you_mean("zzzzzz", &kinds), None);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(distance("titel", "title"), 1);
        assert_eq!(distance("abc", ""), 3);
        assert_eq!(closest("fiel", &["file", "files"]), Some("file"));
    }
}
