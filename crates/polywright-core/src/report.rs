//! What a task's run reports, in fields: the answers PolyWright acts on,
//! held to a schema at the output boundary rather than read out of prose.
//!
//! Each answer is a type here and its JSON Schema beside it, which a graph's
//! output stage declares, so Leviath parses and validates every submission
//! and refuses a malformed one back to the model inside the stage:
//!
//! - [`CodeReport`]: the coder's summary, with what it verified step by
//!   step, what it changed beyond its focus, what blocked it and its
//!   caveats.
//! - [`CheckedReport`]: a project agent's report, with the verdict of its
//!   own check of its work and what that check found.
//!
//! A task keeps the one it got as its [`TaskReport`]. Both are read with
//! [`CodeReport::parse`] and [`CheckedReport::parse`], which refuse unknown
//! fields, so an answer that is not one is never half-read.

use panel_spec::path::ProjectPath;
use polywright_context::bound::reads::ReadSite;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub mod answer;

/// How a schema'd answer is handed in: whole, as the text of the submit
/// tool's `content`. Live run 15's coder passed the fields as the tool's
/// own arguments, with prose in `content`, and every submission was
/// refused as not JSON.
pub const WHOLE_IN_CONTENT: &str = "Submit one JSON object, written whole as the text of \
    submit_output's `content`, never as separate arguments; the example shows its shape.";

/// What a project agent's verdict judges, and what never fails it by
/// itself: said once, in its report's schema ([`CheckedReport::schema`])
/// and in what every dispatch tells its report stage and the part it makes.
/// Live, a map that held its contract was failed over a link the level did
/// not have, code that could not read the map yet, and a parser no stage
/// ran.
pub const VERDICT_SCOPE: &str = "The verdict judges the part the task asked for, against the \
    request and the part's stated contract; a part that breaks either fails. Four things never \
    fail it by themselves: a link the item does not have (make the part without it and say so \
    in the report); something outside the task's focus, such as code that does not read the \
    part's format yet or another item's state (say it in the report, never as a finding); a \
    check that could not be run (say it was not run); and details of the request that a \
    picture, sound or clip misses (a gesture, a prop, the light): when what was made is the \
    thing asked for and usable, pass and list each miss in `findings`, so the user gets it to \
    judge, since a take thrown away costs them the run and leaves the part empty. Only a take \
    that is unusable, or of something else, fails. PolyWright holds a part to its contract as \
    it lands, and fits a picture to its size there: its size, format or channels as its model \
    made it are never a finding.";

/// What a task's run reported, in fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskReport {
    /// The coder's summary.
    Code(Box<CodeReport>),
    /// A project agent's report on its own work.
    Checked(CheckedReport),
}

impl TaskReport {
    /// What it changed outside its focus, and why.
    pub fn beyond_focus(&self) -> &[Beyond] {
        match self {
            Self::Code(report) => &report.beyond_focus,
            Self::Checked(report) => &report.beyond_focus,
        }
    }
}

/// One change made outside the task's focus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Beyond {
    /// The file, relative to the project.
    pub path: String,
    /// Why the task needed it.
    pub why: String,
}

/// How one step of the coder's VERIFY went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It ran, and it passed: no error line but those it printed before
    /// the change.
    Passed,
    /// It ran, and it failed or printed an error.
    Failed,
    /// It could not run here.
    NotRun,
}

impl Outcome {
    /// The outcome's words, as a check line says it.
    pub fn said(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::NotRun => "not run",
        }
    }

    /// Every outcome, as the schema spells it.
    pub const NAMES: [&'static str; 3] = ["passed", "failed", "not_run"];
}

/// One step of the coder's VERIFY.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// How it went.
    pub outcome: Outcome,
    /// The command it ran; empty when it ran none.
    pub command: String,
    /// What it showed (its error and warning lines), or why it could not
    /// run.
    pub detail: String,
}

