use super::*;

/// What Leviath said when the Campaign Video Maker's run failed on the
/// retired Sora models.
pub(crate) const SORA_GONE: &str = "API error: [model-unavailable] HTTP 404 Not Found:  (a 404 \
    for a model this provider lists) - the provider lists this model but could not serve it (or \
    relayed its upstream's failure); usually a short outage, so the call is retried and then \
    moved to the next route [every route failed: openai/sora-2 (model-unavailable), \
    openai/sora-2-pro (model-unavailable)]";

fn route(provider: &str, model: &str) -> ModelRoute {
    ModelRoute {
        provider: provider.to_string(),
        model: model.to_string(),
    }
}

#[test]
fn every_route_unavailable_names_the_gone_routes() {
    assert_eq!(
        gone_routes(SORA_GONE),
        [route("openai", "sora-2"), route("openai", "sora-2-pro")]
    );
    // A gateway's model keeps its vendor; a bare route has no provider.
    assert_eq!(
        gone_routes("every route failed: openrouter/openai/sora-2 (model-retired), veo (retired)"),
        [route("openrouter", "openai/sora-2"), route("", "veo")]
    );
}

#[test]
fn any_route_that_failed_otherwise_or_any_other_error_names_none() {
    let mixed = "[every route failed: openai/sora-2 (model-unavailable), grok/x (rate-limited)]";
    assert!(gone_routes(mixed).is_empty());
    assert!(gone_routes("[every route failed: openai/sora-2]").is_empty());
    assert!(gone_routes("HTTP 400 unsupported modalities").is_empty());
}

#[test]
fn lists_read_as_a_sentence() {
    let words = |list: &[&str]| listed(&list.iter().map(|w| w.to_string()).collect::<Vec<_>>());
    assert_eq!(words(&[]), "");
    assert_eq!(words(&["a"]), "a");
    assert_eq!(words(&["a", "b"]), "a and b");
    assert_eq!(words(&["a", "b", "c"]), "a, b and c");
}

#[test]
fn only_a_second_try_notes_what_happened_to_the_first() {
    let note = "sora-2 is no longer served by OpenAI; retried with grok-imagine-video-1.5.";
    let noted = note_retry(None, &Retry::Was(note.to_string())).unwrap();
    assert_eq!(noted.notes, [note]);
    assert_eq!(note_retry(None, &Retry::Never), None);
}
