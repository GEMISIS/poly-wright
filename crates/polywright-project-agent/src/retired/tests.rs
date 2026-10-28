use super::*;

/// What Leviath said when the Campaign Video Maker's run failed on the
/// retired Sora models, before it knew they were retired.
pub(crate) const SORA_GONE: &str = "API error: [model-unavailable] HTTP 404 Not Found:  (a 404 \
    for a model this provider lists) - the provider lists this model but could not serve it (or \
    relayed its upstream's failure); usually a short outage, so the call is retried and then \
    moved to the next route [every route failed: openai/sora-2 (model-unavailable), \
    openai/sora-2-pro (model-unavailable)]";

/// What Leviath says of the same run once it knows OpenAI retired them
/// (Leviath #1066).
pub(crate) const SORA_RETIRED: &str = "API error: [model-retired] openai/sora-2 was retired by \
    OpenAI on 2026-09-24 [every route failed: openai/sora-2 (model-retired), \
    openai/sora-2-pro (model-retired)]";

fn gone(provider: &str, model: &str, retired: bool) -> Gone {
    Gone {
        route: ModelRoute {
            provider: provider.to_string(),
            model: model.to_string(),
        },
        retired,
    }
}

#[test]
fn every_route_unavailable_or_retired_names_the_gone_routes_and_which() {
    assert_eq!(
        gone_routes(SORA_GONE),
        [
            gone("openai", "sora-2", false),
            gone("openai", "sora-2-pro", false)
        ]
    );
    assert_eq!(
        gone_routes(SORA_RETIRED),
        [
            gone("openai", "sora-2", true),
            gone("openai", "sora-2-pro", true)
        ]
    );
    // The words alone say a model was retired, whatever its route's tag.
    let worded = "openai/sora-2 was retired by OpenAI on 2026-09-24 [every route failed: \
                  openai/sora-2 (model-unavailable), grok/x (model-not-found)]";
    assert_eq!(
        gone_routes(worded),
        [gone("openai", "sora-2", true), gone("grok", "x", false)]
    );
    // A gateway's model keeps its vendor; a bare route has no provider.
    assert_eq!(
        gone_routes("every route failed: openrouter/openai/sora-2 (model-retired), veo (retired)"),
        [
            gone("openrouter", "openai/sora-2", true),
            gone("", "veo", true)
        ]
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
fn what_went_says_whether_it_was_retired_or_is_only_not_served_now() {
    let one = |model: &str, provider: &str, retired: bool| {
        (model.to_string(), provider.to_string(), retired)
    };
    assert_eq!(
        said(&[one("sora-2", "OpenAI", true)]),
        "sora-2 was retired by OpenAI"
    );
    assert_eq!(
        said(&[
            one("sora-2", "OpenAI", true),
            one("sora-2-pro", "OpenAI", true)
        ]),
        "sora-2 and sora-2-pro were retired by OpenAI"
    );
    assert_eq!(
        said(&[one("sora-2", "OpenAI", false)]),
        "sora-2 isn't being served by OpenAI right now (tried again in a day)"
    );
    assert_eq!(
        said(&[
            one("veo", "", false),
            one("sora-2", "OpenAI", true),
            one("x", "Grok", false)
        ]),
        "sora-2 was retired by OpenAI, and veo and x aren't being served by Grok right now \
         (tried again in a day)"
    );
    assert_eq!(
        said(&[one("sora-2", "OpenAI", true), one("sora-2", "OpenAI", true)]),
        "sora-2 was retired by OpenAI"
    );
    assert_eq!(
        said(&[one("veo", "", false)]),
        "veo isn't being served by its provider right now (tried again in a day)"
    );
    let retired = [gone("openai", "sora-2", true)];
    let down = [gone("openai", "sora-2", false), gone("openai", "x", false)];
    let both = [gone("openai", "sora-2", true), gone("openai", "x", false)];
    assert!(passed_over(&retired, "video").contains("won't use it for video again"));
    assert!(passed_over(&down, "video").contains("will pass them over for video for a day"));
    assert!(
        passed_over(&both, "video")
            .contains("the retired ones for video again, nor the others for a day")
    );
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
    let note = "sora-2 was retired by OpenAI; retried with grok-imagine-video-1.5.";
    let noted = note_retry(None, &Retry::Was(note.to_string())).unwrap();
    assert_eq!(noted.notes, [note]);
    assert_eq!(note_retry(None, &Retry::Never), None);
}
