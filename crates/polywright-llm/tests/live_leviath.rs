//! Real turns on Leviath's providers, in process. Opt in, and never part of
//! the normal suite or the coverage gate.
//!
//! It reads credentials only from a throwaway Leviath home (`LEVIATH_HOME`
//! under `/tmp/pwl.`), never the environment, the OS keychain or the user's
//! own `~/.leviath`, and it refuses to run with any `*_API_KEY` or `*_TOKEN`
//! in its environment. Set the home up first, for example:
//!
//! ```text
//! export LEVIATH_HOME=$(mktemp -d /tmp/pwl.XXXX)
//! mkdir -p $LEVIATH_HOME/.leviath
//! printf 'openrouter_api_key = "sk-or-..."\n' > $LEVIATH_HOME/.leviath/config.toml
//! # or, for ChatGPT: LEVIATH_HOME=$LEVIATH_HOME lev auth login codex
//! #   and `[providers] codex_enabled = true` in that config.toml
//! POLYWRIGHT_LIVE_LEVIATH=1 POLYWRIGHT_LIVE_PROVIDER=openrouter \
//!   cargo test -p polywright-llm --test live_leviath -- --ignored --nocapture
//! ```
//!
//! `POLYWRIGHT_LIVE_PROVIDER` is `openrouter`, `codex` or `meta`, and
//! `POLYWRIGHT_LIVE_MODEL` overrides its model (`claude-sonnet-5.5`,
//! `gpt-6.1-sol` and `muse-spark-1.3` by default). The turns name the model
//! bare, as the app does, so the home should hold only that provider's key.
//!
//! Two small turns: the first must call a tool, and the second replays it
//! (sealed reasoning included) with the tool's result, which is what proves
//! the history round-trips. Then, for a model that takes pictures, one turn
//! about a red square.
//!
//! Also: `POLYWRIGHT_LIVE_EFFORT` (`low` by default, the app's own default;
//! `medium`, ...) is the reasoning effort the turns ask for, and each turn
//! prints how many reasoning-summary deltas streamed, whether a sealed
//! reasoning blob came back, and whether each tool call carries a thought
//! signature. `POLYWRIGHT_LIVE_STRICT_PICTURES=1` turns a skipped picture
//! turn into a failure, except for the models named in
//! `POLYWRIGHT_LIVE_TEXT_ONLY` (comma separated bare names that really take
//! no pictures).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use leviath_core::mime::{Blob, MimeRegistry, MimeType, Part};
use polywright_backend::{
    BlobSource, CancelToken, CredentialProvider, Reasoner, StopReason, ToolSpec, TurnEvent,
    TurnItem, TurnRequest, TurnSink,
};
use polywright_llm::{CredsScope, LayeredCredentials, LeviathReasoner};

/// The provider to test, its model, and the Leviath data folder to read.
struct Live {
    provider: String,
    model: String,
    data_dir: PathBuf,
    /// The reasoning effort the turns ask for.
    effort: String,
    /// Whether a skipped picture turn fails the run.
    strict_pictures: bool,
    /// Models that really take no pictures, and so may skip it.
    text_only: Vec<String>,
}

/// What this run is to test, or why it is skipped.
fn live() -> Result<Live, String> {
    if std::env::var("POLYWRIGHT_LIVE_LEVIATH").as_deref() != Ok("1") {
        return Err("set POLYWRIGHT_LIVE_LEVIATH=1".to_string());
    }
    let home = std::env::var("LEVIATH_HOME").map_err(|_| "set LEVIATH_HOME".to_string())?;
    if !(home.starts_with("/tmp/pwl.") || home.starts_with("/private/tmp/pwl.")) {
        return Err(format!(
            "refusing a Leviath home that is not a throwaway /tmp/pwl.* directory: {home}"
        ));
    }
    let secrets: Vec<String> = std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| name.ends_with("_API_KEY") || name.ends_with("_TOKEN"))
        .collect();
    if !secrets.is_empty() {
        return Err(format!(
            "refusing to run with secrets in the environment: unset {secrets:?}"
        ));
    }
    let provider =
        std::env::var("POLYWRIGHT_LIVE_PROVIDER").unwrap_or_else(|_| "openrouter".to_string());
    let default_model = match provider.as_str() {
        "openrouter" => "claude-sonnet-5.5",
        "codex" => "gpt-6.1-sol",
        "meta" => "muse-spark-1.3",
        other => {
            return Err(format!(
                "POLYWRIGHT_LIVE_PROVIDER={other} is not one I test"
            ));
        }
    };
    let model =
        std::env::var("POLYWRIGHT_LIVE_MODEL").unwrap_or_else(|_| default_model.to_string());
    Ok(Live {
        provider,
        model,
        data_dir: PathBuf::from(home).join(".leviath"),
        effort: std::env::var("POLYWRIGHT_LIVE_EFFORT").unwrap_or_else(|_| "low".to_string()),
        strict_pictures: std::env::var("POLYWRIGHT_LIVE_STRICT_PICTURES").as_deref() == Ok("1"),
        text_only: std::env::var("POLYWRIGHT_LIVE_TEXT_ONLY")
            .unwrap_or_default()
            .split(',')
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect(),
    })
}

