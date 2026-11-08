//! The task sets: `tasks/<role>/*.toml`, one task each.
//!
//! A task names its `kind` (which objective check scores it), its prompt,
//! what is attached (project files with line numbers, images, a fixture
//! crate), the answer key a judge matches against, and the rubric a judge
//! scores 0-10 per criterion.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// How a task is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Fix a fixture crate's failing test; objective: `cargo test` passes.
    CargoFix,
    /// Write a panel spec; objective: it parses and validates.
    PanelDesign,
    /// Find the seeded defects in a plan; the judge matches them to the key.
    PlanReview,
    /// Answer a codebase question with `path:line`; the judge matches the
    /// key.
    CodeQuestion,
    /// Summarise into a `CodeReport`; objective: it fits the schema.
    CodeReport,
    /// List a screenshot's layout defects; the judge matches the key.
    VisionDefects,
    /// Hold a tool-calling conversation; objective: the right tools with the
    /// right arguments.
    ToolChat,
}

impl Kind {
    /// Whether the judge's key match is the task's objective score.
    pub fn keyed(self) -> bool {
        matches!(
            self,
            Kind::PlanReview | Kind::CodeQuestion | Kind::VisionDefects
        )
    }

    /// Roughly how many tokens an answer runs to, for the estimate.
    pub fn expected_output_tokens(self) -> u32 {
        match self {
            Kind::CargoFix | Kind::PanelDesign => 1500,
            Kind::PlanReview => 900,
            Kind::CodeQuestion | Kind::CodeReport => 600,
            Kind::VisionDefects => 500,
            Kind::ToolChat => 300,
        }
    }
}

/// One rubric criterion, scored 0-10 by the judge.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Criterion {
    /// Its name, as the judge's JSON keys it.
    pub name: String,
    /// What a 10 looks like.
    pub guide: String,
    /// Its weight in the rubric mean.
    #[serde(default = "one")]
    pub weight: f64,
}

/// A tool a `tool_chat` candidate may call.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToolDef {
    /// Its name.
    pub name: String,
    /// What it does.
    pub description: String,
    /// Its arguments' JSON Schema.
    pub parameters: Value,
}

impl ToolDef {
    /// It in OpenAI's `tools` format.
    pub fn to_openai(&self) -> Value {
        json!({"type": "function", "function": {
            "name": self.name,
            "description": self.description,
            "parameters": self.parameters,
        }})
    }
}

/// One expected tool call in a scripted conversation, and what the tool
/// answers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScriptStep {
    /// The tool that should be called.
    pub tool: String,
    /// Arguments it must be called with (others may be present too).
    #[serde(default)]
    pub args: Map<String, Value>,
    /// What the tool answers, as JSON text.
    pub result: String,
}

/// One task.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Task {
    /// Its id: the file's stem.
    #[serde(skip)]
    pub id: String,
    /// Its role: the folder it is in.
    #[serde(skip)]
    pub role: String,
    /// How it is checked.
    pub kind: Kind,
    /// The system prompt, if any.
    #[serde(default)]
    pub system: Option<String>,
    /// Earlier turns of the conversation (`{role, content}` each), before
    /// the prompt.
    #[serde(default)]
    pub history: Vec<Value>,
    /// The user's prompt.
    pub prompt: String,
    /// Project files attached with line numbers, relative to the repo root.
    #[serde(default)]
    pub files: Vec<String>,
    /// Images attached, relative to the repo root.
    #[serde(default)]
    pub images: Vec<String>,
    /// The fixture crate (`cargo_fix`), relative to the repo root.
    #[serde(default)]
    pub fixture: Option<String>,
    /// The answer key the judge matches against.
    #[serde(default)]
    pub key: Vec<String>,
    /// Extra material only the judge sees (a reference answer).
    #[serde(default)]
    pub judge_notes: Option<String>,
    /// The rubric.
    #[serde(default)]
    pub rubric: Vec<Criterion>,
    /// The objective score's share of the task score, when it has a rubric.
    #[serde(default = "default_objective_weight")]
    pub objective_weight: f64,
    /// Tools (`tool_chat`).
    #[serde(default)]
    pub tools: Vec<ToolDef>,
    /// The expected calls, in order (`tool_chat`).
    #[serde(default)]
    pub script: Vec<ScriptStep>,
    /// The completion's token cap.
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
}

