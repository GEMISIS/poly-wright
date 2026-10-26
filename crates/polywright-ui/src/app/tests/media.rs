//! Models & media and Project models: the routing tables at both levels,
//! editing a rule, the picker of models, setting a provider up from it,
//! and adding a rule.

use chrono::DateTime;
use eframe::egui::OutputCommand;
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use polywright_core::capability::resolve::Scope;
use polywright_core::capability::routing::{
    MediaRouting, RouteRule, RoutingLevel, RoutingView, RuleSource,
};
use polywright_core::capability::{
    ConnectHow, ConnectOutcome, ContentNeed, Direction, ModelInfo, ModelPricing, ProviderAuth,
    ProviderInfo,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::specialist::AgentSummary;
use polywright_core::{Command, Event, Secret, Subject};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::ready_report;
use crate::views::settings_view::media::picker::{
    CONNECT_NOTE, FINISH_SIGN_IN, LISTING, MUSE_ONLY, NONE_FOUND,
};
use crate::views::settings_view::media::{
    EDITOR_EMPTY, EDITOR_INTRO, NO_MODEL, NOT_A_TYPE, PROJECT_EMPTY, PROJECT_INTRO, READING,
};

const IMAGES: &str = "image/png, makes, in agents";
const VIDEO: &str = "video/*, makes, in agents";
const IN_APP: &str = "image/*, reads, in polywright";

fn rule(
    mime: &str,
    direction: Direction,
    scope: Scope,
    models: &[&str],
    source: RuleSource,
) -> RouteRule {
    RouteRule {
        purpose: None,
        mime: mime.to_string(),
        direction,
        scope,
        models: models.iter().map(|m| m.to_string()).collect(),
        source,
        reason: "Sprite artist makes images.".to_string(),
        decided_at: DateTime::from_timestamp(1_792_000_000, 0).expect("a time"),
    }
}

/// A game project's tables: an automatic choice for its sprites, the
/// user's pick for video at both levels, and an editor rule for reading
/// pictures in the app.
fn view() -> RoutingView {
    let project = MediaRouting {
        unfit: Vec::new(),
        rules: vec![
            rule(
                "image/png",
                Direction::Write,
                Scope::Agent,
                &["muse-image-1.0"],
                RuleSource::Auto,
            ),
            rule(
                "video/*",
                Direction::Write,
                Scope::Agent,
                &["google/veo-3.1-fast", "muse-video-0.9"],
                RuleSource::User,
            ),
            rule(
                "model/obj",
                Direction::Write,
                Scope::Agent,
                &["meshy-5"],
                RuleSource::Auto,
            ),
            rule(
                "text/*",
                Direction::Read,
                Scope::InApp,
                &["muse-spark-1.3"],
                RuleSource::Auto,
            ),
        ],
    };
    let user = MediaRouting {
        unfit: Vec::new(),
        rules: vec![
            rule(
                "image/*",
                Direction::Read,
                Scope::InApp,
                &["muse-spark-1.3"],
                RuleSource::User,
            ),
            rule(
                "video/*",
                Direction::Write,
                Scope::Agent,
                &["muse-video-0.9"],
                RuleSource::User,
            ),
            rule(
                "audio/mpeg",
                Direction::Write,
                Scope::Agent,
                &["eleven-v3"],
                RuleSource::User,
            ),
            rule(
                "application/pdf",
                Direction::Read,
                Scope::Agent,
                &["muse-spark-1.3"],
                RuleSource::User,
            ),
        ],
    };
    RoutingView::of(project, user)
}

fn agents() -> Vec<AgentSummary> {
    let agent = |name: &str, mime: &str| AgentSummary {
        id: name.to_lowercase(),
        name: name.to_string(),
        description: String::new(),
        built_in: false,
        read_only: false,
        needs: vec![ContentNeed {
            purpose: None,
            mime: mime.to_string(),
            direction: Direction::Write,
            why: String::new(),
        }],
        route: None,
        status: None,
        stages: Vec::new(),
    };
    vec![
        agent("Sprite artist", "image/png"),
        agent("Cutter", "video/mp4"),
    ]
}

fn model(provider: &str, id: &str, configured: bool, priced: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: Vec::new(),
        output_types: Vec::new(),
        supports_tools: false,
        context_window: None,
        configured,
        pricing: priced.then(|| ModelPricing {
            input_per_mtok: "2".to_string(),
            output_per_mtok: "30".to_string(),
            unit: None,
        }),
    }
}

