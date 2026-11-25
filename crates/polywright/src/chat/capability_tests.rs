use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};

use super::*;

fn id(n: &str) -> CapabilityRequestId {
    CapabilityRequestId(format!("cap_{n}"))
}

fn music() -> Vec<ContentNeed> {
    vec![ContentNeed {
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: "the theme".to_string(),
        purpose: Some("music".to_string()),
    }]
}

fn mesh() -> Vec<ContentNeed> {
    vec![ContentNeed {
        mime: "model/obj".to_string(),
        direction: Direction::Read,
        why: String::new(),
        purpose: None,
    }]
}

fn api_key(steps: &[&str], url: Option<&str>) -> ConnectHow {
    ConnectHow::ApiKey {
        provider: "elevenlabs".to_string(),
        get_key_url: url.map(str::to_string),
        steps: steps.iter().map(|s| s.to_string()).collect(),
    }
}

fn sign_in() -> ConnectHow {
    ConnectHow::SignIn {
        provider: "codex".to_string(),
    }
}

fn endpoint(needs_key: bool) -> ConnectHow {
    ConnectHow::Endpoint {
        name: "router".to_string(),
        base_url: "https://router.dev/v1".to_string(),
        models: vec!["mesh-1".to_string()],
        needs_key,
    }
}

fn script(needs_key: bool) -> ConnectHow {
    ConnectHow::Script {
        name: "acme".to_string(),
        source: "fn inference(state, request) {\n  ()\n}".to_string(),
        base_url: Some("https://api.acme.dev".to_string()),
        models: vec!["mesh-2".to_string()],
        needs_key,
        steps: vec!["Sign up at acme.dev".to_string()],
    }
}

fn offer(how: ConnectHow) -> CapabilityStatus {
    CapabilityStatus::NeedsProvider {
        offer: ProviderOffer {
            provider: ProviderInfo {
                id: "elevenlabs".to_string(),
                name: "ElevenLabs".to_string(),
                auth: ProviderAuth::ApiKey,
                configured: false,
            },
            models: vec![ModelInfo {
                provider: "elevenlabs".to_string(),
                model: "eleven_music_v1".to_string(),
                display_name: None,
                input_types: Vec::new(),
                output_types: vec!["audio/mpeg".to_string()],
                supports_tools: false,
                context_window: None,
                configured: false,
                pricing: None,
            }],
            how,
        },
    }
}

fn finding(how: ConnectHow, sources: &[&str], serves: &[&str]) -> ScoutFinding {
    ScoutFinding {
        summary: "Found one.".to_string(),
        how,
        sources: sources.iter().map(|s| s.to_string()).collect(),
        serves: serves.iter().map(|s| s.to_string()).collect(),
    }
}

/// Requests with `n` open, unknown (research) requests for music.
fn researching(n: usize) -> Requests {
    let mut requests = Requests::default();
    for i in 1..=n {
        requests.needed(
            id(&i.to_string()),
            "Music maker".to_string(),
            music(),
            CapabilityStatus::Unknown,
        );
    }
    requests
}

fn route() -> ModelRoute {
    ModelRoute {
        provider: "elevenlabs".to_string(),
        model: "eleven_music_v1".to_string(),
    }
}

fn say(text: &str) -> Act {
    Act::Say(text.to_string())
}

#[test]
fn an_unknown_need_offers_the_web_search() {
    let mut requests = Requests::default();
    assert!(!requests.holds_setup());
    let text = requests.needed(
        id("1"),
        "Music maker".to_string(),
        music(),
        CapabilityStatus::Unknown,
    );
    assert_eq!(
        text,
        "model request 1, for Music maker: needs a model that can write audio/* for music.\n  \
         No model you have can. /research 1 lets PolyWright search the web for one, which \
         installs web search tools for every agent (a one-way door); /research 1 key also \
         takes a Brave Search key from the next line. /decline 1 says not now; /dismiss 1 \
         drops the request.\n"
    );
    assert!(requests.holds_setup());
    assert!(!requests.busy());
    // What holds setting up names each request, with what it is for when
    // it says.
    requests.needed(id("2"), String::new(), music(), CapabilityStatus::Unknown);
    assert_eq!(
        requests.waiting(),
        ["model request 1 (for Music maker)", "model request 2"]
    );
}

