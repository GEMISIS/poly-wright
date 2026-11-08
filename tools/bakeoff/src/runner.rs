//! The live run: every (role, model) pair runs its role's tasks, each
//! answer is checked and judged, and the spend cap is watched throughout.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use serde_json::{Map, Value, json};
use tokio::sync::Semaphore;

use crate::cache::Cache;
use crate::candidates::{Candidates, bare};
use crate::checks::{self, Objective};
use crate::judge;
use crate::openrouter::{Client, ModelInfo, Reply, Request};
use crate::report::{self, Report, RoleReport};
use crate::score::{self, TaskRun};
use crate::tasks::{self, Kind, Task};
use crate::{Options, tool_dir};

/// The judge's completion cap: room to think, then a short JSON object.
pub const JUDGE_MAX_TOKENS: u32 = 4096;

/// One (role, model) pair and what it runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// The role.
    pub role: String,
    /// The candidate's full id.
    pub model: String,
    /// Its judge's full id, when any task needs judging.
    pub judge: Option<String>,
    /// The role's tasks.
    pub tasks: Vec<Task>,
}

/// Everything a run will do.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// The pairs, in role order.
    pub units: Vec<Unit>,
    /// Candidates left out, and why.
    pub skipped: Vec<String>,
    /// Repeats per task.
    pub runs: u32,
}

impl Plan {
    /// The plan for `options`: each selected role's tasks against its
    /// wanted candidates, with `vision` held to models that read images.
    pub fn build(
        options: &Options,
        candidates: &Candidates,
        models: &BTreeMap<String, ModelInfo>,
    ) -> Result<Self> {
        let tasks_dir = tool_dir().join("tasks");
        let mut plan = Plan {
            runs: options.runs,
            ..Plan::default()
        };
        for role in options.selected_roles() {
            let tasks = tasks::load_role(&tasks_dir, &role)?;
            if tasks.is_empty() {
                plan.skipped.push(format!("{role}: no tasks"));
                continue;
            }
            let needs_judge = tasks.iter().any(|t| t.kind.keyed() || !t.rubric.is_empty());
            for model in candidates.roles.get(&role).into_iter().flatten() {
                if !options.wants_model(model) {
                    continue;
                }
                let info = models.get(model);
                if !models.is_empty() && info.is_none() {
                    plan.skipped
                        .push(format!("{role}: {model} is not in openrouter_ids.txt"));
                    continue;
                }
                if role == "vision" && info.is_some_and(|i| !i.sees_images()) {
                    plan.skipped
                        .push(format!("{role}: {model} does not take image input"));
                    continue;
                }
                plan.units.push(Unit {
                    role: role.clone(),
                    model: model.clone(),
                    judge: needs_judge
                        .then(|| candidates.judge_for(model, options.judge.as_deref()))
                        .flatten(),
                    tasks: tasks.clone(),
                });
            }
        }
        Ok(plan)
    }
}

/// The spend so far against the cap.
#[derive(Debug)]
pub struct Budget {
    /// The cap, in USD.
    cap: f64,
    /// Spent so far, in USD.
    spent: Mutex<f64>,
}

impl Budget {
    /// A budget of `cap` USD.
    pub fn new(cap: f64) -> Self {
        Self {
            cap,
            spent: Mutex::new(0.0),
        }
    }

    /// Record `cost`.
    pub fn add(&self, cost: f64) {
        if let Ok(mut spent) = self.spent.lock() {
            *spent += cost;
        }
    }

    /// What has been spent.
    pub fn spent(&self) -> f64 {
        self.spent.lock().map_or(0.0, |s| *s)
    }

    /// Whether the cap is reached.
    pub fn exhausted(&self) -> bool {
        self.spent() >= self.cap
    }
}

/// What every unit shares.
struct Ctx {
    /// The API client.
    client: Client,
    /// The response cache.
    cache: Cache,
    /// The spend.
    budget: Budget,
    /// The repository root.
    root: PathBuf,
    /// Each fixture's failing test output, computed once.
    failures: Mutex<HashMap<String, String>>,
}

impl Ctx {
    /// Send `request` (or answer from the cache), or `None` once the cap is
    /// reached.
    async fn call(&self, request: &Request) -> Option<Reply> {
        if let Some(reply) = self.cache.get(request) {
            return Some(reply);
        }
        if self.budget.exhausted() {
            return None;
        }
        let reply = self.client.chat(request).await;
        self.budget.add(reply.cost);
        self.cache.put(request, &reply);
        Some(reply)
    }

