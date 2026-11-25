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
use crate::openrouter::{Client, ModelInfo, Reply, Request};
use crate::report::{self, Report, RoleReport};
use crate::score::{self, TaskRun};
use crate::tasks::{self, Kind, Task};
use crate::{Options, tool_dir};
use crate::{estimate, judge};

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
    /// The candidates and the list length the orders are proposed under.
    pub candidates: Candidates,
    /// How many entries a proposed list keeps.
    pub keep: usize,
    /// The failure rate from which a model goes after the others.
    pub max_failure_rate: f64,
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
            candidates: candidates.clone(),
            keep: options.keep,
            max_failure_rate: options.max_failure_rate,
            ..Plan::default()
        };
        for role in options.selected_roles() {
            let tasks = tasks::load_role(&tasks_dir, &role)?;
            if tasks.is_empty() {
                plan.skipped.push(format!("{role}: no tasks"));
                continue;
            }
            let needs_judge = tasks.iter().any(Task::judged);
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

/// The spend against the cap. Each request reserves its estimated cost
/// before it is sent, while spent plus reserved is still under the cap, and
/// settles to its real `usage.cost` when it returns. However many units run
/// at once, what they commit can pass the cap by at most one request's
/// estimate (plus however far real costs exceed the estimates).
#[derive(Debug)]
pub struct Budget {
    /// The cap, in USD.
    cap: f64,
    /// Spent, reserved (USD), and whether a request was ever refused.
    state: Mutex<(f64, f64, bool)>,
}

impl Budget {
    /// A budget of `cap` USD.
    pub fn new(cap: f64) -> Self {
        Self {
            cap,
            state: Mutex::new((0.0, 0.0, false)),
        }
    }

    /// Reserve `estimate` USD for a request, or `false` (and remember the
    /// refusal) when spent plus reserved has reached the cap.
    pub fn reserve(&self, estimate: f64) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        if state.0 + state.1 >= self.cap {
            state.2 = true;
            return false;
        }
        state.1 += estimate;
        true
    }

    /// Settle a request that reserved `estimate`: release it and record
    /// what it really cost.
    pub fn settle(&self, estimate: f64, cost: f64) {
        if let Ok(mut state) = self.state.lock() {
            state.1 = (state.1 - estimate).max(0.0);
            state.0 += cost;
        }
    }

    /// What has been spent.
    pub fn spent(&self) -> f64 {
        self.state.lock().map_or(0.0, |s| s.0)
    }

    /// Whether any request was refused for the cap.
    pub fn stopped(&self) -> bool {
        self.state.lock().map_or(true, |s| s.2)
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
    /// Prices, for each request's reservation.
    models: BTreeMap<String, ModelInfo>,
    /// Each fixture's failing test output, computed before any unit starts.
    failures: HashMap<String, String>,
    /// The limit on one `cargo test` of a candidate's code.
    check_limit: Duration,
}

/// What `request` may cost at most: its prompt (characters ÷ 4, plus a flat
/// amount per image) and its whole completion cap, at `info`'s prices; 0
/// when the model is not in the catalog. A model whose price is unknown (a
/// router's negative sentinel) reserves at `worst`, the most expensive
/// candidate's prices, never at a negative amount.
pub fn reservation(request: &Request, info: Option<&ModelInfo>, worst: (f64, f64)) -> f64 {
    let Some(info) = info else {
        return 0.0;
    };
    let (prompt_price, completion_price) = if info.priced() {
        (info.prompt_price, info.completion_price)
    } else {
        worst
    };
    let text = serde_json::to_string(&request.messages).unwrap_or_default();
    let images = text.matches("data:image/").count() as u64;
    let tools: usize = request.tools.iter().map(|t| t.to_string().len()).sum();
    let prompt = ((text.len() + tools) / 4) as u64 + estimate::IMAGE_TOKENS * images;
    prompt as f64 * prompt_price + f64::from(request.max_tokens) * completion_price
}

impl Ctx {
    /// Send `request` (or answer from the cache), or `None` when the cap
    /// leaves no room for it.
    async fn call(&self, request: &Request) -> Option<Reply> {
        if let Some(reply) = self.cache.get(request) {
            return Some(reply);
        }
        let estimate = reservation(
            request,
            self.models.get(&request.model),
            crate::openrouter::worst_prices(&self.models),
        );
        if !self.budget.reserve(estimate) {
            return None;
        }
        let reply = self.client.chat(request).await;
        self.budget.settle(estimate, reply.cost);
        self.cache.put(request, &reply);
        Some(reply)
    }
}

/// The failing test output of every fixture `plan` uses, each built once,
/// before any unit starts.
async fn fixture_failures(root: &Path, plan: &Plan, limit: Duration) -> HashMap<String, String> {
    let mut fixtures: Vec<String> = plan
        .units
        .iter()
        .flat_map(|u| &u.tasks)
        .filter_map(|t| t.fixture.clone())
        .collect();
    fixtures.sort();
    fixtures.dedup();
    let mut failures = HashMap::new();
    for fixture in fixtures {
        let dir = root.join(&fixture);
        let output = tokio::task::spawn_blocking(move || checks::fixture_failure(&dir, limit))
            .await
            .unwrap_or_default();
        failures.insert(fixture, output);
    }
    failures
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
    /// Whether the cap stopped it partway, after some of it was paid for.
    capped: bool,
    /// The model that answered, when the response names one.
    answered_by: Option<String>,
}

impl Attempt {
    /// Add `reply`'s numbers.
    fn absorb(&mut self, reply: &Reply) {
        self.latency_ms += reply.latency_ms;
        self.completion_tokens += reply.completion_tokens;
        self.cost += reply.cost;
        if reply.model.is_some() {
            self.answered_by.clone_from(&reply.model);
        }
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
            let failure = ctx.failures.get(fixture).cloned().unwrap_or_default();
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

/// Run `task` once on `model` as repeat `sample`; `None` when the cap left
/// no room before anything was paid for.
async fn attempt(ctx: &Ctx, task: &Task, model: &str, sample: u32) -> Option<Result<Attempt>> {
    let messages = match task.messages(&ctx.root, &extra(ctx, task).await) {
        Ok(messages) => messages,
        Err(error) => return Some(Err(error)),
    };
    if task.kind == Kind::ToolChat {
        return converse(ctx, task, model, sample, messages).await.map(Ok);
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
        sample,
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
            let limit = ctx.check_limit;
            tokio::task::spawn_blocking(move || checks::check_cargo_fix(&dir, &answer, limit))
                .await
                .ok()
        }
        Kind::PanelDesign => Some(checks::check_panel(&done.answer)),
        Kind::CodeReport => Some(checks::check_code_report(&done.answer)),
        Kind::ComponentChoice => task
            .choice()
            .map(|(data, expect)| checks::check_component_choice(&done.answer, data, expect)),
        _ => None,
    };
    Some(Ok(done))
}

/// Hold `task`'s scripted tool conversation with `model`; `None` when the
/// cap left no room for its first turn, and `capped` when it stopped a
/// later one.
async fn converse(
    ctx: &Ctx,
    task: &Task,
    model: &str,
    sample: u32,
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
    for turn in 0..task.script.len() + 3 {
        let request = Request {
            model: model.to_owned(),
            messages: messages.clone(),
            tools: task.openai_tools(),
            max_tokens: task.max_tokens,
            sample,
        };
        let Some(reply) = ctx.call(&request).await else {
            if turn == 0 {
                return None;
            }
            done.capped = true;
            done.answer = transcript;
            return Some(done);
        };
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
        sample: run.run,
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

/// Mark `run` as stopped by the spend cap: ungraded, and no failure of the
/// candidate's.
fn stop_ungraded(run: &mut TaskRun) {
    run.judged = true;
    run.failure = None;
    run.objective = None;
    run.rubric = None;
    run.judge_error = Some("stopped at the spend cap before it was graded".to_owned());
}

/// Run every task of `unit`, `runs` times; stops early once the cap is
/// reached.
async fn run_unit(ctx: Arc<Ctx>, unit: Unit, runs: u32) -> Vec<TaskRun> {
    let mut out = Vec::new();
    for task in &unit.tasks {
        for run_index in 0..runs {
            let Some(done) = attempt(&ctx, task, &unit.model, run_index).await else {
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
                answered_by: done.answered_by.clone(),
                judged: task.judged(),
                ..TaskRun::default()
            };
            // A paid attempt is always kept: one the cap cut short, or whose
            // judging the cap refused, goes in ungraded before stopping.
            if done.capped {
                stop_ungraded(&mut run);
                out.push(run);
                return out;
            }
            if let (true, None, Some(judge_id)) = (task.judged(), &done.failure, &unit.judge)
                && grade(&ctx, task, judge_id, &done, &mut run).await.is_none()
            {
                stop_ungraded(&mut run);
                out.push(run);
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
    models: BTreeMap<String, ModelInfo>,
    key: String,
) -> Result<()> {
    let client = Client::new(key, Duration::from_secs(options.timeout_secs))?;
    run_with(root, out, options, plan, models, client)
        .await
        .map(|_| ())
}

/// Run `plan` through `client`, reserving spend at `models`' prices, and
/// write the report into `out`.
pub async fn run_with(
    root: &Path,
    out: &Path,
    options: &Options,
    plan: Plan,
    models: BTreeMap<String, ModelInfo>,
    client: Client,
) -> Result<Report> {
    for skipped in &plan.skipped {
        eprintln!("skipped: {skipped}");
    }
    let check_limit = Duration::from_secs(options.check_timeout_secs);
    let ctx = Arc::new(Ctx {
        client,
        cache: Cache::new(&root.join("target/bakeoff/cache"), !options.no_cache),
        budget: Budget::new(options.max_spend),
        root: root.to_owned(),
        models,
        failures: fixture_failures(root, &plan, check_limit).await,
        check_limit,
    });
    let now = polywright_core::clock::Timestamp::now().local();
    let started = format!(
        "{} {}",
        polywright_core::clock::date(now.date()),
        polywright_core::clock::hour_minute(now)
    );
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
    let report = assemble(
        &plan,
        results,
        &started,
        options,
        ctx.budget.spent(),
        ctx.budget.stopped(),
    );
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
    stopped: bool,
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
        let rules =
            score::Rules::for_role(&plan.candidates, &role, plan.keep, plan.max_failure_rate);
        role_report.choice = score::choose_with(&role_report.scores, &rules);
        roles.push(role_report);
    }
    let expected: usize =
        plan.units.iter().map(|u| u.tasks.len()).sum::<usize>() * plan.runs as usize;
    let finished: usize = results
        .iter()
        .flat_map(|(_, _, runs)| runs)
        .filter(|run| run.score().is_some())
        .count();
    Report {
        started: started.to_owned(),
        runs_per_task: plan.runs,
        max_spend: options.max_spend,
        spent,
        aborted: stopped.then(|| {
            format!(
                "the ${:.2} spend cap was reached after {finished} of {expected} task runs \
                 were graded",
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
            candidates: Candidates::default(),
            keep: score::DEFAULT_KEEP,
            max_failure_rate: score::DEFAULT_MAX_FAILURE_RATE,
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
                BTreeMap::new(),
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
        assert!(why.contains("after 0 of 1 task runs were graded"), "{why}");
        assert!((report.spent - 0.002).abs() < 1e-9, "{}", report.spent);
        // The paid conversation is kept, ungraded, with its cost.
        let role = &report.roles[0];
        let run = &role.runs["openai/fake"][0];
        assert!(run.judge_error.as_deref().unwrap().contains("spend cap"));
        assert_eq!(run.score(), None);
        assert!((run.cost - 0.002).abs() < 1e-9);
        assert!(role.choice.order.is_empty());
        assert!(out.path().join("report.md").is_file());
    }

    #[test]
    fn the_budget_reserves_before_sending_and_settles_after() {
        let budget = Budget::new(1.0);
        // Two concurrent requests: the second still fits under the cap.
        assert!(budget.reserve(0.6));
        assert!(budget.reserve(0.6));
        // A third would start with 1.2 committed: refused.
        assert!(!budget.reserve(0.1));
        assert!(budget.stopped());
        budget.settle(0.6, 0.5);
        assert!(!budget.reserve(0.1), "0.5 spent + 0.6 reserved");
        budget.settle(0.6, 0.5);
        assert!((budget.spent() - 1.0).abs() < 1e-9);
        assert!(!budget.reserve(0.0));
        let fresh = Budget::new(1.0);
        assert!(!fresh.stopped());
    }

    #[test]
    fn a_reservation_is_the_prompt_and_the_whole_completion_cap() {
        let request = Request {
            model: "a/b".into(),
            messages: vec![json!({"role": "user", "content": "x".repeat(4000)})],
            tools: vec![],
            max_tokens: 1000,
            sample: 0,
        };
        assert_eq!(reservation(&request, None, (1.0, 1.0)), 0.0);
        let info = ModelInfo {
            id: "a/b".into(),
            prompt_price: 1e-6,
            completion_price: 1e-5,
            context: 0,
            input_modalities: vec![],
        };
        let usd = reservation(&request, Some(&info), (1.0, 1.0));
        // ~1000 prompt tokens at $1/M and 1000 completion tokens at $10/M.
        assert!((usd - 0.011).abs() < 0.0002, "{usd}");
        // A router's negative sentinel price is unknown: reserve at the
        // worst candidate's prices ($2/M and $20/M), never below zero.
        let router = ModelInfo {
            prompt_price: -1.0,
            completion_price: -1.0,
            ..info
        };
        let usd = reservation(&request, Some(&router), (2e-6, 2e-5));
        assert!((usd - 0.022).abs() < 0.0004, "{usd}");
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
            candidates: Candidates::default(),
            keep: score::DEFAULT_KEEP,
            max_failure_rate: score::DEFAULT_MAX_FAILURE_RATE,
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
        let report = assemble(&plan, results.clone(), "now", &options, 5.0, true);
        assert!(
            report
                .aborted
                .unwrap()
                .contains("after 1 of 2 task runs were graded")
        );
        assert_eq!(
            assemble(&plan, results, "now", &options, 5.0, false).aborted,
            None
        );
        assert_eq!(report.roles.len(), 1);
        assert_eq!(report.roles[0].scores.len(), 1);
        assert_eq!(report.roles[0].judges["openai/a"], "anthropic/j");
    }
}
