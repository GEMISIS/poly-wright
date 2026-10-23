use super::*;
use crate::capability::resolve::META;
use crate::capability::{ConnectHow, ProviderAuth, ProviderInfo};

fn model(provider: &str, id: &str, inputs: &[&str], outputs: &[&str], on: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: inputs.iter().map(|s| s.to_string()).collect(),
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: outputs == ["text/*"],
        context_window: None,
        configured: on,
        pricing: None,
    }
}

fn models() -> Vec<ModelInfo> {
    vec![
        model(
            META,
            "muse-spark-1.3",
            &["text/*", "image/*", "video/*"],
            &["text/*"],
            true,
        ),
        model(
            META,
            "muse-image-1.0",
            &["text/*", "image/*"],
            &["image/*"],
            true,
        ),
        model(
            "openai",
            "gpt-image-2",
            &["text/*", "image/*"],
            &["image/*"],
            true,
        ),
        model(
            "google",
            "veo-3.1-fast",
            &["text/*", "image/*"],
            &["video/*"],
            false,
        ),
    ]
}

fn providers() -> Vec<ProviderInfo> {
    vec![ProviderInfo {
        id: "google".to_string(),
        name: "Google".to_string(),
        auth: ProviderAuth::ApiKey,
        configured: false,
    }]
}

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
        models: models.iter().map(|s| s.to_string()).collect(),
        source,
        reason: format!("{source:?} chose it"),
        decided_at: DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
    }
}

fn table(rules: Vec<RouteRule>) -> MediaRouting {
    MediaRouting {
        rules,
        unfit: Vec::new(),
    }
}

fn render() -> StageNeed {
    StageNeed {
        purpose: None,
        stage: "render".to_string(),
        reads: vec!["image/*".to_string()],
        writes: vec!["image/*".to_string()],
        tools: false,
        clarity: Default::default(),
    }
}

fn route(provider: &str, model: &str, bare: bool) -> StagePick {
    StagePick::Model {
        route: ModelRoute {
            provider: provider.to_string(),
            model: model.to_string(),
        },
        bare,
    }
}

fn with<T>(run: impl FnOnce(&Catalog<'_>) -> T) -> T {
    let models = models();
    let providers = providers();
    let order = vec!["openai".to_string(), META.to_string()];
    run(&Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    })
}

#[test]
fn a_project_user_rule_beats_the_user_s_which_beats_an_automatic_one() {
    let write = Direction::Write;
    let project_user = rule(
        "image/*",
        write,
        Scope::Agent,
        &["openai/gpt-image-2"],
        RuleSource::User,
    );
    let user_user = rule(
        "image/*",
        write,
        Scope::Agent,
        &["muse-image-1.0"],
        RuleSource::User,
    );
    let auto = rule(
        "image/*",
        write,
        Scope::Agent,
        &["muse-image-1.0"],
        RuleSource::Auto,
    );
    with(|catalog| {
        let project = table(vec![auto.clone(), project_user.clone()]);
        let user = table(vec![user_user.clone()]);
        let routed = resolve_routed(&render(), catalog, Scope::Agent, (&project, &user));
        assert_eq!(routed.pick, route("openai", "gpt-image-2", false));
        assert_eq!(routed.from, Some(RoutingLevel::Project));
        assert_eq!(routed.record, None);
        assert_eq!(
            routed.reason,
            "render runs on what your rules name for image/*."
        );
        // Without the project's own rule, the user's decides.
        let project = table(vec![auto.clone()]);
        let routed = resolve_routed(&render(), catalog, Scope::Agent, (&project, &user));
        assert_eq!(routed.pick, route(META, "muse-image-1.0", true));
        assert_eq!(routed.from, Some(RoutingLevel::User));
        // The effective table says the same.
        let all = effective(&table(vec![auto.clone(), project_user.clone()]), &user);
        assert_eq!(
            all,
            vec![EffectiveRule {
                rule: project_user.clone(),
                level: RoutingLevel::Project,
            }]
        );
        let video = rule(
            "video/*",
            write,
            Scope::Agent,
            &["google/veo-3.1-fast"],
            RuleSource::Auto,
        );
        let all = effective(&table(vec![video.clone()]), &user);
        assert_eq!(
            all,
            vec![
                EffectiveRule {
                    rule: user_user.clone(),
                    level: RoutingLevel::User,
                },
                EffectiveRule {
                    rule: video,
                    level: RoutingLevel::Project,
                },
            ]
        );
    });
}

