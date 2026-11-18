use panel_spec::path::ProjectPath;
use serde_json::json;

use super::*;

fn id(text: &str) -> KindId {
    KindId::new(text).unwrap()
}

fn kind(text: &str) -> KindDef {
    toml::from_str(text).unwrap()
}

/// A project kind for characters in a story: a sheet picture, and the
/// scenes they appear in.
fn character() -> KindDef {
    kind(
        r#"
id = "character"
name = "Character"
description = "A person in the story"
fields = { type = "object", properties = { name = { type = "string" } }, required = ["name"] }

[[parts]]
name = "sheet"
accepts = ["image/*"]
description = "What they look like"

[[refs]]
name = "scenes"
kind = "scene"
many = true

[layout]
folder = "art/characters"
"#,
    )
}

fn scene() -> KindDef {
    kind(
        r#"
id = "scene"
name = "Scene"
extends = "file"

[[parts]]
name = "content"
accepts = ["text/markdown"]

[[refs]]
name = "cast"
kind = "character"
many = true
"#,
    )
}

fn bare(name: &str) -> KindDef {
    KindDef::new(id(name), &name.to_uppercase())
}

fn build(project: Vec<KindDef>) -> (KindCatalog, Vec<String>) {
    let (catalog, problems) = KindCatalog::with_project(project);
    let problems = problems.iter().map(ToString::to_string).collect();
    (catalog, problems)
}

fn only_problem(project: Vec<KindDef>) -> String {
    let (_, problems) = build(project);
    assert_eq!(problems.len(), 1, "{problems:?}");
    problems[0].clone()
}

#[test]
fn a_kind_id_is_a_lowercase_name() {
    let good = id("shot_list-2");
    assert_eq!(good.as_str(), "shot_list-2");
    assert_eq!(good.to_string(), "shot_list-2");
    assert_eq!(String::from(good.clone()), "shot_list-2");
    assert_eq!(KindId::try_from("shot_list-2".to_string()), Ok(good));
    for bad in ["", "Shot", "2shot", "a/b", "a.b", &"x".repeat(65)] {
        let error = KindId::new(bad).unwrap_err();
        assert!(error.contains("can't name a kind"), "{error}");
    }
    assert!(serde_json::from_str::<KindId>("\"Nope\"").is_err());
    assert_eq!(serde_json::to_string(&id("shot")).unwrap(), "\"shot\"");
}

#[test]
fn the_core_kinds_are_all_listed_and_valid() {
    let kinds = core_kinds();
    let ids: Vec<&str> = kinds.iter().map(|k| k.id.as_str()).collect();
    assert_eq!(ids, CORE_KINDS);
    for kind in &kinds {
        assert_eq!(kind.check_alone(), Ok(()), "{}", kind.id);
        assert_eq!(kind.extends, None);
        for link in &kind.refs {
            let target = link.kind.as_ref().map_or(FILE, KindId::as_str);
            assert!(CORE_KINDS.contains(&target), "{target}");
        }
    }
    let catalog = KindCatalog::default();
    assert_eq!(catalog, KindCatalog::core());
    assert_eq!(catalog.kinds().len(), CORE_KINDS.len());
    for core in CORE_KINDS {
        assert!(KindCatalog::is_core(core));
        assert_eq!(catalog.get(core).map(|k| k.id.as_str()), Some(core));
    }
    assert!(!KindCatalog::is_core("character"));
    // A file's size counts bytes, so a table reads it as a size.
    let file = catalog.get(FILE).and_then(|k| k.fields.clone()).unwrap();
    assert_eq!(file["properties"]["size"]["format"], "unit:bytes");
    let panel = catalog.get(PANEL).unwrap();
    let doc = MimeType::parse("application/yaml").unwrap();
    assert!(catalog.accepts(PANEL, "doc", &doc));
    assert_eq!(
        panel
            .layout
            .as_ref()
            .unwrap()
            .path_for("todo", "doc", 1, "json"),
        ProjectPath::new(".polywright/panels/todo.yaml")
    );
    assert_eq!(catalog.reference(COLLECTION, "members").unwrap().kind, None);
}

#[test]
fn a_kind_round_trips_through_toml_and_takes_its_defaults() {
    let character = character();
    assert!(!character.parts[0].many);
    assert_eq!(character.refs[0].description, "");
    assert_eq!(
        character.layout,
        Some(Layout::new("art/characters", DEFAULT_LAYOUT_FILE))
    );
    let text = toml::to_string_pretty(&character).unwrap();
    assert_eq!(toml::from_str::<KindDef>(&text).unwrap(), character);
    let minimal = kind("id = \"note\"\nname = \"Note\"\n");
    assert_eq!(
        minimal,
        KindDef {
            name: "Note".to_string(),
            ..bare("note")
        }
    );
    let text = toml::to_string(&minimal).unwrap();
    assert_eq!(text, "id = \"note\"\nname = \"Note\"\ndescription = \"\"\n");
    assert!(toml::from_str::<KindDef>("id = \"Bad\"\nname = \"x\"\n").is_err());
}