    /// The failing test output of the fixture at `fixture`.
    async fn fixture_failure(&self, fixture: &str) -> String {
        if let Some(known) = self
            .failures
            .lock()
            .ok()
            .and_then(|f| f.get(fixture).cloned())
        {
            return known;
        }
        let dir = self.root.join(fixture);
        let output = tokio::task::spawn_blocking(move || checks::fixture_failure(&dir))
            .await
            .unwrap_or_default();
        if let Ok(mut failures) = self.failures.lock() {
            failures.insert(fixture.to_owned(), output.clone());
        }
        output
    }
}

/// What a candidate did on one task, before judging.
#[derive(Debug, Default)]
struct Attempt {
    /// The text the candidate was asked (for the judge).
    asked: String,
    /// What it answered (a transcript, for a conversation).
    answer: String,
    /// Wall-clock, in milliseconds.
    latency_ms: u64,
    /// Completion tokens.
    completion_tokens: u64,
    /// USD.
    cost: f64,
    /// The objective check, when the task has one.
    objective: Option<Objective>,
    /// Why the requests failed, when they did.
    failure: Option<String>,
}

impl Attempt {
    /// Add `reply`'s numbers.
    fn absorb(&mut self, reply: &Reply) {
        self.latency_ms += reply.latency_ms;
        self.completion_tokens += reply.completion_tokens;
        self.cost += reply.cost;
    }
}