#[test]
fn an_automatic_choice_sticks_while_it_still_routes() {
    let auto = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["openai/gpt-image-2"],
        RuleSource::Auto,
    );
    with(|catalog| {
        let project = table(vec![auto.clone()]);
        let routed = resolve_routed(
            &render(),
            catalog,
            Scope::Agent,
            (&project, &MediaRouting::default()),
        );
        // A fresh choice would be Meta's own; the recorded one is kept, and
        // said for this stage, not in the words recorded for the first.
        assert_eq!(routed.pick, route("openai", "gpt-image-2", false));
        assert_eq!(
            routed.reason,
            "render runs on openai/gpt-image-2, as this project chose before: it reads image/* \
             and makes image/*."
        );
        assert_eq!(routed.record, None);
    });
    // A kept Meta model is said as Meta's own, for the stage that asks.
    let meta = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["meta/muse-image-1.0", "muse-image-1.0"],
        RuleSource::Auto,
    );
    with(|catalog| {
        let project = table(vec![meta]);
        let paint = StageNeed {
            stage: "paint".to_string(),
            ..render()
        };
        let routed = resolve_routed(
            &paint,
            catalog,
            Scope::Agent,
            (&project, &MediaRouting::default()),
        );
        assert_eq!(routed.from, Some(RoutingLevel::Project));
        assert!(
            routed
                .reason
                .starts_with("paint runs on Meta's muse-image-1.0"),
            "{}",
            routed.reason
        );
    });
    // Once its model is gone, the resolver chooses again and records it.
    let gone = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["acme/old"],
        RuleSource::Auto,
    );
    let empty = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &[],
        RuleSource::Auto,
    );
    for stale in [gone, empty] {
        with(|catalog| {
            let project = table(vec![stale]);
            let routed = resolve_routed(
                &render(),
                catalog,
                Scope::Agent,
                (&project, &MediaRouting::default()),
            );
            assert_eq!(routed.pick, route(META, "muse-image-1.0", true));
            assert_eq!(routed.from, None);
            let record = routed.record.expect("a fresh choice is recorded");
            assert_eq!(
                record.models,
                vec![
                    "meta/muse-image-1.0".to_string(),
                    "muse-image-1.0".to_string()
                ]
            );
            assert_eq!(record.source, RuleSource::Auto);
            assert_eq!(
                (record.mime.as_str(), record.direction),
                ("image/*", Direction::Write)
            );
            assert_eq!(record.reason, routed.reason);
        });
    }
}

#[test]
fn a_rule_naming_an_unset_provider_offers_to_connect_it() {
    let veo = rule(
        "video/*",
        Direction::Write,
        Scope::Agent,
        &["veo-3.1-fast"],
        RuleSource::User,
    );
    let film = StageNeed {
        stage: "film".to_string(),
        writes: vec!["video/mp4".to_string()],
        ..StageNeed::default()
    };
    with(|catalog| {
        let routed = resolve_routed(
            &film,
            catalog,
            Scope::Agent,
            (&table(vec![veo.clone()]), &MediaRouting::default()),
        );
        assert_eq!(
            routed.pick,
            StagePick::Connect {
                offer: ProviderOffer {
                    provider: providers()[0].clone(),
                    models: vec![models()[3].clone()],
                    how: ConnectHow::ApiKey {
                        provider: "google".to_string(),
                        get_key_url: Some("https://aistudio.google.com/apikey".to_string()),
                    },
                },
            }
        );
    });
    // A provider Leviath doesn't list can't be offered, and a model it
    // doesn't know at all is passed over: the resolver decides.
    let models = models();
    let order = Vec::new();
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    let unknown = rule(
        "video/*",
        Direction::Write,
        Scope::Agent,
        &["nope"],
        RuleSource::User,
    );
    for rules in [vec![veo], vec![unknown]] {
        let routed = resolve_routed(
            &film,
            &catalog,
            Scope::Agent,
            (&table(rules), &MediaRouting::default()),
        );
        assert_eq!(
            routed.pick,
            StagePick::Unknown {
                mime: "video/mp4".to_string()
            }
        );
        assert_eq!(routed.record, None);
    }
}

#[test]
fn a_text_stage_has_no_rule_and_records_nothing() {
    let plan = StageNeed {
        stage: "plan".to_string(),
        tools: true,
        ..StageNeed::default()
    };
    with(|catalog| {
        let routed = resolve_routed(
            &plan,
            catalog,
            Scope::Agent,
            (&MediaRouting::default(), &MediaRouting::default()),
        );
        assert_eq!(routed.pick, route(META, "muse-spark-1.3", true));
        assert_eq!(routed.record, None);
        assert_eq!(routed.from, None);
        assert_eq!(governing(&plan), None);
        // A read is governed by what it reads.
        let look = StageNeed {
            reads: vec!["video/*".to_string()],
            ..plan.clone()
        };
        assert_eq!(
            governing(&look),
            Some(("video/*".to_string(), Direction::Read))
        );
    });
}

