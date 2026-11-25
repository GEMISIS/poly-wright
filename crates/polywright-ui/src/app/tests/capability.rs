//! The card for a task that needs a model that can handle some content,
//! through every state: available, connect with a key or a sign-in, web
//! research, searching, a finding, a script under review, connected,
//! failed, and set aside.

use eframe::egui::OutputCommand;
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ModelInfo, ModelRoute, ProviderAuth, ProviderInfo, ProviderOffer,
    ScoutFinding,
};
use polywright_core::conversation::Role as Who;
use polywright_core::{
    ActivityId, ActivityKind, CapabilityRequestId, Command, Event, Secret, Subject,
};
use polywright_testkit::tracing_guard;

use super::Rig;
use super::conversation::rig_with;
use crate::tests::fixtures::{obj_need, text};
use crate::views::agents::capability::{FINISH_SIGN_IN, KEY_PROMISE, SIGN_IN_NOTE, STEPS_TITLE};

fn cap() -> CapabilityRequestId {
    CapabilityRequestId("cap_1".to_string())
}

fn route() -> ModelRoute {
    ModelRoute {
        provider: "openai".to_string(),
        model: "gpt-4o".to_string(),
    }
}

fn model(id: &str) -> ModelInfo {
    ModelInfo {
        provider: "openai".to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["model/obj".to_string()],
        output_types: Vec::new(),
        supports_tools: true,
        context_window: None,
        configured: false,
        pricing: None,
    }
}

fn offer(how: ConnectHow, models: Vec<ModelInfo>) -> ProviderOffer {
    ProviderOffer {
        provider: ProviderInfo {
            id: "openai".to_string(),
            name: "OpenAI".to_string(),
            auth: ProviderAuth::ApiKey,
            configured: false,
        },
        models,
        how,
    }
}

fn api_key(url: Option<&str>) -> ConnectHow {
    ConnectHow::ApiKey {
        provider: "openai".to_string(),
        get_key_url: url.map(str::to_string),
        steps: Vec::new(),
    }
}

/// A conversation where the mesh checker needs a model, as `status` says.
fn needing(status: CapabilityStatus) -> Rig {
    needing_for("Mesh checker", status)
}

fn needing_for(for_what: &str, status: CapabilityStatus) -> Rig {
    let mut rig = rig_with(vec![text(Who::User, "Check the meshes")]);
    rig.emit(Event::CapabilityNeeded {
        request: cap(),
        for_what: for_what.to_string(),
        needs: vec![obj_need()],
        status,
        holds: None,
    });
    rig.harness.run();
    rig
}

