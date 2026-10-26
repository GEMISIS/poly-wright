use chrono::DateTime;
use polywright_core::capability::resolve::Scope;
use polywright_core::capability::routing::{
    MediaRouting, RouteRule, RoutingLevel, RoutingView, RuleSource,
};
use polywright_core::capability::{ContentNeed, Direction, ModelInfo, ModelPricing, ProviderAuth};
use polywright_core::specialist::AgentSummary;

use super::*;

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
        reason: String::new(),
        decided_at: DateTime::from_timestamp(1_792_000_000, 0).expect("a time"),
    }
}

fn key(mime: &str, direction: Direction, scope: Scope) -> RouteKey {
    (mime.to_string(), direction, scope)
}

fn model(provider: &str, id: &str) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: Vec::new(),
        output_types: Vec::new(),
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

#[test]
fn families_group_content_by_its_kind() {
    let cases = [
        ("text/markdown", Family::Text),
        ("Image/PNG", Family::Image),
        ("video/*", Family::Video),
        ("audio/mpeg", Family::Audio),
        ("model/obj", Family::ThreeD),
        ("application/pdf", Family::Other),
        ("*/*", Family::Other),
    ];
    for (mime, family) in cases {
        assert_eq!(Family::of(mime), family, "{mime}");
    }
    let titles: Vec<&str> = Family::ALL.iter().map(|f| f.title()).collect();
    assert_eq!(titles, ["Text", "Images", "Video", "Audio", "3D", "Other"]);
}

#[test]
fn rows_hold_each_rule_once_in_order() {
    let project = MediaRouting {
        unfit: Vec::new(),
        rules: vec![
            rule(
                "video/*",
                Direction::Write,
                Scope::Agent,
                &["veo"],
                RuleSource::User,
            ),
            rule(
                "image/png",
                Direction::Write,
                Scope::Agent,
                &["muse-image-1.0"],
                RuleSource::Auto,
            ),
        ],
    };
    let user = MediaRouting {
        unfit: Vec::new(),
        rules: vec![
            rule(
                "Video/*",
                Direction::Write,
                Scope::Agent,
                &["muse-video"],
                RuleSource::User,
            ),
            rule(
                "image/png",
                Direction::Read,
                Scope::InApp,
                &["muse-spark-1.3"],
                RuleSource::User,
            ),
        ],
    };
    let view = RoutingView::of(project, user);
    let draft = key("audio/mpeg", Direction::Write, Scope::Agent);
    let rows = rows(&view, RoutingLevel::User, Some(&draft));
    let keys: Vec<(&str, Direction)> = rows.iter().map(|r| (r.key.0.as_str(), r.key.1)).collect();
    assert_eq!(
        keys,
        [
            ("image/png", Direction::Read),
            ("image/png", Direction::Write),
            ("video/*", Direction::Write),
            ("audio/mpeg", Direction::Write),
        ]
    );
    // The user's video rule is overridden by the project's own.
    let video = &rows[2];
    assert!(video.pinned() && video.overridden(RoutingLevel::User));
    assert_eq!(video.models(), ["muse-video"]);
    assert_eq!(
        source_text(video.effective.expect("in effect")),
        "Project · you"
    );
    // The project's automatic choice is not the user's own.
    let made = &rows[1];
    assert!(!made.pinned() && !made.overridden(RoutingLevel::User));
    assert_eq!(made.models(), ["muse-image-1.0"]);
    assert_eq!(source_text(made.effective.expect("in effect")), "Automatic");
    assert_eq!(
        source_text(rows[0].effective.expect("in effect")),
        "Editor · you"
    );
    // The draft has nothing yet.
    assert!(rows[3].models().is_empty() && rows[3].effective.is_none());
    // At the project's level, its own rules are the ones it keeps.
    let at_project = super::rows(&view, RoutingLevel::Project, None);
    assert_eq!(at_project.len(), 3);
    assert!(
        at_project
            .iter()
            .all(|row| !row.overridden(RoutingLevel::Project))
    );
    assert!(std::ptr::eq(
        table(&view, RoutingLevel::Project),
        &view.project
    ));
}

#[test]
fn source_details_say_why_and_when() {
    let mut chosen = rule(
        "image/png",
        Direction::Write,
        Scope::Agent,
        &["m"],
        RuleSource::Auto,
    );
    let at = |rule: &RouteRule| EffectiveRule {
        rule: rule.clone(),
        level: RoutingLevel::Project,
    };
    assert_eq!(
        source_detail(&at(&chosen)),
        "PolyWright chose it Oct 14, 2026."
    );
    chosen.reason = "It makes images.".to_string();
    assert_eq!(
        source_detail(&at(&chosen)),
        "It makes images. Chosen Oct 14, 2026."
    );
    chosen.source = RuleSource::User;
    assert_eq!(source_detail(&at(&chosen)), "You chose it Oct 14, 2026.");
}