#[test]
fn a_provider_offer_names_its_models_purposes_and_how_to_connect() {
    let mut requests = Requests::default();
    let text = requests.needed(
        id("1"),
        String::new(),
        music(),
        offer(api_key(
            &["Sign up", "Make a key"],
            Some("https://elevenlabs.io/keys"),
        )),
    );
    assert_eq!(
        text,
        "model request 1: needs a model that can write audio/* for music.\n  Provider: \
         elevenlabs; models: eleven_music_v1; serves: music; Rhai script: not needed.\n  \
         Connect: an API key, from https://elevenlabs.io/keys\n    1. Sign up\n    2. Make a \
         key\n  /connect 1 connects it, with its key from the next line; /decline 1 says no; \
         /dismiss 1 drops the request.\n"
    );
    // A sign-in, an endpoint with and without a key, and a script.
    let line = |how: ConnectHow| {
        let mut requests = Requests::default();
        let text = requests.needed(id("1"), String::new(), mesh(), offer(how));
        text.lines().skip(1).collect::<Vec<_>>().join("\n")
    };
    assert_eq!(
        line(sign_in()),
        "  Provider: codex; models: eleven_music_v1; Rhai script: not needed.\n  Connect: a \
         browser sign-in\n  /connect 1 starts the sign-in in your browser; /decline 1 says no; \
         /dismiss 1 drops the request."
    );
    assert_eq!(
        line(endpoint(false)),
        "  Provider: router; models: eleven_music_v1; Rhai script: not needed.\n  Connect: the \
         OpenAI-compatible endpoint router at https://router.dev/v1\n  /connect 1 connects it; \
         /decline 1 says no; /dismiss 1 drops the request."
    );
    assert!(line(endpoint(true)).contains("connects it, with its key from the next line"));
    assert_eq!(
        line(api_key(&[], None)),
        "  Provider: elevenlabs; models: eleven_music_v1; Rhai script: not needed.\n  Connect: \
         an API key\n  /connect 1 connects it, with its key from the next line; /decline 1 \
         says no; /dismiss 1 drops the request."
    );
    assert!(
        line(script(false)).contains("Rhai script: needed.\n  Connect: the Rhai provider script")
    );
}

#[test]
fn an_available_model_closes_the_request_at_once() {
    let mut requests = Requests::default();
    let text = requests.needed(
        id("1"),
        String::new(),
        mesh(),
        CapabilityStatus::Available { route: route() },
    );
    assert_eq!(
        text,
        "model request 1: needs a model that can read model/obj.\n  \
         eleven_music_v1 can.\n"
    );
    assert_eq!(requests.list(), NO_REQUESTS);
}

#[test]
fn research_is_sent_then_the_search_runs_and_finds_nothing() {
    let mut requests = researching(1);
    assert_eq!(
        requests.research(None, false, false),
        Act::Send(
            vec![Command::AllowWebResearch {
                request: id("1"),
                allow: true,
                brave_key: None,
            }],
            "model request 1: web search allowed.\n".to_string()
        )
    );
    assert!(requests.busy());
    assert!(!requests.holds_setup());
    // While the answer is under way, the same request takes no other.
    assert_eq!(
        requests.research(None, false, false),
        say("No model request is waiting for /research.\n")
    );
    assert_eq!(
        requests.research(Some(1), false, false),
        say("Model request 1 isn't waiting for /research.\n")
    );
    assert_eq!(
        requests.scout_started(&id("1")),
        "model request 1: searching the web for a model...\n"
    );
    assert!(requests.busy());
    assert_eq!(
        requests.scout_finished(&id("1"), None, None),
        "model request 1: the web search found no model that can write audio/* for music.\n  \
         No model you have can. /research 1 searches again, which installs web search tools \
         for every agent (a one-way door); /research 1 key also takes a Brave Search key from \
         the next line. /decline 1 says not now; /dismiss 1 drops the request.\n"
    );
    assert!(requests.holds_setup());
    // What it found that it couldn't connect is said, and why.
    requests.scout_started(&id("1"));
    let text = requests.scout_finished(
        &id("1"),
        None,
        Some("Found ElevenLabs eleven_text_to_sound_v2, but it returns raw audio.".to_string()),
    );
    assert!(
        text.starts_with(
            "model request 1: the web search found nothing it could connect that can write \
             audio/* for music:\n  Found ElevenLabs eleven_text_to_sound_v2, but it returns raw \
             audio.\n  No model you have can."
        ),
        "{text}"
    );
}

