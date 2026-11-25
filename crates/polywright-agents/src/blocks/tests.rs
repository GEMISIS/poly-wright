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

/// A connected model of `provider` that takes text and makes `makes`
/// (`audio/*`, `video/*`), and calls no tools.
fn maker(provider: &str, id: &str, makes: &str) -> ModelInfo {
    ModelInfo {
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: vec![makes.to_string()],
        ..image_model(provider, id)
    }
}

/// A connected text model of `provider` that takes pictures, sound and
/// video, and calls tools.
fn listener(provider: &str, id: &str) -> ModelInfo {
    ModelInfo {
        input_types: ["text/*", "image/*", "audio/*", "video/*"]
            .map(str::to_string)
            .to_vec(),
        output_types: vec!["text/*".to_string()],
        supports_tools: true,
        ..image_model(provider, id)
    }
}

/// What a block declares is the same on every machine, so it is read with
/// no model connected: its inputs with where each is bound, and its files.
#[test]
fn a_block_declares_its_inputs_and_files_on_any_machine() {
    let image = block(MAKE_IMAGE_ID).unwrap();
    let declared = image.declared();
    let inputs = declared["inputs"].as_array().unwrap();
    assert_eq!(inputs[0]["name"], "task");
    assert_eq!(inputs[0]["binds"][0]["region"], "task");
    // As written: a stage still names what it makes, and no model yet.
    let stages = declared["stages"].as_array().unwrap();
    let draws = stages.iter().find(|stage| stage.get(PURPOSE_KEY).is_some());
    assert_eq!(draws.unwrap()[PURPOSE_KEY]["mime"], "image/*");
    // The coder's graph is its own.
    let code = block(MAKE_CODE_ID).unwrap();
    assert_eq!(code.declared(), coder::definition().graph);
}

/// A media block says what its media is for, as a part's `purpose` does:
/// its template's, unless it is rendered under a name of its own.
#[test]
fn a_media_block_says_what_its_media_is_for() {
    let purpose = |id: &str| block(id).unwrap().purpose();
    assert_eq!(purpose(MAKE_IMAGE_ID).as_deref(), Some("illustration"));
    assert_eq!(purpose(MAKE_SPRITE_ID).as_deref(), Some("sprite"));
    assert_eq!(purpose(MAKE_VIDEO_ID).as_deref(), Some("video"));
    assert_eq!(purpose(MAKE_MUSIC_ID).as_deref(), Some("music"));
    assert_eq!(purpose(MAKE_SPEECH_ID).as_deref(), Some("speech"));
    assert_eq!(purpose(MAKE_SOUND_ID).as_deref(), Some("sound_effect"));
    // A block that makes no media has none.
    assert_eq!(purpose(MAKE_TEXT_ID), None);
    assert_eq!(purpose(CHECK_ID), None);
    assert_eq!(purpose(MAKE_CODE_ID), None);
}

/// The blocks that hand back a file are the ones an agent that makes one
/// file piece is a preset of; a list of some blocks is the whole list's
/// sections for them.
#[test]
fn the_blocks_that_hand_back_a_file_are_listed_and_described_alone() {
    let ids: Vec<&str> = file_makers().into_iter().map(|block| block.id).collect();
    assert_eq!(
        ids,
        [
            MAKE_IMAGE_ID,
            MAKE_SPRITE_ID,
            MAKE_VIDEO_ID,
            MAKE_MUSIC_ID,
            MAKE_SPEECH_ID,
            MAKE_SOUND_ID,
            MAKE_FRAMES_ID,
            MAKE_PIECES_ID,
            MAKE_LONG_MUSIC_ID,
            MAKE_LONG_SPEECH_ID,
            MAKE_LONG_SOUND_ID,
            MAKE_LONG_VIDEO_ID,
        ]
    );
    let check = block(CHECK_ID).unwrap();
    let text = block(MAKE_TEXT_ID).unwrap();
    let two = describe_these([check, text]);
    assert_eq!(
        two,
        format!("{}\n{}", check.described(), text.described().trim_end()) + "\n"
    );
    assert!(describe().contains(&two), "{two}");
    assert!(two.starts_with("## polywright-check\n\nJudges one made picture or text"));
    assert_eq!(describe_these([]), "\n");
}