fn provider(id: &str, name: &str, auth: ProviderAuth) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: name.to_string(),
        auth,
        configured: false,
    }
}

/// What Leviath could use for `mime`.
fn candidates(mime: &str, direction: Direction, models: Vec<ModelInfo>) -> Event {
    Event::RouteCandidates {
        mime: mime.to_string(),
        direction,
        scope: Scope::Agent,
        models,
        providers: vec![
            provider("meta", "Meta", ProviderAuth::ApiKey),
            provider("openai", "OpenAI", ProviderAuth::ApiKey),
            provider("google", "Google", ProviderAuth::ApiKey),
            provider("replicate", "Replicate", ProviderAuth::SignIn),
            provider("local", "Local", ProviderAuth::None),
        ],
    }
}

fn png_models() -> Vec<ModelInfo> {
    vec![
        model("meta", "muse-image-1.0", true, true),
        model("openai", "gpt-image-1", true, false),
        model("google", "imagen-4.0", false, true),
        model("replicate", "flux-1.1-pro", false, false),
        model("local", "sd-xl", false, false),
        model("mystery", "odd-1", false, false),
    ]
}

impl Rig {
    /// The links the last frame asked the platform to open.
    fn opened_links(&self) -> Vec<String> {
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

    /// Whether the control `name` is turned off.
    fn off(&self, name: &str) -> bool {
        self.control(name).accesskit_node().is_disabled()
    }

    /// Activate the control `name` wherever it is scrolled to.
    fn tap(&mut self, name: &str) {
        self.reveal_and_click(name);
        self.harness.run();
    }
}

/// A project window with Settings open at `section`, nothing read yet.
fn opened(section: SettingsSection) -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(ready_report(), Vec::new());
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named("game"))));
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    if rig.has_label(crate::screens::project::drawer::CLOSE) {
        rig.click(crate::screens::project::drawer::CLOSE);
    }
    rig.commands();
    rig.harness.state_mut().open_settings(Some(section));
    rig.harness.run();
    rig
}

/// The same, with the tables and the agents read.
fn read(section: SettingsSection) -> Rig {
    let mut rig = opened(section);
    rig.emit(Event::Routing(Box::new(view())));
    rig.emit(Event::Agents(agents()));
    rig.harness.run();
    rig.commands();
    rig
}

fn set(
    level: RoutingLevel,
    mime: &str,
    direction: Direction,
    scope: Scope,
    models: &[&str],
) -> (RoutingLevel, RouteRule) {
    let rule = rule(mime, direction, scope, models, RuleSource::User);
    (level, rule)
}

/// The rule changes sent, without their times.
fn rules_sent(rig: &Rig) -> Vec<(RoutingLevel, String, Vec<String>)> {
    rig.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::SetRouteRule { level, rule } => {
                assert_eq!(rule.source, RuleSource::User);
                Some((level, rule.mime, rule.models))
            }
            _ => None,
        })
        .collect()
}

fn listing(mime: &str, direction: Direction) -> Command {
    Command::ListRouteCandidates {
        mime: mime.to_string(),
        direction,
        scope: Scope::Agent,
    }
}