impl Rig {
    /// The links the last frames asked the platform to open.
    fn links_opened(&self) -> Vec<String> {
        self.harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|command| match command {
                OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .collect()
    }

    /// Follow the link `label`, and draw the frame that opens it.
    fn follow(&mut self, label: &str) {
        self.control(label).click_accesskit();
        self.harness.step();
    }

    fn refuse_capability(&mut self, message: &str) {
        self.emit(Event::Refused {
            subject: Subject::Capability(cap()),
            message: message.to_string(),
        });
        self.harness.run();
    }

    fn type_secret(&mut self, name: &str, text: &str) {
        self.type_into(Role::PasswordInput, name, text);
    }

    fn disabled(&self, name: &str) -> bool {
        self.control(name).accesskit_node().is_disabled()
    }
}

#[test]
fn a_model_the_user_has_folds_to_one_quiet_line() {
    let _trace = tracing_guard();
    let rig = needing(CapabilityStatus::Available { route: route() });
    assert!(rig.has_label("Mesh checker can read 3D models (.obj) with gpt-4o · OpenAI."));
    let rig = needing_for("", CapabilityStatus::Available { route: route() });
    assert!(rig.has_label("This task can read 3D models (.obj) with gpt-4o · OpenAI."));
}

#[test]
fn a_service_with_fitting_models_is_connected_with_a_key_that_is_then_forgotten() {
    let _trace = tracing_guard();
    let models = ["a", "b", "c", "d", "e", "f"].map(model).to_vec();
    let url = "https://platform.openai.com/api-keys";
    let mut rig = needing(CapabilityStatus::NeedsProvider {
        offer: offer(api_key(Some(url)), models),
    });
    assert!(rig.has_label("Needs a model that can read 3D models (.obj)"));
    assert!(rig.has_label("for Mesh checker"));
    assert!(rig.has_label("CONNECT OPENAI"));
    assert!(rig.has_label(
        "OpenAI has models that can read 3D models (.obj). Connect it to use them here."
    ));
    assert!(rig.has_label("+2 more"));
    assert!(rig.has_label(KEY_PROMISE));
    assert!(rig.disabled("Connect OpenAI"), "no key yet");

    rig.follow("Get a key");
    assert_eq!(rig.links_opened(), [url]);
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Request cap_1"));
    assert!(rig.has_label("Needs model/obj (Read)"));
    assert!(rig.has_label("API key for openai"));
    assert!(rig.has_label("Models: a, b, c, d, e, f"));

    rig.type_secret("OpenAI key", "  sk-test  ");
    rig.reveal_and_click("Connect OpenAI");
    assert_eq!(
        rig.commands(),
        [Command::ConnectProvider {
            request: cap(),
            how: api_key(Some(url)),
            key: Some(Secret::new("sk-test".to_string())),
        }]
    );
    let screen = rig.project_screen();
    assert!(
        screen.ui_state.agents.keys.values().all(String::is_empty),
        "the key is cleared"
    );
    assert!(rig.has_label("Connecting OpenAI and checking its models…"));
    assert!(!rig.has_label("Dismiss the request for Mesh checker"));

    rig.refuse_capability("OpenAI didn’t accept that key.");
    assert!(rig.has_label("OpenAI didn’t accept that key."));
    assert!(!rig.has_label("Connecting OpenAI and checking its models…"));

    rig.emit(Event::CapabilityResolved {
        request: cap(),
        route: route(),
    });
    rig.harness.run();
    assert!(
        rig.has_label("Connected. Mesh checker can read 3D models (.obj) with gpt-4o · OpenAI.")
    );
}

#[test]
fn one_model_reads_as_one_and_an_unsafe_key_page_is_not_linked() {
    let _trace = tracing_guard();
    let rig = needing(CapabilityStatus::NeedsProvider {
        offer: offer(api_key(Some("javascript:alert(1)")), vec![model("gpt-4o")]),
    });
    assert!(rig.has_label(
        "OpenAI has a model that can read 3D models (.obj). Connect it to use them here."
    ));
    assert!(rig.has_label("gpt-4o"));
    assert!(!rig.has_label("Get a key"));
    let rig = needing(CapabilityStatus::NeedsProvider {
        offer: offer(api_key(None), Vec::new()),
    });
    assert!(!rig.has_label("Get a key"));
}

#[test]
fn signing_in_opens_the_browser_and_waits_for_the_user_there() {
    let _trace = tracing_guard();
    let how = ConnectHow::SignIn {
        provider: "codex".to_string(),
    };
    let mut rig = needing(CapabilityStatus::NeedsProvider {
        offer: offer(how.clone(), Vec::new()),
    });
    assert!(rig.has_label("Opens OpenAI in your browser."));
    rig.reveal_and_click("Sign in to OpenAI");
    assert_eq!(
        rig.commands(),
        [Command::ConnectProvider {
            request: cap(),
            how: how.clone(),
            key: None,
        }]
    );
    assert!(rig.has_label("Opening your browser…"));

    let url = "https://auth.example.com/authorize";
    rig.emit(Event::CapabilitySignIn {
        request: cap(),
        url: url.to_string(),
        code: Some("AB-12".to_string()),
    });
    rig.harness.step();
    assert_eq!(rig.links_opened(), [url], "the page opens by itself");
    rig.harness.run();
    assert!(rig.has_label(FINISH_SIGN_IN));
    assert!(rig.has_label(SIGN_IN_NOTE));
    assert!(rig.has_label("AB-12"));
    rig.follow("Open the sign-in page again");
    assert_eq!(rig.links_opened(), [url]);
    rig.reveal_and_click("Details");
    assert!(rig.has_label(&format!("Sign-in page: {url}")));

    rig.refuse_capability("The sign-in expired.");
    assert!(rig.has_label("The sign-in expired."));
    assert!(!rig.has_label(FINISH_SIGN_IN));
    rig.reveal_and_click("Retry");
    assert_eq!(
        rig.commands(),
        [Command::ConnectProvider {
            request: cap(),
            how,
            key: None,
        }]
    );
}

#[test]
fn a_sign_in_the_user_did_not_start_offers_no_retry_or_unsafe_link() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    rig.emit(Event::CapabilitySignIn {
        request: cap(),
        url: "file:///etc/passwd".to_string(),
        code: None,
    });
    rig.harness.step();
    assert!(rig.links_opened().is_empty());
    rig.refuse_capability("No.");
    assert!(!rig.has_label("Open the sign-in page again"));
    assert!(!rig.has_label("Retry"));
}

