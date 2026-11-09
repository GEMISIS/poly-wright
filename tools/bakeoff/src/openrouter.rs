//! OpenRouter: chat completions (with `usage.cost`) and the model list.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The API's base URL.
pub const BASE: &str = "https://openrouter.ai/api/v1";

/// The model list's file in `tools/bakeoff`, written by `--refresh-ids`.
pub const IDS_FILE: &str = "openrouter_ids.txt";

/// Sent as `HTTP-Referer`, so the spend shows up under the project.
pub const REFERER: &str = "https://github.com/GEMISIS/poly-wright";

/// Sent as `X-Title`.
pub const TITLE: &str = "PolyWright bake-off";

/// One model OpenRouter serves: its prices and what it reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Its full id.
    pub id: String,
    /// USD per prompt token.
    pub prompt_price: f64,
    /// USD per completion token.
    pub completion_price: f64,
    /// Its context window, in tokens.
    pub context: u64,
    /// Its input modalities (`text`, `image`, ...).
    pub input_modalities: Vec<String>,
}

impl ModelInfo {
    /// Whether it reads images.
    pub fn sees_images(&self) -> bool {
        self.input_modalities.iter().any(|m| m == "image")
    }
}

impl ModelInfo {
    /// Whether both prices are real. OpenRouter lists a router with a
    /// negative sentinel price, which means the price is not known.
    pub fn priced(&self) -> bool {
        self.prompt_price >= 0.0 && self.completion_price >= 0.0
    }
}

/// The highest prompt and completion price among the priced `models`: what
/// to reserve for a model whose own price is unknown.
pub fn worst_prices(models: &std::collections::BTreeMap<String, ModelInfo>) -> (f64, f64) {
    models
        .values()
        .filter(|info| info.priced())
        .fold((0.0, 0.0), |(prompt, completion), info| {
            (
                prompt.max(info.prompt_price),
                completion.max(info.completion_price),
            )
        })
}

/// Every model in a `GET /models` body.
pub fn parse_models(body: &Value) -> Vec<ModelInfo> {
    let price = |model: &Value, key: &str| {
        let value = &model["pricing"][key];
        value
            .as_str()
            .and_then(|s| s.parse().ok())
            .or_else(|| value.as_f64())
            .unwrap_or(0.0)
    };
    body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|model| {
            Some(ModelInfo {
                id: model["id"].as_str()?.to_owned(),
                prompt_price: price(model, "prompt"),
                completion_price: price(model, "completion"),
                context: model["context_length"].as_u64().unwrap_or(0),
                input_modalities: model["architecture"]["input_modalities"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            })
        })
        .collect()
}

/// The ids file's text: a header, then one tab-separated line per model,
/// sorted by id: id, USD per million prompt tokens, per million completion
/// tokens, context, input modalities.
pub fn ids_file_text(models: &[ModelInfo]) -> String {
    let mut sorted: Vec<&ModelInfo> = models.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    let mut text = String::from(
        "# OpenRouter's models, written by `cargo xtask bakeoff --refresh-ids`.\n\
         # id\tusd_per_mtok_prompt\tusd_per_mtok_completion\tcontext\tinput_modalities\n",
    );
    for m in sorted {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            m.id,
            round6(m.prompt_price * 1e6),
            round6(m.completion_price * 1e6),
            m.context,
            m.input_modalities.join(",")
        ));
    }
    text
}

/// `x` to six decimals, without trailing noise.
fn round6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// The models in an ids file's text, by id.
pub fn parse_ids_file(text: &str) -> BTreeMap<String, ModelInfo> {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| {
            let mut cols = line.split('\t');
            let id = cols.next()?.trim().to_owned();
            let num = |s: Option<&str>| s.and_then(|s| s.trim().parse::<f64>().ok());
            let prompt = num(cols.next()).unwrap_or(0.0) / 1e6;
            let completion = num(cols.next()).unwrap_or(0.0) / 1e6;
            let context = num(cols.next()).unwrap_or(0.0) as u64;
            let input_modalities = cols
                .next()
                .unwrap_or("")
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            Some((
                id.clone(),
                ModelInfo {
                    id,
                    prompt_price: prompt,
                    completion_price: completion,
                    context,
                    input_modalities,
                },
            ))
        })
        .collect()
}

/// The ids file at `path`, or an empty map (with a warning) when there is
/// none yet.
pub fn load_ids_file(path: &Path) -> Result<BTreeMap<String, ModelInfo>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(parse_ids_file(&text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!(
                "warning: no {}; run `cargo xtask bakeoff --refresh-ids` for prices",
                path.display()
            );
            Ok(BTreeMap::new())
        }
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// Fetch the public model list (no key needed) and rewrite the ids file in
/// `tool_dir`.
pub async fn refresh_ids(tool_dir: &Path) -> Result<()> {
    let body: Value = reqwest::Client::new()
        .get(format!("{BASE}/models"))
        .header("HTTP-Referer", REFERER)
        .header("X-Title", TITLE)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let models = parse_models(&body);
    if models.is_empty() {
        bail!("OpenRouter's model list came back empty");
    }
    let path = tool_dir.join(IDS_FILE);
    std::fs::write(&path, ids_file_text(&models))?;
    println!("wrote {} models to {}", models.len(), path.display());
    Ok(())
}

/// One chat completion request.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The full model id.
    pub model: String,
    /// The messages, in OpenAI's chat format.
    pub messages: Vec<Value>,
    /// Tools the model may call, in OpenAI's format; none when empty.
    pub tools: Vec<Value>,
    /// The completion's token cap.
    pub max_tokens: u32,
    /// Which repeat (`--runs`) this is. Never sent; it only keys the
    /// cache, so each repeat is a fresh sample rather than a cached copy.
    pub sample: u32,
}