/// A machine where every block but the sound effects one renders: a maker
/// of pictures, of music, of speech and of video, and a model that hears
/// and watches.
fn studio() -> ModelSnapshot {
    machine(vec![
        image_model("meta", "muse-image-1.0"),
        maker("google", "lyria-3", "audio/*"),
        maker("openai", "gpt-6-mini-tts", "audio/*"),
        maker("google", "veo-4", "video/*"),
        listener("google", "gemini-4-argon"),
    ])
}

/// The stage `name` of `graph`.
fn stage_of<'a>(graph: &'a Value, name: &str) -> &'a Value {
    let stages = graph["stages"].as_array().unwrap();
    stages.iter().find(|stage| stage["name"] == name).unwrap()
}

/// The region `name` of `graph`.
fn region_of<'a>(graph: &'a Value, name: &str) -> &'a Value {
    let regions = graph["layout"]["regions"].as_array().unwrap();
    regions
        .iter()
        .find(|region| region["name"] == name)
        .unwrap()
}

/// The names in the list `value` holds.
fn names_in(value: &Value) -> Vec<&str> {
    let listed = value.as_array().into_iter().flatten();
    listed.filter_map(Value::as_str).collect()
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
    let models = stage_of(graph, stage)["model"]["models"]
        .as_array()
        .unwrap();
    models.iter().map(|entry| text(&entry["model"])).collect()
}

#[test]
fn the_blocks_are_found_by_id_and_installed_under_polywrights_prefix() {
    let ids: Vec<&str> = all().iter().map(|block| block.id).collect();
    assert_eq!(
        ids,
        [
            MAKE_IMAGE_ID,
            MAKE_SPRITE_ID,
            CHECK_ID,
            MAKE_TEXT_ID,
            MAKE_DATA_ID,
            MAKE_VIDEO_ID,
            MAKE_MUSIC_ID,
            MAKE_SPEECH_ID,
            MAKE_SOUND_ID,
            MAKE_CODE_ID,
            MAKE_FRAMES_ID,
            MAKE_PIECES_ID,
            MAKE_LONG_MUSIC_ID,
            MAKE_LONG_SPEECH_ID,
            MAKE_LONG_SOUND_ID,
            MAKE_LONG_VIDEO_ID,
        ]
    );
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
            "polywright-check",
            "polywright-make-text",
            "polywright-make-data",
            "polywright-make-video",
            "polywright-make-music",
            "polywright-make-speech",
            "polywright-make-sound",
            "polywright-make-code",
            "polywright-make-frames",
            "polywright-make-pieces",
            "polywright-make-long-music",
            "polywright-make-long-speech",
            "polywright-make-long-sound",
            "polywright-make-long-video",
        ]
    );
}

/// A set block says which block its workers run and the file each hands
/// back; any other block has no workers.
#[test]
fn a_set_block_names_its_workers_block_and_the_file_each_hands_back() {
    let of = |id: &str| block(id).unwrap().workers();
    let workers = |set, block, artifact| {
        Some(Workers {
            set,
            block,
            artifact,
        })
    };
    assert_eq!(
        of(MAKE_FRAMES_ID),
        workers(Set::Frames, MAKE_SPRITE_ID, "image")
    );
    assert_eq!(
        of(MAKE_PIECES_ID),
        workers(Set::Pieces, MAKE_IMAGE_ID, "image")
    );
    assert_eq!(
        of(MAKE_LONG_MUSIC_ID),
        workers(Set::Long(Joined::Audio), MAKE_MUSIC_ID, "audio")
    );
    assert_eq!(
        of(MAKE_LONG_SPEECH_ID),
        workers(Set::Long(Joined::Audio), MAKE_SPEECH_ID, "audio")
    );
    assert_eq!(
        of(MAKE_LONG_SOUND_ID),
        workers(Set::Long(Joined::Audio), MAKE_SOUND_ID, "audio")
    );
    assert_eq!(
        of(MAKE_LONG_VIDEO_ID),
        workers(Set::Long(Joined::Video), MAKE_VIDEO_ID, "video")
    );
    assert_eq!(of(MAKE_IMAGE_ID), None);
    // Each worker's block hands back the file named.
    for set in all().iter().filter_map(Block::workers) {
        let worker = block(set.block).unwrap();
        let names: Vec<String> = worker.artifacts().into_iter().map(|a| a.name).collect();
        assert_eq!(names, [set.artifact], "{}", set.block);
    }
}