#[test]
fn a_layout_places_each_item_s_files_in_its_folder() {
    let layout = Layout::new("art/shots", "{id}/{slot}-{n}.{ext}");
    assert_eq!(layout.check(), Ok(()));
    assert_eq!(
        layout.path_for("s1", "frame", 2, "png").unwrap().as_str(),
        "art/shots/s1/frame-2.png"
    );
    // A pattern without {n} still gives the second file a name of its own.
    let plain = Layout::new("levels", DEFAULT_LAYOUT_FILE);
    let path = |n, ext| plain.path_for("forest", "background", n, ext).unwrap();
    assert_eq!(path(1, "webp").as_str(), "levels/forest-background.webp");
    assert_eq!(path(2, "webp").as_str(), "levels/forest-background-2.webp");
    // A part's pieces are numbered from the first (live run 8's tiles were
    // `-tiles.png`, then `-tiles-2.png` to `-tiles-7.png`).
    let piece = |n| plain.piece_path_for("pond", "tiles", n, "png").unwrap();
    assert_eq!(piece(1).as_str(), "levels/pond-tiles-1.png");
    assert_eq!(piece(2).as_str(), "levels/pond-tiles-2.png");
    assert_eq!(
        layout
            .piece_path_for("s1", "frame", 1, "png")
            .unwrap()
            .as_str(),
        "art/shots/s1/frame-1.png"
    );
    let bare = Layout::new("levels", "{id}/{slot}");
    let path = bare.path_for("forest", "map", 3, "json").unwrap();
    assert_eq!(path.as_str(), "levels/forest/map-3");
    let dotted = Layout::new("levels", "{id}/.{slot}");
    let path = dotted.path_for("forest", "map", 2, "json").unwrap();
    assert_eq!(path.as_str(), "levels/forest/.map-2");
    let no_id = Layout {
        file: "{slot}.{ext}".to_string(),
        ..layout.clone()
    };
    assert!(no_id.check().unwrap_err().contains("must contain {id}"));
    let unknown = Layout {
        file: "{id}-{name}.{ext}".to_string(),
        ..layout.clone()
    };
    assert!(unknown.check().unwrap_err().contains("placeholder"));
    let outside = Layout {
        folder: "../elsewhere".to_string(),
        ..layout
    };
    assert!(outside.check().unwrap_err().contains("can't be used"));
}

#[test]
fn mime_patterns_are_exact_types_families_or_anything() {
    for good in [
        "*/*",
        "image/*",
        "image/png",
        "Image/PNG",
        "application/vnd.pipeui+json",
    ] {
        let slot = PartSlot {
            name: "frame".to_owned(),
            accepts: vec![good.to_owned()],
            many: false,
            description: String::new(),
            purpose: None,
            contract: None,
            spec: serde_json::Map::new(),
        };
        assert_eq!(slot.check(), Ok(()), "{good}");
    }
    for bad in ["im age/*", "png", "a/b/c", "image/png; q=1"] {
        let slot = PartSlot {
            name: "frame".to_owned(),
            accepts: vec!["image/*".to_owned(), bad.to_owned()],
            many: false,
            description: String::new(),
            purpose: None,
            contract: None,
            spec: serde_json::Map::new(),
        };
        let error = slot.check().unwrap_err();
        assert!(error.contains("is not a mime pattern"), "{error}");
        assert!(error.contains(&format!("{bad:?}")), "{error}");
    }
}

#[test]
fn a_pattern_is_within_another_when_it_matches_no_more() {
    assert!(pattern_within("*/*", "*/*"));
    assert!(!pattern_within("*/*", "image/*"));
    assert!(pattern_within("image/*", "*/*"));
    assert!(pattern_within("image/*", "IMAGE/*"));
    assert!(!pattern_within("image/*", "video/*"));
    assert!(!pattern_within("image/*", "image/png"));
    assert!(pattern_within("image/png", "image/*"));
    assert!(pattern_within("image/png", "image/png"));
    assert!(!pattern_within("image/png", "image/jpeg"));
}

#[test]
fn a_kind_on_its_own_needs_a_name_and_well_formed_parts_refs_and_layout() {
    let check = |edit: &dyn Fn(&mut KindDef)| {
        let mut kind = character();
        edit(&mut kind);
        kind.check_alone().unwrap_err()
    };
    assert_eq!(check(&|k| k.name = "  ".to_string()), "it has no name");
    let schema = check(&|k| k.fields = Some(json!({"type": "object", "nope": 1})));
    assert!(
        schema.starts_with("its fields schema is not one"),
        "{schema}"
    );
    let slot_name = check(&|k| k.parts[0].name = "Sheet".to_string());
    assert!(
        slot_name.contains("its part \"Sheet\" needs a name"),
        "{slot_name}"
    );
    let empty = check(&|k| k.parts[0].accepts.clear());
    assert_eq!(empty, "its part \"sheet\" accepts no mime types");
    let pattern = check(&|k| k.parts[0].accepts.push("png".to_string()));
    assert!(
        pattern.starts_with("its part \"sheet\": \"png\" is not"),
        "{pattern}"
    );
    let ref_name = check(&|k| k.refs[0].name = "a b".to_string());
    assert!(
        ref_name.contains("its ref \"a b\" needs a name"),
        "{ref_name}"
    );
    let two_parts = check(&|k| k.parts.push(k.parts[0].clone()));
    assert_eq!(two_parts, "it has two parts named \"sheet\"");
    let two_refs = check(&|k| k.refs.push(k.refs[0].clone()));
    assert_eq!(two_refs, "it has two refs named \"scenes\"");
    let layout = check(&|k| k.layout.as_mut().unwrap().file = "x".to_string());
    assert!(layout.contains("must contain {id}"), "{layout}");
    let mut no_layout = character();
    no_layout.layout = None;
    assert_eq!(no_layout.check_alone(), Ok(()));
}