#[test]
fn polywright_s_own_rules_name_muse_models_only() {
    let mut own = rule(
        "video/*",
        Direction::Read,
        Scope::InApp,
        &["muse-spark-1.3", "meta/muse-wonder-1.0"],
        RuleSource::User,
    );
    assert_eq!(validate(&own), Ok(()));
    own.models.push(" google/gemini-3-pro ".to_string());
    assert_eq!(
        validate(&own),
        Err(
            "PolyWright itself runs on Meta's Muse models only, so google/gemini-3-pro can't be \
             used here. Set it for agents instead."
                .to_string()
        )
    );
    own.scope = Scope::Agent;
    assert_eq!(validate(&own), Ok(()));
    own.models = vec![" ".to_string()];
    assert_eq!(validate(&own), Err("Name at least one model.".to_string()));
    for mime in ["video", "/mp4", "video/", ""] {
        own.mime = mime.to_string();
        assert!(validate(&own).is_err(), "{mime}");
    }
}

#[test]
fn recording_never_overwrites_the_user_and_skips_what_is_known() {
    let user = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["openai/gpt-image-2"],
        RuleSource::User,
    );
    let auto = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["muse-image-1.0"],
        RuleSource::Auto,
    );
    let mut project = table(vec![user.clone()]);
    assert!(!project.record(auto.clone()));
    assert_eq!(project.rules, vec![user]);
    let mut project = MediaRouting::default();
    assert!(project.record(auto.clone()));
    assert!(!project.record(auto.clone()));
    let newer = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["openai/gpt-image-2"],
        RuleSource::Auto,
    );
    assert!(project.record(newer.clone()));
    assert_eq!(project.rules, vec![newer]);
    assert!(
        project
            .find("IMAGE/* ", Direction::Write, Scope::Agent)
            .is_some()
    );
    assert!(
        project
            .find("image/*", Direction::Read, Scope::Agent)
            .is_none()
    );
    assert!(project.clear("image/*", Direction::Write, Scope::Agent));
    assert!(!project.clear("image/*", Direction::Write, Scope::Agent));
    assert_eq!(project, MediaRouting::default());
}

#[test]
fn a_table_reads_back_from_toml() {
    let project = table(vec![rule(
        "video/*",
        Direction::Write,
        Scope::Agent,
        &["google/veo-3.1-fast"],
        RuleSource::Auto,
    )]);
    let text = toml::to_string(&project).unwrap();
    assert!(text.contains("use = \"agent\""), "{text}");
    assert!(text.contains("source = \"auto\""), "{text}");
    assert_eq!(toml::from_str::<MediaRouting>(&text).unwrap(), project);
    assert_eq!(
        toml::from_str::<MediaRouting>("").unwrap(),
        MediaRouting::default()
    );
    let mut bare = project.rules[0].clone();
    bare.reason.clear();
    let text = toml::to_string(&table(vec![bare])).unwrap();
    assert!(!text.contains("reason"), "{text}");
    assert_eq!(serde_json::to_value(RoutingLevel::User).unwrap(), "user");
}

#[test]
fn candidates_are_every_model_that_handles_the_type() {
    with(|catalog| {
        let ids = |list: Vec<ModelInfo>| list.into_iter().map(|m| m.model).collect::<Vec<_>>();
        assert_eq!(
            ids(candidates(
                "image/png",
                Direction::Write,
                Scope::Agent,
                catalog
            )),
            vec!["gpt-image-2", "muse-image-1.0"]
        );
        assert_eq!(
            ids(candidates(
                "image/png",
                Direction::Write,
                Scope::InApp,
                catalog
            )),
            vec!["muse-image-1.0"]
        );
        assert_eq!(
            ids(candidates(
                "video/*",
                Direction::Write,
                Scope::Agent,
                catalog
            )),
            vec!["veo-3.1-fast"]
        );
    });
}