/// The frames block takes its frames as records PolyWright fills, the
/// key pose and a change's pictures as paths, and hands back the key pose
/// it drew; its key pose is drawn on the sprite models, by the sprite
/// rules.
#[test]
fn the_frames_block_takes_its_frames_as_records_and_draws_its_key_pose_as_a_sprite() {
    let mut expected = common();
    expected.extend([
        input("animation", "text", false),
        input("frames", "list of record", false),
        input("key_pose", "path in the working directory", false),
        input("key_from", "path in the working directory", false),
        input("references", "list of file (image/*)", false),
        input(
            "reference_paths",
            "list of path in the working directory",
            false,
        ),
        input("model", "model", false),
    ]);
    assert_eq!(inputs_of(MAKE_FRAMES_ID), expected);
    let frames = block(MAKE_FRAMES_ID).unwrap();
    let artifacts = frames.artifacts();
    assert_eq!(
        (artifacts[0].name.as_str(), artifacts[0].mime.as_str()),
        ("key_pose", "image/*")
    );
    assert!(!artifacts[0].required);
    let rendered = frames.render(&studio()).unwrap();
    assert_eq!(
        models_of(&rendered.graph, "draw_key"),
        models_of(
            &block(MAKE_SPRITE_ID)
                .unwrap()
                .render(&studio())
                .unwrap()
                .graph,
            "draw"
        )
    );
    let rules = region_of(&rendered.graph, "rules")["seed"]["literal"].clone();
    assert_eq!(text(&rules), rules::Rules::Sprite.words());
    // Its answer is a verdict on what its workers made, held to the schema.
    assert_eq!(
        stage_of(&rendered.graph, "report")["output"]["schema"],
        CheckedReport::schema()
    );
    // Its workers are a stage of its own, which hands each frame to the
    // sprite block, in the folder PolyWright puts their pictures in.
    let worker = stage_of(&rendered.graph, "draw_state");
    assert_eq!(worker["allow_as_worker"], true);
    assert!(text(&worker["system_prompt"]).contains("polywright-make-sprite"));
    assert!(text(&stage_of(&rendered.graph, "keep_key")["system_prompt"]).contains(SETS_FOLDER));
}

/// The pieces block takes its pieces as records, renders on any machine,
/// and hands its pieces to the picture block.
#[test]
fn the_pieces_block_takes_its_pieces_as_records_and_hands_them_to_the_picture_block() {
    let mut expected = common();
    expected.extend([
        input("set", "text", false),
        input("pieces", "list of record", false),
        input("references", "list of file (image/*)", false),
        input(
            "reference_paths",
            "list of path in the working directory",
            false,
        ),
    ]);
    assert_eq!(inputs_of(MAKE_PIECES_ID), expected);
    let pieces = block(MAKE_PIECES_ID).unwrap();
    let rendered = pieces.shipped(&studio(), "1.0.0").unwrap();
    assert_eq!(rendered.name, "polywright-make-pieces");
    // With no picture model connected its workers couldn't draw, so it is
    // not rendered either, saying what the picture block lacks.
    let unrendered = pieces.render(&ModelSnapshot::default()).unwrap_err();
    assert_eq!(
        (unrendered.block.as_str(), unrendered.stage.as_str()),
        (MAKE_IMAGE_ID, "draw")
    );
    let draw = stage_of(&rendered.graph, "draw");
    assert!(text(&draw["system_prompt"]).contains("polywright-make-image"));
    assert_eq!(pieces.artifacts()[0].name, "pieces");
}