#[test]
fn web_research_is_asked_as_a_one_way_door_with_an_optional_brave_key() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    assert!(rig.has_label("No model you have can read 3D models (.obj)."));
    assert!(rig.has_label("one-way door"));
    assert!(rig.has_label(
        "PolyWright can search the web for a model that reads .obj files. This installs web \
         search tools for all your agents."
    ));
    rig.reveal_and_click("Details");
    assert!(rig.has_label_containing("web_search and web_fetch"));

    rig.type_secret("Brave Search key (optional)", "brave-1");
    rig.reveal_and_click("Allow web research");
    assert_eq!(
        rig.commands(),
        [Command::AllowWebResearch {
            request: cap(),
            allow: true,
            brave_key: Some(Secret::new("brave-1".to_string())),
        }]
    );
    assert!(rig.has_label("Installing web search tools…"));
    assert!(rig.disabled("Not now"));

    rig.refuse_capability("Web research needs the researcher agent installed first.");
    assert!(rig.has_label("Web research needs the researcher agent installed first."));
    rig.reveal_and_click("Allow web research");
    assert_eq!(
        rig.commands(),
        [Command::AllowWebResearch {
            request: cap(),
            allow: true,
            brave_key: None,
        }]
    );
    rig.refuse_capability("Still no.");
    rig.reveal_and_click("Not now");
    assert_eq!(
        rig.commands(),
        [Command::AllowWebResearch {
            request: cap(),
            allow: false,
            brave_key: None,
        }]
    );
    assert!(rig.has_label(
        "Not now. PolyWright won’t search the web for a model that can read 3D models (.obj)."
    ));
}

#[test]
fn a_sound_effect_with_no_model_says_what_is_missing_and_what_can_be_done() {
    // No provider PolyWright reaches makes sound effects (issue #416): the
    // card for a sound-effect piece says so in words, and offers the search
    // for one or to leave it.
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![text(Who::User, "Make a sound for Arcane Spark")]);
    rig.emit(Event::CapabilityNeeded {
        request: cap(),
        for_what: "Sound Designer".to_string(),
        needs: vec![polywright_core::capability::ContentNeed {
            mime: "audio/*".to_string(),
            direction: polywright_core::capability::Direction::Write,
            why: "it makes spell sounds".to_string(),
            purpose: Some("sound_effect".to_string()),
        }],
        status: CapabilityStatus::Unknown,
        holds: None,
    });
    rig.harness.run();
    assert!(rig.has_label("Needs a model that can make audio for sound effect"));
    assert!(rig.has_label("No model you have can make audio for sound effect."));
    assert!(rig.has_label(
        "PolyWright can search the web for a model that makes audio. This installs web search \
         tools for all your agents."
    ));
    assert!(!rig.disabled("Allow web research"));
    rig.reveal_and_click("Not now");
    assert_eq!(
        rig.commands(),
        [Command::AllowWebResearch {
            request: cap(),
            allow: false,
            brave_key: None,
        }]
    );
    assert!(rig.has_label(
        "Not now. PolyWright won’t search the web for a model that can make audio for sound \
         effect."
    ));
}

#[test]
fn the_search_shows_how_long_it_has_run_and_what_it_reads() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    rig.emit(Event::ActivityStarted {
        id: ActivityId(9),
        label: "Coder".to_string(),
        kind: ActivityKind::Agent,
        cancellable: false,
    });
    rig.emit(Event::ScoutStarted { request: cap() });
    rig.harness.run();
    assert!(rig.has_label("Searching the web…"));
    assert!(rig.has_label_containing("For a model that reads .obj files · "));
    assert!(!rig.has_label_containing("Reading"));
    rig.emit(Event::ActivityStarted {
        id: ActivityId(10),
        label: "Provider scout".to_string(),
        kind: ActivityKind::Agent,
        cancellable: true,
    });
    rig.emit(Event::ActivityUpdated {
        id: ActivityId(10),
        detail: "Reading openrouter.ai".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label_containing(" · Reading openrouter.ai"));
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Request cap_1"));

    rig.refuse_capability("The search stopped.");
    rig.reveal_and_click("Retry");
    assert_eq!(
        rig.commands(),
        [Command::AllowWebResearch {
            request: cap(),
            allow: true,
            brave_key: None,
        }]
    );
}