#[test]
fn a_bare_rule_finds_its_model_on_the_first_provider_in_order() {
    let models = vec![
        model(
            "openrouter",
            "meta/muse-image-1.0",
            &["image/*"],
            &["image/*"],
            true,
        ),
        model(META, "muse-image-1.0", &["image/*"], &["image/*"], true),
    ];
    let order = vec![META.to_string()];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    let bare = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["muse-image-1.0"],
        RuleSource::User,
    );
    let routed = resolve_routed(
        &render(),
        &catalog,
        Scope::Agent,
        (&table(vec![bare]), &MediaRouting::default()),
    );
    assert_eq!(routed.pick, route(META, "muse-image-1.0", true));
    let pinned = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["openrouter/meta/muse-image-1.0"],
        RuleSource::User,
    );
    let routed = resolve_routed(
        &render(),
        &catalog,
        Scope::Agent,
        (&table(vec![pinned]), &MediaRouting::default()),
    );
    assert_eq!(
        routed.pick,
        route("openrouter", "meta/muse-image-1.0", false)
    );
}

#[test]
fn a_view_shows_both_tables_and_what_is_in_effect() {
    let user = table(vec![rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["x/y"],
        RuleSource::User,
    )]);
    let view = RoutingView::of(MediaRouting::default(), user.clone());
    assert_eq!(view.user, user);
    assert_eq!(view.effective[0].level, RoutingLevel::User);
}

#[test]
fn a_rule_naming_a_provider_that_cannot_be_connected_falls_through() {
    let models = vec![model("local", "veo-local", &[], &["video/*"], false)];
    let providers = vec![ProviderInfo {
        id: "local".to_string(),
        name: "Local".to_string(),
        auth: ProviderAuth::None,
        configured: false,
    }];
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &[],
    };
    let film = StageNeed {
        stage: "film".to_string(),
        writes: vec!["video/*".to_string()],
        ..StageNeed::default()
    };
    let user = rule(
        "video/*",
        Direction::Write,
        Scope::Agent,
        &["veo-local"],
        RuleSource::User,
    );
    let routed = resolve_routed(
        &film,
        &catalog,
        Scope::Agent,
        (&table(vec![user]), &MediaRouting::default()),
    );
    assert_eq!(
        routed.pick,
        StagePick::Unknown {
            mime: "video/*".to_string()
        }
    );
}

#[test]
fn the_project_table_is_kept_in_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load(dir.path()), Ok(MediaRouting::default()));
    let project = table(vec![rule(
        "audio/*",
        Direction::Write,
        Scope::Agent,
        &["openai/tts-2"],
        RuleSource::User,
    )]);
    save(dir.path(), &project).unwrap();
    assert_eq!(load(dir.path()), Ok(project.clone()));
    std::fs::write(dir.path().join(ROUTING_FILE), "rules = 3").unwrap();
    assert!(
        load(dir.path())
            .unwrap_err()
            .contains("is not a routing table")
    );
    let folder = dir.path().join("as-dir");
    std::fs::create_dir_all(folder.join(ROUTING_FILE)).unwrap();
    assert!(load(&folder).unwrap_err().contains("Couldn't read"));
    assert!(
        save(&folder, &project)
            .unwrap_err()
            .contains("Couldn't write")
    );
}

#[test]
fn an_automatic_choice_on_a_gateway_moves_to_meta_once_meta_serves_it() {
    let gateway = |on: bool| {
        vec![
            model(
                "openrouter",
                "meta/muse-image-1.0",
                &["text/*", "image/*"],
                &["image/*"],
                true,
            ),
            model(
                META,
                "muse-image-1.0",
                &["text/*", "image/*"],
                &["image/*"],
                on,
            ),
        ]
    };
    let order = vec!["openrouter".to_string(), META.to_string()];
    let old = rule(
        "image/*",
        Direction::Write,
        Scope::Agent,
        &["muse-image-1.0"],
        RuleSource::Auto,
    );
    let project = table(vec![old]);
    // Meta not set up: the recorded bare choice stands, on the gateway.
    let models = gateway(false);
    let kept = resolve_routed(
        &render(),
        &Catalog {
            models: &models,
            providers: &[],
            order: &order,
        },
        Scope::Agent,
        (&project, &MediaRouting::default()),
    );
    assert_eq!(kept.pick, route("openrouter", "meta/muse-image-1.0", true));
    assert_eq!(kept.record, None);
    // Meta set up: it is chosen again, Meta first with the bare fallback.
    let models = gateway(true);
    let moved = resolve_routed(
        &render(),
        &Catalog {
            models: &models,
            providers: &[],
            order: &order,
        },
        Scope::Agent,
        (&project, &MediaRouting::default()),
    );
    assert_eq!(moved.pick, route(META, "muse-image-1.0", false));
    let record = moved.record.expect("the new choice is recorded");
    assert_eq!(
        record.models,
        vec![
            "meta/muse-image-1.0".to_string(),
            "muse-image-1.0".to_string()
        ]
    );
}
