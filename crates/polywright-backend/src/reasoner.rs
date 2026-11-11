//! Reasoners: where the Project Agent's turns run (Meta's Model API, at first).
//!
//! A turn's context is a list of Leviath [`Region`]s, laid out the way a
//! Leviath run lays out its own: each region is labelled with its name, the
//! stable ones go first so providers can cache the prefix, and the stored
//! parts they hold (pictures, clips, documents, by [`BlobRef`]) travel beside
//! the text. A request names bytes only by reference; the reasoner asks the
//! request's [`BlobSource`] for them right before it sends, and sends each
//! one natively or as its stand-in text, depending on what the model takes.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use leviath_core::mime::{BlobRef, Part};
use leviath_core::region::{EntryContent, Region, RegionKind, Volatility};
use leviath_core::tool_routing::{self, ResultSink, Stored};
use polywright_core::spend::CallSpend;
use serde::{Deserialize, Serialize};

use crate::BoxFuture;

/// A pinned region (never evicted) of `name` holding `text` as one entry,
/// within `budget` tokens. `volatility` says how much it moves between
/// turns, which decides where it goes: stable ones first. Text larger than
/// the budget keeps its start, cut and marked by Leviath's own fallback for
/// a write that does not fit ([`tool_routing::store_result`]).
pub fn pinned_region(name: &str, volatility: Volatility, budget: usize, text: String) -> Region {
    let mut region = Region::new(name.to_string(), RegionKind::Pinned, budget);
    region.volatility = volatility;
    let content = EntryContent::from(text);
    let tokens = content.tokens(None);
    tool_routing::store_result(&mut region, content, tokens);
    region
}

/// A keyed region (Leviath's `keyed` kind) of `name`, shown to the model
/// under its heading with `description`: one entry per key, a write under a
/// key replacing what it held, and the least recently written entries
/// evicted, never a sticky one, once it would hold more than `budget` tokens
/// or `max_entries` entries.
pub fn keyed_region(
    name: &str,
    description: &str,
    volatility: Volatility,
    budget: usize,
    max_entries: Option<usize>,
) -> Region {
    let mut region = Region::new(
        name.to_string(),
        RegionKind::HashMap { max_entries },
        budget,
    );
    region.volatility = volatility;
    region.description = Some(description.to_string());
    region.describe_in_prompt = true;
    region
}

/// Write `content` under `key` in the keyed `region`, as its most recently
/// written entry, the region evicting what it must to make room. Content
/// larger than the room it can make is cut, then left as a marker, by
/// Leviath's own fallback ([`tool_routing::store_result`]); what became of
/// it is returned.
pub fn put(region: &mut Region, key: &str, content: EntryContent) -> Stored {
    let tokens = content.tokens(None);
    tool_routing::store_result(&mut Keyed { region, key }, content, tokens)
}

/// Route a tool's result, `content`, into the keyed `region` under `key`,
/// the way a Leviath run routes one ([`tool_routing::route_into`]), and
/// return the pointer to leave in the conversation in its place. `None`
/// when the region could not take even a cut copy: it is then left as it
/// was, and the result stays in the conversation.
pub fn route(region: &mut Region, key: &str, content: EntryContent) -> Option<String> {
    let before = region.clone();
    let tokens = content.tokens(None);
    let routed = tool_routing::route_into(
        &mut Keyed { region, key },
        &before.name,
        content,
        tokens,
        false,
    );
    if routed.stored == Stored::Dropped {
        *region = before;
        return None;
    }
    Some(routed.pointer)
}

/// Writes under one key of a keyed region, for Leviath's tool routing: each
/// replaces what the key held, and the region evicts its least recently
/// written entries, never a sticky one, to make room.
struct Keyed<'a> {
    region: &'a mut Region,
    key: &'a str,
}

impl ResultSink for Keyed<'_> {
    fn put(&mut self, content: EntryContent, tokens: usize) -> leviath_core::Result<()> {
        self.region
            .upsert_by_key(self.key, content, tokens)
            .map_err(leviath_core::Error::Other)
    }

    /// The whole budget, but for what the other sticky entries hold: the
    /// rest can be evicted.
    fn room(&self) -> usize {
        let held: usize = self
            .region
            .content
            .iter()
            .filter(|entry| entry.sticky && entry.key.as_deref() != Some(self.key))
            .map(|entry| entry.tokens)
            .sum();
        self.region.max_tokens.saturating_sub(held)
    }
}

