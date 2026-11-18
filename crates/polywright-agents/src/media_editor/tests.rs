use super::*;

/// The names of `graph`'s regions.
fn regions(graph: &Value) -> Vec<&str> {
    graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|region| region["name"].as_str())
        .collect()
}

/// `graph`'s region `name`.
fn region<'a>(graph: &'a Value, name: &str) -> &'a Value {
    let all = graph["layout"]["regions"].as_array().unwrap();
    all.iter().find(|region| region["name"] == name).unwrap()
}

#[test]
fn the_editor_runs_on_the_models_it_is_given_bare_and_takes_and_makes_the_file_s_type() {
    let models = [
        "gpt-image-1".to_string(),
        "nano-banana-pro-preview".to_string(),
    ];
    let editor = media_editor(&models, "image/png");
    assert_eq!(editor.id, MEDIA_EDITOR_ID);
    assert_eq!(editor.name, "Media editor");
    assert!(!editor.read_only);
    let graph = &editor.graph;
    assert_eq!(graph["entry"], "edit");
    let stage = &graph["stages"][0];
    assert_eq!(graph["stages"].as_array().unwrap().len(), 1);
    assert_eq!(
        stage["model"]["models"],
        json!([{"model": "gpt-image-1"}, {"model": "nano-banana-pro-preview"}])
    );
    assert_eq!(stage["model"]["allow_user_default"], false);
    assert!(!stage["model"].to_string().contains("provider"));
    assert_eq!(stage["mode"], "output");
    assert_eq!(stage["tools"], json!(["submit_output"]));
    assert_eq!(stage["output_routing"], json!({"image/*": MADE}));
    assert_eq!(
        stage["output"]["artifacts"],
        json!([{
            "name": "image",
            "mime_type": "image/*",
            "required": true,
            "description": "The changed image file.",
        }])
    );
    assert!(stage["max_iterations"].as_u64().is_some_and(|cap| cap <= 2));
    // It writes, reads and runs nothing itself.
    for tool in [
        "read_file",
        "write_file",
        "edit_file",
        "shell",
        "bash",
        "context_export",
    ] {
        assert_eq!(graph["tool_permissions"][tool], "deny", "{tool}");
    }
    // Every input is bound to a region it has, and the file has its own.
    let names = regions(graph);
    let inputs: Vec<&str> = graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| {
            let bound = input["binds"][0]["region"].as_str().unwrap();
            assert!(names.contains(&bound), "{bound}");
            input["name"].as_str().unwrap()
        })
        .collect();
    for input in [
        "task",
        "request",
        "autonomy",
        "items",
        "project",
        "constraints",
    ] {
        assert!(inputs.contains(&input), "{input}");
    }
    assert_eq!(graph["inputs"][0]["required"], true);
    assert_eq!(
        region(graph, ATTACHMENTS_REGION)["accepts"],
        json!(["image/png"])
    );
    assert_eq!(region(graph, MADE)["accepts"], json!(["image/*"]));
}

#[test]
fn a_sound_narrows_the_editor_to_sound() {
    let editor = media_editor(&["acme-sound-1".to_string()], "audio/wav");
    let stage = &editor.graph["stages"][0];
    assert_eq!(stage["output_routing"], json!({"audio/*": MADE}));
    assert_eq!(stage["output"]["artifacts"][0]["mime_type"], "audio/*");
    assert_eq!(
        region(&editor.graph, ATTACHMENTS_REGION)["accepts"],
        json!(["audio/wav"])
    );
}

#[test]
fn as_it_ships_it_is_a_dispatchable_built_in_taking_every_medium() {
    let catalog = crate::catalog();
    let shipped = catalog.specialist(MEDIA_EDITOR_ID).expect("dispatchable");
    assert_eq!(*shipped, super::shipped());
    let stage = &shipped.graph["stages"][0];
    for medium in ["image/*", "audio/*", "video/*"] {
        assert_eq!(stage["output_routing"][medium], MADE, "{medium}");
    }
    let accepts = &region(&shipped.graph, ATTACHMENTS_REGION)["accepts"];
    assert_eq!(*accepts, json!(["image/*", "audio/*", "video/*"]));
    // It names no model: its models are picked for each file, so it is
    // never installed in Leviath, and runs only narrowed to one file.
    assert_eq!(stage["model"]["models"], json!([]));
    assert!(shipped.models_per_task());
    let installed = catalog.blueprints(polywright_backend::VERSION);
    assert!(
        !installed
            .iter()
            .any(|blueprint| blueprint.specialist == MEDIA_EDITOR_ID)
    );
    assert!(!installed.is_empty());
    assert_eq!(edited_type(&shipped.graph), None);
}

#[test]
fn the_type_an_editor_takes_is_the_one_it_was_narrowed_to() {
    let editor = media_editor(&["gpt-image-1".to_string()], "image/png");
    assert!(!editor.models_per_task());
    assert_eq!(edited_type(&editor.graph).as_deref(), Some("image/png"));
    // Any other graph takes no one file's type.
    assert_eq!(edited_type(&json!({})), None);
    assert_eq!(edited_type(&json!({"layout": {"regions": []}})), None);
    let region = |accepts: serde_json::Value| json!({"layout": {"regions": [{"name": ATTACHMENTS_REGION, "accepts": accepts}]}});
    assert_eq!(edited_type(&region(json!(null))), None);
    assert_eq!(edited_type(&region(json!([1]))), None);
    assert_eq!(edited_type(&region(json!(["image/*"]))), None);
}

#[test]
fn what_the_model_makes_is_never_written_over_the_file_it_was_given() {
    // Said on the stage, so the user's own Leviath setting never decides.
    let shipped = super::shipped();
    let per_file = media_editor(&["gpt-image-1".to_string()], "image/png");
    for editor in [shipped, per_file] {
        let output = &editor.graph["stages"][0]["output"];
        assert_eq!(output["overwrite_artifacts"], json!(false));
    }
}