/// The long template is rendered once a worker: the block each segment is
/// made by, and the type of the whole, differ, and nothing of the
/// template's own placeholders is left.
#[test]
fn the_long_template_is_rendered_for_each_worker_with_its_segments_as_records() {
    let mut expected = common();
    expected.push(input("segments", "list of record", false));
    let mut models = studio();
    models
        .models
        .push(maker("openai", "sound-maker-1", "audio/*"));
    for (id, worker, mime) in [
        (MAKE_LONG_MUSIC_ID, MAKE_MUSIC_ID, "audio/*"),
        (MAKE_LONG_SPEECH_ID, MAKE_SPEECH_ID, "audio/*"),
        (MAKE_LONG_SOUND_ID, MAKE_SOUND_ID, "audio/*"),
        (MAKE_LONG_VIDEO_ID, MAKE_VIDEO_ID, "video/*"),
    ] {
        assert_eq!(inputs_of(id), expected, "{id}");
        let long = block(id).unwrap();
        assert_eq!(long.artifacts()[0].mime, mime, "{id}");
        let shipped = long.shipped(&models, "1.0.0").unwrap();
        for placeholder in ["@WORKER@", "@MIME@", "@WHAT@"] {
            assert!(!shipped.manifest.contains(placeholder), "{id}");
        }
        let make = stage_of(&shipped.graph, "make");
        let named = block(worker).unwrap().blueprint_name();
        assert!(text(&make["system_prompt"]).contains(&named), "{id}");
    }
}