fn found(rig: &mut Rig, how: ConnectHow, sources: &[&str]) {
    rig.emit(Event::ScoutFinished {
        request: cap(),
        unconnected: None,
        finding: Some(ScoutFinding {
            summary: "**OpenRouter** serves models that read OBJ.".to_string(),
            how,
            sources: sources.iter().map(|url| url.to_string()).collect(),
            serves: Vec::new(),
        }),
    });
    rig.harness.run();
}

fn endpoint(needs_key: bool, models: &[&str]) -> ConnectHow {
    ConnectHow::Endpoint {
        name: "OpenRouter".to_string(),
        base_url: "https://openrouter.ai/api/v1".to_string(),
        models: models.iter().map(|id| id.to_string()).collect(),
        needs_key,
    }
}

#[test]
fn a_finding_shows_its_summary_sources_and_how_to_connect_it() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    let source = "https://openrouter.ai/models?input=obj";
    found(
        &mut rig,
        endpoint(true, &["mesh-large"]),
        &[source, "ftp://nope"],
    );
    assert!(rig.has_label("WHAT THE SEARCH FOUND"));
    assert!(rig.has_label("CONNECT OPENROUTER"));
    assert!(rig.has_label("openrouter.ai"));
    assert!(rig.has_label("mesh-large"));
    assert!(rig.has_label("Sources"));
    rig.follow("openrouter.ai/models");
    assert_eq!(rig.links_opened(), [source]);
    rig.reveal_and_click("Details");
    assert!(rig.has_label("OpenAI-compatible endpoint OpenRouter at https://openrouter.ai/api/v1"));
    assert!(rig.has_label(source));

    rig.type_secret("OpenRouter key", "or-1");
    rig.reveal_and_click("Connect OpenRouter");
    assert_eq!(
        rig.commands(),
        [Command::ConnectProvider {
            request: cap(),
            how: endpoint(true, &["mesh-large"]),
            key: Some(Secret::new("or-1".to_string())),
        }]
    );
}

#[test]
fn an_endpoint_without_a_key_connects_in_one_click() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    found(&mut rig, endpoint(false, &[]), &[]);
    assert!(!rig.has_label("Sources"));
    rig.reveal_and_click("Connect OpenRouter");
    assert_eq!(
        rig.commands(),
        [Command::ConnectProvider {
            request: cap(),
            how: endpoint(false, &[]),
            key: None,
        }]
    );
}

#[test]
fn a_finding_on_a_known_service_names_it() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    found(&mut rig, api_key(None), &[]);
    assert!(rig.has_label("CONNECT OPENAI"));
    found(
        &mut rig,
        ConnectHow::SignIn {
            provider: "acme-ai".to_string(),
        },
        &[],
    );
    assert!(rig.has_label("Sign in to Acme Ai"));
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Browser sign-in to acme-ai"));
    found(
        &mut rig,
        ConnectHow::SignIn {
            provider: "meta".to_string(),
        },
        &[],
    );
    assert!(
        rig.has_label("Sign in to this provider"),
        "a hidden provider is never named"
    );
}

fn script(needs_key: bool, base_url: Option<&str>, models: &[&str]) -> ConnectHow {
    ConnectHow::Script {
        name: "Meshwise".to_string(),
        source: "fn models() {\n    [\"meshwise-1\"]\n}".to_string(),
        base_url: base_url.map(str::to_string),
        models: models.iter().map(|id| id.to_string()).collect(),
        needs_key,
        steps: Vec::new(),
    }
}

#[test]
fn a_script_is_shown_whole_and_approved_with_its_key() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    let how = script(true, Some("https://api.meshwise.dev"), &["meshwise-1"]);
    found(&mut rig, how.clone(), &[]);
    assert!(rig.has_label("Review this script before it runs"));
    assert!(rig.has_label("one-way door"));
    assert!(rig.has_label(
        "This script connects Meshwise so Mesh checker can read 3D models (.obj). It runs on \
         your computer, so read all of it before you approve."
    ));
    assert!(rig.has_label("api.meshwise.dev"));
    assert!(rig.has_label("meshwise-1"));
    assert!(rig.has_label("1\n2\n3"), "every line is numbered");
    assert!(rig.has_label("fn models() {\n    [\"meshwise-1\"]\n}"));
    assert!(rig.disabled("Approve the script"), "the key comes first");
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Rhai provider script Meshwise for https://api.meshwise.dev"));

    rig.type_secret("Meshwise key", "mw-1");
    rig.reveal_and_click("Approve the script");
    assert_eq!(
        rig.commands(),
        [
            Command::ApproveScript {
                request: cap(),
                approve: true,
            },
            Command::ConnectProvider {
                request: cap(),
                how,
                key: Some(Secret::new("mw-1".to_string())),
            },
        ]
    );
    assert!(rig.has_label("Connecting Meshwise and checking its models…"));
    assert!(rig.disabled("Decline the script"));
}