#[test]
fn project_kinds_join_the_core_ones_and_may_link_to_each_other() {
    let (catalog, problems) = build(vec![character(), scene()]);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(catalog.kinds().len(), CORE_KINDS.len() + 2);
    assert_eq!(catalog.get("character").unwrap().parts.len(), 1);
    let png = MimeType::parse("image/png").unwrap();
    let markdown = MimeType::parse("text/markdown").unwrap();
    assert!(catalog.accepts("character", "sheet", &png));
    assert!(!catalog.accepts("character", "sheet", &markdown));
    assert!(!catalog.accepts("character", "nope", &png));
    assert!(!catalog.accepts("nope", "sheet", &png));
    assert!(catalog.accepts("scene", "content", &markdown));
    assert!(!catalog.accepts("scene", "content", &png));
    assert!(catalog.is_a("scene", "scene"));
    assert!(catalog.is_a("scene", FILE));
    assert!(!catalog.is_a("scene", PANEL));
    assert!(!catalog.is_a("character", FILE));
    assert!(!catalog.is_a("nope", FILE));
    assert_eq!(catalog.slot("nope", "sheet"), None);
    assert_eq!(catalog.reference("nope", "cast"), None);
    assert_eq!(
        catalog.reference("scene", "cast").unwrap().kind,
        Some(id("character"))
    );
}

#[test]
fn a_kind_extending_a_core_kind_inherits_its_parts_refs_and_layout() {
    let mut reel = kind(
        r#"
id = "reel"
name = "Reel"
extends = "collection"

[[refs]]
name = "members"
kind = "clip"
many = true

[[refs]]
name = "music"
kind = "file"
"#,
    );
    let clip = kind(
        r#"
id = "clip"
name = "Clip"
extends = "file"

[[parts]]
name = "content"
accepts = ["video/mp4", "video/*"]

[[parts]]
name = "poster"
accepts = ["image/*"]
"#,
    );
    let (catalog, problems) = build(vec![reel.clone(), clip]);
    assert_eq!(problems, Vec::<String>::new());
    let clip = catalog.get("clip").unwrap();
    let slots: Vec<&str> = clip.parts.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(slots, ["content", "poster"]);
    assert_eq!(clip.parts[0].accepts, ["video/mp4", "video/*"]);
    let reel_resolved = catalog.get("reel").unwrap();
    let refs: Vec<&str> = reel_resolved.refs.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(refs, ["members", "music"]);
    assert_eq!(reel_resolved.refs[0].kind, Some(id("clip")));
    assert_eq!(reel_resolved.layout, None);

    let task_like = kind(
        r#"
id = "job"
name = "Job"
extends = "task"

[[refs]]
name = "conversation"
kind = "conversation"
"#,
    );
    let (catalog, problems) = build(vec![task_like]);
    assert_eq!(problems, Vec::<String>::new());
    let job = catalog.get("job").unwrap();
    let refs: Vec<&str> = job.refs.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(refs, ["agent", "conversation", "resolves"]);

    reel.extends = Some(id(PANEL));
    reel.refs.clear();
    let (catalog, _) = build(vec![reel.clone()]);
    assert_eq!(
        catalog.get("reel").unwrap().layout,
        KindCatalog::core().get(PANEL).unwrap().layout
    );
    let own = Layout::new("reels", DEFAULT_LAYOUT_FILE);
    reel.layout = Some(own.clone());
    let (catalog, _) = build(vec![reel]);
    assert_eq!(catalog.get("reel").unwrap().layout, Some(own));
}

#[test]
fn a_kind_may_only_narrow_what_it_inherits() {
    let mut wider = scene();
    wider.parts[0].many = true;
    assert!(only_problem(vec![wider]).contains("holds many files"));
    let mut other = scene();
    other.extends = Some(id(PANEL));
    other.parts[0].name = "doc".to_string();
    let problem = only_problem(vec![other]);
    assert!(
        problem.contains("accepts text/markdown, which the kind it extends does not"),
        "{problem}"
    );

    let narrowing = |text: &str| {
        let mut job = kind("id = \"job\"\nname = \"Job\"\nextends = \"task\"\n");
        let link: RefDef = toml::from_str(text).unwrap();
        job.refs.push(link);
        job
    };
    let reviewer = kind("id = \"reviewer\"\nname = \"Reviewer\"\nextends = \"agent\"\n");
    let (_, problems) = build(vec![
        reviewer.clone(),
        narrowing("name = \"agent\"\nkind = \"reviewer\"\n"),
    ]);
    assert_eq!(problems, Vec::<String>::new());
    let (_, problems) = build(vec![narrowing("name = \"agent\"\nkind = \"agent\"\n")]);
    assert_eq!(problems, Vec::<String>::new());
    for widening in [
        "name = \"agent\"\n",
        "name = \"agent\"\nkind = \"task\"\n",
        "name = \"agent\"\nkind = \"character\"\n",
        "name = \"agent\"\nkind = \"agent\"\nmany = true\n",
    ] {
        let problem = only_problem(vec![character(), scene(), narrowing(widening)]);
        assert!(
            problem.contains("links more widely"),
            "{widening}: {problem}"
        );
    }
}

