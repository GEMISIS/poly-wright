//! The look's critique, in fields: the vision model answers by calling
//! [`SUBMIT_CRITIQUE`], whose arguments a schema holds to an `ok` verdict
//! and findings that each say how severe they are, which of the panel's
//! components they are about, what they ask for and what to change
//! ([`tool`]). PolyWright reads the call strictly ([`read`]): an unknown
//! field, a component the panel doesn't have, an action without its pack,
//! or an `ok` its findings contradict is refused back to the vision model with why,
//! and asked again. Blocking is the finding's severity, never words in it.
//!
//! A blocking finding that asks for what the catalog can't do is kept as
//! polish, with why, by its fields ([`undoable`]): what a runtime state
//! shows ([`RUNTIME`]), a file bound to a component that takes none, or a
//! pack the component carries already. A chart moved or resized is kept
//! from blocking by the measure ([`super::measured::hold`]), which alone
//! knows it is whole.

use panel_spec::PanelSpec;
use panel_spec::catalog::Catalog;
use panel_spec::shape::{Shape, matches};
use polywright_backend::ToolSpec;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::look_desk::{Action, Judged, LookFinding, LookRequest, LookVerdict};

/// The tool the vision model answers a look with.
pub(crate) const SUBMIT_CRITIQUE: &str = "submit_critique";

/// What a finding about the whole panel names as its component.
pub(crate) const WHOLE_PANEL: &str = "panel";

/// How many times the vision model is asked for a critique it can't get right before
/// the look is left unjudged.
pub(crate) const CRITIQUE_TRIES: usize = 3;

/// What the vision model is told when it answers without the tool.
pub(crate) const CALL_THE_TOOL: &str = "Answer by calling submit_critique once, with every \
    finding in its fields, and nothing else.";

/// How a refused critique's result starts, before why.
pub(crate) const REFUSED: &str = "That critique can't be read:";

/// How severe a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Severity {
    /// It keeps the panel from being used or trusted: the panel goes back
    /// to its writer for it.
    Blocking,
    /// It would only polish the panel: kept with it for a later pass.
    Polish,
}

/// One finding, as the vision model submits it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Finding {
    /// How severe it is.
    pub(crate) severity: Severity,
    /// The component it is about ([`components`]).
    pub(crate) component: String,
    /// What it asks for.
    pub(crate) action: Action,
    /// The pack to add, for [`Action::AddPack`] alone.
    #[serde(default)]
    pub(crate) pack: Option<String>,
    /// What is wrong.
    pub(crate) problem: String,
    /// What to change, and to what.
    pub(crate) fix: String,
}

impl Finding {
    /// It as its writer reads it.
    fn found(self) -> LookFinding {
        LookFinding {
            component: self.component,
            action: self.action,
            pack: self.pack,
            problem: self.problem,
            fix: self.fix,
            not_doable: None,
        }
    }
}

/// The vision model's critique.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Critique {
    /// Whether the panel can be used as it is: no finding is blocking.
    pub(crate) ok: bool,
    /// What it found.
    pub(crate) findings: Vec<Finding>,
    /// In a sentence.
    pub(crate) summary: String,
}

/// The components of `spec` a finding may name: each slot, header first,
/// once (`header` for the header's entries), then [`WHOLE_PANEL`].
pub(crate) fn components(spec: &PanelSpec) -> Vec<String> {
    let mut named: Vec<String> = Vec::new();
    for instance in spec.header.iter().chain(&spec.components) {
        let slot = instance.slot.as_deref().unwrap_or("header").to_owned();
        if !named.contains(&slot) {
            named.push(slot);
        }
    }
    named.push(WHOLE_PANEL.to_owned());
    named
}

/// [`SUBMIT_CRITIQUE`] for a look at `spec`: its arguments' schema, closed,
/// with `spec`'s components and `catalog`'s packs as enums.
pub(crate) fn tool(spec: &PanelSpec, catalog: &Catalog) -> ToolSpec {
    let packs: Vec<&String> = catalog.packs.keys().collect();
    let text = |description: &str| json!({"type": "string", "description": description});
    ToolSpec {
        name: SUBMIT_CRITIQUE.to_owned(),
        description: "Hand back your critique of the panel: every finding a user would notice, \
            and whether the panel can be used as it is."
            .to_owned(),
        parameters: json!({
            "type": "object",
            "properties": {
                "ok": {"type": "boolean", "description": "true when no finding is blocking."},
                "findings": {
                    "type": "array",
                    "description": "Every finding; empty when there is nothing.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "severity": {"type": "string", "enum": ["blocking", "polish"]},
                            "component": {
                                "type": "string",
                                "enum": components(spec),
                                "description": "The component it is about, by its slot; panel for the whole panel."
                            },
                            "action": {"type": "string", "enum": Action::NAMES},
                            "pack": {
                                "type": "string",
                                "enum": packs,
                                "description": "The pack to add: only with add_pack."
                            },
                            "problem": text("What is wrong, in a sentence."),
                            "fix": text("Which prop, binding or pack to change, and to what.")
                        },
                        "required": ["severity", "component", "action", "problem", "fix"],
                        "additionalProperties": false
                    }
                },
                "summary": text("One sentence.")
            },
            "required": ["ok", "findings", "summary"],
            "additionalProperties": false
        }),
    }
}