/// A long block's entry is built as the list of blocks is: the same
/// entry, built again, names its worker and the file each hands back.
#[test]
fn a_long_block_entry_names_its_worker_and_its_file() {
    let built = |id: &'static str, worker, joined| {
        let long = Long {
            worker,
            mime: "x/*",
            what: "thing",
        };
        super::long(id, ("Name", "What it does."), long, joined)
    };
    let video = built(MAKE_LONG_VIDEO_ID, MAKE_VIDEO_ID, Joined::Video);
    assert_eq!(video.workers, block(MAKE_LONG_VIDEO_ID).unwrap().workers);
    let music = built(MAKE_LONG_MUSIC_ID, MAKE_MUSIC_ID, Joined::Audio);
    assert_eq!(music.workers, block(MAKE_LONG_MUSIC_ID).unwrap().workers);
    assert_eq!(
        (music.id, music.answer),
        (MAKE_LONG_MUSIC_ID, Answer::Checked)
    );
    assert_eq!(block(MAKE_LONG_MUSIC_ID).unwrap().answer(), Answer::Checked);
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
    let models = studio();
    let checked = [
        MAKE_IMAGE_ID,
        MAKE_SPRITE_ID,
        CHECK_ID,
        MAKE_VIDEO_ID,
        MAKE_MUSIC_ID,
        MAKE_SPEECH_ID,
    ];
    for id in checked {
        let rendered = block(id).unwrap().render(&models).unwrap();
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

/// The name, type in words and whether it is required of each input `id`
/// declares.
fn inputs_of(id: &str) -> Vec<(String, String, bool)> {
    let inputs = block(id).unwrap().inputs().into_iter();
    inputs
        .map(|input| (input.name, input.kind, input.required))
        .collect()
}

/// One input as [`inputs_of`] lists it.
fn input(name: &str, kind: &str, required: bool) -> (String, String, bool) {
    (name.to_string(), kind.to_string(), required)
}

/// The five inputs every block takes, as [`inputs_of`] lists them.
fn common() -> Vec<(String, String, bool)> {
    vec![
        input("task", "text", true),
        input("instructions", "text", false),
        input("context", "text", false),
        input("spec", "text", false),
        input("note", "text", false),
    ]
}

/// The text block's answer is the text: it hands back no file and holds
/// its answer to no schema or format of its own, so the caller's `format`
/// and the schema it sends with a run decide both.
#[test]
fn the_text_block_answers_with_the_text_in_the_callers_shape() {
    let mut expected = common();
    expected.extend([
        input(
            "references",
            "list of file (text/*, application/*, image/*)",
            false,
        ),
        input(
            "reference_paths",
            "list of path in the working directory",
            false,
        ),
        input("format", "text", false),
    ]);
    assert_eq!(inputs_of(MAKE_TEXT_ID), expected);
    let text_block = block(MAKE_TEXT_ID).unwrap();
    assert_eq!(text_block.artifacts(), []);
    // It renders where nothing is connected: it makes no media.
    let rendered = text_block.render(&ModelSnapshot::default()).unwrap();
    let graph = &rendered.graph;
    let format = graph["inputs"].as_array().unwrap().last().unwrap();
    assert_eq!(format["binds"], json!(["output_format"]));
    let write = stage_of(graph, "write");
    assert_eq!(write["mode"], "output");
    assert_eq!(write["tools"], json!(["submit_output"]));
    let output = write["output"].as_object().unwrap();
    let keys: Vec<&String> = output.keys().collect();
    assert_eq!(keys, ["instructions"]);
    assert_eq!(graph.get("output"), None);
    for stage in ["gather", "write"] {
        assert_eq!(
            models_of(graph, stage),
            roles::table().names(roles::Role::Defined)
        );
    }
    // It reads the project and asks the user, and writes nothing.
    let gather = names_in(&stage_of(graph, "gather")["tools"]);
    for tool in ["read_file", "context_attach", "ask_user_choice"] {
        assert!(gather.contains(&tool), "{tool}: {gather:?}");
    }
    for tool in ["write_file", "edit_file", "shell"] {
        assert_eq!(graph["tool_permissions"][tool], "deny", "{tool}");
    }
}

/// The frames are a region of their own, filled in the caller's order, and
/// the one region of pictures the video model reads: Leviath opens the clip
/// on the first picture its stage reads and can close it on the last.
#[test]
fn the_video_block_films_from_its_frames_in_order_and_never_from_a_reference() {
    let mut expected = common();
    let paths = "list of path in the working directory";
    expected.extend([
        input("frames", "list of file (image/*)", false),
        input("frame_paths", paths, false),
        input("references", "list of file (image/*)", false),
        input("reference_paths", paths, false),
        input("seconds", "int", false),
        input("model", "model", false),
    ]);
    assert_eq!(inputs_of(MAKE_VIDEO_ID), expected);
    let video = block(MAKE_VIDEO_ID).unwrap();
    assert_eq!(
        video.artifacts(),
        [BlockArtifact {
            name: "video".to_string(),
            mime: "video/*".to_string(),
            required: true,
            description: "The clip that was made.".to_string(),
        }]
    );
    let rendered = video.render(&studio()).unwrap();
    let graph = &rendered.graph;
    let film = stage_of(graph, "film");
    assert_eq!(models_of(graph, "film"), ["veo-4"]);
    // A media stage names no tools and takes its prompt from the brief.
    assert_eq!(film["tools"], json!([]));
    assert_eq!(film["prompt_regions"], json!(["brief"]));
    assert_eq!(film["output_routing"], json!({"video/*": "made"}));
    // A clip is a job that is waited for; its length is never a setting.
    assert_eq!(film["model"]["request_timeout_secs"], 900);
    assert_eq!(film["model"].get("params"), None);
    // Of the regions that take pictures, it reads the frames alone.
    let hidden = names_in(&film["hide"]);
    let regions = graph["layout"]["regions"].as_array().unwrap();
    let pictures: Vec<&str> = regions
        .iter()
        .filter(|region| names_in(&region["accepts"]).contains(&"image/*"))
        .filter_map(|region| region["name"].as_str())
        .collect();
    assert_eq!(pictures, ["frames", "references"]);
    let read: Vec<&str> = pictures
        .into_iter()
        .filter(|name| !hidden.contains(name))
        .collect();
    assert_eq!(read, ["frames"]);
    // Each list of files is bound to the region its files go in, where
    // PolyWright places them; `prepare` attaches the paths, and reads both
    // regions.
    let binds: Vec<(&str, &str)> = graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|input| {
            Some((
                input["name"].as_str()?,
                input["binds"][0]["region"].as_str()?,
            ))
        })
        .filter(|(name, _)| name.starts_with("frame") || name.starts_with("reference"))
        .collect();
    assert_eq!(
        binds,
        [
            ("frames", "frames"),
            ("frame_paths", "frame_paths"),
            ("references", "references"),
            ("reference_paths", "reference_paths"),
        ]
    );
    let prepare = stage_of(graph, "prepare");
    assert!(names_in(&prepare["tools"]).contains(&"context_attach"));
    let unseen = names_in(&prepare["hide"]);
    assert!(!unseen.contains(&"frames") && !unseen.contains(&"references"));
    let prompt = text(&prepare["system_prompt"]);
    for said in [
        "one call at a time, in the order listed",
        "the video model never sees them",
        "never try to verify which picture was sent",
    ] {
        assert!(prompt.contains(said), "{said}");
    }
    assert_eq!(binds_model(graph), "film");
}