#[test]
fn a_kind_that_does_not_fit_is_left_out_with_why() {
    let named_like_core = KindDef {
        name: "Mine".to_string(),
        ..bare(PANEL)
    };
    assert!(only_problem(vec![named_like_core]).contains("another kind has its id"));
    let twice = only_problem(vec![bare("note"), bare("note")]);
    assert_eq!(
        twice,
        "the kind \"note\" can't be used: another kind has its id"
    );
    let nameless = KindDef {
        name: String::new(),
        ..bare("note")
    };
    assert!(only_problem(vec![nameless]).ends_with("it has no name"));
    let extends_project = KindDef {
        extends: Some(id("note")),
        ..bare("memo")
    };
    let problem = only_problem(vec![bare("note"), extends_project]);
    assert!(
        problem.contains("it extends \"note\", which is not a core kind"),
        "{problem}"
    );
    let unknown_link = only_problem(vec![character()]);
    assert_eq!(
        unknown_link,
        "the kind \"character\" can't be used: its ref \"scenes\" links to scene, which is not \
         a kind here"
    );
}

#[test]
fn a_kind_linking_to_a_kind_that_was_left_out_is_left_out_too() {
    let mut broken_scene = scene();
    broken_scene.name = String::new();
    let (catalog, problems) = build(vec![character(), broken_scene]);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].contains("\"scene\""), "{problems:?}");
    assert!(problems[1].contains("\"character\""), "{problems:?}");
    assert_eq!(catalog.get("character"), None);

    let mut first = bare("first");
    first.refs.push(RefDef {
        name: "next".to_string(),
        kind: Some(id("second")),
        many: false,
        description: String::new(),
        filter: ItemFilter::default(),
    });
    let mut second = bare("second");
    second.refs.push(RefDef {
        name: "next".to_string(),
        kind: Some(id("third")),
        many: false,
        description: String::new(),
        filter: ItemFilter::default(),
    });
    let (catalog, problems) = build(vec![first, second]);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(catalog.kinds().len(), CORE_KINDS.len());
}

#[test]
fn fields_are_checked_against_the_kind_and_the_kind_it_extends() {
    let mut level = kind(
        r#"
id = "level"
name = "Level"
extends = "collection"
fields = { type = "object", properties = { difficulty = { type = "integer" } } }
"#,
    );
    let (catalog, problems) = build(vec![level.clone()]);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(
        catalog.field_errors("level", &json!({"title": "One", "difficulty": 2})),
        vec![]
    );
    let errors = catalog.field_errors("level", &json!({"title": 1, "difficulty": "hard"}));
    let pointers: Vec<&str> = errors.iter().map(|e| e.pointer.as_str()).collect();
    assert_eq!(pointers, ["/title", "/difficulty"]);
    assert_eq!(catalog.field_errors("nope", &json!(1)), vec![]);
    // The same, as a person is told them: by the field's name on its
    // form, in words, each place once.
    assert_eq!(
        catalog.plain_field_errors("level", &json!({"title": 1, "difficulty": "hard"})),
        [
            "Title: This needs to be text.",
            "Difficulty: This needs to be a whole number."
        ]
    );
    assert_eq!(
        catalog.plain_field_errors("level", &json!("not fields")),
        ["This value doesn't fit here."]
    );
    assert_eq!(
        catalog.plain_field_errors("nope", &json!(1)),
        Vec::<String>::new()
    );
    level.extends = None;
    level.fields = None;
    let (catalog, _) = build(vec![level]);
    assert_eq!(catalog.field_errors("level", &json!({"title": 1})), vec![]);
}

#[test]
fn a_project_s_mime_rows_layer_over_the_registry() {
    let rows: toml::Table = toml::from_str(
        r#"
["application/x-level+json"]
family = "document"
text = true
extensions = ["level"]
"#,
    )
    .unwrap();
    let registry = project_registry(&MimeRegistry::builtin(), &rows).unwrap();
    let level = registry.from_extension("level").unwrap();
    assert_eq!(level.as_str(), "application/x-level+json");
    assert_eq!(registry.info(&level).source, PROJECT_MIME_SOURCE);
    let bad: toml::Table = toml::from_str("[png]\nfamily = \"image\"\n").unwrap();
    assert!(project_registry(&MimeRegistry::builtin(), &bad).is_err());
}