/// The critique in `arguments`, a call of [`SUBMIT_CRITIQUE`] for a look at
/// `spec`, or why it can't be read.
pub(crate) fn read(
    arguments: &Value,
    spec: &PanelSpec,
    catalog: &Catalog,
) -> Result<Critique, String> {
    let critique: Critique =
        serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?;
    let named = components(spec);
    let mut wrong = Vec::new();
    for (at, finding) in critique.findings.iter().enumerate() {
        if !named.contains(&finding.component) {
            wrong.push(format!(
                "findings[{at}].component \"{}\" is none of the panel's: one of {}",
                finding.component,
                named.join(", ")
            ));
        }
        match (finding.action, &finding.pack) {
            (Action::AddPack, None) => {
                wrong.push(format!(
                    "findings[{at}] adds a pack but names none in `pack`"
                ));
            }
            (Action::AddPack, Some(pack)) if catalog.pack(pack).is_none() => {
                wrong.push(format!("findings[{at}].pack \"{pack}\" is no pack"));
            }
            (Action::AddPack, Some(_)) | (_, None) => {}
            (_, Some(_)) => {
                wrong.push(format!("findings[{at}] names a `pack` but doesn't add one"));
            }
        }
        if finding.problem.trim().is_empty() || finding.fix.trim().is_empty() {
            wrong.push(format!("findings[{at}] says no problem or no fix"));
        }
    }
    let blocking = critique
        .findings
        .iter()
        .any(|finding| finding.severity == Severity::Blocking);
    if critique.ok == blocking {
        wrong.push(match blocking {
            true => "`ok` is true, but a finding is blocking".to_owned(),
            false => "`ok` is false, but no finding is blocking".to_owned(),
        });
    }
    match wrong.is_empty() {
        true => Ok(critique),
        false => Err(wrong.join("; ")),
    }
}

/// The components that show a runtime state no spec changes, but for
/// which item they show.
pub(crate) const RUNTIME: [&str; 1] = ["view.agent_status"];

/// The files a component may take, by what they are kept as.
const SAMPLE_FILES: [&str; 5] = [
    "application/json",
    "image/png",
    "text/plain",
    "audio/mpeg",
    "video/mp4",
];

/// Why `finding`, blocking on `spec`, asks for what the catalog can't do,
/// by its fields: the component it names shows a runtime state, and it
/// asks for anything but another item; it binds a file to a component that
/// takes none; or it adds a pack the component carries already. `None`
/// when it can be done, as far as PolyWright can tell.
pub(crate) fn undoable(
    finding: &LookFinding,
    spec: &PanelSpec,
    catalog: &Catalog,
) -> Option<String> {
    let instances = spec
        .header
        .iter()
        .chain(&spec.components)
        .filter(|instance| instance.slot.as_deref().unwrap_or("header") == finding.component);
    for instance in instances {
        let Some(id) = instance.component.as_deref() else {
            continue;
        };
        if RUNTIME.contains(&id) && finding.action != Action::BindItem {
            return Some(format!(
                "`{id}` shows the agent's state as PolyWright knows it at run time; no change \
                 to the spec makes it live"
            ));
        }
        let Some(known) = catalog.component(id) else {
            continue;
        };
        let files = SAMPLE_FILES.iter().any(|mime| {
            let one = Shape::asset(mime);
            matches(&known.accepts, &one).is_ok()
                || matches(&known.accepts, &Shape::collection(one)).is_ok()
        });
        if finding.action == Action::BindFile && !files {
            return Some(format!(
                "`{id}` takes {}, never a file; a JSON part is read through its props",
                known.accepts
            ));
        }
        let carried = finding
            .pack
            .as_ref()
            .filter(|pack| instance.controllers.iter().any(|on| on.id == **pack));
        if let Some(pack) = carried {
            return Some(format!(
                "`{id}` carries {pack} already; what it shows is the renderer's"
            ));
        }
    }
    None
}

impl Critique {
    /// It as the verdict on the panel `spec`, the file `request` asked
    /// about: a repair for what is blocking that the catalog can do
    /// ([`undoable`]), the polish kept beside it either way.
    pub(crate) fn verdict(self, request: &LookRequest, spec: &PanelSpec) -> LookVerdict {
        let catalog = Catalog::builtin();
        let (mut problems, mut polish) = (Vec::new(), Vec::new());
        for finding in self.findings {
            let blocking = finding.severity == Severity::Blocking;
            let mut found = finding.found();
            match (blocking, undoable(&found, spec, &catalog)) {
                (true, None) => problems.push(found),
                (true, Some(why)) => {
                    found.not_doable = Some(why);
                    polish.push(found);
                }
                (false, _) => polish.push(found),
            }
        }
        LookVerdict {
            hash: request.hash.clone(),
            judged: match problems.is_empty() {
                true => Judged::Good,
                false => Judged::Repair,
            },
            problems,
            polish,
            summary: self.summary,
            round: request.round,
            repairing: request.repairing.clone(),
            brief: request.brief.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
