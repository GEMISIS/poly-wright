use super::*;

const LISTED: &str = include_str!("openrouter_ids.txt");

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(ToString::to_string).collect()
}

#[test]
fn every_id_is_bare_and_listed_by_openrouter() {
    let table = table();
    for model in &table.file.model {
        assert!(!model.id.contains('/'), "{} is not bare", model.id);
        let spellings: Vec<&str> = table
            .file
            .alias
            .iter()
            .filter(|alias| alias.id == model.id)
            .map(|alias| alias.spelling.as_str())
            .chain([model.id.as_str()])
            .collect();
        let hits = LISTED
            .lines()
            .filter(|line| spellings.contains(&line.rsplit('/').next().unwrap_or_default()))
            .count();
        assert!(hits >= 1, "{} should be listed", model.id);
    }
}

#[test]
fn the_snapshot_is_sorted() {
    let lines: Vec<&str> = LISTED.lines().collect();
    let mut sorted = lines.clone();
    sorted.sort_unstable();
    assert_eq!(lines, sorted);
}

#[test]
fn every_list_falls_back_across_makers_and_ends_on_meta() {
    let table = table();
    for role in Role::ALL {
        let list = table.list(role);
        assert_eq!(
            list.len(),
            table.names(role).len(),
            "{role:?} names a model"
        );
        let codex = list.iter().filter(|m| m.reach.contains(&Tier::Codex));
        assert!(codex.count() >= 2, "{role:?} needs two Codex models");
        let meta: Vec<_> = list
            .iter()
            .filter(|m| m.reach.contains(&Tier::Meta))
            .collect();
        assert_eq!(meta.len(), 1);
        assert_eq!(meta[0].id, list.last().unwrap().id);
        for model in list {
            assert!(!model.id.contains("-contributor"));
            assert!(!model.id.contains("fable") && !model.id.contains("astra"));
            assert!(model.reach.contains(&Tier::Openrouter));
            assert!(!model.notes.is_empty());
        }
    }
}

#[test]
fn aliases_fold_to_one_name() {
    let table = table();
    assert_eq!(table.canonical("muse-wonder"), "muse-wonder-1.0");
    assert_eq!(table.canonical("Muse-Wonder-1.0"), "muse-wonder-1.0");
    assert_eq!(table.canonical("muse-spark"), "muse-spark-1.3");
    assert_eq!(table.canonical("muse-spark-1.3"), "muse-spark-1.3");
    assert_eq!(table.canonical("muse-image-1.0"), "muse-image-1.0");
    assert_eq!(table.canonical("claude-opus-5.5"), "claude-opus-5.5");
}

#[test]
fn a_maker_comes_from_the_table_then_the_name_then_the_provider() {
    let table = table();
    assert_eq!(table.family_of("grok-4.7"), Some("xai"));
    assert_eq!(table.family_of("muse-wonder"), Some("meta"));
    for (name, family) in [
        ("claude-3", "anthropic"),
        ("gpt-5", "openai"),
        ("o3-mini", "openai"),
        ("imagen-4", "google"),
        ("kimi-k2", "moonshot"),
        ("deepseek-v4", "deepseek"),
        ("glm-5", "zhipu"),
        ("qwen3", "qwen"),
        ("muse-image-1.0", "meta"),
        ("Llama-5", "meta"),
    ] {
        assert_eq!(table.family_of(name), Some(family), "{name}");
    }
    assert_eq!(table.family_of("mystery-1"), None);
    assert_eq!(table.maker_of_route("openrouter", "x-ai/grok-4.7"), "xai");
    assert_eq!(
        table.maker_of_route("openrouter", "moonshotai/kimi-k3"),
        "moonshot"
    );
    assert_eq!(table.maker_of_route("openrouter", "Qwen/qwen3"), "qwen");
    assert_eq!(table.maker_of_route("openai", "gpt-6.1-sol"), "openai");
    assert_eq!(table.maker_of_route("someone", "mystery-1"), "someone");
    assert_eq!(table.maker_of_route("grok", "mystery-1"), "xai");
    assert_eq!(table.maker_of_route("xai", "mystery-1"), "xai");
    assert_eq!(table.maker_of_route("meta", "mystery-1"), "meta");
}

#[test]
fn rank_is_the_place_in_the_list_and_the_length_when_absent() {
    let table = table();
    assert_eq!(table.rank(Role::Defined, "claude-sonnet-5.5"), 1);
    assert_eq!(table.rank(Role::Defined, "muse-spark"), 5);
    assert_eq!(table.rank(Role::Open, "muse-wonder"), 6);
    assert_eq!(table.rank(Role::Defined, "claude-opus-5.5"), 6);
    assert_eq!(table.rank(Role::Defined, "unknown"), 6);
    assert_eq!(table.rank_canonical(Role::Defined, "gpt-6.1-sol"), 0);
}

#[test]
fn entries_name_models_never_providers() {
    let table = table();
    let entries = table.entries(Role::Fast);
    assert_eq!(entries[0], json!({"model": "claude-haiku-5.5"}));
    assert_eq!(entries.len(), 6);
}