impl Request {
    /// The request body: the messages, tools, token cap and
    /// `usage: {include: true}` for the cost.
    pub fn body(&self) -> Value {
        let mut body = json!({
            "model": self.model,
            "messages": self.messages,
            "max_tokens": self.max_tokens,
            "usage": {"include": true},
        });
        if !self.tools.is_empty() {
            body["tools"] = Value::Array(self.tools.clone());
        }
        body
    }

    /// The parameters besides model and messages, for the cache key.
    pub fn params(&self) -> Value {
        json!({"tools": self.tools, "max_tokens": self.max_tokens, "sample": self.sample})
    }
}

/// What a request came back with. Errors are folded in, never returned:
/// a timeout or an HTTP error is a scored failure, not a crash.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    /// The assistant's text.
    pub content: String,
    /// Its tool calls, as OpenRouter sent them.
    #[serde(default)]
    pub tool_calls: Vec<Value>,
    /// Why it stopped (`stop`, `length`, `tool_calls`, `content_filter`).
    #[serde(default)]
    pub finish_reason: String,
    /// Prompt tokens.
    #[serde(default)]
    pub prompt_tokens: u64,
    /// Completion tokens (reasoning included).
    #[serde(default)]
    pub completion_tokens: u64,
    /// What it cost, in USD (`usage.cost`).
    #[serde(default)]
    pub cost: f64,
    /// Wall-clock from send to the whole body, in milliseconds.
    #[serde(default)]
    pub latency_ms: u64,
    /// What went wrong, when something did.
    #[serde(default)]
    pub error: Option<String>,
    /// Whether it came from the cache (its cost was not spent again).
    #[serde(default, skip_serializing)]
    pub cached: bool,
    /// The model that answered, as the response's `model` field names it:
    /// a router answers with the model it chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Reply {
    /// A failed request.
    pub fn failed(error: impl Into<String>, latency_ms: u64) -> Self {
        Self {
            error: Some(error.into()),
            latency_ms,
            ..Self::default()
        }
    }

    /// Why it counts as a failure, if it does: an error, a refusal, or no
    /// answer at all.
    pub fn failure(&self) -> Option<String> {
        if let Some(error) = &self.error {
            return Some(error.clone());
        }
        if self.finish_reason == "content_filter" {
            return Some("refused (content_filter)".to_owned());
        }
        if self.content.trim().is_empty() && self.tool_calls.is_empty() {
            return Some(format!(
                "empty answer (finish_reason {})",
                self.finish_reason
            ));
        }
        None
    }
}

