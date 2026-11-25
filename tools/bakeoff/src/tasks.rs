//! The task sets: `tasks/<role>/*.toml`, one task each.
//!
//! A task names its `kind` (which objective check scores it), its prompt,
//! what is attached (project files with line numbers, images, a fixture
//! crate), the answer key a judge matches against, and the rubric a judge
//! scores 0-10 per criterion.
//!
//! An `arrangement` task is told what the panel builder is told: its
//! system prompt, when the task gives none, is the builder's fixed regions
//! ([`builder_system`]), and its prompt is followed by a fixed project
//! ([`crate::checks::arrangement_listing`]).
//!
//! A `component_choice` task (the `decide` role) has no prompt of its own:
//! it describes one piece of a kind (`[piece]`) and the component expected
//! for it (`[expect]`), and its system prompt and question are the ones the
//! app sends ([`panel_spec::arrange::decision`],
//! [`panel_spec::arrange::context::decision_text`]), made when it loads.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use panel_spec::arrange::context::{Question, decision_text};
use panel_spec::arrange::{ArrangeKind, check, decision};
use panel_spec::piece::{DataType, Piece, PieceSource, Shown};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// How a task is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Fix a fixture crate's failing test; objective: `cargo test` passes.
    CargoFix,
    /// Arrange a panel, as the panel builder does; objective: it compiles
    /// against a fixed project.
    Arrangement,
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
    /// Choose the component that shows one piece of a kind; objective: the
    /// expected component, with the expected options.
    ComponentChoice,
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
            Kind::CargoFix => 1500,
            Kind::Arrangement => 600,
            Kind::PlanReview => 900,
            Kind::CodeQuestion | Kind::CodeReport => 600,
            Kind::VisionDefects => 500,
            Kind::ToolChat => 300,
            Kind::ComponentChoice => 80,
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

/// The piece a `component_choice` task asks about, as the app would know
/// it when it asks.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PieceCase {
    /// The sort of project it is drawn from (`game`, `research`), so the
    /// set can be held to a spread of them.
    pub project_type: String,
    /// The project's name.
    pub project: String,
    /// What the project is, in a sentence.
    #[serde(default)]
    pub about: String,
    /// The kind the piece is of.
    pub kind: String,
    /// What the kind is.
    #[serde(default)]
    pub kind_about: String,
    /// The piece's name.
    pub name: String,
    /// What the piece is.
    #[serde(default)]
    pub description: String,
    /// The shape of its data.
    pub data: DataType,
    /// Values items hold for it; the app's bounds are applied to them.
    #[serde(default)]
    pub samples: Vec<String>,
    /// The kind's other pieces, by name.
    #[serde(default)]
    pub siblings: Vec<String>,
}

impl PieceCase {
    /// The question the app would ask about it.
    pub fn question(&self) -> String {
        let piece = Piece::new(&self.name, self.data.clone(), PieceSource::Field)
            .described(&self.description);
        let others = self
            .siblings
            .iter()
            .map(|name| Piece::new(name, DataType::ShortText, PieceSource::Field));
        let kind = ArrangeKind {
            id: self.kind.clone(),
            name: self.kind.clone(),
            description: self.kind_about.clone(),
            items: None,
            pieces: others.chain([piece.clone()]).collect(),
        };
        let samples: Vec<String> = self
            .samples
            .iter()
            .take(decision::SAMPLES)
            .map(|sample| decision::sample(sample))
            .collect();
        decision_text(&Question {
            project: &self.project,
            about: &self.about,
            kind: &kind,
            piece: &piece,
            samples: &samples,
        })
    }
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
    /// The user's prompt. A `component_choice` task's is made from its
    /// `piece`.
    #[serde(default)]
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
    /// The piece asked about (`component_choice`).
    #[serde(default)]
    pub piece: Option<PieceCase>,
    /// The component expected for the piece, with the options that must be
    /// set (`component_choice`).
    #[serde(default)]
    pub expect: Option<Shown>,
}