/// The text `region` reads as: its entries in order, each stored part as
/// its stand-in.
pub fn region_text(region: &Region) -> String {
    let entries: Vec<&str> = region
        .content
        .iter()
        .map(|entry| entry.content.as_str())
        .collect();
    entries.join("\n\n")
}

/// Fetches the bytes a stored part's reference names, or `None` when they
/// can't be found.
pub type FetchBlob = dyn Fn(&BlobRef) -> Option<Arc<[u8]>> + Send + Sync;

/// Where a request's stored parts get their bytes: the project's blob cache,
/// or the project file a part was recorded from. Asked on the blocking pool
/// right before a request is sent, never while one is built, so a transcript
/// or a request in memory holds references only.
#[derive(Clone)]
pub struct BlobSource(Arc<FetchBlob>);

impl BlobSource {
    /// A source that fetches with `fetch`.
    pub fn new(fetch: impl Fn(&BlobRef) -> Option<Arc<[u8]>> + Send + Sync + 'static) -> Self {
        Self(Arc::new(fetch))
    }

    /// The bytes `blob` names, or `None` when they can't be found.
    pub fn fetch(&self, blob: &BlobRef) -> Option<Arc<[u8]>> {
        (self.0)(blob)
    }
}

impl Default for BlobSource {
    /// A source with no bytes: every stored part is sent as its stand-in.
    fn default() -> Self {
        Self::new(|_| None)
    }
}

impl std::fmt::Debug for BlobSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlobSource")
    }
}

/// A tool the model may call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSpec {
    /// The tool's name; see [`crate::tools`].
    pub name: String,
    /// What it does, for the model.
    pub description: String,
    /// Its arguments, as a JSON Schema object.
    pub parameters: serde_json::Value,
}

/// One item of a conversation's model history. Serializable, so a transcript
/// can store it verbatim and replay it unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum TurnItem {
    /// The user said this.
    User {
        /// The text.
        text: String,
        /// What they attached to it, such as pictures, by reference: the
        /// bytes stay in the project's blob cache.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        parts: Vec<Part>,
    },
    /// The agent said this.
    Agent {
        /// The text.
        text: String,
    },
    /// The agent called a tool.
    ToolCall {
        /// The provider's id for the call.
        id: String,
        /// The tool.
        name: String,
        /// Its arguments.
        arguments: serde_json::Value,
        /// The provider's opaque signature for the call, to hand back with
        /// it on the next turn: a Gemini model refuses a replayed call
        /// without the one it issued. `None` for every other provider.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thought_signature: Option<String>,
    },
    /// A tool's result, sent back to the agent.
    ToolResult {
        /// The call it answers.
        id: String,
        /// What the tool returned.
        output: String,
        /// Whether the tool failed.
        is_error: bool,
    },
    /// A provider item to replay exactly as received, such as a sealed
    /// reasoning item. Never edited: histories are append-only.
    Opaque {
        /// The item, verbatim.
        item: serde_json::Value,
    },
    /// A sealed reasoning blob to hand back to the provider that made it on
    /// the next turn, so its thinking carries across turns. Never edited.
    #[serde(rename = "reasoning")]
    Reasoning {
        /// The blob, verbatim.
        blob: String,
    },
}

impl TurnItem {
    /// The user said `text`, with nothing attached.
    pub fn user(text: impl Into<String>) -> Self {
        Self::User {
            text: text.into(),
            parts: Vec::new(),
        }
    }
}

/// A signal to stop a turn, shared between the caller and the reasoner.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A token that is not cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the turn to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the turn was asked to stop.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl PartialEq for CancelToken {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CancelToken {}