/// The stage a block's `model` input puts the caller's pick first on.
fn binds_model(graph: &Value) -> String {
    let inputs = graph["inputs"].as_array().unwrap();
    let model = inputs
        .iter()
        .find(|input| input["name"] == "model")
        .unwrap();
    text(&model["binds"][0]["stage_model"])
}

/// A check stage runs on the connected models that take what was made and
/// call tools, and is told it can perceive it; where there are none it runs
/// on its role's list and is told to pass what it cannot perceive.
#[test]
fn a_check_of_a_sound_or_clip_runs_on_a_model_that_takes_it_where_one_is_connected() {
    let seeded = |graph: &Value, region: &str| text(&region_of(graph, region)["seed"]["literal"]);
    let with = studio();
    let mut without = studio();
    without
        .models
        .retain(|model| model.model != "gemini-4-argon");
    // A model that takes the type and calls no tools cannot run the stage.
    let mut deaf = listener("openai", "gpt-6-hears");
    deaf.supports_tools = false;
    without.models.push(deaf);
    for (id, says, mime) in [
        (MAKE_VIDEO_ID, "watching", "video/*"),
        (MAKE_MUSIC_ID, "hearing", "audio/*"),
        (MAKE_SPEECH_ID, "hearing", "audio/*"),
    ] {
        let block = block(id).unwrap();
        let perceiving = block.render(&with).unwrap();
        assert_eq!(models_of(&perceiving.graph, "check"), ["gemini-4-argon"]);
        let told = seeded(&perceiving.graph, says);
        assert_eq!(
            told,
            format!(
                "This stage's model takes {mime}: the file in `made` is in front of you. Watch \
                 or listen to it, whole, and judge it."
            )
        );
        // Its own list is no role's: only the other text stages have one.
        let roled: Vec<&str> = perceiving
            .roles
            .iter()
            .map(|role| role.stage.as_str())
            .collect();
        assert_eq!(roled, ["prepare", "hand_back"], "{id}");
        let blind = block.render(&without).unwrap();
        assert_eq!(
            models_of(&blind.graph, "check"),
            roles::table().names(roles::Role::Fast),
            "{id}"
        );
        let told = seeded(&blind.graph, says);
        assert!(
            told.starts_with(&format!(
                "No model connected on this machine takes {mime} and calls tools"
            )),
            "{told}"
        );
        assert!(
            told.contains("write the verdict `pass`, then the line `not checked: "),
            "{told}"
        );
        for rendered in [&perceiving, &blind] {
            for stage in rendered.graph["stages"].as_array().unwrap() {
                assert_eq!(stage.get(READS_KEY), None);
                assert_eq!(stage.get("model_role"), None);
            }
            // A check that cannot go on never loses what was made.
            let edges = rendered.graph["edges"].as_array().unwrap();
            let kept = edges.iter().any(|edge| {
                edge["from"] == "check" && edge["to"] == "hand_back" && edge["when"] == "error"
            });
            assert!(kept, "{id}");
        }
    }
}