#[test]
fn both_levels_show_every_rule_by_kind_with_where_it_comes_from() {
    let _trace = tracing_guard();
    let mut rig = opened(SettingsSection::Media);
    // The agents were asked for at start-up; the tables are asked for now.
    assert_eq!(rig.commands(), [Command::LoadRouting]);
    assert!(rig.has_label(EDITOR_INTRO));
    assert!(rig.has_label(READING));
    rig.emit(Event::Routing(Box::new(view())));
    rig.emit(Event::Agents(agents()));
    rig.harness.run();
    assert!(!rig.has_label(READING));
    for heading in ["TEXT", "IMAGES", "VIDEO", "AUDIO", "3D", "OTHER"] {
        assert!(rig.has_label(heading), "{heading}");
    }
    assert!(rig.has_label("Makes · In agents"));
    assert!(rig.has_label("Reads · In PolyWright"));
    assert!(rig.has_label("Automatic"));
    assert!(rig.has_label("Editor · you"));
    assert!(rig.has_label("Project · you"));
    assert!(rig.has_label("Used by Sprite artist"));
    assert!(rig.has_label("Used by Cutter"));
    assert!(rig.has_label("This project's own rule comes first."));
    // The same rules at the project's level, its own first.
    rig.click(SettingsSection::ProjectMedia.label());
    assert!(rig.has_label(PROJECT_INTRO));
    assert!(!rig.has_label("This project's own rule comes first."));
    // Opening Settings again reads the tables again; the agents are known.
    rig.click(crate::screens::settings::CLOSE);
    rig.harness.run();
    rig.commands();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::ProjectMedia));
    rig.harness.run();
    assert_eq!(rig.commands(), [Command::LoadRouting]);
}

#[test]
fn no_rules_say_so_and_a_refusal_shows_in_their_place() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.emit(Event::Setup(ready_report()));
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named("game"))));
    // Listing the agents at start-up was refused: they are asked for again.
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "Couldn't list the agents.".to_string(),
    });
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig.commands();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Media));
    rig.harness.run();
    assert_eq!(rig.commands(), [Command::LoadRouting, Command::LoadAgents]);
    // A refusal while the tables wait is theirs, though the agents wait too.
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "Couldn't read .polywright/models.toml.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("Couldn't read .polywright/models.toml."));
    assert!(!rig.has_label(READING));
    rig.emit(Event::Routing(Box::default()));
    rig.harness.run();
    assert!(rig.has_label(EDITOR_EMPTY));
    rig.click(SettingsSection::ProjectMedia.label());
    assert!(rig.has_label(PROJECT_EMPTY));
}

#[test]
fn a_rule_is_pinned_reordered_and_cleared_at_its_level() {
    let _trace = tracing_guard();
    let mut rig = read(SettingsSection::ProjectMedia);
    rig.tap(&format!("Edit {IMAGES}"));
    assert!(rig.has_label("TRIED IN THIS ORDER"));
    assert!(rig.off("Move muse-image-1.0 up") && rig.off("Move muse-image-1.0 down"));
    // An automatic choice can be cleared, to be chosen again.
    assert!(rig.has_label("Clearing it lets PolyWright choose again, and say why."));
    rig.tap(&format!("Pin {IMAGES}"));
    assert_eq!(
        rules_sent(&rig),
        [(
            RoutingLevel::Project,
            "image/png".to_string(),
            vec!["muse-image-1.0".to_string()]
        )]
    );
    assert!(rig.has_label("Saving…"));
    let mut pinned = view();
    let (_, made) = set(
        RoutingLevel::Project,
        "image/png",
        Direction::Write,
        Scope::Agent,
        &["muse-image-1.0"],
    );
    pinned.project.set(made);
    rig.emit(Event::Routing(Box::new(RoutingView::of(
        pinned.project,
        pinned.user,
    ))));
    rig.harness.run();
    assert!(rig.has_label("Saved"));
    assert!(!rig.has_label(&format!("Pin {IMAGES}")));
    rig.tap(&format!("Clear {IMAGES}"));
    assert_eq!(
        rig.commands(),
        [Command::ClearRouteRule {
            level: RoutingLevel::Project,
            mime: "image/png".to_string(),
            direction: Direction::Write,
            scope: Scope::Agent,
        }]
    );
    // Another row opens in its place; its models move and go.
    rig.tap(&format!("Edit {VIDEO}"));
    assert!(rig.has_label("Clearing it falls back to Editor · you: muse-video-0.9."));
    rig.tap("Move google/veo-3.1-fast down");
    rig.tap("Move muse-video-0.9 up");
    rig.tap("Remove google/veo-3.1-fast");
    let moved = vec![
        "muse-video-0.9".to_string(),
        "google/veo-3.1-fast".to_string(),
    ];
    assert_eq!(
        rules_sent(&rig),
        [
            (RoutingLevel::Project, "video/*".to_string(), moved.clone()),
            (RoutingLevel::Project, "video/*".to_string(), moved),
            (
                RoutingLevel::Project,
                "video/*".to_string(),
                vec!["muse-video-0.9".to_string()]
            ),
        ]
    );
    rig.tap(&format!("Done {VIDEO}"));
    assert!(!rig.has_label("TRIED IN THIS ORDER"));
}

