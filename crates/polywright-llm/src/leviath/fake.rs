//! A scripted Leviath provider, for the reasoner's tests: each call to
//! `infer_stream` plays the next script, and every request is recorded.

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::Stream;
use leviath_providers::capabilities::ModelMime;
use leviath_providers::files::MediaLimits;
use leviath_providers::provider::{StreamChunk, ToolCallDelta};
use leviath_providers::{
    FinishReason, InferenceRequest, InferenceResponse, ModelCapabilities, ModelPricing, Provider,
    ProviderError, TokenUsage,
};
use leviath_runtime::{ModelDefaults, ProviderRegistry};

/// What one call does.
pub(crate) enum Script {
    /// Refuse before streaming anything.
    Refuse(ProviderError),
    /// Stream these, then end.
    Chunks(Vec<Result<StreamChunk, ProviderError>>),
    /// Stream these, then never end.
    Hang(Vec<StreamChunk>),
}

/// A provider that plays scripts.
pub(crate) struct FakeProvider {
    /// Its registered name.
    name: String,
    /// The models it serves: `(asked, its own id)`.
    serves: Vec<(String, String)>,
    /// What its models take.
    pub(crate) input: Vec<String>,
    /// What its models answer in.
    pub(crate) output: Vec<String>,
    /// Its models' capabilities.
    pub(crate) caps: ModelCapabilities,
    /// What it documents about media.
    pub(crate) limits: MediaLimits,
    /// Whether asking for its capabilities panics.
    pub(crate) panics: bool,
    /// Whether its catalog is still unread.
    pub(crate) unread: AtomicBool,
    /// How long reading its catalog takes, in milliseconds.
    pub(crate) prime_delay_ms: AtomicU64,
    /// How often its catalog was asked for.
    pub(crate) primes: AtomicUsize,
    /// What its models charge, when it says.
    pub(crate) pricing: Option<ModelPricing>,
    /// The calls still to play.
    scripts: Mutex<VecDeque<Script>>,
    /// Every request it was sent.
    requests: Mutex<Vec<InferenceRequest>>,
}