#[test]
fn a_brave_key_is_read_from_the_next_line_but_never_the_terminal() {
    let mut requests = researching(1);
    assert_eq!(
        requests.research(Some(1), true, true),
        say(KEY_FROM_TERMINAL)
    );
    let Act::Key(key_for, ask) = requests.research(Some(1), true, false) else {
        unreachable!("a key is asked for");
    };
    assert_eq!(
        ask,
        "Give the Brave Search key on the next line. It goes straight to Leviath, and is never \
         shown or kept.\n"
    );
    assert_eq!(
        requests.keyed(key_for.clone(), Secret::new("brave".to_string())),
        Act::Send(
            vec![Command::AllowWebResearch {
                request: id("1"),
                allow: true,
                brave_key: Some(Secret::new("brave".to_string())),
            }],
            "model request 1: web search allowed, with your Brave Search key.\n".to_string()
        )
    );
    // A key for a request that has since closed sends nothing.
    requests.dismiss(Some(1));
    assert_eq!(
        requests.keyed(key_for, Secret::new("brave".to_string())),
        say(NOT_OPEN)
    );
}

#[test]
fn a_found_provider_waits_for_its_offer_and_a_refusal_goes_back() {
    let mut requests = researching(1);
    requests.research(None, false, false);
    let text = requests.scout_finished(
        &id("1"),
        Some(finding(
            endpoint(true),
            &["https://router.dev", "https://docs.router.dev"],
            &["music"],
        )),
        None,
    );
    assert_eq!(
        text,
        "model request 1: the web search found: Found one.\n  Provider: router; models: \
         mesh-1; serves: music; Rhai script: not needed.\n  Sources: https://router.dev, \
         https://docs.router.dev\n"
    );
    assert!(requests.busy(), "the offer to connect it follows");
    // The offer comes, with what the scout said its models serve.
    let offered = requests.needed(id("1"), String::new(), mesh(), offer(endpoint(true)));
    assert!(offered.contains("serves: music;"), "{offered}");
    assert!(!requests.busy());
    let Act::Key(key_for, _) = requests.connect(None, false) else {
        unreachable!("the endpoint takes a key");
    };
    assert_eq!(requests.connect(None, true), say(KEY_FROM_TERMINAL));
    assert_eq!(
        requests.keyed(key_for, Secret::new("sk".to_string())),
        Act::Send(
            vec![Command::ConnectProvider {
                request: id("1"),
                how: endpoint(true),
                key: Some(Secret::new("sk".to_string())),
            }],
            "model request 1: connecting router, with its key.\n".to_string()
        )
    );
    assert!(requests.busy());
    // Refused: it asks again.
    requests.refused(&id("1"));
    assert!(requests.holds_setup());
    // A refusal with nothing under way, or about a request never seen,
    // changes nothing.
    requests.refused(&id("1"));
    requests.refused(&id("9"));
    assert!(requests.holds_setup());
}

#[test]
fn a_sign_in_prints_the_page_and_holds_until_it_lands() {
    let mut requests = Requests::default();
    requests.needed(id("1"), String::new(), mesh(), offer(sign_in()));
    assert_eq!(
        requests.connect(Some(1), false),
        Act::Send(
            vec![Command::ConnectProvider {
                request: id("1"),
                how: sign_in(),
                key: None,
            }],
            "model request 1: connecting ElevenLabs.\n".to_string()
        )
    );
    assert_eq!(
        requests.connect(Some(1), false),
        say("Model request 1 isn't waiting for /connect.\n")
    );
    assert_eq!(
        requests.sign_in(&id("1"), "https://codex.dev/login", Some("AB-12")),
        "model request 1: finish signing in at https://codex.dev/login, and enter the code \
         AB-12. PolyWright checks every few seconds; /dismiss 1 drops the request.\n"
    );
    assert!(requests.busy());
    assert!(!requests.holds_setup());
    assert_eq!(
        requests.sign_in(&id("1"), "https://codex.dev/login", None),
        "model request 1: finish signing in at https://codex.dev/login. PolyWright checks \
         every few seconds; /dismiss 1 drops the request.\n"
    );
    assert_eq!(
        requests.resolved(&id("1"), &route()),
        "model request 1 met: eleven_music_v1.\n"
    );
    assert!(!requests.busy());
    assert_eq!(requests.list(), NO_REQUESTS);
}