/// What the panel builder is told in every project: what it does, the
/// arrangement language, and the components it chooses between.
pub fn builder_system() -> String {
    use panel_spec::arrange::{BUILDER_GROUPS, components_text, context::format_text};
    [
        polywright_agents::panel_builder::ROLE.to_owned(),
        format_text(),
        components_text(&BUILDER_GROUPS),
    ]
    .join("\n\n")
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
        if task.kind == Kind::Arrangement && task.system.is_none() {
            task.system = Some(builder_system());
        }
        if let Some(piece) = &task.piece {
            task.system = Some(decision::INSTRUCTIONS.to_owned());
            task.prompt = piece.question();
            task.max_tokens = task.max_tokens.min(decision::MAX_TOKENS);
        }
        if task.prompt.trim().is_empty() {
            bail!("a task needs a `prompt`");
        }
        Ok(task)
    }

    /// The data and the expected choice of a `component_choice` task.
    pub fn choice(&self) -> Option<(&DataType, &Shown)> {
        Some((&self.piece.as_ref()?.data, self.expect.as_ref()?))
    }

    /// What a `component_choice` task must have: a piece the app would ask
    /// about (more than one component is made for it, [`decision::asked`])
    /// and an expected choice that is one of its candidates.
    fn check_choice(&self) -> Result<()> {
        let Some((data, expect)) = self.choice() else {
            bail!("a component_choice task needs `[piece]` and `[expect]`");
        };
        if !decision::asked(data) {
            bail!(
                "one component is made for a {}: the app takes it and never asks",
                data.said()
            );
        }
        if let Err(why) = check(data, expect) {
            bail!("`expect` is no valid choice: {why}");
        }
        Ok(())
    }

    /// What a task of its kind must have.
    fn check(&self) -> Result<()> {
        if !(0.0..=1.0).contains(&self.objective_weight) {
            bail!("`objective_weight` must be within 0..=1");
        }
        match self.kind {
            Kind::ComponentChoice => self.check_choice(),
            _ if self.piece.is_some() || self.expect.is_some() => {
                bail!("only a component_choice task has `[piece]` and `[expect]`")
            }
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

    /// A `component_choice` task about a long text, expecting `expect`.
    fn choice_task(data: &str, expect: &str) -> Result<Task> {
        let text = format!(
            "kind = \"component_choice\"\n[piece]\nproject_type = \"movie\"\n\
             project = \"demo\"\nabout = \"A film\"\nkind = \"beat\"\nname = \"screenplay\"\n\
             description = \"The scene\"\ndata = {data}\n\
             samples = [\"one\", \"two\", \"three\", \"four\"]\nsiblings = [\"name\"]\n{expect}"
        );
        Task::parse(&text, "decide", "decide/t")
    }

    #[test]
    fn a_component_choice_asks_the_apps_question() {
        let long = "{ type = \"long_text\" }";
        let expect = "[expect]\ncomponent = \"text.doc\"\noptions = { format = \"screenplay\" }\n";
        let task = choice_task(long, expect).unwrap();
        assert_eq!(task.system.as_deref(), Some(decision::INSTRUCTIONS));
        assert_eq!(task.max_tokens, decision::MAX_TOKENS);
        assert!(!task.judged());
        assert!(
            task.prompt
                .starts_with("project: demo. A film.\nkind: beat.\npiece: screenplay (long text)"),
            "{}",
            task.prompt
        );
        // The app's bound on samples, and the candidates as the catalog says.
        assert!(task.prompt.contains("- three") && !task.prompt.contains("- four"));
        assert!(task.prompt.contains("sibling pieces: name\n"));
        assert!(task.prompt.contains("- text.doc: "));
        let (data, expected) = task.choice().unwrap();
        assert_eq!(*data, DataType::LongText);
        assert_eq!(expected.component, "text.doc");
        assert_eq!(expected.options["format"], "screenplay");
        assert_eq!(Kind::ComponentChoice.expected_output_tokens(), 80);
    }

    #[test]
    fn a_component_choice_needs_a_piece_worth_asking_about_and_a_valid_key() {
        let long = "{ type = \"long_text\" }";
        let error = |result: Result<Task>| result.unwrap_err().to_string();
        assert!(error(choice_task(long, "")).contains("needs `[piece]` and `[expect]`"));
        assert!(
            error(Task::parse(
                "kind = \"component_choice\"\n[expect]\ncomponent = \"text.doc\"\n",
                "decide",
                "t"
            ))
            .contains("needs `[piece]` and `[expect]`")
        );
        let toggle = choice_task(
            "{ type = \"toggle\" }",
            "[expect]\ncomponent = \"toggle\"\n",
        );
        assert!(error(toggle).contains("never asks"));
        let wrong = choice_task(long, "[expect]\ncomponent = \"image\"\n");
        assert!(error(wrong).contains("`expect` is no valid choice"));
        let stray = Task::parse(
            "kind = \"code_report\"\nprompt = \"x\"\n[expect]\ncomponent = \"image\"\n",
            "fast",
            "t",
        );
        assert!(error(stray).contains("only a component_choice task"));
        let empty = Task::parse("kind = \"code_report\"\n", "fast", "t");
        assert!(error(empty).contains("needs a `prompt`"));
    }

    /// Pieces that were in the set until the app stopped asking about
    /// them: one component is made for each, beside the plain file view,
    /// so it is taken with no call. Each with the component it gets.
    const NEVER_ASKED: [(&str, &str, &str); 4] = [
        (
            "a game character's palette, one picture of swatches",
            "image/png",
            "image",
        ),
        ("a film's storyboard frame", "image/*", "image"),
        ("a song's demo recording", "audio/*", "audio"),
        ("a lesson's recording", "video/*", "video"),
    ];

    #[test]
    fn a_piece_one_component_is_made_for_is_no_task_and_gets_that_component() {
        for (what, accepts, component) in NEVER_ASKED {
            let data = format!("{{ type = \"file\", accepts = [\"{accepts}\"], many = false }}");
            let expect = format!("[expect]\ncomponent = \"{component}\"\n");
            let refused = choice_task(&data, &expect).unwrap_err().to_string();
            assert!(refused.contains("never asks"), "{what}: {refused}");
            let shape = DataType::File {
                accepts: vec![accepts.to_owned()],
                many: false,
                contract: None,
                spec: Map::new(),
            };
            assert!(!decision::asked(&shape), "{what}");
            assert_eq!(decision::general(&shape).component, component, "{what}");
        }
    }

    #[test]
    fn the_decide_set_is_spread_over_project_types_and_answers() {
        let tasks = load_role(&crate::tool_dir().join("tasks"), "decide").unwrap();
        assert!(tasks.len() >= 24, "{} tasks", tasks.len());
        let mut types = std::collections::BTreeSet::new();
        let mut components = std::collections::BTreeSet::new();
        let mut general = 0;
        let mut with_options = 0;
        for task in &tasks {
            assert_eq!(task.kind, Kind::ComponentChoice, "{}", task.id);
            let piece = task.piece.as_ref().unwrap();
            let (data, expect) = task.choice().unwrap();
            types.insert(piece.project_type.clone());
            components.insert(expect.component.clone());
            general += usize::from(*expect == decision::general(data));
            with_options += usize::from(!expect.options.is_empty());
            assert!(!piece.description.is_empty(), "{}", task.id);
            assert!(task.prompt.len() < 4000, "{}", task.id);
        }
        for wanted in [
            "game", "movie", "music", "writing", "research", "software", "course", "product",
        ] {
            assert!(types.contains(wanted), "no {wanted} piece");
        }
        // The general component is right for some and wrong for most, so a
        // model that always answers with the first candidate scores low.
        assert!(general >= 6 && general * 2 < tasks.len(), "{general}");
        assert!(with_options >= 6, "{with_options}");
        for wanted in [
            "text.area",
            "text.doc",
            "text.code",
            "text.diagram",
            "image.frames",
            "image.tiles",
        ] {
            assert!(components.contains(wanted), "no piece expects {wanted}");
        }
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
