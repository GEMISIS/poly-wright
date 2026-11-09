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
//! `gpt-6.1-sol` and `muse-spark-1.3` by default). The turns are pinned to
//! that provider.
//!
//! Two small turns: the first must call a tool, and the second replays it
//! (sealed reasoning included) with the tool's result, which is what proves
//! the history round-trips. Then, for a model that takes pictures, one turn
//! about a red square.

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
        models: vec![format!("{}/{}", live.provider, live.model)],
        blobs,
        effort: Some("low".to_string()),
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

/// Whether `live`'s model takes pictures, as its provider says.
fn takes_pictures(live: &Live, credentials: &dyn CredentialProvider) -> bool {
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
    registry.get(&live.provider).is_some_and(|provider| {
        provider
            .mime(&live.model)
            .accepts(&MimeType::parse("image/png").expect("a type"))
    })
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
    assert_eq!(second.stop, StopReason::EndTurn);
    assert!(
        second
            .items
            .iter()
            .any(|item| matches!(item, TurnItem::Agent { text } if text.contains("12:34"))),
        "the reply uses the tool's result"
    );
    let thinking = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, TurnEvent::ThinkingDelta(_)))
        .count();
    eprintln!("reasoning-summary deltas streamed: {thinking}");

    if !takes_pictures(&live, credentials.as_ref()) {
        eprintln!(
            "{} takes no pictures: the picture turn is skipped",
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
    assert!(
        third.items.iter().any(
            |item| matches!(item, TurnItem::Agent { text } if text.to_lowercase().contains("red"))
        ),
        "the model saw the picture"
    );
}