#[test]
fn words_for_rows() {
    assert_eq!(
        key_text(&key(" image/png ", Direction::Write, Scope::Agent)),
        "image/png, makes, in agents"
    );
    assert_eq!(
        key_text(&key("text/*", Direction::Read, Scope::InApp)),
        "text/*, reads, in polywright"
    );
    let pricing = ModelPricing {
        input_per_mtok: " 3 ".to_string(),
        output_per_mtok: "15".to_string(),
        unit: None,
    };
    assert_eq!(price_text(&pricing), "$3 in · $15 out per 1M tokens");
    let unit = polywright_core::capability::UnitPrice {
        usd: "0.04".to_string(),
        unit: "IMAGE".to_string(),
        label: "img".to_string(),
    };
    let image = ModelPricing {
        input_per_mtok: "0".to_string(),
        output_per_mtok: "0.0".to_string(),
        unit: Some(unit.clone()),
    };
    assert_eq!(price_text(&image), "$0.04/img");
    // Billed both ways, or only partly by the token.
    let both = ModelPricing {
        unit: Some(unit),
        ..pricing.clone()
    };
    assert_eq!(
        price_text(&both),
        "$0.04/img · $3 in · $15 out per 1M tokens"
    );
    let half = ModelPricing {
        input_per_mtok: "0".to_string(),
        ..both
    };
    assert_eq!(
        price_text(&half),
        "$0.04/img · $0 in · $15 out per 1M tokens"
    );
    let auths = [
        ProviderAuth::ApiKey,
        ProviderAuth::SignIn,
        ProviderAuth::None,
        ProviderAuth::Other,
    ]
    .map(auth_text);
    assert_eq!(
        auths,
        ["API key", "Sign-in", "No sign-in", "Set up in Leviath"]
    );
    assert!(mime_ok(" image/png ") && mime_ok("video/*"));
    assert!(!mime_ok("image") && !mime_ok("/png") && !mime_ok("image/") && !mime_ok("a/b/c"));
}

#[test]
fn clearing_falls_back_by_precedence() {
    let project = MediaRouting {
        unfit: Vec::new(),
        rules: vec![rule(
            "video/*",
            Direction::Write,
            Scope::Agent,
            &["veo"],
            RuleSource::User,
        )],
    };
    let user = MediaRouting {
        unfit: Vec::new(),
        rules: vec![rule(
            "video/*",
            Direction::Write,
            Scope::Agent,
            &["muse-video", "veo"],
            RuleSource::User,
        )],
    };
    let view = RoutingView::of(project, user);
    let video = key("video/*", Direction::Write, Scope::Agent);
    let to_user = fallback(&view, RoutingLevel::Project, &video);
    assert_eq!(
        fallback_text(to_user.as_ref()),
        "Clearing it falls back to Editor · you: muse-video, veo."
    );
    let to_project = fallback(&view, RoutingLevel::User, &video);
    assert_eq!(
        to_project.expect("the project's").level,
        RoutingLevel::Project
    );
    let view = RoutingView::of(MediaRouting::default(), view.user.clone());
    assert_eq!(
        fallback_text(fallback(&view, RoutingLevel::User, &video).as_ref()),
        "Clearing it lets PolyWright choose again, and say why."
    );
}

#[test]
fn agents_use_the_rules_that_govern_their_needs() {
    let agent = |name: &str, mime: &str, direction: Direction| AgentSummary {
        id: name.to_lowercase(),
        name: name.to_string(),
        description: String::new(),
        built_in: false,
        read_only: false,
        needs: vec![ContentNeed {
            purpose: None,
            mime: mime.to_string(),
            direction,
            why: String::new(),
        }],
        route: None,
        status: None,
        stages: Vec::new(),
    };
    let agents = [
        agent("Sprite artist", "image/png", Direction::Write),
        agent("Critic", "image/png", Direction::Read),
        agent("Cutter", "video/mp4", Direction::Write),
    ];
    let images = key("image/*", Direction::Write, Scope::Agent);
    assert_eq!(used_by(&agents, &images), ["Sprite artist"]);
    let in_app = key("image/*", Direction::Write, Scope::InApp);
    assert!(used_by(&agents, &in_app).is_empty());
}

#[test]
fn a_model_is_named_bare_unless_another_comes_first() {
    let on_gateway = model("openrouter", "meta/muse-image-1.0");
    let on_meta = model("meta", "muse-image-1.0");
    let other = model("openai", "gpt-image-1");
    let listed_models = [on_meta.clone(), on_gateway.clone(), other.clone()];
    assert_eq!(model_name(&listed_models, &on_meta), "muse-image-1.0");
    assert_eq!(
        model_name(&listed_models, &on_gateway),
        "openrouter/meta/muse-image-1.0"
    );
    assert_eq!(model_name(&listed_models, &other), "gpt-image-1");
    let names = ["muse-image-1.0".to_string()];
    assert!(listed(&names, &listed_models, &on_meta));
    assert!(!listed(&names, &listed_models, &on_gateway));
    let pinned = ["openai/gpt-image-1".to_string()];
    assert!(listed(&pinned, &listed_models, &other));
}