#[test]
fn leviath_s_mime_rows_layer_over_the_built_in_ones() {
    use leviath_core::mime::TokenRule;
    use leviath_core::mime::registry::MimeRow;

    let level = MimeRow {
        family: Some("document".to_string()),
        text: Some(true),
        tokens: Some(TokenRule::PerByte(0.25)),
        extensions: Some(vec!["level".to_string()]),
        ..MimeRow::default()
    };
    let wav = MimeRow {
        text: Some(false),
        ..MimeRow::default()
    };
    let rows = BTreeMap::from([
        ("application/x-level".to_string(), level),
        ("audio/wav".to_string(), wav),
    ]);
    let registry = leviath_registry(&rows).unwrap();
    let found = registry.from_extension("level").unwrap();
    assert_eq!(found.as_str(), "application/x-level");
    let info = registry.info(&found);
    assert_eq!(
        (info.family.as_str(), info.source.as_str()),
        ("document", LEVIATH_MIME_SOURCE)
    );
    // A row Leviath doesn't list keeps the built-in one.
    let png = registry.info(&MimeType::parse("image/png").unwrap());
    assert!(!png.text);
    assert_eq!(png.source, "builtin");
    let project: toml::Table = toml::from_str("[\"audio/wav\"]\nfamily = \"speech\"\n").unwrap();
    let layered = project_registry(&registry, &project).unwrap();
    let wav = layered.info(&MimeType::parse("audio/wav").unwrap());
    assert_eq!((wav.family.as_str(), wav.text), ("speech", false));
    let bad = BTreeMap::from([("png".to_string(), MimeRow::default())]);
    assert!(leviath_registry(&bad).is_err());
}

#[test]
fn a_kind_ref_names_its_kind_s_slots_and_the_one_a_file_fills() {
    let shot = kind(
        r#"
id = "shot"
name = "Shot"

[[parts]]
name = "frame"
accepts = ["image/*"]

[[parts]]
name = "clip"
accepts = ["video/*"]
"#,
    );
    let (catalog, problems) = build(vec![shot]);
    assert_eq!(problems, Vec::<String>::new());
    let whole = KindRef {
        kind: id("shot"),
        slot: None,
    };
    let names =
        |r: &KindRef| -> Vec<String> { r.slots(&catalog).iter().map(|s| s.name.clone()).collect() };
    assert_eq!(names(&whole), vec!["frame", "clip"]);
    let png = MimeType::parse("image/png").unwrap();
    let mp4 = MimeType::parse("video/mp4").unwrap();
    let wav = MimeType::parse("audio/wav").unwrap();
    assert_eq!(whole.slot_for(&catalog, &mp4).unwrap().name, "clip");
    assert_eq!(whole.slot_for(&catalog, &wav), None);
    let frame = KindRef {
        kind: id("shot"),
        slot: Some("frame".to_owned()),
    };
    assert_eq!(names(&frame), vec!["frame"]);
    assert_eq!(frame.slot_for(&catalog, &png).unwrap().name, "frame");
    assert_eq!(frame.slot_for(&catalog, &mp4), None);
    let unknown = KindRef {
        kind: id("nope"),
        slot: None,
    };
    assert_eq!(names(&unknown), Vec::<String>::new());
    assert_eq!(whole.to_string(), "shot");
    assert_eq!(frame.to_string(), "shot.frame");
    let text = toml::to_string(&frame).unwrap();
    assert_eq!(toml::from_str::<KindRef>(&text).unwrap(), frame);
    assert!(!toml::to_string(&whole).unwrap().contains("slot"));
}

#[test]
fn a_slot_says_what_its_pictures_look_like_by_its_contract() {
    let def: KindDef = toml::from_str(
        "id = \"sprite\"\nname = \"Sprite\"\n[[parts]]\nname = \"frame\"\n\
         accepts = [\"image/*\"]\ncontract = \"image@1\"\n\
         spec = { width = 64, height = 32, alpha = true, pixel_art = true }\n\
         [[parts]]\nname = \"photo\"\naccepts = [\"image/*\"]\n",
    )
    .unwrap();
    let spec = def.parts[0].image().unwrap();
    assert_eq!(spec.size(), (64, 32));
    assert_eq!(
        spec.describe(),
        "64x32 pixels, pixel art, transparent background"
    );
    assert_eq!(def.parts[1].image(), None);
    assert!(def.parts.iter().all(|slot| slot.check().is_ok()));
    // It round-trips, leaving out what is not set.
    let text = toml::to_string(&def).unwrap();
    assert_eq!(toml::from_str::<KindDef>(&text).unwrap(), def);
    assert!(!text.contains("spec = {}"), "{text}");
}

#[test]
fn an_image_size_must_be_within_the_contract() {
    let slot = PartSlot {
        name: "frame".to_owned(),
        accepts: vec!["image/*".to_owned()],
        many: false,
        description: String::new(),
        purpose: None,
        contract: Some(ContractRef::current(Contract::Image)),
        spec: json!({"width": 0, "height": 8})
            .as_object()
            .cloned()
            .unwrap(),
    };
    let error = slot.check().unwrap_err();
    assert!(error.contains("/spec/width"), "{error}");
}