/// The text of a message list's last user message.
fn user_text(messages: &[Value]) -> String {
    let Some(user) = messages.iter().rev().find(|m| m["role"] == "user") else {
        return String::new();
    };
    match &user["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The extra material a task of `kind` is given.
async fn extra(ctx: &Ctx, task: &Task) -> String {
    match task.kind {
        Kind::CargoFix => {
            let fixture = task.fixture.as_deref().unwrap_or_default();
            let failure = ctx.fixture_failure(fixture).await;
            format!(
                "{}\n=== cargo test output ===\n{failure}",
                checks::fixture_listing(&ctx.root.join(fixture))
            )
        }
        Kind::PanelDesign => format!(
            "{}\n\n{}",
            polywright_agents::guide::panel_guide(),
            checks::todo_web_listing()
        ),
        Kind::CodeReport => format!(
            "The JSON Schema your answer must satisfy:\n```json\n{}\n```",
            serde_json::to_string_pretty(&polywright_core::report::CodeReport::schema())
                .unwrap_or_default()
        ),
        _ => String::new(),
    }
}

/// Run `task` once on `model`; `None` once the cap is reached.
async fn attempt(ctx: &Ctx, task: &Task, model: &str) -> Option<Result<Attempt>> {
    let messages = match task.messages(&ctx.root, &extra(ctx, task).await) {
        Ok(messages) => messages,
        Err(error) => return Some(Err(error)),
    };
    if task.kind == Kind::ToolChat {
        return converse(ctx, task, model, messages).await.map(Ok);
    }
    let mut done = Attempt {
        asked: user_text(&messages),
        ..Attempt::default()
    };
    let request = Request {
        model: model.to_owned(),
        messages,
        tools: Vec::new(),
        max_tokens: task.max_tokens,
    };
    let reply = ctx.call(&request).await?;
    done.absorb(&reply);
    done.answer = reply.content.clone();
    done.failure = reply.failure();
    if done.failure.is_some() {
        return Some(Ok(done));
    }
    done.objective = match task.kind {
        Kind::CargoFix => {
            let dir = ctx.root.join(task.fixture.as_deref().unwrap_or_default());
            let answer = done.answer.clone();
            tokio::task::spawn_blocking(move || checks::check_cargo_fix(&dir, &answer))
                .await
                .ok()
        }
        Kind::PanelDesign => Some(checks::check_panel(&done.answer)),
        Kind::CodeReport => Some(checks::check_code_report(&done.answer)),
        _ => None,
    };
    Some(Ok(done))
}

/// Hold `task`'s scripted tool conversation with `model`.
async fn converse(
    ctx: &Ctx,
    task: &Task,
    model: &str,
    mut messages: Vec<Value>,
) -> Option<Attempt> {
    let mut done = Attempt {
        asked: format!(
            "{}\n\nTools: {}",
            user_text(&messages),
            serde_json::to_string(&task.openai_tools()).unwrap_or_default()
        ),
        ..Attempt::default()
    };
    let (mut step, mut correct, mut calls) = (0usize, 0usize, 0usize);
    let mut transcript = String::new();
    let mut last = None;
    for _ in 0..task.script.len() + 3 {
        let request = Request {
            model: model.to_owned(),
            messages: messages.clone(),
            tools: task.openai_tools(),
            max_tokens: task.max_tokens,
        };
        let reply = ctx.call(&request).await?;
        done.absorb(&reply);
        if let Some(why) = reply.failure() {
            done.failure = Some(why);
            break;
        }
        if reply.tool_calls.is_empty() {
            transcript.push_str(&format!("assistant: {}\n", reply.content));
            last = Some(reply.content.clone());
            break;
        }
        let content = match reply.content.is_empty() {
            true => Value::Null,
            false => Value::String(reply.content.clone()),
        };
        messages
            .push(json!({"role": "assistant", "content": content, "tool_calls": reply.tool_calls}));
        for call in &reply.tool_calls {
            calls += 1;
            let name = call["function"]["name"].as_str().unwrap_or_default();
            let raw = call["function"]["arguments"].as_str().unwrap_or("{}");
            let args: Map<String, Value> = serde_json::from_str(raw).unwrap_or_default();
            let result = match task.script.get(step) {
                Some(expected) if checks::call_matches(expected, name, &args) => {
                    correct += 1;
                    step += 1;
                    expected.result.clone()
                }
                _ => json!({"error": "unexpected call or arguments"}).to_string(),
            };
            transcript.push_str(&format!("assistant calls {name}({raw})\ntool: {result}\n"));
            messages.push(json!({"role": "tool", "tool_call_id": call["id"], "content": result}));
        }
    }
    done.answer = transcript;
    if done.failure.is_some() {
        return Some(done);
    }
    let score = correct as f64 / task.script.len().max(calls) as f64;
    let detail = format!(
        "{correct} of {} expected calls made correctly, {calls} call(s) in all",
        task.script.len()
    );
    done.objective = Some(match last {
        Some(_) => Objective {
            score,
            failure: None,
            detail,
        },
        None => Objective {
            score,
            failure: Some("no final answer".to_owned()),
            detail,
        },
    });
    Some(done)
}

/// Judge `done`'s answer to `task` with `judge`, filling `run`.
async fn grade(
    ctx: &Ctx,
    task: &Task,
    judge_id: &str,
    done: &Attempt,
    run: &mut TaskRun,
) -> Option<()> {
    let detail = done.objective.as_ref().map_or("", |o| o.detail.as_str());
    let request = Request {
        model: judge_id.to_owned(),
        messages: judge::messages(task, &done.asked, &done.answer, detail),
        tools: Vec::new(),
        max_tokens: JUDGE_MAX_TOKENS,
    };
    let reply = ctx.call(&request).await?;
    run.judge_cost = reply.cost;
    if let Some(why) = reply.failure() {
        run.judge_error = Some(format!("judge {}: {why}", bare(judge_id)));
        return Some(());
    }
    match judge::parse_verdict(&reply.content, task) {
        Ok(verdict) => {
            run.rubric = verdict.rubric_mean(task);
            if task.kind.keyed() {
                run.objective = Some(verdict.key_score(task.key.len()));
                run.detail.push_str(&format!(
                    "\nkey: found {} of {}, {} invented",
                    verdict.matched.len(),
                    task.key.len(),
                    verdict.invented
                ));
            }
            if !verdict.notes.is_empty() {
                run.detail.push_str(&format!("\njudge: {}", verdict.notes));
            }
        }
        Err(error) => run.judge_error = Some(format!("judge {}: {error}", bare(judge_id))),
    }
    Some(())
}

/// Run every task of `unit`, `runs` times; stops early once the cap is
/// reached.
async fn run_unit(ctx: Arc<Ctx>, unit: Unit, runs: u32) -> Vec<TaskRun> {
    let mut out = Vec::new();
    for task in &unit.tasks {
        for run_index in 0..runs {
            let Some(done) = attempt(&ctx, task, &unit.model).await else {
                return out;
            };
            let done = match done {
                Ok(done) => done,
                Err(error) => Attempt {
                    failure: Some(format!("could not build the task: {error}")),
                    ..Attempt::default()
                },
            };
            let mut run = TaskRun {
                task: task.id.clone(),
                run: run_index,
                objective: done.objective.as_ref().map(|o| o.score),
                objective_weight: if task.rubric.is_empty() {
                    1.0
                } else {
                    task.objective_weight
                },
                latency_ms: done.latency_ms,
                completion_tokens: done.completion_tokens,
                cost: done.cost,
                failure: done
                    .failure
                    .clone()
                    .or_else(|| done.objective.as_ref().and_then(|o| o.failure.clone())),
                detail: done
                    .objective
                    .as_ref()
                    .map(|o| o.detail.clone())
                    .unwrap_or_default(),
                answer: done.answer.clone(),
                ..TaskRun::default()
            };
            let judged = task.kind.keyed() || !task.rubric.is_empty();
            if let (true, None, Some(judge_id)) = (judged, &done.failure, &unit.judge)
                && grade(&ctx, task, judge_id, &done, &mut run).await.is_none()
            {
                return out;
            }
            eprintln!(
                "[{}] {} {} run {}: {} ({:.1}s, ${:.4}){}",
                unit.role,
                bare(&unit.model),
                task.id,
                run_index + 1,
                run.score()
                    .map_or("ungraded".to_owned(), |s| format!("{:.2}", s)),
                run.latency_ms as f64 / 1000.0,
                run.cost + run.judge_cost,
                run.failure
                    .as_ref()
                    .map_or(String::new(), |f| format!(" FAILED: {f}")),
            );
            out.push(run);
        }
    }
    out
}

/// Run `plan` and write the report into `out`.
pub async fn run(
    root: &Path,
    out: &Path,
    options: &Options,
    plan: Plan,
    key: String,
) -> Result<()> {
    let client = Client::new(key, Duration::from_secs(options.timeout_secs))?;
    run_with(root, out, options, plan, client).await.map(|_| ())
}

/// Run `plan` through `client` and write the report into `out`.
pub async fn run_with(
    root: &Path,
    out: &Path,
    options: &Options,
    plan: Plan,
    client: Client,
) -> Result<Report> {
    for skipped in &plan.skipped {
        eprintln!("skipped: {skipped}");
    }
    let ctx = Arc::new(Ctx {
        client,
        cache: Cache::new(&root.join("target/bakeoff/cache"), !options.no_cache),
        budget: Budget::new(options.max_spend),
        root: root.to_owned(),
        failures: Mutex::new(HashMap::new()),
    });
    let started = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let semaphore = Arc::new(Semaphore::new(options.jobs));
    let mut handles = Vec::new();
    for unit in plan.units.clone() {
        let ctx = Arc::clone(&ctx);
        let semaphore = Arc::clone(&semaphore);
        let runs = plan.runs;
        handles.push(tokio::spawn(async move {
            let _permit = semaphore.acquire_owned().await;
            let role = unit.role.clone();
            let model = unit.model.clone();
            (role, model, run_unit(ctx, unit, runs).await)
        }));
    }
    let mut results: Vec<(String, String, Vec<TaskRun>)> = Vec::new();
    for handle in handles {
        results.push(handle.await?);
    }
    let report = assemble(&plan, results, &started, options, ctx.budget.spent());
    report::write(out, &report)?;
    println!(
        "Spent ${:.4}. Report: {}",
        report.spent,
        out.join("report.md").display()
    );
    if let Some(why) = &report.aborted {
        println!("Stopped early: {why}");
    }
    Ok(report)
}

/// The report from every unit's runs.
pub fn assemble(
    plan: &Plan,
    results: Vec<(String, String, Vec<TaskRun>)>,
    started: &str,
    options: &Options,
    spent: f64,
) -> Report {
    let mut roles: Vec<RoleReport> = Vec::new();
    for role in options.selected_roles() {
        let mut role_report = RoleReport {
            role: role.clone(),
            ..RoleReport::default()
        };
        for (r, model, runs) in &results {
            if *r != role || runs.is_empty() {
                continue;
            }
            role_report.scores.push(score::summarize(model, runs));
            role_report.runs.insert(model.clone(), runs.clone());
        }
        for unit in plan.units.iter().filter(|u| u.role == role) {
            if let Some(judge) = &unit.judge {
                role_report.judges.insert(unit.model.clone(), judge.clone());
            }
        }
        if role_report.scores.is_empty() {
            continue;
        }
        role_report
            .scores
            .sort_by(|a, b| b.quality.total_cmp(&a.quality));
        role_report.choice = score::choose(&role_report.scores);
        roles.push(role_report);
    }
    let expected: usize =
        plan.units.iter().map(|u| u.tasks.len()).sum::<usize>() * plan.runs as usize;
    let finished: usize = results.iter().map(|(_, _, runs)| runs.len()).sum();
    Report {
        started: started.to_owned(),
        runs_per_task: plan.runs,
        max_spend: options.max_spend,
        spent,
        aborted: (finished < expected).then(|| {
            format!(
                "the ${:.2} spend cap was reached after {finished} of {expected} task runs",
                options.max_spend
            )
        }),
        roles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    /// The fake judge's verdict.
    const VERDICT: &str = r#"{"criteria": {"answer": 8, "concise": 9}, "matched": [], "invented": 0, "notes": "fine"}"#;

    /// One request's JSON body, read off `stream`.
    fn read_body(stream: &std::net::TcpStream) -> Value {
        let mut reader = BufReader::new(stream);
        let mut length = 0usize;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    /// A stand-in OpenRouter on localhost: the judge (`anthropic/judge`)
    /// returns [`VERDICT`]; the candidate calls `read_file` until the tool
    /// has answered, then answers. Every reply costs $0.001.
    fn fake_openrouter() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let request = read_body(&stream);
                let last_role = request["messages"]
                    .as_array()
                    .and_then(|m| m.last())
                    .map(|m| m["role"].clone());
                let message = if request["model"] == "anthropic/judge" {
                    json!({"content": VERDICT})
                } else if last_role == Some(json!("tool")) {
                    json!({"content": "#b42318; hover only underlines it."})
                } else {
                    json!({"content": null, "tool_calls": [{"id": "c1", "type": "function",
                        "function": {"name": "read_file",
                                     "arguments": r#"{"path": "samples/todo-web/styles.css"}"#}}]})
                };
                let reply = json!({
                    "choices": [{"finish_reason": "stop", "message": message}],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 20, "cost": 0.001}
                })
                .to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });
        format!("http://{address}")
    }

    /// A plan of the shipped `chat/delete-colour` task on one fake model.
    fn chat_plan() -> Plan {
        let task = tasks::load_role(&tool_dir().join("tasks"), "chat")
            .unwrap()
            .into_iter()
            .find(|t| t.id == "chat/delete-colour")
            .unwrap();
        Plan {
            units: vec![Unit {
                role: "chat".into(),
                model: "openai/fake".into(),
                judge: Some("anthropic/judge".into()),
                tasks: vec![task],
            }],
            skipped: vec![],
            runs: 1,
        }
    }

    /// Run [`chat_plan`] against a fresh fake with `flags`.
    fn run_fake(flags: &[&str], out: &Path) -> Report {
        let mut args = vec!["--roles", "chat", "--no-cache"];
        args.extend_from_slice(flags);
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let options = Options::parse(&args).unwrap();
        let client =
            Client::with_base("k".into(), Duration::from_secs(10), &fake_openrouter()).unwrap();
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(run_with(
                &crate::repo_root(),
                out,
                &options,
                chat_plan(),
                client,
            ))
            .unwrap()
    }

    #[test]
    fn a_whole_run_converses_judges_and_reports() {
        let out = tempfile::tempdir().unwrap();
        let report = run_fake(&[], out.path());
        assert_eq!(report.aborted, None);
        assert!((report.spent - 0.003).abs() < 1e-9, "{}", report.spent);
        let role = &report.roles[0];
        let run = &role.runs["openai/fake"][0];
        assert_eq!(run.failure, None, "{}", run.detail);
        assert_eq!(run.judge_error, None);
        assert_eq!(run.objective, Some(1.0));
        assert_eq!(run.rubric, Some(8.5));
        // 0.6 x 1.0 + 0.4 x 0.85
        assert!((role.scores[0].quality - 94.0).abs() < 1e-9);
        assert!(
            run.answer.contains("assistant calls read_file"),
            "{}",
            run.answer
        );
        assert!(out.path().join("roles.proposed.toml").is_file());
    }

    #[test]
    fn the_spend_cap_stops_a_run_with_a_partial_report() {
        let out = tempfile::tempdir().unwrap();
        let report = run_fake(&["--max-spend", "0.0015"], out.path());
        let why = report.aborted.unwrap();
        assert!(why.contains("after 0 of 1 task runs"), "{why}");
        assert!((report.spent - 0.002).abs() < 1e-9, "{}", report.spent);
        assert!(out.path().join("report.md").is_file());
    }

    #[test]
    fn the_budget_stops_at_the_cap() {
        let budget = Budget::new(1.0);
        assert!(!budget.exhausted());
        budget.add(0.6);
        assert!(!budget.exhausted());
        budget.add(0.4);
        assert!(budget.exhausted());
        assert!((budget.spent() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn user_text_reads_strings_and_parts() {
        let m = vec![
            json!({"role": "system", "content": "s"}),
            json!({"role": "user", "content": [{"type": "text", "text": "a"}, {"type": "image_url"}]}),
        ];
        assert_eq!(user_text(&m), "a");
        assert_eq!(user_text(&[json!({"role": "user", "content": "b"})]), "b");
        assert_eq!(user_text(&[]), "");
    }

    #[test]
    fn the_plan_filters_models_and_vision() {
        let candidates = Candidates::load(&tool_dir().join("candidates.toml")).unwrap();
        let mut models = BTreeMap::new();
        for id in candidates.roles.values().flatten() {
            models.insert(
                id.clone(),
                ModelInfo {
                    id: id.clone(),
                    prompt_price: 1e-6,
                    completion_price: 1e-6,
                    context: 1,
                    input_modalities: if id.contains("glm") || id.contains("haiku") {
                        vec!["text".into()]
                    } else {
                        vec!["text".into(), "image".into()]
                    },
                },
            );
        }
        let options = Options::parse(&["--roles".into(), "vision,fast".into()]).unwrap();
        let plan = Plan::build(&options, &candidates, &models).unwrap();
        assert!(
            plan.units
                .iter()
                .all(|u| u.role == "vision" || u.role == "fast")
        );
        assert!(
            plan.skipped
                .iter()
                .any(|s| s.contains("claude-haiku-5.5 does not take image input"))
        );
        assert!(
            plan.units
                .iter()
                .any(|u| u.role == "fast" && u.model.contains("haiku"))
        );
        assert!(plan.units.iter().all(|u| u.judge.is_some()));

        models.remove("openai/gpt-6.1-terra");
        let plan = Plan::build(&options, &candidates, &models).unwrap();
        assert!(
            plan.skipped
                .iter()
                .any(|s| s.contains("gpt-6.1-terra is not in"))
        );
    }

    #[test]
    fn a_short_run_is_reported_as_stopped() {
        let options = Options::parse(&["--roles".into(), "fast".into()]).unwrap();
        let task =
            Task::parse("kind = \"code_report\"\nprompt = \"p\"\n", "fast", "fast/a").unwrap();
        let plan = Plan {
            units: vec![
                Unit {
                    role: "fast".into(),
                    model: "openai/a".into(),
                    judge: Some("anthropic/j".into()),
                    tasks: vec![task.clone()],
                },
                Unit {
                    role: "fast".into(),
                    model: "openai/b".into(),
                    judge: None,
                    tasks: vec![task],
                },
            ],
            skipped: vec![],
            runs: 1,
        };
        let run = TaskRun {
            task: "fast/a".into(),
            objective: Some(1.0),
            latency_ms: 1000,
            ..TaskRun::default()
        };
        let results = vec![
            ("fast".to_owned(), "openai/a".to_owned(), vec![run]),
            ("fast".to_owned(), "openai/b".to_owned(), vec![]),
        ];
        let report = assemble(&plan, results, "now", &options, 5.0);
        assert!(report.aborted.unwrap().contains("after 1 of 2 task runs"));
        assert_eq!(report.roles.len(), 1);
        assert_eq!(report.roles[0].scores.len(), 1);
        assert_eq!(report.roles[0].judges["openai/a"], "anthropic/j");
    }
}