/// One template, three blocks: each on the models made for its purpose,
/// with its own rules, the same inputs and the same artifact.
#[test]
fn the_three_audio_blocks_differ_in_their_models_and_rules() {
    let mut expected = common();
    expected.extend([
        input("seconds", "int", false),
        input("references", "list of file (audio/*)", false),
        input(
            "reference_paths",
            "list of path in the working directory",
            false,
        ),
        input("model", "model", false),
    ]);
    let models = studio();
    let rendered = |id: &str| block(id).unwrap().render(&models).unwrap().graph;
    let (music, speech) = (rendered(MAKE_MUSIC_ID), rendered(MAKE_SPEECH_ID));
    // A model that speaks never composes, and the other way round.
    assert_eq!(models_of(&music, "make"), ["lyria-3"]);
    assert_eq!(models_of(&speech, "make"), ["gpt-6-mini-tts"]);
    assert_eq!(music["title"], "PolyWright make music");
    assert_eq!(speech["title"], "PolyWright make speech");
    for id in [MAKE_MUSIC_ID, MAKE_SPEECH_ID, MAKE_SOUND_ID] {
        assert_eq!(inputs_of(id), expected, "{id}");
        assert_eq!(
            block(id).unwrap().artifacts(),
            [BlockArtifact {
                name: "audio".to_string(),
                mime: "audio/*".to_string(),
                required: true,
                description: "The sound that was made.".to_string(),
            }],
            "{id}"
        );
    }
    for graph in [&music, &speech] {
        let make = stage_of(graph, "make");
        assert_eq!(make["tools"], json!([]));
        assert_eq!(make["prompt_regions"], json!(["brief"]));
        assert_eq!(make["output_routing"], json!({"audio/*": "made"}));
        assert_eq!(make["model"].get("params"), None);
        assert_eq!(binds_model(graph), "make");
    }
    let rules = |graph: &Value| text(&region_of(graph, "rules")["seed"]["literal"]);
    let composed = rules(&music);
    for said in [
        "How music is made here",
        "instrumental, no vocals",
        "the end leads straight back into the start",
        "The brief says the length in seconds, from `seconds`",
        "never a word such as short, long or draft",
    ] {
        assert!(composed.contains(said), "{said}: {composed}");
    }
    let spoken = rules(&speech);
    for said in [
        "How a line is spoken here",
        "The model speaks every word of its prompt",
        "A spoken line runs as long as its words",
        "`seconds` is not a target",
    ] {
        assert!(spoken.contains(said), "{said}: {spoken}");
    }
}

/// No family of models is known to be made for sound effects, and one that
/// composes or speaks is known not to make them: the block is not rendered,
/// and says so plainly. A connected model nothing is known of is used,
/// since nothing better is connected.
#[test]
fn the_sound_block_is_not_rendered_where_only_music_and_speech_models_are_connected() {
    let sound = block(MAKE_SOUND_ID).unwrap();
    let refused = sound.shipped(&studio(), "1.0.0").unwrap_err();
    assert_eq!(
        (
            refused.block.as_str(),
            refused.stage.as_str(),
            refused.mime.as_str(),
            refused.purpose.as_str()
        ),
        ("make-sound", "make", "audio/*", "sound_effect")
    );
    assert_eq!(refused.makers, []);
    assert_eq!(
        refused.words(),
        "No connected model makes audio/* for sound effect, which the make-sound block's make \
         stage needs."
    );
    let mut models = studio();
    models
        .models
        .push(maker("openai", "sound-maker-1", "audio/*"));
    let rendered = sound.render(&models).unwrap();
    assert_eq!(models_of(&rendered.graph, "make"), ["sound-maker-1"]);
    let rules = text(&region_of(&rendered.graph, "rules")["seed"]["literal"]);
    assert!(
        rules.starts_with("How a sound effect is made here"),
        "{rules}"
    );
    assert!(rules.contains("One sound a run"), "{rules}");
    // Where a model made for the purpose is connected, one that is only
    // not known to be unfit stays out of the list.
    let music = block(MAKE_MUSIC_ID).unwrap().render(&models).unwrap();
    assert_eq!(models_of(&music.graph, "make"), ["lyria-3"]);
}

