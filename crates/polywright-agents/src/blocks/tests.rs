//! Tests for the blocks: what each declares, and how each renders on a
//! machine.

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::routing::UnfitMarks;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};

use super::*;

/// A connected model of `provider` that takes text and pictures and makes
/// pictures.
fn image_model(provider: &str, id: &str) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: vec!["image/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// `model`, its provider not set up.
fn unconnected(mut model: ModelInfo) -> ModelInfo {
    model.configured = false;
    model
}

/// A machine with `models`, each provider set up when one of its models
/// is, routed in the order the providers first appear.
fn machine(models: Vec<ModelInfo>) -> ModelSnapshot {
    let mut order: Vec<String> = Vec::new();
    for model in &models {
        if !order.contains(&model.provider) {
            order.push(model.provider.clone());
        }
    }
    let providers = order
        .iter()
        .map(|id| ProviderInfo {
            id: id.clone(),
            name: id.to_uppercase(),
            auth: ProviderAuth::ApiKey,
            configured: models
                .iter()
                .any(|model| model.provider == *id && model.configured),
        })
        .collect();
    ModelSnapshot {
        models,
        providers,
        order,
        unfit: Vec::new(),
        mime_rows: ModelSnapshot::rows_of(&MimeRegistry::builtin()),
    }
}

/// The bare names `stage` of `graph` lists.
fn models_of(graph: &Value, stage: &str) -> Vec<String> {
    let stages = graph["stages"].as_array().unwrap();
    let stage = stages.iter().find(|s| s["name"] == stage).unwrap();
    let models = stage["model"]["models"].as_array().unwrap();
    models.iter().map(|entry| text(&entry["model"])).collect()
}

#[test]
fn the_blocks_are_found_by_id_and_installed_under_polywrights_prefix() {
    let ids: Vec<&str> = all().iter().map(|block| block.id).collect();
    assert_eq!(ids, [MAKE_IMAGE_ID, MAKE_SPRITE_ID, CHECK_ID]);
    assert_eq!(
        block("make-sprite").map(|block| block.name),
        Some("Make sprite")
    );
    assert_eq!(block("make-song"), None);
    let names: Vec<String> = all().iter().map(Block::blueprint_name).collect();
    assert_eq!(
        names,
        [
            "polywright-make-image",
            "polywright-make-sprite",
            "polywright-check"
        ]
    );
}

#[test]
fn a_block_says_what_it_takes_and_what_it_hands_back() {
    let image = block(MAKE_IMAGE_ID).unwrap();
    let inputs: Vec<(String, String, bool)> = image
        .inputs()
        .into_iter()
        .map(|input| (input.name, input.kind, input.required))
        .collect();
    let input =
        |name: &str, kind: &str, required: bool| (name.to_string(), kind.to_string(), required);
    assert_eq!(
        inputs,
        [
            input("task", "text", true),
            input("instructions", "text", false),
            input("context", "text", false),
            input("spec", "text", false),
            input("note", "text", false),
            input("references", "list of file (image/*)", false),
            input(
                "reference_paths",
                "list of path in the working directory",
                false
            ),
            input("model", "model", false),
        ]
    );
    assert_eq!(
        image.artifacts(),
        [BlockArtifact {
            name: "image".to_string(),
            mime: "image/*".to_string(),
            required: true,
            description: "The picture that was made.".to_string(),
        }]
    );
    // The sprite block is the same template under another name.
    let sprite = block(MAKE_SPRITE_ID).unwrap();
    assert_eq!(sprite.inputs(), image.inputs());
    assert_eq!(sprite.artifacts(), image.artifacts());
}

/// The check hands back its verdict alone, and takes the made file either
/// way a caller can give it.
#[test]
fn the_check_takes_the_made_file_attached_or_by_path_and_hands_back_no_file() {
    let check = block(CHECK_ID).unwrap();
    assert_eq!(check.artifacts(), []);
    let kinds: Vec<(String, String)> = check
        .inputs()
        .into_iter()
        .filter(|input| input.name.starts_with("made"))
        .map(|input| (input.name, input.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("made".to_string(), "file (image/*, text/*)".to_string()),
            (
                "made_path".to_string(),
                "path in the working directory".to_string()
            ),
        ]
    );
}

/// The list whoever builds an agent reads, word for word.
#[test]
fn the_blocks_are_described_from_their_templates() {
    assert_eq!(describe(), include_str!("described.txt"));
}

#[test]
fn a_media_stage_gets_the_connected_makers_mixed_and_capped_by_bare_name() {
    let models = machine(vec![
        image_model("openai", "gpt-image-3"),
        image_model("openai", "gpt-image-2"),
        image_model("openai", "gpt-image-1"),
        // The same model through a gateway is one name, never two.
        image_model("openrouter", "openai/gpt-image-3"),
        image_model("google", "imagen-5"),
        image_model("google", "imagen-4"),
        image_model("meta", "muse-image-1.0"),
        // Not connected: never listed.
        unconnected(image_model("xai", "grok-imagine-image")),
    ]);
    let rendered = block(MAKE_IMAGE_ID).unwrap().render(&models).unwrap();
    let drawn = models_of(&rendered.graph, "draw");
    assert_eq!(drawn.len(), MAX_MODELS, "{drawn:?}");
    assert!(drawn.iter().all(|name| !name.contains('/')), "{drawn:?}");
    let of = |prefix: &str| drawn.iter().filter(|name| name.starts_with(prefix)).count();
    assert_eq!(
        (of("gpt-image"), of("imagen")),
        (PER_MAKER, PER_MAKER),
        "{drawn:?}"
    );
    let mut unique = drawn.clone();
    unique.dedup();
    assert_eq!(unique, drawn);
    // Text stages run on their roles' lists, as the built-ins do.
    assert_eq!(
        models_of(&rendered.graph, "prepare"),
        roles::table().names(roles::Role::Vision)
    );
    assert_eq!(
        models_of(&rendered.graph, "check"),
        roles::table().names(roles::Role::Vision)
    );
    assert_eq!(
        models_of(&rendered.graph, "hand_back"),
        roles::table().names(roles::Role::Fast)
    );
    let roles: Vec<&str> = rendered
        .roles
        .iter()
        .map(|role| role.stage.as_str())
        .collect();
    assert_eq!(roles, ["prepare", "check", "hand_back"]);
    // Nothing Leviath does not read is left on a stage.
    for stage in rendered.graph["stages"].as_array().unwrap() {
        assert_eq!(stage.get("model_role"), None);
        assert_eq!(stage.get(PURPOSE_KEY), None);
    }
}

#[test]
fn one_connected_maker_renders_with_what_it_has() {
    let models = machine(vec![image_model("meta", "muse-image-1.0")]);
    let rendered = block(MAKE_SPRITE_ID).unwrap().render(&models).unwrap();
    assert_eq!(models_of(&rendered.graph, "draw"), ["muse-image-1.0"]);
    assert_eq!(rendered.id, "make-sprite");
    assert_eq!(rendered.graph["title"], "PolyWright make sprite");
}

#[test]
fn a_block_with_no_connected_maker_is_not_rendered_and_says_what_to_connect() {
    let models = machine(vec![unconnected(image_model("openai", "gpt-image-3"))]);
    let refused = block(MAKE_SPRITE_ID).unwrap().render(&models).unwrap_err();
    assert_eq!(
        (
            refused.block.as_str(),
            refused.stage.as_str(),
            refused.mime.as_str(),
            refused.purpose.as_str()
        ),
        ("make-sprite", "draw", "image/*", "sprite")
    );
    let words = refused.words();
    assert!(
        words.starts_with(
            "No connected model makes image/* for sprite, which the make-sprite block's draw \
             stage needs. Connecting one of these would: "
        ),
        "{words}"
    );
    assert!(words.contains("openai (GPT image)"), "{words}");
    // A machine whose registry does not know the type has no one to name.
    let refused = block(MAKE_IMAGE_ID)
        .unwrap()
        .shipped(&ModelSnapshot::default(), "1.0.0")
        .unwrap_err();
    assert_eq!(refused.makers, []);
    assert_eq!(
        refused.words(),
        "No connected model makes image/* for illustration, which the make-image block's draw \
         stage needs."
    );
}

#[test]
fn a_model_marked_unfit_for_the_purpose_is_left_out() {
    let mut models = machine(vec![
        image_model("openai", "gpt-image-3"),
        image_model("meta", "muse-image-1.0"),
    ]);
    let mut marks = UnfitMarks::default();
    marks.mark_unfit("gpt-image-3", "sprite", "it draws sheets");
    models.unfit = marks.unfit;
    // The mark is for sprites: the sprite block passes the model over, and
    // the picture block still leads with it.
    let sprite = block(MAKE_SPRITE_ID).unwrap().render(&models).unwrap();
    assert_eq!(models_of(&sprite.graph, "draw"), ["muse-image-1.0"]);
    let image = block(MAKE_IMAGE_ID).unwrap().render(&models).unwrap();
    assert_eq!(
        models_of(&image.graph, "draw"),
        ["gpt-image-3", "muse-image-1.0"]
    );
}

#[test]
fn the_two_picture_blocks_differ_in_their_rules_and_both_answer_with_a_verdict() {
    let models = machine(vec![image_model("meta", "muse-image-1.0")]);
    let rules = |id: &str| {
        let rendered = block(id).unwrap().render(&models).unwrap();
        let regions = rendered.graph["layout"]["regions"]
            .as_array()
            .unwrap()
            .clone();
        let rules = regions
            .iter()
            .find(|region| region["name"] == "rules")
            .unwrap();
        text(&rules["seed"]["literal"])
    };
    let (image, sprite) = (rules(MAKE_IMAGE_ID), rules(MAKE_SPRITE_ID));
    assert!(image.starts_with("How a picture is drawn here."), "{image}");
    assert!(
        image.contains("a whole scene") && image.contains("tiles seamlessly"),
        "{image}"
    );
    assert!(
        sprite.starts_with("How a sprite is drawn here."),
        "{sprite}"
    );
    for said in [
        "plain flat single-color background",
        "no anti-aliasing",
        "key pose",
        "lays out a sheet",
    ] {
        assert!(sprite.contains(said), "{said}: {sprite}");
    }
    // Both hold to one picture a run, and to no pixel sizes.
    for rules in [&image, &sprite] {
        assert!(rules.contains("Never a sheet, grid or set of several in one picture"));
        assert!(rules.contains("never ask for a size in pixels"));
    }
    for block in all() {
        let id = block.id;
        let rendered = block.render(&models).unwrap();
        let stages = rendered.graph["stages"].as_array().unwrap();
        let output: Vec<&Value> = stages.iter().filter(|s| s["mode"] == "output").collect();
        assert_eq!(output.len(), 1, "{id}");
        assert_eq!(
            output[0]["output"]["schema"],
            CheckedReport::schema(),
            "{id}"
        );
        assert_eq!(
            output[0]["output"]["example"],
            CheckedReport::example(),
            "{id}"
        );
    }
}

#[test]
fn a_block_with_no_media_stage_renders_on_any_machine() {
    let shipped = block(CHECK_ID)
        .unwrap()
        .shipped(&ModelSnapshot::default(), "1.2.3")
        .unwrap();
    assert_eq!(shipped.name, "polywright-check");
    assert_eq!(
        (shipped.specialist.as_str(), shipped.agent.as_str()),
        ("check", "Check")
    );
    assert_eq!(shipped.digest, blueprints::digest(&shipped.manifest));
    let stages: Vec<&str> = shipped
        .stages
        .iter()
        .map(|stage| stage.name.as_str())
        .collect();
    assert_eq!(stages, ["judge", "verdict"]);
    // The manifest is the blueprint Leviath reads: its head, then the
    // graph, with nothing of the template's own keys.
    let file: toml::Table = toml::from_str(&shipped.manifest).unwrap();
    assert_eq!(file["blueprint"]["name"].as_str(), Some("polywright-check"));
    assert_eq!(file["blueprint"]["version"].as_str(), Some("1.2.3"));
    assert!(!shipped.manifest.contains("model_role"));
}

/// The machine a block's digest is for: the same machine renders the same
/// manifest, and another list of models another one.
#[test]
fn a_block_renders_the_same_on_the_same_machine_and_differs_with_its_models() {
    let block = block(MAKE_IMAGE_ID).unwrap();
    let one = machine(vec![image_model("meta", "muse-image-1.0")]);
    let two = machine(vec![
        image_model("meta", "muse-image-1.0"),
        image_model("google", "imagen-5"),
    ]);
    let first = block.shipped(&one, "1.0.0").unwrap();
    assert_eq!(first, block.shipped(&one, "1.0.0").unwrap());
    let other = block.shipped(&two, "1.0.0").unwrap();
    assert_ne!(first.digest, other.digest);
    assert_ne!(first.graph_digest, other.graph_digest);
}

/// Writes every block's manifest, rendered for a machine with one picture
/// maker, as `<dir>/<name>/agent.toml`, and the description list, for
/// checking them with the real CLI:
///
/// ```text
/// POLYWRIGHT_BLOCKS_OUT=<dir> cargo test -p polywright-agents write_block_manifests -- --ignored
/// LEVIATH_HOME=<a throwaway directory> lev validate <dir>/polywright-make-image
/// ```
#[test]
#[ignore = "writes files for `lev validate`; set POLYWRIGHT_BLOCKS_OUT"]
fn write_block_manifests() {
    let out = std::path::PathBuf::from(std::env::var("POLYWRIGHT_BLOCKS_OUT").unwrap());
    let models = machine(vec![
        image_model("openai", "gpt-image-2"),
        image_model("meta", "muse-image-1.0"),
    ]);
    for block in all() {
        let shipped = block.shipped(&models, "0.0.0").unwrap();
        let dir = out.join(&shipped.name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("agent.toml"), &shipped.manifest).unwrap();
    }
    std::fs::write(out.join("described.txt"), describe()).unwrap();
}