#[test]
fn removing_the_last_model_clears_the_rule_or_does_nothing() {
    let _trace = tracing_guard();
    let mut rig = read(SettingsSection::Media);
    // The user's own rule goes.
    rig.tap("Edit audio/mpeg, makes, in agents");
    rig.tap("Remove eleven-v3");
    assert_eq!(
        rig.commands(),
        [Command::ClearRouteRule {
            level: RoutingLevel::User,
            mime: "audio/mpeg".to_string(),
            direction: Direction::Write,
            scope: Scope::Agent,
        }]
    );
    // A rule this level does not keep has nothing to clear.
    rig.tap(&format!("Edit {IMAGES}"));
    rig.tap("Remove muse-image-1.0");
    assert!(rig.commands().is_empty());
}

#[test]
fn the_picker_adds_a_model_and_sets_a_provider_up() {
    let _trace = tracing_guard();
    let mut rig = read(SettingsSection::ProjectMedia);
    rig.tap(&format!("Edit {IMAGES}"));
    rig.tap(&format!("Add a model for {IMAGES}"));
    assert_eq!(rig.commands(), [listing("image/png", Direction::Write)]);
    assert!(rig.has_label(LISTING));
    rig.emit(candidates("image/png", Direction::Write, png_models()));
    rig.harness.run();
    assert!(!rig.has_label(LISTING));
    assert!(rig.has_label("Added"));
    assert!(rig.has_label("muse-image-1.0 · Meta"));
    assert!(rig.has_label("$2 in · $30 out per 1M tokens"));
    assert!(rig.has_label("imagen-4.0 · Google · Not set up · API key"));
    assert!(rig.has_label("sd-xl · Local · Not set up · No sign-in"));
    assert!(rig.has_label("odd-1 · Mystery · Not set up · Set up in Leviath"));
    rig.tap("Add gpt-image-1");
    assert_eq!(
        rules_sent(&rig),
        [(
            RoutingLevel::Project,
            "image/png".to_string(),
            vec!["muse-image-1.0".to_string(), "gpt-image-1".to_string()]
        )]
    );
    // A key: where to get one, and Connect once it is typed.
    rig.tap("Set up Google for imagen-4.0");
    assert!(rig.has_label(CONNECT_NOTE));
    assert!(rig.off("Connect Google"));
    rig.control("Get a key").click_accesskit();
    rig.harness.step();
    assert_eq!(rig.opened_links(), ["https://aistudio.google.com/apikey"]);
    rig.harness.run();
    rig.type_into(Role::PasswordInput, "Google key", " g-key ");
    rig.tap("Connect Google");
    assert_eq!(
        rig.commands(),
        [Command::ConnectRouteProvider {
            how: ConnectHow::ApiKey {
                provider: "google".to_string(),
                get_key_url: Some("https://aistudio.google.com/apikey".to_string()),
            },
            key: Some(Secret::new("g-key".to_string())),
        }]
    );
    assert!(rig.off("Connect Google"), "busy");
    // Connected, the models are listed again.
    rig.emit(Event::ProviderConnected(ConnectOutcome::Done));
    rig.harness.run();
    assert_eq!(rig.commands(), [listing("image/png", Direction::Write)]);
    // Set up again closes it.
    rig.tap("Set up Google for imagen-4.0");
    assert!(!rig.has_label(CONNECT_NOTE));
    // A sign-in opens the browser, then waits to be checked again.
    rig.tap("Set up Replicate for flux-1.1-pro");
    rig.tap("Sign in to Replicate");
    assert_eq!(
        rig.commands(),
        [Command::ConnectRouteProvider {
            how: ConnectHow::SignIn {
                provider: "replicate".to_string(),
            },
            key: None,
        }]
    );
    let url = "https://replicate.com/signin";
    rig.emit(Event::ProviderConnected(ConnectOutcome::OpenInBrowser {
        url: url.to_string(),
    }));
    rig.harness.step();
    assert_eq!(rig.opened_links(), [url]);
    rig.harness.run();
    assert!(rig.has_label(FINISH_SIGN_IN));
    rig.commands();
    rig.tap("Check again");
    assert_eq!(rig.commands(), [listing("image/png", Direction::Write)]);
    // Nothing found, and the list closed.
    rig.emit(candidates("image/png", Direction::Write, Vec::new()));
    rig.harness.run();
    assert!(rig.has_label(NONE_FOUND));
    rig.tap(&format!("Add a model for {IMAGES}"));
    assert!(!rig.has_label(NONE_FOUND));
}