/// 1.0.
fn one() -> f64 {
    1.0
}

/// The default objective share.
fn default_objective_weight() -> f64 {
    0.6
}

/// The default token cap: room for a reasoning model to think and answer.
fn default_max_tokens() -> u32 {
    8192
}

impl Task {
    /// Parse a task file's text, giving it `role` and `id`.
    pub fn parse(text: &str, role: &str, id: &str) -> Result<Self> {
        let mut task: Task = toml::from_str(text)?;
        task.role = role.to_owned();
        task.id = id.to_owned();
        task.check()?;
        Ok(task)
    }

    /// What a task of its kind must have.
    fn check(&self) -> Result<()> {
        if !(0.0..=1.0).contains(&self.objective_weight) {
            bail!("`objective_weight` must be within 0..=1");
        }
        match self.kind {
            Kind::CargoFix if self.fixture.is_none() => bail!("a cargo_fix task needs `fixture`"),
            Kind::ToolChat if self.tools.is_empty() || self.script.is_empty() => {
                bail!("a tool_chat task needs `tools` and `script`")
            }
            Kind::VisionDefects if self.images.is_empty() => {
                bail!("a vision_defects task needs `images`")
            }
            kind if kind.keyed() && self.key.is_empty() => {
                bail!("a {kind:?} task needs an answer `key`")
            }
            _ => Ok(()),
        }
    }

    /// Whether its answers need the judge: it has a rubric or an answer key.
    pub fn judged(&self) -> bool {
        self.kind.keyed() || !self.rubric.is_empty()
    }

    /// The rubric's total weight.
    pub fn rubric_weight(&self) -> f64 {
        self.rubric.iter().map(|c| c.weight).sum()
    }

    /// The tools in OpenAI's format.
    pub fn openai_tools(&self) -> Vec<Value> {
        self.tools.iter().map(ToolDef::to_openai).collect()
    }

    /// The opening messages: the system prompt, then the prompt with every
    /// attached file (numbered), `extra` text, and the images.
    pub fn messages(&self, root: &Path, extra: &str) -> Result<Vec<Value>> {
        let mut text = self.prompt.trim().to_owned();
        for file in &self.files {
            let body = std::fs::read_to_string(root.join(file))
                .with_context(|| format!("task {}: reading {file}", self.id))?;
            text.push_str(&format!("\n\n=== {file} ===\n{}", numbered(&body)));
        }
        if !extra.is_empty() {
            text.push_str("\n\n");
            text.push_str(extra);
        }
        let mut messages = Vec::new();
        if let Some(system) = &self.system {
            messages.push(json!({"role": "system", "content": system.trim()}));
        }
        messages.extend(self.history.iter().cloned());
        if self.images.is_empty() {
            messages.push(json!({"role": "user", "content": text}));
            return Ok(messages);
        }
        let mut parts = vec![json!({"type": "text", "text": text})];
        for image in &self.images {
            let bytes = std::fs::read(root.join(image))
                .with_context(|| format!("task {}: reading {image}", self.id))?;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            parts.push(json!({"type": "image_url",
                "image_url": {"url": format!("data:image/png;base64,{data}")}}));
        }
        messages.push(json!({"role": "user", "content": parts}));
        Ok(messages)
    }
}

/// `text` with a right-aligned line number before each line.
pub fn numbered(text: &str) -> String {
    text.lines()
        .enumerate()
        .map(|(i, line)| format!("{:>4}| {line}\n", i + 1))
        .collect()
}