impl FakeProvider {
    /// A text-only provider called `name` serving `models` under their own
    /// names.
    pub(crate) fn new(name: &str, models: &[&str]) -> Self {
        Self {
            name: name.to_string(),
            serves: models
                .iter()
                .map(|model| (model.to_string(), model.to_string()))
                .collect(),
            input: vec!["text/*".to_string()],
            output: vec!["text/*".to_string()],
            caps: ModelCapabilities::default(),
            limits: MediaLimits::NONE,
            panics: false,
            unread: AtomicBool::new(false),
            prime_delay_ms: AtomicU64::new(0),
            primes: AtomicUsize::new(0),
            pricing: None,
            scripts: Mutex::new(VecDeque::new()),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// The same, also serving `asked` as `id`.
    pub(crate) fn serving_as(mut self, asked: &str, id: &str) -> Self {
        self.serves.push((asked.to_string(), id.to_string()));
        self
    }

    /// The same, its models taking `input`.
    pub(crate) fn taking(mut self, input: &[&str]) -> Self {
        self.input = input.iter().map(|pattern| pattern.to_string()).collect();
        self
    }

    /// The same, its models answering in `output`.
    pub(crate) fn answering(mut self, output: &[&str]) -> Self {
        self.output = output.iter().map(|pattern| pattern.to_string()).collect();
        self
    }

    /// Play `script` on the next call.
    pub(crate) fn script(&self, script: Script) {
        self.scripts.lock().unwrap().push_back(script);
    }

    /// Every request sent so far.
    pub(crate) fn requests(&self) -> Vec<InferenceRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Provider for FakeProvider {
    async fn infer(
        &self,
        _request: &InferenceRequest,
    ) -> leviath_providers::Result<InferenceResponse> {
        Err(ProviderError::Other("only streams".to_string()))
    }

    async fn infer_stream(
        &self,
        request: &InferenceRequest,
    ) -> leviath_providers::Result<
        Pin<Box<dyn Stream<Item = leviath_providers::Result<StreamChunk>> + Send>>,
    > {
        self.requests.lock().unwrap().push(request.clone());
        let script = self.scripts.lock().unwrap().pop_front();
        match script.expect("a script for every call") {
            Script::Refuse(error) => Err(error),
            Script::Chunks(chunks) => Ok(Box::pin(futures_util::stream::iter(chunks))),
            Script::Hang(chunks) => {
                let played = futures_util::stream::iter(chunks.into_iter().map(Ok));
                Ok(Box::pin(futures_util::StreamExt::chain(
                    played,
                    futures_util::stream::pending(),
                )))
            }
        }
    }

    async fn count_tokens(&self, text: &str, _model: &str) -> usize {
        text.len()
    }

    fn max_context_tokens(&self, _model: &str) -> usize {
        self.caps.max_context_tokens
    }

    fn pricing(&self, _model: &str) -> Option<ModelPricing> {
        self.pricing
    }

    fn name(&self) -> &str {
        &self.name
    }

    /// Its capabilities for a model it serves (by its own id), and Leviath's
    /// placeholder for any other.
    fn capabilities(&self, model: &str) -> ModelCapabilities {
        assert!(!self.panics, "asked for capabilities");
        match self.serves.iter().any(|(_, id)| id == model) {
            true => self.caps.clone(),
            false => ModelCapabilities::default(),
        }
    }

    fn mime(&self, _model: &str) -> ModelMime {
        let input: Vec<&str> = self.input.iter().map(String::as_str).collect();
        let output: Vec<&str> = self.output.iter().map(String::as_str).collect();
        ModelMime::new(&input, &output)
    }

    /// Nothing while its catalog is unread; its models once it is.
    fn serves_model(&self, model_key: &str) -> Option<String> {
        if self.catalog_unread() {
            return None;
        }
        self.serves
            .iter()
            .find(|(asked, _)| asked == model_key)
            .map(|(_, id)| id.clone())
    }

    fn catalog_unread(&self) -> bool {
        self.unread.load(Ordering::SeqCst)
    }

    /// Reads its catalog, taking as long as it was told to.
    async fn prime_capabilities(&self) -> leviath_providers::Result<()> {
        self.primes.fetch_add(1, Ordering::SeqCst);
        let delay = self.prime_delay_ms.load(Ordering::SeqCst);
        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
        self.unread.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn effort_extra(&self, model: &str, effort: leviath_core::Effort) -> serde_json::Value {
        match model {
            "no-effort" => serde_json::Value::Null,
            _ => serde_json::json!({ "reasoning": { "effort": effort.as_str() } }),
        }
    }

    fn media_limits(&self, _model: &str) -> MediaLimits {
        self.limits
    }
}

/// A registry holding `providers`, under their names.
pub(crate) fn registry(providers: &[Arc<FakeProvider>]) -> ProviderRegistry {
    let mut registry = ProviderRegistry::new();
    for provider in providers {
        registry.register(
            provider.name.clone(),
            Arc::clone(provider) as Arc<dyn Provider>,
        );
    }
    registry
}

/// Defaults naming `order` as the user's provider order.
pub(crate) fn defaults(order: &[&str]) -> ModelDefaults {
    ModelDefaults {
        provider_order: order.iter().map(|name| name.to_string()).collect(),
        ..ModelDefaults::default()
    }
}

/// An empty chunk.
pub(crate) fn chunk() -> StreamChunk {
    StreamChunk {
        delta: String::new(),
        tool_calls: Vec::new(),
        tokens: None,
        finish_reason: None,
        reasoning: None,
        reasoning_delta: None,
        parts: Vec::new(),
    }
}

/// A chunk of reply text.
pub(crate) fn text(delta: &str) -> StreamChunk {
    StreamChunk {
        delta: delta.to_string(),
        ..chunk()
    }
}

/// A chunk of the reasoning summary.
pub(crate) fn thinking(delta: &str) -> StreamChunk {
    StreamChunk {
        reasoning_delta: Some(delta.to_string()),
        ..chunk()
    }
}

/// A chunk carrying the sealed reasoning blob.
pub(crate) fn sealed(blob: &str) -> StreamChunk {
    StreamChunk {
        reasoning: Some(blob.to_string()),
        ..chunk()
    }
}

/// A tool call fragment.
pub(crate) fn call(index: usize, id: Option<&str>, name: Option<&str>, args: &str) -> StreamChunk {
    StreamChunk {
        tool_calls: vec![ToolCallDelta {
            index,
            id: id.map(str::to_string),
            name: name.map(str::to_string),
            arguments_delta: args.to_string(),
            thought_signature: None,
        }],
        ..chunk()
    }
}

/// The last chunk: why it ended, and what it cost.
pub(crate) fn finish(reason: FinishReason, input: usize, output: usize) -> StreamChunk {
    StreamChunk {
        finish_reason: Some(reason),
        tokens: Some(TokenUsage::new(input, 1, 2, output)),
        ..chunk()
    }
}

/// A whole reply of `text`.
pub(crate) fn reply(text_of: &str) -> Script {
    Script::Chunks(vec![
        Ok(text(text_of)),
        Ok(finish(FinishReason::Complete, 10, 5)),
    ])
}