#[test]
fn a_reviewer_list_puts_the_authors_maker_last() {
    let table = table();
    let ids = |author| -> Vec<&str> {
        table
            .reviewer_list(author)
            .iter()
            .map(|model| model.id.as_str())
            .collect()
    };
    assert_eq!(
        ids(Some("anthropic")),
        [
            "gemini-4-argon",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "muse-wonder-1.0",
            "claude-opus-5.5",
            "claude-sonnet-5.5"
        ]
    );
    assert_eq!(ids(Some("meta")).last().copied(), Some("muse-wonder-1.0"));
    assert_eq!(ids(Some("meta"))[0], "claude-opus-5.5");
    assert_eq!(ids(None), table.names(Role::Review));
}

#[test]
fn a_role_list_is_recognized_whole_or_partitioned() {
    let table = table();
    for role in Role::STAGE {
        assert_eq!(table.is_role_list(&table.names(role)), Some(role));
    }
    let partitioned: Vec<String> = table
        .reviewer_list(Some("anthropic"))
        .iter()
        .map(|model| model.id.clone())
        .collect();
    assert_eq!(table.is_role_list(&partitioned), Some(Role::Review));
    assert_eq!(table.is_role_list(&strings(&["gpt-6.1-sol"])), None);
}

#[test]
fn words_name_every_role_once() {
    let words = table().words();
    for role in Role::STAGE {
        assert_eq!(words.matches(&format!("- {} (", role.word())).count(), 1);
        assert!(words.contains(role.purpose()));
    }
    // Chat is the Project Agent's own, never offered to an agent stage.
    assert!(!words.contains("- chat ("));
    assert!(words.contains("claude-haiku-5.5"));
}

#[test]
fn roles_parse_from_their_words() {
    for role in Role::ALL {
        let spelled = format!(" {} ", role.word().to_uppercase());
        assert_eq!(Role::parse(&spelled), Some(role));
    }
    assert_eq!(Role::parse("nonsense"), None);
    assert!(
        Role::Chat
            .purpose()
            .starts_with("the Project Agent's own conversation turns")
    );
    assert!(Role::Decide.purpose().starts_with("one narrow choice"));
}

#[test]
fn a_stages_role_follows_its_clarity() {
    assert_eq!(Role::for_clarity(Clarity::Defined, true), Role::Defined);
    assert_eq!(Role::for_clarity(Clarity::Open, false), Role::Open);
    assert_eq!(Role::for_clarity(Clarity::ByTask, true), Role::Open);
    assert_eq!(Role::for_clarity(Clarity::ByTask, false), Role::Defined);
    for clarity in [Clarity::Defined, Clarity::Open, Clarity::ByTask] {
        for ambiguous in [false, true] {
            assert_ne!(Role::for_clarity(clarity, ambiguous), Role::Chat);
        }
    }
}

#[test]
fn a_stage_role_round_trips() {
    let plain = StageRole {
        stage: "build".into(),
        role: Role::Defined,
        reviews: None,
    };
    let text = serde_json::to_string(&plain).unwrap();
    assert_eq!(text, r#"{"stage":"build","role":"defined"}"#);
    assert_eq!(serde_json::from_str::<StageRole>(&text).unwrap(), plain);
    let review = StageRole {
        stage: "check".into(),
        role: Role::Review,
        reviews: Some("build".into()),
    };
    let text = serde_json::to_string(&review).unwrap();
    assert_eq!(serde_json::from_str::<StageRole>(&text).unwrap(), review);
}

#[test]
fn tiers_are_spelled_in_lowercase() {
    let text = serde_json::to_string(&Tier::Openrouter).unwrap();
    assert_eq!(text, "\"openrouter\"");
}

#[test]
fn every_id_of_every_role_list_has_a_model_row() {
    let table = table();
    for role in Role::ALL {
        let listed = &table.file.roles[&role];
        assert_eq!(table.list(role).len(), listed.len(), "{role:?}");
        assert_eq!(table.names(role), *listed, "{role:?}");
        assert_eq!(table.entries(role).len(), listed.len(), "{role:?}");
    }
    assert_eq!(table.file.roles.len(), Role::ALL.len());
}

/// A table whose chat list differs from open.
const DISTINCT: &str = r#"alias = []

[[model]]
id = "alpha"
family = "anthropic"
reach = ["openrouter"]
notes = "a"

[[model]]
id = "beta"
family = "openai"
reach = ["openrouter"]
notes = "b"

[[model]]
id = "gamma"
family = "google"
reach = ["openrouter"]
notes = "c"

[roles]
defined = ["alpha"]
open = ["alpha", "beta"]
review = ["alpha"]
design = ["alpha"]
vision = ["alpha"]
fast = ["alpha"]
chat = ["gamma", "beta"]
decide = ["beta", "gamma"]
"#;

#[test]
fn a_chat_list_that_differs_from_open_is_never_a_stage_list() {
    let table = Roles::parse(DISTINCT).unwrap();
    assert_eq!(table.names(Role::Chat), strings(&["gamma", "beta"]));
    assert_eq!(table.is_role_list(&table.names(Role::Chat)), None);
    assert_eq!(
        table.is_role_list(&table.names(Role::Open)),
        Some(Role::Open)
    );
    assert!(Roles::parse("nonsense =").is_err());
    assert_eq!(table.names(Role::Decide), strings(&["beta", "gamma"]));
    assert_eq!(table.is_role_list(&table.names(Role::Decide)), None);
    assert_eq!(Role::STAGE.len() + 2, Role::ALL.len());
    assert!(!Role::STAGE.contains(&Role::Decide));
}