/// The coder's VERIFY, step by step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verified {
    /// The build.
    pub build: Check,
    /// The tests.
    pub tests: Check,
    /// A bounded headless run of the app.
    pub run: Check,
    /// The change exercised.
    pub exercise: Check,
}

impl Verified {
    /// The steps' names, in order: the keys of its record and its schema.
    pub const STEPS: [&'static str; 4] = ["build", "tests", "run", "exercise"];

    /// Each step by its name, in order.
    pub fn steps(&self) -> [(&'static str, &Check); 4] {
        let [build, tests, run, exercise] = Self::STEPS;
        [
            (build, &self.build),
            (tests, &self.tests),
            (run, &self.run),
            (exercise, &self.exercise),
        ]
    }
}

/// A decision only the user can make, which stopped the coder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blocked {
    /// The decision.
    pub decision: String,
    /// The options it sees.
    pub options: Vec<String>,
    /// Which it recommends, and why.
    pub recommendation: String,
}

/// A file the coder created, changed or deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileNote {
    /// The file, relative to the project.
    pub path: String,
    /// What it does now.
    pub what: String,
}

/// The coder's summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeReport {
    /// One sentence: what the change does now, or that it is incomplete or
    /// blocked, and why.
    pub outcome: String,
    /// The files it created, changed or deleted.
    pub files: Vec<FileNote>,
    /// Its VERIFY, step by step.
    pub verified: Verified,
    /// What it changed outside its focus.
    pub beyond_focus: Vec<Beyond>,
    /// The decisions that stopped it.
    pub blocked: Vec<Blocked>,
    /// What the user must act on or know about this change: a choice they
    /// may want otherwise, unverified behaviour, skipped tests, follow-ups.
    pub caveats: Vec<String>,
    /// Where its code reads each item value it binds: the project's binding
    /// manifest, as the coder fills it in ([`ReadSite`]). Each is checked
    /// against the code before it is kept; one that doesn't read is left
    /// out, with why.
    #[serde(default)]
    pub bindings: Vec<ReadSite>,
}

/// A check's schema: its outcome, command and detail.
fn check_schema(step: &str) -> Value {
    json!({
        "type": "object",
        "description": format!("The {step} step of your last VERIFY."),
        "properties": {
            "outcome": {"type": "string", "enum": Outcome::NAMES},
            "command": {"type": "string", "description": "The command it ran; empty when none."},
            "detail": {"type": "string", "description": "Its error and warning lines, the change's own first, then each one `baseline` lists marked (pre-existing); or why it could not run here."}
        },
        "required": ["outcome", "command", "detail"],
        "additionalProperties": false
    })
}

/// An example's change beyond the focus.
fn beyond() -> Beyond {
    Beyond {
        path: "<a file outside the focus; [] when you stayed within it>".to_string(),
        why: "<why the task needed it>".to_string(),
    }
}

/// The schema of a list of [`Beyond`].
fn beyond_schema() -> Value {
    json!({
        "type": "array",
        "description": "Each file changed outside `focus`, and why the task needed it; empty when you stayed within it.",
        "items": {
            "type": "object",
            "properties": {"path": {"type": "string"}, "why": {"type": "string"}},
            "required": ["path", "why"],
            "additionalProperties": false
        }
    })
}

/// A list of strings, described.
fn texts(description: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": description})
}