#[test]
fn a_script_is_shown_whole_and_approved_with_its_key() {
    let mut requests = researching(1);
    let text = requests.scout_finished(&id("1"), Some(finding(script(true), &[], &[])), None);
    assert_eq!(
        text,
        "model request 1: the web search found: Found one.\n  Provider: acme; models: mesh-2; \
         Rhai script: needed.\n  The script runs on this machine (a one-way door), so read all \
         of it first. It is the Rhai provider script acme, which connects to \
         https://api.acme.dev:\n     1 | fn inference(state, request) {\n     2 |   ()\n     3 \
         | }\n    1. Sign up at acme.dev\n  /script approve 1 runs it, with its key from the next line; /script \
         decline 1 refuses it; /dismiss 1 drops the request.\n"
    );
    assert!(requests.holds_setup());
    assert_eq!(requests.script(None, true, true), say(KEY_FROM_TERMINAL));
    let Act::Key(key_for, ask) = requests.script(None, true, false) else {
        unreachable!("the script takes a key");
    };
    assert!(ask.starts_with("Give the acme key"), "{ask}");
    assert_eq!(
        requests.keyed(key_for, Secret::new("sk".to_string())),
        Act::Send(
            vec![
                Command::ApproveScript {
                    request: id("1"),
                    approve: true,
                },
                Command::ConnectProvider {
                    request: id("1"),
                    how: script(true),
                    key: Some(Secret::new("sk".to_string())),
                },
            ],
            "model request 1: script acme approved, connecting it with its key.\n".to_string()
        )
    );
    assert_eq!(
        requests.script(Some(1), true, false),
        say("Model request 1 isn't waiting for /script.\n")
    );
}

#[test]
fn a_script_without_a_key_is_approved_or_declined_outright() {
    let mut requests = researching(2);
    let found = |requests: &mut Requests, n: &str| {
        requests.scout_finished(&id(n), Some(finding(script(false), &[], &[])), None)
    };
    let text = found(&mut requests, "1");
    assert!(
        text.contains("which connects to https://api.acme.dev"),
        "{text}"
    );
    found(&mut requests, "2");
    assert_eq!(
        requests.script(Some(1), true, false),
        Act::Send(
            vec![Command::ApproveScript {
                request: id("1"),
                approve: true,
            }],
            "model request 1: script acme approved.\n".to_string()
        )
    );
    assert!(requests.busy());
    assert_eq!(
        requests.script(None, false, false),
        Act::Send(
            vec![Command::ApproveScript {
                request: id("2"),
                approve: false,
            }],
            "model request 2: script acme declined; the request is closed.\n".to_string()
        )
    );
    assert_eq!(
        requests.script(None, false, false),
        say("No model request is waiting for /script.\n")
    );
}