/// The credentials: the throwaway home's Leviath settings, an in-memory
/// store for PolyWright's own items, no environment and no keychain.
fn credentials(live: &Live) -> Arc<dyn CredentialProvider> {
    let store: Arc<keyring_core::CredentialStore> =
        keyring_core::mock::Store::new().expect("an in-memory store");
    Arc::new(LayeredCredentials::new(
        CredsScope {
            leviath_data_dir: Some(live.data_dir.clone()),
            env: false,
            own_service: "dev.polywright.app.live-test".to_string(),
        },
        Box::new(move || Ok(Arc::clone(&store))),
        Box::new(|_| None),
        None,
    ))
}

fn turn(live: &Live, history: Vec<TurnItem>, blobs: BlobSource) -> TurnRequest {
    TurnRequest {
        instructions: "You are a terse test agent. Follow the user's instruction exactly."
            .to_string(),
        context: Vec::new(),
        history,
        tools: vec![ToolSpec {
            name: "get_time".to_string(),
            description: "The current time, as HH:MM.".to_string(),
            parameters: serde_json::json!({ "type": "object", "properties": {} }),
        }],
        // A bare name, as the app sends it: Leviath's resolver then names the
        // provider's own id for it (OpenRouter's `anthropic/claude-sonnet-5.5`),
        // which is what the model's capabilities and mime are filed under. A
        // pinned `provider/model` keeps the bare name, and Leviath answers
        // text-only for it. The throwaway home holds one provider's key.
        models: vec![live.model.clone()],
        blobs,
        effort: Some(live.effort.clone()),
        max_output_tokens: Some(2048),
        cancel: CancelToken::new(),
    }
}

/// A 64-pixel red square, as a PNG.
fn red_square() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([220, 20, 20, 255]))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("a PNG");
    bytes
}

/// How long to wait for a provider's model list, generously: the product
/// primes within seconds, a test can afford to wait for the answer.
const PRIME: std::time::Duration = std::time::Duration::from_secs(20);

/// Whether `live`'s model takes pictures, as its provider says once built
/// the way the reasoner builds it: Leviath's capability cache loaded, and the
/// provider's catalog primed before the model is asked about.
async fn takes_pictures(live: &Live, credentials: &dyn CredentialProvider) -> bool {
    let secrets = credentials.secrets().expect("the credentials");
    let creds: Vec<leviath_runtime::ProviderCreds> = secrets
        .entries
        .iter()
        .map(|entry| leviath_runtime::ProviderCreds {
            name: entry.provider.clone(),
            api_key: entry.api_key.as_ref().map(|key| key.expose().to_string()),
            base_url: entry.base_url.clone(),
            model_capabilities: Default::default(),
            request_timeout_secs: None,
            rate_limit: None,
            options: entry.options.clone().into_iter().collect(),
        })
        .collect();
    let registry = leviath_runtime::build_provider_registry(&creds).expect("a registry");
    if let Some(cache) = &secrets.capability_cache {
        registry.load_capability_cache(cache);
    }
    let primed = registry
        .prime_named(PRIME, std::slice::from_ref(&live.provider))
        .await;
    eprintln!("catalog primed over the network: {primed:?}");
    let Some(provider) = registry.get(&live.provider) else {
        return false;
    };
    let png = MimeType::parse("image/png").expect("a type");
    let bare = provider.mime(&live.model).accepts(&png);
    let resolved = provider.serves_model(&live.model);
    let listed = resolved
        .as_deref()
        .map(|id| provider.mime(id).accepts(&png));
    eprintln!(
        "mime by the bare name {}: {bare}; the catalog resolves it to {resolved:?}, whose mime takes pictures: {listed:?}",
        live.model
    );
    // The turn names the model bare and the resolver hands the request the
    // provider's own id, so that is the id to ask about.
    let takes = listed.unwrap_or(bare);
    if let Some(effort) = leviath_core::Effort::parse(&live.effort) {
        let id = resolved.as_deref().unwrap_or(&live.model);
        eprintln!(
            "the effort {} goes to the wire as: {}",
            live.effort,
            provider.effort_extra(id, effort)
        );
    }
    eprintln!("{}/{} takes pictures: {takes}", live.provider, live.model);
    takes
}