impl CodeReport {
    /// Its JSON Schema, which the coder's summary stage declares.
    pub fn schema() -> Value {
        let mut steps = serde_json::Map::new();
        for step in Verified::STEPS {
            steps.insert(step.to_string(), check_schema(step));
        }
        json!({
            "type": "object",
            "properties": {
                "outcome": {"type": "string", "description": "One sentence: what the change does now, or that it is incomplete or blocked, and why."},
                "files": {
                    "type": "array",
                    "description": "Each file you created, changed or deleted.",
                    "items": {
                        "type": "object",
                        "properties": {"path": {"type": "string"}, "what": {"type": "string", "description": "What it does now."}},
                        "required": ["path", "what"],
                        "additionalProperties": false
                    }
                },
                "verified": {
                    "type": "object",
                    "properties": steps,
                    "required": Verified::STEPS,
                    "additionalProperties": false
                },
                "beyond_focus": beyond_schema(),
                "blocked": {
                    "type": "array",
                    "description": "Each decision only the user can make that stopped you; empty when nothing did.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "decision": {"type": "string"},
                            "options": {"type": "array", "items": {"type": "string"}},
                            "recommendation": {"type": "string"}
                        },
                        "required": ["decision", "options", "recommendation"],
                        "additionalProperties": false
                    }
                },
                "caveats": texts("Only what the user must act on or know about this change (a choice they may want otherwise, unverified behaviour, skipped tests, follow-ups), one each; never the request or the discussion restated."),
                "bindings": {
                    "type": "array",
                    "description": "Each item value the code reads (a field `task` lists among the items' values): the item, the field, and the file and line of the code that reads it, by its key from the item's values file or as its marked constant. A value no code reads is listed nowhere here; say why in caveats.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "item": {"type": "string", "description": "The item, kind/id."},
                            "field": {"type": "string"},
                            "path": {"type": "string", "description": "The code file, from the project's root."},
                            "line": {"type": "integer", "minimum": 1, "description": "The line that reads it."}
                        },
                        "required": ["item", "field", "path", "line"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["outcome", "files", "verified", "beyond_focus", "blocked", "caveats", "bindings"],
            "additionalProperties": false
        })
    }

    /// The report in `answer`, or why it is not one.
    pub fn parse(answer: &str) -> Result<Self, String> {
        serde_json::from_str(answer.trim()).map_err(|error| error.to_string())
    }

    /// An answer of its shape, which the summary stage shows the model: a
    /// report itself, so it always holds to [`CodeReport::schema`].
    pub fn example() -> String {
        let check = |outcome, command: &str, detail: &str| Check {
            outcome,
            command: command.to_string(),
            detail: detail.to_string(),
        };
        let report = Self {
            outcome: "<one sentence: what the change does now>".to_string(),
            files: vec![FileNote {
                path: "<a file, relative to the project>".to_string(),
                what: "<what it does now>".to_string(),
            }],
            verified: Verified {
                build: check(Outcome::Passed, "<the build command>", ""),
                tests: check(Outcome::Passed, "<the test command>", ""),
                run: check(Outcome::Failed, "<the run command>", "<its error lines>"),
                exercise: check(Outcome::NotRun, "", "<why it could not run here>"),
            },
            beyond_focus: vec![beyond()],
            blocked: vec![Blocked {
                decision: "<a decision only the user can make; [] when none stopped you>"
                    .to_string(),
                options: vec!["<an option>".to_string(), "<another>".to_string()],
                recommendation: "<which you recommend, and why>".to_string(),
            }],
            caveats: vec!["<a detail you decided or could not verify>".to_string()],
            bindings: vec![ReadSite {
                item: "<kind>/<id>".to_string(),
                field: "<a field the code reads>".to_string(),
                path: ProjectPath::new("<the code file>").expect("a project path"),
                line: 1,
            }],
        };
        serde_json::to_string(&report).expect("a report is JSON")
    }

    /// It in words, for the Project Agent and the task's card: the outcome,
    /// what blocked it, the files, each check, and the caveats.
    pub fn said(&self) -> String {
        let mut lines = vec![self.outcome.trim().to_string()];
        for blocked in &self.blocked {
            lines.push(format!(
                "Blocked: {} Options: {}. Recommended: {}",
                blocked.decision.trim(),
                blocked.options.join("; "),
                blocked.recommendation.trim()
            ));
        }
        for file in &self.files {
            lines.push(format!("- {}: {}", file.path, file.what.trim()));
        }
        for (step, check) in self.verified.steps() {
            lines.push(check_line(step, check));
        }
        for caveat in &self.caveats {
            lines.push(format!("Caveat: {}", caveat.trim()));
        }
        lines.join("\n")
    }
}