/// The code block is the coder as the built-in runs it, under a block's
/// name, with the four inputs every block takes beside its task.
#[test]
fn the_code_block_is_the_coder_with_a_blocks_inputs() {
    use polywright_core::report::CodeReport;
    let coder = crate::specialists::all()
        .into_iter()
        .find(|built_in| built_in.id == crate::CODER_ID)
        .unwrap();
    let code = block(MAKE_CODE_ID).unwrap();
    assert_eq!(code.artifacts(), []);
    let inputs = inputs_of(MAKE_CODE_ID);
    assert_eq!(inputs[..5], common());
    let own = coder.graph["inputs"].as_array().unwrap();
    assert_eq!(inputs.len(), own.len() + 4);
    // It renders where nothing is connected, and the same on any machine.
    let rendered = code.render(&ModelSnapshot::default()).unwrap();
    assert_eq!(rendered, code.render(&studio()).unwrap());
    assert_eq!(
        (rendered.id.as_str(), rendered.name.as_str()),
        ("make-code", "Make code")
    );
    assert_eq!(rendered.description, code.description);
    assert!(!rendered.read_only);
    assert_eq!(rendered.roles, coder.roles);
    let graph = &rendered.graph;
    assert_eq!(graph["title"], "PolyWright make code");
    assert_eq!(graph["description"], code.description);
    assert_eq!(graph["stages"], coder.graph["stages"]);
    assert_eq!(graph["edges"], coder.graph["edges"]);
    assert_eq!(
        stage_of(graph, "summary")["output"]["schema"],
        CodeReport::schema()
    );
    // Each added input has a region of its own that every stage is told
    // about, with the other inputs.
    let regions = graph["layout"]["regions"].as_array().unwrap();
    let first: Vec<&str> = regions[..5]
        .iter()
        .filter_map(|region| region["name"].as_str())
        .collect();
    assert_eq!(first, ["task", "instructions", "context", "spec", "note"]);
    for name in ["instructions", "context", "spec", "note"] {
        let region = region_of(graph, name);
        assert_eq!(region["describe_in_prompt"], true, "{name}");
        assert_eq!(region["volatility"], "stable", "{name}");
        let declared = graph["inputs"].as_array().unwrap();
        let input = declared.iter().find(|input| input["name"] == name).unwrap();
        assert_eq!(input["binds"], json!([{"region": name}]), "{name}");
        assert_eq!(input["description"], region["description"], "{name}");
    }
    let shipped = code.shipped(&ModelSnapshot::default(), "1.2.3").unwrap();
    assert_eq!(shipped.name, "polywright-make-code");
}

/// Writes every block's manifest that renders on a machine with a maker of
/// pictures, music, speech and video (no connected model makes sound
/// effects), as `<dir>/<name>/agent.toml`, and the description list, for
/// checking them with the real CLI:
///
/// ```text
/// POLYWRIGHT_BLOCKS_OUT=<dir> cargo test -p polywright-agents write_block_manifests -- --ignored
/// LEVIATH_HOME=<a throwaway directory> lev validate <dir>/polywright-make-image
/// ```
///
/// With `POLYWRIGHT_BLOCKS_SOUND` set, the machine also has a maker of
/// sound effects, so that block is written too.
#[test]
#[ignore = "writes files for `lev validate`; set POLYWRIGHT_BLOCKS_OUT"]
fn write_block_manifests() {
    let out = std::path::PathBuf::from(std::env::var("POLYWRIGHT_BLOCKS_OUT").unwrap());
    let mut models = studio();
    if std::env::var("POLYWRIGHT_BLOCKS_SOUND").is_ok() {
        models
            .models
            .push(maker("openai", "sound-maker-1", "audio/*"));
    }
    for block in all() {
        let Ok(shipped) = block.shipped(&models, "0.0.0") else {
            continue;
        };
        let dir = out.join(&shipped.name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("agent.toml"), &shipped.manifest).unwrap();
    }
    std::fs::write(out.join("described.txt"), describe()).unwrap();
}