/// Everything a reasoner needs for one turn.
#[derive(Debug, Clone)]
pub struct TurnRequest {
    /// The agent's instructions: the same on every turn.
    pub instructions: String,
    /// Context, as regions (see [`pinned_region`] and [`keyed_region`]),
    /// sent most stable first whatever their order here.
    pub context: Vec<Region>,
    /// The conversation so far, oldest first, ending with the newest input.
    pub history: Vec<TurnItem>,
    /// The tools the agent may call.
    pub tools: Vec<ToolSpec>,
    /// The models to try, best first, each bare (`claude-sonnet-5.5`) or
    /// pinned to a provider (`openrouter/claude-sonnet-5.5`). What each one
    /// takes, and so whether a stored part goes as its bytes or as its
    /// stand-in, is the serving provider's to say.
    pub models: Vec<String>,
    /// Where stored parts' bytes come from.
    pub blobs: BlobSource,
    /// The reasoning effort, such as `low`.
    pub effort: Option<String>,
    /// A cap on the reply's length.
    pub max_output_tokens: Option<u32>,
    /// Stops the turn when cancelled.
    pub cancel: CancelToken,
}

/// Something that happened during a turn, streamed as it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEvent {
    /// More reply text.
    TextDelta(String),
    /// More of the reasoning summary.
    ThinkingDelta(String),
    /// The agent began calling a tool.
    ToolCallStarted {
        /// The provider's id for the call.
        id: String,
        /// The tool.
        name: String,
    },
}

/// Where a reasoner streams a turn's events, from any thread.
pub type TurnSink = Arc<dyn Fn(TurnEvent) + Send + Sync>;

/// Why a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    /// The agent finished its reply.
    EndTurn,
    /// The agent called tools and waits for their results.
    ToolUse,
    /// The reply hit the length cap.
    MaxTokens,
    /// The provider declined the request.
    Refusal,
    /// The caller cancelled it.
    Cancelled,
}

/// What a turn's calls to providers used and cost.
///
/// The live run of 2026-11-11 billed 22 of PolyWright's own turns that no
/// total showed, because a turn carried its token counts and nothing else.
/// So a turn carries what its calls cost too, as the reasoner priced them.
/// A call is counted once its request reached a provider, whether it
/// answered, failed or was stopped; one that never left (no key, no model,
/// stopped before it was sent) is no call. What they cost is a
/// [`CallSpend`], the one sum every cost is kept in: what was priced and,
/// apart, whether some call was not, so a call nothing priced makes the
/// whole a floor and never erases what the others cost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Usage {
    /// What its calls cost, and how many reached a provider.
    pub spent: CallSpend,
    /// Tokens read: fresh, read from the cache and written to it.
    pub input_tokens: u64,
    /// Tokens written.
    pub output_tokens: u64,
    /// Of the tokens read, those served from the provider's cache.
    pub cached_tokens: u64,
    /// Of the tokens read, those written into the provider's cache.
    pub cache_write_tokens: u64,
}

impl Usage {
    /// This and `other` together: every count added, and their costs by
    /// [`CallSpend::and`].
    pub fn and(self, other: Usage) -> Usage {
        Usage {
            spent: self.spent.and(other.spent),
            input_tokens: self.input_tokens.saturating_add(other.input_tokens),
            output_tokens: self.output_tokens.saturating_add(other.output_tokens),
            cached_tokens: self.cached_tokens.saturating_add(other.cached_tokens),
            cache_write_tokens: self
                .cache_write_tokens
                .saturating_add(other.cache_write_tokens),
        }
    }
}

/// A finished turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnOutcome {
    /// Everything the agent produced this turn, in order: opaque reasoning
    /// items, text, and tool calls. Append these to the history unchanged.
    pub items: Vec<TurnItem>,
    /// Why it ended.
    pub stop: StopReason,
    /// What it used and cost.
    pub usage: Usage,
}

/// What [`ReasonerError::NoCredentials`] says when no provider holds a key
/// or a sign-in at all: the words that say how to connect one are the
/// caller's to add, from the providers the UI shows.
pub const NOT_CONNECTED: &str = "no model provider is connected";

/// Why a turn failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReasonerError {
    /// No API key is configured.
    #[error("no API key: {0}")]
    NoCredentials(String),
    /// The provider rejected the key.
    #[error("the API key was rejected: {0}")]
    Unauthorized(String),
    /// The provider is rate-limiting; try again later.
    #[error("rate limited: {0}")]
    RateLimited(String),
    /// The connection failed.
    #[error("could not reach the model: {0}")]
    Transport(String),
    /// The provider answered with something this client does not understand.
    #[error("unexpected response from the model: {0}")]
    Protocol(String),
    /// No provider is available to run the turn: none is connected, or every
    /// connected one failed to start.
    #[error("no model provider is available: {0}")]
    Unavailable(String),
    /// A provider is connected but has no model to run the turn on.
    #[error("no model is available: {0}")]
    NoModel(String),
    /// PolyWright hit a bug making the call, which it contained: what the
    /// panic said.
    #[error("PolyWright hit a bug: {0}")]
    Bug(String),
}

