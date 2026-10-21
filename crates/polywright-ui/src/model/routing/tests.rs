use polywright_core::capability::resolve::Scope;
use polywright_core::capability::routing::RoutingView;
use polywright_core::capability::{ConnectHow, ConnectOutcome, Direction};
use polywright_core::{Command, Event, Subject};

use super::{RouteCandidates, Routing};
use crate::model::Model;

fn listed(mime: &str) -> RouteCandidates {
    RouteCandidates {
        mime: mime.to_string(),
        direction: Direction::Write,
        scope: Scope::Agent,
        models: Vec::new(),
        providers: Vec::new(),
    }
}

fn ask(mime: &str) -> Command {
    Command::ListRouteCandidates {
        mime: mime.to_string(),
        direction: Direction::Write,
        scope: Scope::Agent,
    }
}

#[test]
fn what_is_sent_shows_at_once_and_settles_with_its_answer() {
    let mut routing = Routing::default();
    routing.pending(&Command::LoadRouting);
    routing.pending(&Command::ClearRouteRule {
        level: polywright_core::capability::routing::RoutingLevel::User,
        mime: "image/*".to_string(),
        direction: Direction::Read,
        scope: Scope::InApp,
    });
    assert!(routing.loading && routing.saving);
    routing.loaded(Box::default());
    assert!(!routing.loading && !routing.saving);
    assert_eq!(routing.view.as_deref(), Some(&RoutingView::default()));
    routing.pending(&ask("image/*"));
    // An answer for another type leaves the one asked for waiting.
    routing.listed(listed("video/*"));
    assert!(routing.listing.is_some());
    routing.listed(listed("image/*"));
    assert_eq!(routing.listing, None);
    assert!(
        routing
            .candidates
            .as_ref()
            .is_some_and(|c| c.mime == "image/*")
    );
    // Other commands change nothing here.
    routing.pending(&Command::LoadAgents);
    assert_eq!(routing.connecting, None);
}

#[test]
fn a_provider_connected_lists_the_models_again() {
    let mut routing = Routing::default();
    let how = ConnectHow::ApiKey {
        provider: "google".to_string(),
        get_key_url: None,
    };
    routing.pending(&Command::ConnectRouteProvider {
        how: how.clone(),
        key: None,
    });
    assert_eq!(routing.connecting.as_deref(), Some("google"));
    // Nothing asked yet: nothing to list again.
    assert_eq!(routing.provider_connected(ConnectOutcome::Done), None);
    assert_eq!(routing.connecting, None);
    routing.pending(&ask("image/png"));
    assert_eq!(
        routing.provider_connected(ConnectOutcome::Done),
        Some(ask("image/png"))
    );
    // A sign-in opens its page; one that is not a web page does not.
    let sign_in = |url: &str| ConnectOutcome::OpenInBrowser {
        url: url.to_string(),
    };
    let openai = Command::ConnectRouteProvider {
        how: ConnectHow::SignIn {
            provider: "openai".to_string(),
        },
        key: None,
    };
    routing.pending(&openai);
    let url = "https://example.com/sign-in";
    routing.provider_connected(sign_in(url));
    assert_eq!(routing.signing_in.as_deref(), Some("openai"));
    assert_eq!(routing.take_urls(), [url]);
    routing.pending(&openai);
    routing.provider_connected(sign_in("file:///etc"));
    assert!(routing.take_urls().is_empty());
    routing.provider_connected(ConnectOutcome::Done);
    assert_eq!(routing.signing_in, None);
    // An endpoint is never connected from Settings: nothing shows pending.
    routing.pending(&Command::ConnectRouteProvider {
        how: ConnectHow::Endpoint {
            name: "gateway".to_string(),
            base_url: "https://example.com".to_string(),
            models: Vec::new(),
            needs_key: false,
        },
        key: None,
    });
    assert_eq!(routing.connecting, None);
}

#[test]
fn a_refusal_or_a_stopped_worker_ends_every_wait() {
    let mut model = Model::default();
    for command in [
        Command::LoadRouting,
        ask("image/png"),
        Command::ConnectRouteProvider {
            how: ConnectHow::SignIn {
                provider: "openai".to_string(),
            },
            key: None,
        },
    ] {
        model.sent(&command);
    }
    model.apply(
        Event::Refused {
            subject: Subject::Settings,
            message: "Couldn't connect openai.".to_string(),
        },
        0.0,
    );
    let routing = &model.routing;
    assert!(!routing.loading && routing.listing.is_none() && routing.connecting.is_none());
    assert_eq!(
        model.setup.refusal.as_deref(),
        Some("Couldn't connect openai.")
    );
    model.sent(&Command::LoadRouting);
    model.send_failed();
    assert!(!model.routing.loading);
}

#[test]
fn the_model_follows_a_connection_with_the_list_again() {
    let mut model = Model::default();
    model.sent(&ask("image/png"));
    model.apply(Event::ProviderConnected(ConnectOutcome::Done), 0.0);
    assert_eq!(model.take_follow_ups(), [ask("image/png")]);
}