#[test]
fn a_script_without_a_key_is_approved_alone_or_declined() {
    let _trace = tracing_guard();
    let mut rig = needing_for("", CapabilityStatus::Unknown);
    found(&mut rig, script(false, None, &[]), &[]);
    assert!(rig.has_label_containing("so the task can read"));
    assert!(rig.has_label("Nothing stated"));
    assert!(!rig.has_label("Models"));
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Rhai provider script Meshwise"));
    rig.reveal_and_click("Approve the script");
    assert_eq!(
        rig.commands(),
        [Command::ApproveScript {
            request: cap(),
            approve: true,
        }]
    );
    rig.refuse_capability("The script didn’t load.");
    rig.reveal_and_click("Decline the script");
    assert_eq!(
        rig.commands(),
        [Command::ApproveScript {
            request: cap(),
            approve: false,
        }]
    );
    assert!(rig.has_label("You declined the script. Nothing was installed."));
}

#[test]
fn the_steps_to_get_access_show_as_a_numbered_list() {
    let _trace = tracing_guard();
    let steps = vec![
        "Sign up at https://foley.test".to_string(),
        "Pick a plan that includes API access".to_string(),
        "Create a key under Settings, API keys".to_string(),
    ];
    let keyed = ConnectHow::ApiKey {
        provider: "openai".to_string(),
        get_key_url: None,
        steps: steps.clone(),
    };
    let rig = needing(CapabilityStatus::NeedsProvider {
        offer: offer(keyed, vec![model("gpt-4o")]),
    });
    assert!(rig.has_label(&STEPS_TITLE.to_uppercase()));
    for (number, step) in ["1.", "2.", "3."].iter().zip(&steps) {
        assert!(rig.has_label(number), "{number}");
        assert!(rig.has_label(step), "{step}");
    }
    // A script's steps come before its key, under the source.
    let mut rig = needing(CapabilityStatus::Unknown);
    let ConnectHow::Script {
        name,
        source,
        base_url,
        models,
        needs_key,
        ..
    } = script(true, None, &["foley-forge-2"])
    else {
        unreachable!()
    };
    let how = ConnectHow::Script {
        name,
        source,
        base_url,
        models,
        needs_key,
        steps: vec!["Subscribe to the Creator plan".to_string()],
    };
    found(&mut rig, how, &[]);
    assert!(rig.has_label(&STEPS_TITLE.to_uppercase()));
    assert!(rig.has_label("1."));
    assert!(rig.has_label("Subscribe to the Creator plan"));
    // No steps, no list.
    let rig = needing(CapabilityStatus::NeedsProvider {
        offer: offer(api_key(None), Vec::new()),
    });
    assert!(!rig.has_label(&STEPS_TITLE.to_uppercase()));
}

#[test]
fn a_script_offered_for_a_known_service_is_reviewed_too() {
    let _trace = tracing_guard();
    let rig = needing(CapabilityStatus::NeedsProvider {
        offer: offer(script(false, None, &[]), Vec::new()),
    });
    assert!(rig.has_label("Approve the script"));
}

#[test]
fn a_search_that_found_nothing_can_search_again() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    rig.emit(Event::ScoutFinished {
        request: cap(),
        unconnected: None,
        finding: None,
    });
    rig.harness.run();
    assert!(rig.has_label("The search didn’t find a model that reads .obj files."));
    rig.reveal_and_click("Search again");
    assert_eq!(
        rig.commands(),
        [Command::AllowWebResearch {
            request: cap(),
            allow: true,
            brave_key: None,
        }]
    );
}

#[test]
fn dismissing_folds_the_card_and_a_refusal_reopens_it() {
    let _trace = tracing_guard();
    let mut rig = needing(CapabilityStatus::Unknown);
    rig.reveal_and_click("Dismiss the request for Mesh checker");
    assert_eq!(rig.commands(), [Command::DismissCapability(cap())]);
    assert!(rig.has_label("Dismissed: needs a model that can read 3D models (.obj)."));
    rig.refuse_capability("Couldn’t dismiss it.");
    assert!(rig.has_label("Couldn’t dismiss it."));
    assert!(rig.has_label("Allow web research"));
}
