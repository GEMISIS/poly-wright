use super::*;
use crate::capability::resolve::META;
use crate::capability::{ModelRoute, ProviderAuth, ProviderInfo};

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

fn route(provider: &str, model: &str) -> StagePick {
    StagePick::Model {
        route: ModelRoute {
            provider: provider.to_string(),
            model: model.to_string(),
        },
        bare: true,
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
fn a_stage_runs_on_the_resolvers_pick_with_why() {
    with(|catalog| {
        let routed = resolve_routed(&render(), catalog, Scope::Agent, &UnfitMarks::default());
        assert_eq!(routed.pick, route(META, "muse-image-1.0"));
        assert!(
            routed.reason.contains("muse-image-1.0"),
            "{}",
            routed.reason
        );
    });
}

#[test]
fn a_model_marked_unfit_for_the_purpose_is_passed_over() {
    let mut marks = UnfitMarks::default();
    assert!(marks.mark_unfit("vendor/muse-image-1.0", "Sprite Sheet", "refused"));
    assert!(!marks.mark_unfit("muse-image-1.0", "sprite_sheet", "again"));
    assert!(marks.is_unfit("muse-image-1.0", "sprite sheet"));
    assert!(!marks.is_unfit("muse-image-1.0", "icon"));
    with(|catalog| {
        let sprite = StageNeed {
            purpose: Some("sprite_sheet".to_string()),
            ..render()
        };
        let routed = resolve_routed(&sprite, catalog, Scope::Agent, &marks);
        assert_eq!(routed.pick, route("openai", "gpt-image-2"));
        // Another purpose, or none, still takes it.
        let routed = resolve_routed(&render(), catalog, Scope::Agent, &marks);
        assert_eq!(routed.pick, route(META, "muse-image-1.0"));
    });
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
fn the_unfit_marks_are_kept_in_the_projects_folder() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load(dir.path()), Ok(UnfitMarks::default()));
    let mut marks = UnfitMarks::default();
    marks.mark_unfit("lyria-002", "sound_effect", "it makes music");
    save(dir.path(), &marks).unwrap();
    assert_eq!(load(dir.path()), Ok(marks.clone()));
    std::fs::write(dir.path().join(UNFIT_FILE), "unfit = 3").unwrap();
    assert!(
        load(dir.path())
            .unwrap_err()
            .contains("is not a list of unfit models")
    );
    let folder = dir.path().join("as-dir");
    std::fs::create_dir_all(folder.join(UNFIT_FILE)).unwrap();
    assert!(load(&folder).unwrap_err().contains("Couldn't read"));
    assert!(
        save(&folder, &marks)
            .unwrap_err()
            .contains("Couldn't write")
    );
}

#[test]
fn a_mark_with_a_time_lapses_and_one_without_holds_for_good() {
    let dir = tempfile::tempdir().unwrap();
    // A mark written before marks could lapse has no time: it holds.
    std::fs::write(
        dir.path().join(UNFIT_FILE),
        "[[unfit]]\nmodel = \"tunesmith-1\"\npurpose = \"music\"\nreason = \"refused\"\n\
         decided_at = \"2026-10-01T00:00:00Z\"\n",
    )
    .unwrap();
    let mut marks = load(dir.path()).unwrap();
    assert_eq!(marks.unfit[0].until, None);
    assert!(marks.is_unfit("tunesmith-1", "music"));
    // A mark that lapsed counts as none, and a new mark replaces it.
    let hour = chrono::Duration::hours(1);
    let past = Some(Utc::now() - hour);
    assert!(marks.mark_unfit_until("sora-2", "video", "down", past));
    assert!(!marks.is_unfit("sora-2", "video"));
    let later = Some(Utc::now() + hour);
    assert!(marks.mark_unfit_until("sora-2", "video", "down", later));
    assert!(marks.is_unfit("sora-2", "video"));
    assert_eq!(marks.unfit.len(), 2);
    // Its time is kept.
    save(dir.path(), &marks).unwrap();
    assert_eq!(load(dir.path()).unwrap().unfit[1].until, later);
    // A shorter mark changes nothing; marking it for good does.
    assert!(!marks.mark_unfit_until("sora-2", "video", "down", Some(Utc::now())));
    assert!(marks.mark_unfit("sora-2", "video", "retired"));
    assert_eq!(marks.unfit[1].until, None);
    assert_eq!(marks.unfit[1].reason, "retired");
    // Nothing outlasts a mark for good.
    assert!(!marks.mark_unfit_until("sora-2", "video", "down", later));
    assert!(!marks.mark_unfit("sora-2", "video", "retired"));
    // A mark lapsed at `now` no longer marks.
    let mark = &marks.unfit[1];
    assert!(mark.marks("sora-2", "video", Utc::now()));
    let lapsed = UnfitModel {
        until: past,
        ..mark.clone()
    };
    assert!(!lapsed.holds_at(Utc::now()));
}

#[test]
fn a_retired_project_table_reads_back_its_rules_and_marks() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load_retired(dir.path()), Ok(None));
    std::fs::write(
        dir.path().join(RETIRED_FILE),
        r#"
[[rules]]
mime = "audio/*"
direction = "write"
use = "agent"
models = ["google/lyria-002"]
source = "user"
decided_at = "2027-01-15T08:00:00Z"

[[rules]]
mime = "audio/*"
models = ["elevenlabs/sfx-1", "tts-2"]
purpose = "sound_effect"

[[unfit]]
model = "lyria-002"
purpose = "sound_effect"
reason = "it makes music"
decided_at = "2027-01-15T08:00:00Z"
"#,
    )
    .unwrap();
    let retired = load_retired(dir.path()).unwrap().unwrap();
    assert!(!retired.is_empty());
    let said: Vec<String> = retired.rules.iter().map(RetiredRule::describe).collect();
    assert_eq!(
        said,
        vec![
            "audio/* -> google/lyria-002",
            "audio/* (sound_effect) -> elevenlabs/sfx-1, tts-2"
        ]
    );
    assert_eq!(retired.unfit.len(), 1);
    assert!(Retired::default().is_empty());
    let marks_only = Retired {
        rules: Vec::new(),
        unfit: retired.unfit.clone(),
    };
    assert!(!marks_only.is_empty());
    std::fs::write(dir.path().join(RETIRED_FILE), "rules = 3").unwrap();
    assert!(
        load_retired(dir.path())
            .unwrap_err()
            .contains("is not a routing table")
    );
    let folder = dir.path().join("as-dir");
    std::fs::create_dir_all(folder.join(RETIRED_FILE)).unwrap();
    assert!(load_retired(&folder).unwrap_err().contains("Couldn't read"));
}