/// A turn that failed, with what its calls were billed before it did: a
/// route that reached a provider and then failed was billed all the same,
/// so a failed turn's cost is counted like any other's.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{error}")]
pub struct TurnFailure {
    /// Why it failed.
    pub error: ReasonerError,
    /// What its calls used before it failed; no call when none reached a
    /// provider.
    pub usage: Usage,
}

impl From<ReasonerError> for TurnFailure {
    /// A failure before any call reached a provider.
    fn from(error: ReasonerError) -> Self {
        Self {
            error,
            usage: Usage::default(),
        }
    }
}

/// Runs the Project Agent's turns.
pub trait Reasoner: Send + Sync {
    /// Run one turn, streaming its events to `sink`, and resolve with the
    /// finished turn, or why it failed and what it was billed meanwhile.
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, TurnFailure>>;

    /// Forget any credential kept between turns, so the next turn reads it
    /// from the credential store again. Called after the user stores a key.
    fn forget_credentials(&self);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_token_is_not_cancelled() {
        assert!(!CancelToken::new().is_cancelled());
        assert!(!CancelToken::default().is_cancelled());
    }

    #[test]
    fn cancelling_a_token_is_seen_by_every_clone() {
        let token = CancelToken::new();
        let held_by_the_reasoner = token.clone();
        token.cancel();
        assert!(token.is_cancelled());
        assert!(held_by_the_reasoner.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled(), "cancelling twice is harmless");
    }

    #[test]
    fn tokens_are_equal_only_to_their_clones() {
        let token = CancelToken::new();
        assert_eq!(token, token.clone());
        assert_ne!(token, CancelToken::new());
    }

    #[test]
    fn a_tool_calls_signature_round_trips_and_is_left_out_when_absent() {
        let signed = TurnItem::ToolCall {
            id: "call_1".to_string(),
            name: "read_file".to_string(),
            arguments: serde_json::json!({}),
            thought_signature: Some("sig".to_string()),
        };
        let json = serde_json::to_value(&signed).unwrap();
        assert_eq!(json["thought_signature"], "sig");
        assert_eq!(serde_json::from_value::<TurnItem>(json).unwrap(), signed);
        let older: TurnItem = serde_json::from_value(serde_json::json!({
            "type": "tool_call", "id": "c", "name": "n", "arguments": {}
        }))
        .unwrap();
        let unsigned = serde_json::to_value(&older).unwrap();
        assert!(unsigned.get("thought_signature").is_none(), "{unsigned}");
    }

    #[test]
    fn turn_items_round_trip_with_a_type_tag() {
        let items = [
            TurnItem::user("Add a button"),
            TurnItem::User {
                text: "Like this".to_string(),
                parts: vec![Part::stored(picture())],
            },
            TurnItem::Agent {
                text: "On it".to_string(),
            },
            TurnItem::ToolCall {
                id: "call_1".to_string(),
                name: "read_file".to_string(),
                arguments: serde_json::json!({"path": "index.html"}),
                thought_signature: None,
            },
            TurnItem::ToolResult {
                id: "call_1".to_string(),
                output: "1: <html>".to_string(),
                is_error: false,
            },
            TurnItem::Opaque {
                item: serde_json::json!({"type": "reasoning", "encrypted_content": "x"}),
            },
        ];
        let tags = [
            "user",
            "user",
            "agent",
            "tool_call",
            "tool_result",
            "opaque",
        ];
        for (item, tag) in items.into_iter().zip(tags) {
            let json = serde_json::to_value(&item).unwrap();
            assert_eq!(json["type"], tag);
            let back: TurnItem = serde_json::from_value(json).unwrap();
            assert_eq!(back, item);
        }
    }

    fn picture() -> BlobRef {
        leviath_core::mime::Blob::new("image/png".parse().unwrap(), b"png".to_vec())
            .named("cat.png")
            .describe(&leviath_core::mime::MimeRegistry::builtin())
    }

