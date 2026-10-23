//! Models & media and Project models: the routing tables at both levels, a
//! rule open with the picker, and a provider being set up from it.

use chrono::{DateTime, Utc};
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::Event;
use polywright_core::capability::resolve::Scope;
use polywright_core::capability::routing::{MediaRouting, RouteRule, RoutingView, RuleSource};
use polywright_core::capability::{
    ContentNeed, Direction, ModelInfo, ModelPricing, ProviderAuth, ProviderInfo,
};
use polywright_core::specialist::AgentSummary;
use polywright_ui::SettingsSection;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The routing scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("settings-media", Launch::Project, editor_level),
        Scene::app("settings-media-picker", Launch::Project, editor_picker),
        Scene::app("settings-project-media", Launch::Project, project_level),
        Scene::app(
            "settings-project-media-setup",
            Launch::Project,
            project_setup,
        ),
    ]
}

fn when() -> DateTime<Utc> {
    DateTime::from_timestamp(1_792_000_000, 0).expect("a time")
}

fn rule(
    mime: &str,
    direction: Direction,
    scope: Scope,
    models: &[&str],
    source: RuleSource,
    reason: &str,
) -> RouteRule {
    RouteRule {
        purpose: None,
        mime: mime.to_string(),
        direction,
        scope,
        models: models.iter().map(|m| m.to_string()).collect(),
        source,
        reason: reason.to_string(),
        decided_at: when(),
    }
}

/// A game project's tables: automatic choices for its art, the user's own
/// pick for video, and the user's editor-wide rules.
pub fn view() -> RoutingView {
    let project = MediaRouting {
        unfit: Vec::new(),
        rules: vec![
            rule(
                "image/png",
                Direction::Write,
                Scope::Agent,
                &["muse-image-1.0"],
                RuleSource::Auto,
                "Sprite artist runs on muse-image-1.0: it makes images (.png), and that is the \
                 best model set up that can.",
            ),
            rule(
                "video/*",
                Direction::Write,
                Scope::Agent,
                &["google/veo-3.1-fast", "muse-video-0.9"],
                RuleSource::User,
                "",
            ),
            rule(
                "model/obj",
                Direction::Write,
                Scope::Agent,
                &["meshy-5"],
                RuleSource::Auto,
                "Prop maker runs on meshy-5: it makes 3D models (.obj).",
            ),
            rule(
                "text/*",
                Direction::Read,
                Scope::InApp,
                &["muse-spark-1.3"],
                RuleSource::Auto,
                "PolyWright reads text with Meta's Muse Spark.",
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
                "",
            ),
            rule(
                "video/*",
                Direction::Write,
                Scope::Agent,
                &["muse-video-0.9"],
                RuleSource::User,
                "",
            ),
            rule(
                "audio/mpeg",
                Direction::Write,
                Scope::Agent,
                &["elevenlabs/eleven-v3"],
                RuleSource::User,
                "",
            ),
        ],
    };
    RoutingView::of(project, user)
}

fn agent(id: &str, name: &str, needs: &[(&str, Direction)]) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        description: String::new(),
        built_in: false,
        read_only: false,
        needs: needs
            .iter()
            .map(|(mime, direction)| ContentNeed {
                purpose: None,
                mime: mime.to_string(),
                direction: *direction,
                why: String::new(),
            })
            .collect(),
        route: None,
        status: None,
    }
}

fn agents() -> Vec<AgentSummary> {
    vec![
        agent(
            "sprite-artist",
            "Sprite artist",
            &[("image/png", Direction::Write)],
        ),
        agent(
            "tile-painter",
            "Tile painter",
            &[("image/png", Direction::Write)],
        ),
        agent(
            "trailer-cutter",
            "Trailer cutter",
            &[("video/mp4", Direction::Write)],
        ),
        agent(
            "prop-maker",
            "Prop maker",
            &[("model/obj", Direction::Write)],
        ),
    ]
}

fn model(
    provider: &str,
    id: &str,
    name: &str,
    configured: bool,
    price: Option<(&str, &str)>,
) -> ModelInfo {
    ModelInfo {
        context_window: None,
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: Some(name.to_string()),
        input_types: vec!["text/plain".to_string()],
        output_types: vec!["image/png".to_string()],
        supports_tools: false,
        configured,
        pricing: price.map(|(input, output)| ModelPricing {
            input_per_mtok: input.to_string(),
            output_per_mtok: output.to_string(),
            unit: None,
        }),
    }
}

fn provider(id: &str, name: &str, auth: ProviderAuth, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: name.to_string(),
        auth,
        configured,
    }
}

/// What Leviath could use to make PNGs.
fn candidates(mime: &str, scope: Scope) -> Event {
    Event::RouteCandidates {
        mime: mime.to_string(),
        direction: Direction::Write,
        scope,
        models: vec![
            model(
                "meta",
                "muse-image-1.0",
                "Muse Image 1.0",
                true,
                Some(("1.25", "10")),
            ),
            model(
                "openai",
                "gpt-image-1",
                "GPT Image 1",
                true,
                Some(("5", "40")),
            ),
            model("google", "imagen-4.0", "Imagen 4", false, Some(("2", "30"))),
            model("replicate", "flux-1.1-pro", "FLUX 1.1 Pro", false, None),
        ],
        providers: vec![
            provider("meta", "Meta", ProviderAuth::ApiKey, true),
            provider("openai", "OpenAI", ProviderAuth::ApiKey, true),
            provider("google", "Google", ProviderAuth::ApiKey, false),
            provider("replicate", "Replicate", ProviderAuth::SignIn, false),
        ],
    }
}

/// A project with its tables read, Settings open at `section`.
fn open(stage: &mut Stage, section: SettingsSection) {
    common::answer(
        stage,
        Startup {
            report: fixtures::ready_report(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.harness.state_mut().open_settings(Some(section));
    stage.settle();
    stage.emit(Event::Routing(Box::new(view())));
    stage.emit(Event::Agents(agents()));
    stage.settle();
}

/// Scroll the control named `label` into view and click it.
fn press(stage: &mut Stage, label: &str) {
    let control = stage
        .harness
        .query_all_by_label(label)
        .find(|node| node.accesskit_node().role() != Role::Label);
    if let Some(node) = control {
        node.scroll_to_me();
    }
    stage.settle();
    stage.click(label);
}

/// Scroll the picker into view.
fn show_picker(stage: &mut Stage) {
    if let Some(node) = stage.harness.query_all_by_label("Choose a model").next() {
        node.scroll_to_me();
    }
    stage.settle();
}

fn editor_level(stage: &mut Stage) {
    open(stage, SettingsSection::Media);
}

fn editor_picker(stage: &mut Stage) {
    open(stage, SettingsSection::Media);
    press(stage, "Edit image/png, makes, in agents");
    press(stage, "Add a model for image/png, makes, in agents");
    stage.emit(candidates("image/png", Scope::Agent));
    stage.settle();
    show_picker(stage);
}

fn project_level(stage: &mut Stage) {
    open(stage, SettingsSection::ProjectMedia);
}

fn project_setup(stage: &mut Stage) {
    open(stage, SettingsSection::ProjectMedia);
    press(stage, "Edit image/png, makes, in agents");
    press(stage, "Add a model for image/png, makes, in agents");
    stage.emit(candidates("image/png", Scope::Agent));
    stage.settle();
    press(stage, "Set up Google for imagen-4.0");
    if let Some(node) = stage.harness.query_all_by_label("Connect Google").next() {
        node.scroll_to_me();
    }
    stage.settle();
}