/// A summary of what the events of one turn say about reasoning.
fn reasoning_report(label: &str, items: &[TurnItem], deltas: usize) {
    let blob: Option<usize> = items.iter().find_map(|item| match item {
        TurnItem::Reasoning { blob } => Some(blob.len()),
        _ => None,
    });
    let signatures: Vec<usize> = items
        .iter()
        .filter_map(|item| match item {
            TurnItem::ToolCall {
                thought_signature, ..
            } => Some(thought_signature.as_ref().map_or(0, String::len)),
            _ => None,
        })
        .collect();
    eprintln!(
        "{label}: ThinkingDelta events {deltas}, reasoning blob length {blob:?}, \
         tool-call thought_signature present {:?} (lengths {signatures:?})",
        signatures.iter().map(|len| *len > 0).collect::<Vec<_>>()
    );
}

/// How many reasoning-summary deltas `events` holds.
fn deltas(events: &Mutex<Vec<TurnEvent>>) -> usize {
    events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, TurnEvent::ThinkingDelta(_)))
        .count()
}

#[tokio::test]
#[ignore = "talks to a real provider: see the module docs"]
async fn a_real_tool_turn_its_replay_and_a_picture() {
    let live = match live() {
        Ok(live) => live,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    let credentials = credentials(&live);
    let reasoner = LeviathReasoner::new(Arc::clone(&credentials));
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    let sink: TurnSink = Arc::new(move |event| seen.lock().unwrap().push(event));

    let mut history = vec![TurnItem::user(
        "Call the get_time tool once. Do not answer until you have its result.",
    )];
    let first = reasoner
        .turn(
            turn(&live, history.clone(), BlobSource::default()),
            Arc::clone(&sink),
        )
        .await
        .expect("the first turn");
    eprintln!("first turn: {first:#?}");
    let first_deltas = deltas(&events);
    reasoning_report("first turn", &first.items, first_deltas);
    let google = live.model.starts_with("gemini");
    let blob_len = first.items.iter().find_map(|item| match item {
        TurnItem::Reasoning { blob } => Some(blob.len()),
        _ => None,
    });
    if google {
        // Leviath replays Gemini's thinking through the sealed reasoning
        // blob rather than a per-call signature: a blob on turn one must
        // survive the replay turn below.
        match blob_len {
            Some(len) => eprintln!("{} sealed a reasoning blob of {len} bytes", live.model),
            None => eprintln!(
                "WARN: {} returned no reasoning blob at effort {}",
                live.model, live.effort
            ),
        }
        assert!(
            blob_len.is_some() || live.effort == "low",
            "Gemini at effort {} returns reasoning details",
            live.effort
        );
    }
    assert_eq!(first.stop, StopReason::ToolUse);
    let call = first
        .items
        .iter()
        .find_map(|item| match item {
            TurnItem::ToolCall { id, name, .. } if name == "get_time" => Some(id.clone()),
            _ => None,
        })
        .expect("a get_time call");
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, TurnEvent::ToolCallStarted { name, .. } if name == "get_time"))
    );

    history.extend(first.items);
    history.push(TurnItem::ToolResult {
        id: call,
        output: "12:34".to_string(),
        is_error: false,
    });
    let second = reasoner
        .turn(
            turn(&live, history, BlobSource::default()),
            Arc::clone(&sink),
        )
        .await
        .expect("the replayed turn");
    eprintln!("second turn: {second:#?}");
    if google && blob_len.is_some() {
        eprintln!("replay with the reasoning blob accepted by {}", live.model);
    }
    assert_eq!(second.stop, StopReason::EndTurn);
    assert!(
        second
            .items
            .iter()
            .any(|item| matches!(item, TurnItem::Agent { text } if text.contains("12:34"))),
        "the reply uses the tool's result"
    );
    reasoning_report("replay turn", &second.items, deltas(&events) - first_deltas);
    eprintln!(
        "reasoning-summary deltas streamed in all: {}",
        deltas(&events)
    );

    if !takes_pictures(&live, credentials.as_ref()).await {
        eprintln!(
            "{} takes no pictures: the picture turn is skipped",
            live.model
        );
        assert!(
            !live.strict_pictures || live.text_only.contains(&live.model),
            "STRICT: {} was skipped for pictures; name it in POLYWRIGHT_LIVE_TEXT_ONLY if it \
             really takes none",
            live.model
        );
        return;
    }
    let bytes = red_square();
    let blob = Blob::new(MimeType::parse("image/png").expect("a type"), bytes.clone())
        .named("square.png")
        .describe(&MimeRegistry::builtin());
    let sha = blob.sha256.clone();
    let blobs = BlobSource::new(move |asked| (asked.sha256 == sha).then(|| Arc::from(&bytes[..])));
    let picture = vec![TurnItem::User {
        text: "What single colour fills this picture? Answer with one word.".to_string(),
        parts: vec![Part::stored(blob).named("square.png")],
    }];
    let third = reasoner
        .turn(turn(&live, picture, blobs), sink)
        .await
        .expect("the picture turn");
    eprintln!("picture turn: {third:#?}");
    reasoning_report("picture turn", &third.items, 0);
    assert!(
        third.items.iter().any(
            |item| matches!(item, TurnItem::Agent { text } if text.to_lowercase().contains("red"))
        ),
        "the model saw the picture"
    );
}