    #[test]
    fn a_user_item_keeps_references_to_what_was_attached_never_the_bytes() {
        let item = TurnItem::User {
            text: "Like this".to_string(),
            parts: vec![Part::stored(picture())],
        };
        let json = serde_json::to_value(&item).unwrap();
        assert_eq!(json["parts"][0]["body"]["sha256"], picture().sha256);
        assert!(!json.to_string().contains("cG5n"), "no base64 bytes");
        let plain = serde_json::to_value(TurnItem::user("hi")).unwrap();
        assert!(plain.get("parts").is_none(), "{plain}");
        let older: TurnItem = serde_json::from_value(serde_json::json!({
            "type": "user", "text": "hi"
        }))
        .unwrap();
        assert_eq!(older, TurnItem::user("hi"));
    }

    #[test]
    fn a_pinned_region_holds_its_text_as_one_entry_within_its_budget() {
        let region = pinned_region("project", Volatility::Stable, 100, "name = \"demo\"".into());
        assert_eq!(region.name, "project");
        assert_eq!(region.volatility, Volatility::Stable);
        assert_eq!(region.kind, RegionKind::Pinned);
        assert_eq!(region.max_tokens, 100);
        assert_eq!(region_text(&region), "name = \"demo\"");
        let mut two = region.clone();
        two.add_entry("more", 1).unwrap();
        assert_eq!(region_text(&two), "name = \"demo\"\n\nmore");
    }

    #[test]
    fn text_over_a_pinned_regions_budget_keeps_its_start_marked() {
        let text = "x".repeat(2000);
        let region = pinned_region("files", Volatility::Rewritten, 200, text);
        let kept = region_text(&region);
        assert!(kept.starts_with(&"x".repeat(760)), "{kept}");
        assert!(
            kept.ends_with("x... [truncated, 1240 chars omitted]"),
            "{kept}"
        );
        assert!(region.current_tokens <= 200, "{}", region.current_tokens);
    }

    #[test]
    fn a_keyed_region_replaces_by_key_and_evicts_the_least_recently_written() {
        let mut region = keyed_region(
            "reads",
            "What was read.",
            Volatility::Rewritten,
            10,
            Some(2),
        );
        assert_eq!(
            region.kind,
            RegionKind::HashMap {
                max_entries: Some(2)
            }
        );
        assert_eq!(region.volatility, Volatility::Rewritten);
        assert_eq!(region.description.as_deref(), Some("What was read."));
        assert!(region.describe_in_prompt);
        assert_eq!(put(&mut region, "a", "aaaa".into()), Stored::Whole);
        put(&mut region, "b", "bbbb".into());
        // Writing `a` again replaces it in place and makes it the newest...
        put(&mut region, "a", "AAAA".into());
        assert_eq!(region.keys(), ["a", "b"]);
        // ...so a third key evicts `b`, past two entries.
        put(&mut region, "c", "cccc".into());
        assert_eq!(region.keys(), ["a", "c"]);
        assert_eq!(region_text(&region), "AAAA\n\ncccc");
        // Past the token budget, the oldest go until the new one fits.
        put(&mut region, "d", "d".repeat(40).into());
        assert_eq!(region.keys(), ["d"]);
    }

    #[test]
    fn an_entry_over_a_keyed_regions_room_is_cut_around_the_sticky_ones() {
        let mut region = keyed_region("tasks", "Tasks.", Volatility::Rewritten, 300, None);
        region
            .upsert_by_key_sticky("going", "g".repeat(400), 100, true)
            .unwrap();
        let stored = put(&mut region, "big", "x".repeat(2000).into());
        assert_eq!(stored, Stored::Truncated { omitted: 1240 });
        assert_eq!(region.keys(), ["going", "big"]);
        assert!(region.current_tokens <= 300, "{}", region.current_tokens);
        // A sticky entry's own room counts it as replaced.
        let stored = put(&mut region, "going", "y".repeat(2000).into());
        assert_eq!(stored, Stored::Truncated { omitted: 840 });
        assert_eq!(region.keys(), ["going"]);
        assert!(region.get_by_key("going").unwrap().sticky);
        // Too large to cut into the room: only a marker is left.
        let mut small = keyed_region("reads", "Reads.", Volatility::Rewritten, 10, None);
        assert_eq!(
            put(&mut small, "big", "x".repeat(100).into()),
            Stored::Dropped
        );
        assert_eq!(region_text(&small), "[result omitted]");
    }