/// A completion body as a [`Reply`].
pub fn parse_reply(body: &Value, latency_ms: u64) -> Reply {
    if let Some(error) = body.get("error") {
        let message = error["message"].as_str().unwrap_or("unknown error");
        return Reply::failed(format!("API error: {message}"), latency_ms);
    }
    let choice = &body["choices"][0];
    let message = &choice["message"];
    let usage = &body["usage"];
    Reply {
        content: message["content"].as_str().unwrap_or_default().to_owned(),
        tool_calls: message["tool_calls"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        finish_reason: choice["finish_reason"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        prompt_tokens: usage["prompt_tokens"].as_u64().unwrap_or(0),
        completion_tokens: usage["completion_tokens"].as_u64().unwrap_or(0),
        cost: usage["cost"].as_f64().unwrap_or(0.0),
        latency_ms,
        error: None,
        cached: false,
        model: body["model"].as_str().map(str::to_owned),
    }
}

/// An authenticated OpenRouter client.
#[derive(Debug, Clone)]
pub struct Client {
    /// The HTTP client.
    http: reqwest::Client,
    /// The API key.
    key: String,
    /// The per-request timeout.
    timeout: Duration,
    /// The API's base URL ([`BASE`], or a stand-in under test).
    base: String,
}

impl Client {
    /// A client with `key` and a per-request `timeout`.
    pub fn new(key: String, timeout: Duration) -> Result<Self> {
        Self::with_base(key, timeout, BASE)
    }

    /// A client of the API at `base` instead of OpenRouter's.
    pub fn with_base(key: String, timeout: Duration, base: &str) -> Result<Self> {
        let http = reqwest::Client::builder().build()?;
        Ok(Self {
            http,
            key,
            timeout,
            base: base.trim_end_matches('/').to_owned(),
        })
    }

    /// Send `request` and wait for the whole answer.
    pub async fn chat(&self, request: &Request) -> Reply {
        let started = Instant::now();
        let sent = self
            .http
            .post(format!("{}/chat/completions", self.base))
            .bearer_auth(&self.key)
            .header("HTTP-Referer", REFERER)
            .header("X-Title", TITLE)
            .json(&request.body())
            .timeout(self.timeout)
            .send()
            .await;
        let elapsed = |started: Instant| started.elapsed().as_millis() as u64;
        let response = match sent {
            Ok(response) => response,
            Err(error) if error.is_timeout() => {
                return Reply::failed("timed out", elapsed(started));
            }
            Err(error) => return Reply::failed(format!("request failed: {error}"), 0),
        };
        let status = response.status();
        let text = match response.text().await {
            Ok(text) => text,
            Err(error) if error.is_timeout() => {
                return Reply::failed("timed out", elapsed(started));
            }
            Err(error) => return Reply::failed(format!("reading the body: {error}"), 0),
        };
        let latency = elapsed(started);
        match serde_json::from_str::<Value>(&text) {
            Ok(body) if status.is_success() || body.get("error").is_some() => {
                parse_reply(&body, latency)
            }
            _ => Reply::failed(format!("HTTP {status}: {}", snippet(&text)), latency),
        }
    }
}

/// The first 200 characters of `text`.
fn snippet(text: &str) -> String {
    text.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_round_trip_through_the_ids_file() {
        let body = json!({"data": [
            {"id": "z/b", "pricing": {"prompt": "0.000002", "completion": "0.00001"},
             "context_length": 1000, "architecture": {"input_modalities": ["text", "image"]}},
            {"id": "a/a", "pricing": {"prompt": "0", "completion": "0"},
             "architecture": {"input_modalities": ["text"]}},
            {"no": "id"}
        ]});
        let models = parse_models(&body);
        assert_eq!(models.len(), 2);
        let text = ids_file_text(&models);
        let first = text.lines().find(|l| !l.starts_with('#')).unwrap();
        assert!(first.starts_with("a/a\t"), "{text}");
        let back = parse_ids_file(&text);
        let b = &back["z/b"];
        assert!((b.prompt_price - 0.000002).abs() < 1e-12);
        assert!((b.completion_price - 0.00001).abs() < 1e-12);
        assert_eq!(b.context, 1000);
        assert!(b.sees_images());
        assert!(!back["a/a"].sees_images());
    }

    #[test]
    fn a_negative_price_is_unknown_and_the_worst_price_skips_it() {
        let body = json!({"data": [
            {"id": "openrouter/auto", "pricing": {"prompt": "-1", "completion": "-1"}},
            {"id": "a/cheap", "pricing": {"prompt": "0.000001", "completion": "0.000002"}},
            {"id": "a/dear", "pricing": {"prompt": "0.000005", "completion": "0.00001"}}
        ]});
        let models = parse_models(&body);
        let text = ids_file_text(&models);
        let back = parse_ids_file(&text);
        assert!(!back["openrouter/auto"].priced());
        assert!(back["a/cheap"].priced());
        let (prompt, completion) = worst_prices(&back);
        assert!((prompt - 0.000005).abs() < 1e-12, "{prompt}");
        assert!((completion - 0.00001).abs() < 1e-12, "{completion}");
        assert_eq!(worst_prices(&Default::default()), (0.0, 0.0));
    }

    #[test]
    fn the_body_asks_for_usage_and_carries_tools() {
        let mut request = Request {
            model: "a/b".into(),
            messages: vec![json!({"role": "user", "content": "hi"})],
            tools: vec![],
            max_tokens: 10,
            sample: 0,
        };
        assert_eq!(request.body()["usage"]["include"], true);
        assert!(request.body().get("tools").is_none());
        request.tools.push(json!({"type": "function"}));
        assert_eq!(request.body()["tools"][0]["type"], "function");
    }

    #[test]
    fn replies_errors_and_refusals() {
        let body = json!({
            "choices": [{"finish_reason": "stop", "message": {"content": "ok"}}],
            "usage": {"prompt_tokens": 5, "completion_tokens": 7, "cost": 0.25}
        });
        let reply = parse_reply(&body, 1200);
        assert_eq!(reply.content, "ok");
        assert_eq!(reply.completion_tokens, 7);
        assert!((reply.cost - 0.25).abs() < 1e-12);
        assert_eq!(reply.failure(), None);
        assert_eq!(reply.model, None);
        let routed = parse_reply(
            &json!({"model": "anthropic/claude-opus-5.5",
                "choices": [{"finish_reason": "stop", "message": {"content": "ok"}}]}),
            1,
        );
        assert_eq!(routed.model.as_deref(), Some("anthropic/claude-opus-5.5"));

        let error = parse_reply(&json!({"error": {"message": "no credits"}}), 3);
        assert!(error.failure().unwrap().contains("no credits"));

        let refused = parse_reply(
            &json!({"choices": [{"finish_reason": "content_filter", "message": {"content": "x"}}]}),
            1,
        );
        assert!(refused.failure().unwrap().contains("refused"));
        let empty = parse_reply(
            &json!({"choices": [{"finish_reason": "length", "message": {}}]}),
            1,
        );
        assert!(empty.failure().unwrap().contains("empty"));
    }
}