#[test]
fn polywright_s_own_rules_take_muse_models_only() {
    let _trace = tracing_guard();
    let mut rig = read(SettingsSection::Media);
    rig.tap(&format!("Edit {IN_APP}"));
    rig.tap(&format!("Add a model for {IN_APP}"));
    assert_eq!(rig.commands(), [listing("image/*", Direction::Read)]);
    rig.emit(candidates(
        "image/*",
        Direction::Read,
        vec![
            model("meta", "muse-spark-1.3", true, false),
            model("meta", "muse-vision-2", true, false),
            model("openai", "gpt-4o", true, false),
            model("google", "gemini-3", false, false),
        ],
    ));
    rig.harness.run();
    assert!(rig.has_label(MUSE_ONLY));
    assert!(rig.off("Add gpt-4o") && rig.off("Add gemini-3"));
    assert!(!rig.has_label("Set up Google for gemini-3"));
    rig.tap("Add muse-vision-2");
    assert_eq!(
        rules_sent(&rig),
        [(
            RoutingLevel::User,
            "image/*".to_string(),
            vec!["muse-spark-1.3".to_string(), "muse-vision-2".to_string()]
        )]
    );
}

#[test]
fn a_new_rule_starts_from_its_content_type() {
    let _trace = tracing_guard();
    let mut rig = read(SettingsSection::Media);
    rig.tap("Add a rule…");
    rig.tap("Cancel");
    assert!(!rig.has_label("New rule"));
    rig.tap("Add a rule…");
    rig.type_into(Role::TextInput, "Content type", "image");
    assert!(rig.has_label(NOT_A_TYPE));
    assert!(rig.off("Choose models…"));
    rig.type_into(Role::TextInput, "Content type", "/webp");
    assert!(!rig.has_label(NOT_A_TYPE));
    rig.tap("Reads");
    rig.tap("In PolyWright");
    rig.tap("Choose models…");
    assert_eq!(rig.commands(), [listing("image/webp", Direction::Read)]);
    assert!(rig.has_label("New"));
    assert!(rig.has_label(NO_MODEL));
    // Closed with no model, it is gone.
    rig.tap("Done image/webp, reads, in polywright");
    assert!(!rig.has_label(NO_MODEL));
    // Saved, it is the table's own.
    rig.tap("Add a rule…");
    rig.type_into(Role::TextInput, "Content type", "image/webp");
    rig.tap("Reads");
    rig.tap("In PolyWright");
    rig.tap("Choose models…");
    assert!(rig.has_label("New"));
    let mut saved = view();
    let (_, webp) = set(
        RoutingLevel::User,
        "image/webp",
        Direction::Read,
        Scope::InApp,
        &["muse-spark-1.3"],
    );
    saved.user.set(webp);
    rig.emit(Event::Routing(Box::new(RoutingView::of(
        saved.project,
        saved.user,
    ))));
    rig.harness.run();
    assert!(!rig.has_label("New"));
    rig.tap("Done image/webp, reads, in polywright");
    assert!(rig.has_label("image/webp"));
    // A rule that exists already just opens.
    rig.tap("Add a rule…");
    rig.type_into(Role::TextInput, "Content type", "audio/mpeg");
    rig.tap("Choose models…");
    assert!(rig.has_label("Move eleven-v3 up"));
    rig.tap("Done audio/mpeg, makes, in agents");
    assert!(rig.has_label("audio/mpeg"));
}