#[test]
fn a_kinds_view_schema_shows_its_links_as_item_pickers() {
    // A link to many: a list of pickers, after the fields in order.
    let mut character = character();
    character.fields = Some(json!({
        "type": "object",
        "properties": {"name": {"type": "string"}},
        "x-order": ["name"]
    }));
    let schema = character.view_schema().unwrap();
    assert_eq!(
        schema["properties"]["scenes"],
        json!({"type": "array", "items": {"type": "string", "format": "ref:scene"},
               "x-link": true})
    );
    assert_eq!(schema["x-order"], json!(["name", "scenes"]));
    // A link the order names already stays where it is.
    character.fields.as_mut().unwrap()["x-order"] = json!(["scenes", "name"]);
    let schema = character.view_schema().unwrap();
    assert_eq!(schema["x-order"], json!(["scenes", "name"]));
    // A link to one, described; one to any kind; a field of the same name
    // wins.
    let mut level = bare("level");
    let link = |name: &str, kind: Option<KindId>, description: &str| RefDef {
        name: name.into(),
        kind,
        many: false,
        description: description.into(),
        filter: ItemFilter::default(),
    };
    level.refs = vec![
        link("tileset", Some(id("tileset")), "The tile set"),
        link("anything", None, ""),
        link("title", None, ""),
    ];
    level.fields = Some(json!({"properties": {"title": {"type": "string"}}}));
    let schema = level.view_schema().unwrap();
    assert_eq!(
        schema["properties"]["tileset"],
        json!({"type": "string", "format": "ref:tileset", "x-link": true,
               "description": "The tile set"})
    );
    assert_eq!(schema["properties"]["anything"]["format"], json!("ref:"));
    assert_eq!(schema["properties"]["title"], json!({"type": "string"}));
    // With no fields, the links alone; with no links, the fields as they
    // are; fields that are not an object, or whose properties are not, as
    // they are.
    level.fields = None;
    assert_eq!(level.view_schema().unwrap()["type"], json!("object"));
    assert_eq!(bare("plain").view_schema(), None);
    level.fields = Some(json!(true));
    assert_eq!(level.view_schema(), Some(json!(true)));
    level.fields = Some(json!({"properties": 3}));
    assert_eq!(level.view_schema(), Some(json!({"properties": 3})));
}

#[test]
fn a_field_is_labelled_by_its_title_else_its_name_in_words() {
    let mut hero = character();
    hero.fields = Some(json!({"type": "object", "properties": {
        "name": {"type": "string", "title": "Full name"},
        "move_speed": {"type": "number"},
    }}));
    let mut loose = bare("loose");
    loose.fields = Some(json!({"type": "object"}));
    let (catalog, problems) = build(vec![hero, scene(), bare("plain"), loose]);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(catalog.field_label("character", "name"), "Full name");
    assert_eq!(catalog.field_label("character", "move_speed"), "Move speed");
    assert_eq!(catalog.field_label("character", "age"), "Age");
    // A kind's own fields first, then those of the kind it extends.
    assert_eq!(catalog.field_label("scene", "truncated"), "Truncated");
    assert_eq!(catalog.field_label("plain", "hit_points"), "Hit points");
    assert_eq!(catalog.field_label("nothing", "hp"), "Hp");
    assert_eq!(catalog.field_label("loose", "max_hp"), "Max hp");
}

#[test]
fn a_named_piece_is_a_file_of_the_item_in_the_folder_of_the_part() {
    let layout = Layout::new("art/cards", DEFAULT_LAYOUT_FILE);
    let path = layout
        .named_path_for("spring", "cards", "cover", "png")
        .unwrap();
    assert_eq!(path.as_str(), "art/cards/spring-cover.png");
    let dirs = Layout::new("art/cards", "{id}/{slot}.{ext}");
    let path = dirs
        .named_path_for("spring", "cards", "back", "jpg")
        .unwrap();
    assert_eq!(path.as_str(), "art/cards/spring/spring-back.jpg");
    // A layout that can't name a file says so.
    let outside = Layout::new("../out", DEFAULT_LAYOUT_FILE);
    assert!(
        outside
            .named_path_for("spring", "cards", "cover", "png")
            .is_err()
    );
}

#[test]
fn the_command_kind_says_a_declared_fails_on_is_the_only_criterion() {
    let kinds = core_kinds();
    let command = kinds
        .iter()
        .find(|kind| kind.id.as_str() == COMMAND)
        .unwrap();
    let fields = command.fields.as_ref().unwrap();
    let said = fields["properties"]["fails_on"]["description"]
        .as_str()
        .unwrap();
    assert!(
        said.contains("Declared, these are the only lines that count"),
        "{said}"
    );
}