/// One check, in a line: `tests: passed (cargo test)`, then its detail.
pub fn check_line(step: &str, check: &Check) -> String {
    let command = match check.command.trim() {
        "" => String::new(),
        command => format!(" ({command})"),
    };
    let detail = match check.detail.trim() {
        "" => String::new(),
        detail => format!(": {detail}"),
    };
    format!("{step}: {}{command}{detail}", check.outcome.said())
}

/// What a project agent's own check of its work came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// What the task asked for was made, and every check of it passed.
    Pass,
    /// A check failed, or something it asked for was not made.
    Fail,
}

impl Verdict {
    /// It in words, for a person: "Its own check passed".
    pub fn said(self) -> &'static str {
        match self {
            Self::Pass => "Its own check passed",
            Self::Fail => "Its own check failed",
        }
    }
}

/// One thing a project agent's check found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    /// The part of the work it is about: a file, an item's part, a frame.
    pub part: String,
    /// What is wrong.
    pub problem: String,
    /// What would fix it.
    pub fix: String,
}

/// A project agent's report on its own work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckedReport {
    /// What its check came to.
    pub verdict: Verdict,
    /// What its check found; each one a failure keeps.
    pub findings: Vec<Finding>,
    /// The report itself, in Markdown, in the sections its instructions
    /// ask for.
    pub report: String,
    /// What it changed outside its focus.
    pub beyond_focus: Vec<Beyond>,
}

impl CheckedReport {
    /// Its JSON Schema, which every project agent's report stage declares.
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "verdict": {
                    "type": "string",
                    "enum": ["pass", "fail"],
                    "description": format!("pass when what the task asked for was made and every check of it passed; fail when a check of it failed or something it asked for was not made. A fail fails the task. {VERDICT_SCOPE}")
                },
                "findings": {
                    "type": "array",
                    "description": "What the checks found wrong, one each; empty on a pass with nothing to fix.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "part": {"type": "string", "description": "What it is about: a file, an item's part, a frame."},
                            "problem": {"type": "string"},
                            "fix": {"type": "string", "description": "What would fix it."}
                        },
                        "required": ["part", "problem", "fix"],
                        "additionalProperties": false
                    }
                },
                "report": {"type": "string", "description": "The report, in Markdown, in the sections the instructions ask for."},
                "beyond_focus": beyond_schema()
            },
            "required": ["verdict", "findings", "report", "beyond_focus"],
            "additionalProperties": false
        })
    }

    /// The report in `answer`, or why it is not one.
    pub fn parse(answer: &str) -> Result<Self, String> {
        serde_json::from_str(answer.trim()).map_err(|error| error.to_string())
    }

    /// An answer of its shape, which every report stage shows the model: a
    /// report itself, so it always holds to [`CheckedReport::schema`].
    pub fn example() -> String {
        let report = Self {
            verdict: Verdict::Fail,
            findings: vec![Finding {
                part: "<a file, an item's part or a frame>".to_string(),
                problem: "<what is wrong>".to_string(),
                fix: "<what would fix it>".to_string(),
            }],
            report: "<the report, in Markdown, in the sections asked for>".to_string(),
            beyond_focus: vec![beyond()],
        };
        serde_json::to_string(&report).expect("a report is JSON")
    }

    /// What failed, when its verdict is a fail: each finding, or that its
    /// check failed when it lists none. `None` for a pass.
    pub fn failure(&self) -> Option<String> {
        if self.verdict == Verdict::Pass {
            return None;
        }
        let found: Vec<String> = self
            .findings
            .iter()
            .map(|finding| {
                format!(
                    "{}: {} (fix: {})",
                    finding.part.trim(),
                    finding.problem.trim().trim_end_matches('.'),
                    finding.fix.trim().trim_end_matches('.')
                )
            })
            .collect();
        Some(match found.is_empty() {
            true => "The agent's own check of its work failed.".to_string(),
            false => format!(
                "The agent's own check of its work failed: {}.",
                found.join("; ")
            ),
        })
    }
}

#[cfg(test)]
mod tests;