#[test]
fn decline_says_no_to_whatever_is_asked_and_dismiss_drops_anything() {
    let mut requests = researching(1);
    requests.needed(id("2"), String::new(), mesh(), offer(sign_in()));
    requests.needed(id("3"), String::new(), mesh(), CapabilityStatus::Unknown);
    requests.scout_finished(&id("3"), Some(finding(script(false), &[], &[])), None);
    requests.needed(id("4"), String::new(), mesh(), CapabilityStatus::Unknown);
    requests.research(Some(4), false, false);
    // The latest that asks something: 3, the script.
    assert_eq!(
        requests.decline(None),
        Act::Send(
            vec![Command::ApproveScript {
                request: id("3"),
                approve: false,
            }],
            "model request 3: script acme declined; the request is closed.\n".to_string()
        )
    );
    assert_eq!(
        requests.decline(Some(2)),
        Act::Send(
            vec![Command::DismissCapability(id("2"))],
            "model request 2: ElevenLabs declined; the request is closed.\n".to_string()
        )
    );
    assert_eq!(
        requests.decline(Some(1)),
        Act::Send(
            vec![Command::AllowWebResearch {
                request: id("1"),
                allow: false,
                brave_key: None,
            }],
            "model request 1: web search declined; the request is closed.\n".to_string()
        )
    );
    // 4's answer is under way: nothing to decline.
    assert_eq!(
        requests.decline(None),
        say("No model request is waiting for /decline.\n")
    );
    assert_eq!(
        requests.decline(Some(4)),
        say("Model request 4 isn't waiting for /decline.\n")
    );
    assert_eq!(
        requests.decline(Some(7)),
        say("There is no open model request 7; /requests lists them.\n")
    );
    // Dismiss takes it whatever it waits for.
    assert_eq!(
        requests.dismiss(None),
        Act::Send(
            vec![Command::DismissCapability(id("4"))],
            "model request 4 dismissed.\n".to_string()
        )
    );
    assert_eq!(
        requests.dismiss(None),
        say("No model request is waiting for /dismiss.\n")
    );
}

#[test]
fn every_command_says_when_nothing_fits() {
    let mut requests = Requests::default();
    assert_eq!(
        requests.connect(None, false),
        say("No model request is waiting for /connect.\n")
    );
    assert_eq!(
        requests.script(Some(3), true, false),
        say("There is no open model request 3; /requests lists them.\n")
    );
    assert_eq!(
        requests.research(Some(3), false, false),
        say("There is no open model request 3; /requests lists them.\n")
    );
    // Events about requests never seen print nothing.
    assert_eq!(requests.scout_started(&id("9")), "");
    assert_eq!(requests.scout_finished(&id("9"), None, None), "");
    assert_eq!(requests.sign_in(&id("9"), "https://x", None), "");
}

#[test]
fn requests_are_listed_with_their_choices() {
    let mut requests = researching(1);
    requests.needed(id("2"), String::new(), mesh(), offer(sign_in()));
    requests.connect(Some(2), false);
    let listed = requests.list();
    assert_eq!(
        listed,
        format!(
            "{}model request 2: needs a model that can read model/obj.\n  Provider: codex; \
             models: eleven_music_v1; Rhai script: not needed.\n  Connect: a browser \
             sign-in\n  /connect 2 starts the sign-in in your browser; /decline 2 says no; \
             /dismiss 2 drops the request.\n",
            researching(1).list()
        )
    );
    requests.scout_started(&id("1"));
    assert!(requests.list().starts_with(
        "model request 1, for Music maker: needs a model that can write audio/* for music.\n\
         model request 2"
    ));
}

#[test]
fn a_script_source_is_read_only_from_a_script() {
    assert_eq!(numbered_source(&sign_in()), "");
    assert_eq!(how_models(&api_key(&[], None)), &[] as &[String]);
    assert_eq!(steps(&endpoint(false)), "");
}

#[test]
fn without_a_number_each_command_skips_requests_it_does_not_fit() {
    let mut requests = researching(1);
    requests.needed(id("2"), String::new(), mesh(), offer(sign_in()));
    requests.needed(id("3"), String::new(), mesh(), CapabilityStatus::Unknown);
    requests.needed(id("4"), String::new(), mesh(), offer(sign_in()));
    // The latest for /research is 3, past the offer in 4.
    assert_eq!(
        requests.research(None, false, false),
        Act::Send(
            vec![Command::AllowWebResearch {
                request: id("3"),
                allow: true,
                brave_key: None,
            }],
            "model request 3: web search allowed.\n".to_string()
        )
    );
    requests.dismiss(Some(4));
    requests.needed(id("5"), String::new(), mesh(), CapabilityStatus::Unknown);
    // The latest for /connect is 2, past the searches in 5 and 3.
    assert_eq!(
        requests.connect(None, false),
        Act::Send(
            vec![Command::ConnectProvider {
                request: id("2"),
                how: sign_in(),
                key: None,
            }],
            "model request 2: connecting ElevenLabs.\n".to_string()
        )
    );
}