#[test]
fn a_kind_names_its_fields_unless_it_takes_more() {
    let open = kind(
        r#"
id = "bag"
name = "Bag"
fields = { type = "object", properties = { name = { type = "string" } }, additionalProperties = true }
"#,
    );
    let shut = kind(
        r#"
id = "tag"
name = "Tag"
fields = { type = "object", properties = { label = { type = "string" }, mood = { type = "string" } }, additionalProperties = false }
"#,
    );
    let (catalog, problems) = build(vec![character(), scene(), open, shut, bare("blank")]);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(catalog.field_names("character"), Some(vec!["name".into()]));
    assert_eq!(
        catalog.field_names("tag"),
        Some(vec!["label".into(), "mood".into()])
    );
    // More allowed, nothing said, or no such kind: nothing is closed.
    assert_eq!(catalog.field_names("bag"), None);
    assert_eq!(catalog.field_names("blank"), None);
    assert_eq!(catalog.field_names("ghost"), None);
    let given = |value: serde_json::Value| value.as_object().unwrap().clone();
    let now = given(json!({"title": "A", "mood": "calm", "zzz": 1}));
    // A title-like word is pointed at the kind's own, a close spelling at
    // its field, and a stranger only gets the list.
    assert_eq!(
        catalog.unknown_fields("tag", &now, None),
        [
            "its field \"title\" is not a field of a tag, which calls it \"label\" \
             (its fields are label, mood)",
            "its field \"zzz\" is not a field of a tag (its fields are label, mood)",
        ]
    );
    let near = given(json!({"moood": "calm"}));
    assert_eq!(
        catalog.unknown_fields("tag", &near, None),
        ["its field \"moood\" is not a field of a tag \
          (its fields are label, mood; did you mean \"mood\"?)"]
    );
    // What the item held already, as it was, is not judged again.
    let held = given(json!({"title": "A", "zzz": 1}));
    assert_eq!(catalog.unknown_fields("tag", &held, Some(&held)).len(), 0);
    let changed = given(json!({"title": "B", "zzz": 1}));
    assert_eq!(
        catalog.unknown_fields("tag", &changed, Some(&held)).len(),
        1
    );
    assert!(catalog.unknown_fields("bag", &now, None).is_empty());
}

#[test]
fn a_kind_extending_a_core_kind_names_the_fields_of_both() {
    let doc = kind(
        r#"
id = "doc"
name = "Doc"
extends = "file"
fields = { type = "object", properties = { name = { type = "string" }, summary = { type = "string" } } }
"#,
    );
    let (catalog, problems) = build(vec![doc]);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(
        catalog.field_names("doc"),
        Some(
            ["name", "summary", "path", "size", "text", "truncated"]
                .map(String::from)
                .to_vec()
        )
    );
}

#[test]
fn a_kind_lists_the_fields_that_take_one_of_a_fixed_set_of_values() {
    let tune = kind(
        r#"
id = "tune"
name = "Tune"
extends = "file"
fields = { type = "object", properties = { name = { type = "string" }, mood = { type = "string", enum = ["calm", "tense"] }, rank = { type = "integer", enum = [1, 2] }, tempo = { type = "string", enum = ["slow", "fast"], default = "slow" } } }
"#,
    );
    let (catalog, problems) = build(vec![tune, bare("blank")]);
    assert_eq!(problems, Vec::<String>::new());
    let choice = |name: &str, values: &[&str]| ChoiceField {
        name: name.to_owned(),
        values: values.iter().map(|value| (*value).to_owned()).collect(),
        several: false,
    };
    // By name, not as declared; a number is listed as text; a field
    // listing no values is no choice.
    assert_eq!(
        catalog.choice_fields("tune"),
        [
            choice("mood", &["calm", "tense"]),
            choice("rank", &["1", "2"]),
            choice("tempo", &["slow", "fast"]),
        ]
    );
    assert!(catalog.choice_fields("blank").is_empty());
    assert!(catalog.choice_fields("ghost").is_empty());
    // A field the item holds, or the kind defaults, is not left empty.
    let given = |value: serde_json::Value| value.as_object().unwrap().clone();
    let left = |fields| catalog.choices_left_empty("tune", &fields);
    assert_eq!(
        left(given(json!({"name": "A"}))),
        [
            choice("mood", &["calm", "tense"]),
            choice("rank", &["1", "2"])
        ]
    );
    assert_eq!(
        left(given(json!({"mood": "calm", "rank": null, "tempo": null}))),
        [choice("rank", &["1", "2"])]
    );
    assert!(left(given(json!({"mood": "calm", "rank": 2}))).is_empty());
}

#[test]
fn choice_fields_come_by_name_with_the_kinds_own_first_and_its_own_winning() {
    // Declared out of alphabetical order: a schema's properties are read
    // by name.
    let zine = kind(
        r#"
id = "zine"
name = "Zine"
extends = "file"
fields = { type = "object", properties = { zeta = { type = "string", enum = ["z"] }, alpha = { type = "string", enum = ["a"] }, text = { type = "string", enum = ["own", "mine"] } } }
"#,
    );
    let (catalog, problems) = build(vec![zine]);
    assert_eq!(problems, Vec::<String>::new());
    let names: Vec<String> = catalog
        .choice_fields("zine")
        .into_iter()
        .map(|choice| choice.name)
        .collect();
    assert_eq!(names, ["alpha", "text", "zeta"]);
    // A field the kind and the kind it extends both declare is named once,
    // with the kind's own values, and a field only the parent has follows.
    // The command kind lists its `category` as an enum.
    let runner = kind(
        r#"
id = "runner"
name = "Runner"
extends = "command"
fields = { type = "object", properties = { category = { type = "string", enum = ["own", "mine"] } } }
"#,
    );
    let (both, problems) = build(vec![runner]);
    assert_eq!(problems, Vec::<String>::new());
    let found = both.choice_fields("runner");
    let own: Vec<&ChoiceField> = found.iter().filter(|c| c.name == "category").collect();
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].values, ["own", "mine"]);
    assert_eq!(found[0].name, "category");
}