/// Every task of `role`, from `tasks_dir/<role>/*.toml`, by id.
pub fn load_role(tasks_dir: &Path, role: &str) -> Result<Vec<Task>> {
    let dir = tasks_dir.join(role);
    let mut paths: Vec<PathBuf> = match std::fs::read_dir(&dir) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
            .collect(),
        Err(_) => return Ok(Vec::new()),
    };
    paths.sort();
    paths
        .iter()
        .map(|path| {
            let id = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = std::fs::read_to_string(path)?;
            Task::parse(&text, role, &format!("{role}/{id}"))
                .with_context(|| format!("in {}", path.display()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbering_starts_at_one() {
        assert_eq!(numbered("a\nb"), "   1| a\n   2| b\n");
    }

    #[test]
    fn kinds_need_what_they_check() {
        assert!(Task::parse("kind = \"cargo_fix\"\nprompt = \"x\"\n", "defined", "t").is_err());
        assert!(Task::parse("kind = \"plan_review\"\nprompt = \"x\"\n", "review", "t").is_err());
        assert!(Task::parse("kind = \"tool_chat\"\nprompt = \"x\"\n", "chat", "t").is_err());
        assert!(
            Task::parse(
                "kind = \"vision_defects\"\nprompt = \"x\"\nkey=[\"a\"]\n",
                "vision",
                "t"
            )
            .is_err()
        );
        assert!(
            Task::parse(
                "kind = \"code_report\"\nprompt = \"x\"\nobjective_weight = 2.0\n",
                "fast",
                "t"
            )
            .is_err()
        );
        let task = Task::parse(
            "kind = \"plan_review\"\nprompt = \"x\"\nkey = [\"a\"]\n[[rubric]]\nname = \"n\"\nguide = \"g\"\n",
            "review",
            "review/t",
        )
        .unwrap();
        assert_eq!(task.id, "review/t");
        assert_eq!(task.max_tokens, 8192);
        assert!((task.rubric_weight() - 1.0).abs() < 1e-9);
        assert!(Kind::PlanReview.keyed() && !Kind::CodeReport.keyed());
    }

    #[test]
    fn messages_attach_files_and_images() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.js"), "let x;\n").unwrap();
        std::fs::write(dir.path().join("p.png"), [1u8, 2, 3]).unwrap();
        let mut task = Task::parse(
            "kind = \"code_question\"\nsystem = \"be brief\"\nprompt = \"Q\"\nfiles = [\"a.js\"]\nkey = [\"a.js:1\"]\n",
            "open",
            "open/q",
        )
        .unwrap();
        let messages = task.messages(dir.path(), "EXTRA").unwrap();
        assert_eq!(messages[0]["role"], "system");
        let text = messages[1]["content"].as_str().unwrap();
        assert!(
            text.starts_with("Q\n\n=== a.js ===\n   1| let x;"),
            "{text}"
        );
        assert!(text.ends_with("EXTRA"));

        task.images = vec!["p.png".into()];
        let messages = task.messages(dir.path(), "").unwrap();
        let parts = messages[1]["content"].as_array().unwrap();
        assert_eq!(parts[1]["image_url"]["url"], "data:image/png;base64,AQID");

        task.files = vec!["missing.js".into()];
        assert!(task.messages(dir.path(), "").is_err());
    }

    #[test]
    fn tools_take_openais_shape() {
        let tool = ToolDef {
            name: "f".into(),
            description: "d".into(),
            parameters: json!({"type": "object"}),
        };
        assert_eq!(tool.to_openai()["function"]["name"], "f");
    }

    #[test]
    fn every_shipped_task_loads_and_its_files_exist() {
        let root = crate::repo_root();
        let tasks_dir = crate::tool_dir().join("tasks");
        for role in crate::ROLES {
            let tasks = load_role(&tasks_dir, role).unwrap();
            assert!(!tasks.is_empty(), "{role} has no tasks");
            for task in &tasks {
                task.messages(&root, "").unwrap();
                if let Some(fixture) = &task.fixture {
                    assert!(root.join(fixture).join("Cargo.toml").is_file(), "{fixture}");
                }
                for image in &task.images {
                    let size = std::fs::metadata(root.join(image)).unwrap().len();
                    assert!(size < 300 * 1024, "{image} is {size} bytes");
                }
            }
        }
        assert!(load_role(&tasks_dir, "nothing-here").unwrap().is_empty());
    }
}