    #[test]
    fn a_routed_result_leaves_leviaths_pointer_or_stays_in_the_conversation() {
        let mut region = keyed_region("reads", "Reads.", Volatility::Rewritten, 200, None);
        let pointer = route(&mut region, "a.rs", "fn main() {}".into()).unwrap();
        assert!(
            pointer.starts_with("[output (3 tokens) is in your context under the 'reads' heading"),
            "{pointer}"
        );
        assert!(pointer.ends_with("Preview: fn main() {}]"), "{pointer}");
        let cut = route(&mut region, "b.rs", "x".repeat(2000).into()).unwrap();
        assert!(
            cut.starts_with("[output was too large for context region 'reads'"),
            "{cut}"
        );
        // A region that can't take even a cut copy is left as it was.
        let mut small = keyed_region("reads", "Reads.", Volatility::Rewritten, 10, None);
        put(&mut small, "a.rs", "fn a".into());
        let before = small.clone();
        assert_eq!(route(&mut small, "b.rs", "x".repeat(100).into()), None);
        assert_eq!(small.keys(), before.keys());
        assert_eq!(region_text(&small), "fn a");
    }

    #[test]
    fn a_blob_source_fetches_with_its_function_and_the_default_has_nothing() {
        let blob = picture();
        let source = BlobSource::new(|blob: &BlobRef| Some(Arc::from(blob.sha256.as_bytes())));
        assert_eq!(source.fetch(&blob).as_deref(), Some(blob.sha256.as_bytes()));
        assert_eq!(BlobSource::default().fetch(&blob), None);
        assert_eq!(format!("{:?}", source.clone()), "BlobSource");
    }

    #[test]
    fn errors_say_what_went_wrong() {
        let cases = [
            (
                ReasonerError::NoCredentials("set one in Settings".to_string()),
                "no API key: set one in Settings",
            ),
            (
                ReasonerError::Unauthorized("401".to_string()),
                "the API key was rejected: 401",
            ),
            (
                ReasonerError::RateLimited("slow down".to_string()),
                "rate limited: slow down",
            ),
            (
                ReasonerError::Transport("refused".to_string()),
                "could not reach the model: refused",
            ),
            (
                ReasonerError::Protocol("bad json".to_string()),
                "unexpected response from the model: bad json",
            ),
            (
                ReasonerError::Unavailable("none connected".to_string()),
                "no model provider is available: none connected",
            ),
            (
                ReasonerError::NoModel("no ranked model".to_string()),
                "no model is available: no ranked model",
            ),
            (
                ReasonerError::Bug("index out of bounds".to_string()),
                "PolyWright hit a bug: index out of bounds",
            ),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn usage_starts_with_no_call_and_nothing_spent() {
        let none = Usage::default();
        assert_eq!((none.spent.calls, none.spent.cost_micros()), (0, Some(0)));
    }

    #[test]
    fn usages_add_and_an_unpriced_call_keeps_what_the_others_cost() {
        let one = Usage {
            spent: CallSpend {
                priced_micros: 300,
                unpriced: false,
                calls: 1,
            },
            input_tokens: 10,
            output_tokens: 2,
            cached_tokens: 4,
            cache_write_tokens: 1,
        };
        let both = one.and(one);
        assert_eq!(
            (both.input_tokens, both.output_tokens, both.cached_tokens),
            (20, 4, 8)
        );
        assert_eq!((both.spent.calls, both.cache_write_tokens), (2, 2));
        assert_eq!(both.spent.cost_micros(), Some(600));
        let unknown = Usage {
            spent: CallSpend {
                priced_micros: 0,
                unpriced: true,
                calls: 1,
            },
            ..one
        };
        for floor in [one.and(unknown), unknown.and(one)] {
            assert_eq!(floor.spent.cost_micros(), None);
            assert_eq!(floor.spent.priced_micros, 300, "what was priced stays");
        }
    }

    #[test]
    fn a_failure_says_its_error_and_one_before_any_call_cost_nothing() {
        let failure = TurnFailure::from(ReasonerError::Bug("x".to_string()));
        assert_eq!(failure.to_string(), "PolyWright hit a bug: x");
        assert_eq!(failure.usage, Usage::default());
    }
}