#[test]
fn a_list_of_fixed_values_is_a_choice_and_an_empty_list_or_a_null_is_no_value() {
    // Built from JSON: TOML has no null.
    let gear: KindDef = serde_json::from_value(json!({
        "id": "gear",
        "name": "Gear",
        "fields": {"type": "object", "properties": {
            "tags": {"type": "array", "items": {"type": "string", "enum": ["fast", "small"]}},
            "grade": {"type": ["string", "null"], "enum": ["a", null, "b"]},
            "mood": {"type": "string", "enum": ["calm"], "default": "calm"},
            "size": {"type": ["string", "null"], "enum": ["s", "m"], "default": null},
            "plain": {"type": "array", "items": {"type": "string"}},
            "via": {"oneOf": [{"type": "string", "enum": ["x"]}]}
        }}
    }))
    .unwrap();
    let (catalog, problems) = build(vec![gear]);
    assert_eq!(problems, Vec::<String>::new());
    let found = catalog.choice_fields("gear");
    let seen: Vec<(&str, &[String], bool)> = found
        .iter()
        .map(|choice| {
            (
                choice.name.as_str(),
                choice.values.as_slice(),
                choice.several,
            )
        })
        .collect();
    // A null listed in an enum is not a value; a list with no values
    // listed, and an enum reached through oneOf, are not choices.
    assert_eq!(
        seen,
        [
            ("grade", &["a".to_owned(), "b".to_owned()][..], false),
            ("mood", &["calm".to_owned()][..], false),
            ("size", &["s".to_owned(), "m".to_owned()][..], false),
            ("tags", &["fast".to_owned(), "small".to_owned()][..], true),
        ]
    );
    let given = |value: serde_json::Value| value.as_object().unwrap().clone();
    let left = |fields| -> Vec<String> {
        catalog
            .choices_left_empty("gear", &fields)
            .into_iter()
            .map(|choice| choice.name)
            .collect()
    };
    // A null default is no value; the default of mood is one.
    assert_eq!(left(given(json!({}))), ["grade", "size", "tags"]);
    assert_eq!(left(given(json!({"tags": []}))), ["grade", "size", "tags"]);
    let full = given(json!({"tags": ["fast"], "grade": "a", "size": "m"}));
    assert!(left(full).is_empty());
}

#[test]
fn a_spelling_guess_is_asked_not_stated_and_a_containing_word_is_one() {
    let (catalog, _) = build(vec![kind(
        r#"
id = "clip"
name = "Clip"
fields = { type = "object", properties = { subtitle = { type = "string" } } }
"#,
    )]);
    let given = json!({"title": "A"}).as_object().unwrap().clone();
    // `title` is a naming word, but the kind has no such field: it is only
    // near `subtitle`.
    let said = catalog.unknown_fields("clip", &given, None);
    assert_eq!(
        said,
        [
            "its field \"title\" is not a field of a clip (its fields are subtitle; \
          did you mean \"subtitle\"?)"
        ]
    );
}

#[test]
fn a_kind_with_no_fields_of_its_own_is_open_whatever_its_parts_specs_add() {
    let (catalog, problems) = build(vec![kind(
        r#"
id = "level"
name = "Level"
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 16, height = 16 }
"#,
    )]);
    assert_eq!(problems, Vec::<String>::new());
    // The kind got a fields schema of its spec fields alone.
    assert!(catalog.get("level").unwrap().fields.is_some());
    assert_eq!(catalog.field_names("level"), None);
    // With a field of its own, it closes, and the spec fields count as named.
    let (catalog, _) = build(vec![kind(
        r#"
id = "level"
name = "Level"
fields = { type = "object", properties = { title = { type = "string" } } }
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 16, height = 16 }
"#,
    )]);
    let names = catalog.field_names("level").unwrap();
    assert!(
        names.contains(&"title".to_owned()) && names.len() > 1,
        "{names:?}"
    );
}

#[test]
fn a_schema_that_composes_others_does_not_close_its_kind() {
    for word in ["allOf", "anyOf", "oneOf"] {
        let text = format!(
            "id = \"mix\"\nname = \"Mix\"\nfields = {{ type = \"object\", properties = {{ name = {{ type = \"string\" }} }}, {word} = [{{ properties = {{ extra = {{ type = \"string\" }} }} }}] }}\n"
        );
        let (catalog, problems) = build(vec![kind(&text)]);
        assert_eq!(problems, Vec::<String>::new(), "{word}");
        assert_eq!(catalog.field_names("mix"), None, "{word}");
    }
}
