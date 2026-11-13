use polywright_core::capability::{ContentNeed, Direction, ModelInfo, ModelRoute};
use serde_json::json;

use super::*;

fn need(mime: &str, direction: Direction) -> ContentNeed {
    ContentNeed {
        purpose: None,
        mime: mime.to_string(),
        direction,
        why: String::new(),
    }
}

#[test]
fn content_types_read_as_what_they_are() {
    let cases = [
        ("model/obj", "3D models (.obj)"),
        ("Model/OBJ; charset=x", "3D models (.obj)"),
        ("model/gltf-binary", "3D models (.glb)"),
        ("model/gltf+json", "3D models (.gltf)"),
        ("image/png", "images (.png)"),
        ("image/jpeg", "images (.jpg)"),
        ("image/svg+xml", "images (.svg)"),
        ("image/*", "images"),
        ("audio/x-wav", "audio (.wav)"),
        ("video/mp4", "video (.mp4)"),
        ("text/plain", "text (.txt)"),
        ("text/markdown", "text (.md)"),
        ("font/woff2", "fonts (.woff2)"),
        ("application/pdf", "PDF documents"),
        ("application/vnd.ms-excel", "files (.ms-excel)"),
        ("*/*", "any content"),
        ("model", "3D models"),
        ("application/", "files"),
    ];
    for (mime, name) in cases {
        assert_eq!(content_name(mime), name, "{mime}");
    }
}

#[test]
fn needs_read_as_sentences() {
    let obj = need("model/obj", Direction::Read);
    let png = need("image/png", Direction::Write);
    let images = need("image/*", Direction::Read);
    assert_eq!(need_phrase(&obj), "Reads 3D models (.obj)");
    assert_eq!(need_phrase(&png), "Makes images (.png)");
    assert_eq!(
        needs_title(&[obj.clone(), png.clone()]),
        "Needs a model that can read 3D models (.obj) and make images (.png)"
    );
    assert_eq!(needs_title(&[]), "Needs a model for this task");
    // What media is for is said for a need to make it, never to read it.
    let mut song = need("audio/*", Direction::Write);
    song.purpose = Some("sound_effect".to_string());
    assert_eq!(
        needs_title(std::slice::from_ref(&song)),
        "Needs a model that can make audio for sound effect"
    );
    song.direction = Direction::Read;
    assert_eq!(needs_title(&[song]), "Needs a model that can read audio");
    assert_eq!(
        files_phrase(&[obj, png, images]),
        "reads .obj files and makes .png files and reads images"
    );
    assert_eq!(files_phrase(&[]), "fits this task");
    assert_eq!(
        files_phrase(&[need("model", Direction::Read)]),
        "reads 3D models"
    );
}

#[test]
fn stages_and_sentences_start_with_a_capital() {
    assert_eq!(stage_name("generate"), "Generate stage");
    assert_eq!(stage_name("plan_sounds"), "Plan sounds stage");
    assert_eq!(stage_name("mix-down"), "Mix down stage");
    assert_eq!(stage_name(""), " stage");
    assert_eq!(sentence("no model"), "No model");
    assert_eq!(sentence(""), "");
}

#[test]
fn tools_and_permissions_read_as_what_the_specialist_may_do() {
    let coder = json!({
        "tool_permissions": {"read_file": "allow", "edit_file": "ask", "shell": "ask", "bash": "deny"},
        "stages": [
            {"name": "plan", "tools": ["read_file", "list_dir", "context_read", "shell"]},
            {"name": "build", "tools": ["edit_file", "write_file", "shell", "bash", "submit_output"],
             "tool_permissions": {"write_file": "ask"}},
            {"name": "look", "tools": ["web_search", "system_info", "mystery", 3]}
        ]
    });
    assert_eq!(
        tools(&coder)[..2],
        [
            ("read_file".to_string(), "allow".to_string()),
            ("list_dir".to_string(), "allow".to_string()),
        ]
    );
    assert_eq!(
        abilities(&coder),
        "Reads files · searches the web · checks your system · uses other tools · \
         runs shell commands and edits files only with your approval"
    );
    // A phrase it may do freely through one tool is not also asked.
    let mixed = json!({"stages": [{"tools": ["write_file"], "tool_permissions": {"write_file": "allow"}},
                                  {"tools": ["edit_file"], "tool_permissions": {"edit_file": "ask"}}]});
    assert_eq!(abilities(&mixed), "Edits files");
    let asks = json!({"tool_permissions": {"shell": "ask"}, "stages": [{"tools": ["shell"]}]});
    assert_eq!(
        abilities(&asks),
        "Runs shell commands only with your approval"
    );
    assert_eq!(abilities(&json!(null)), "Uses no tools");
    assert_eq!(
        abilities(&json!({"stages": [{"tools": ["submit_output"]}]})),
        "Uses no tools"
    );
}

#[test]
fn services_models_and_links_read_by_name() {
    assert_eq!(service_name("openai").as_deref(), Some("OpenAI"));
    assert_eq!(service_name("gemini").as_deref(), Some("Google"));
    assert_eq!(service_name("codex").as_deref(), Some("ChatGPT (OpenAI)"));
    assert_eq!(
        service_name("acme-mesh__ai").as_deref(),
        Some("Acme Mesh Ai")
    );
    assert_eq!(
        service_name("meta"),
        None,
        "a hidden provider is never named"
    );
    let mut route = ModelRoute {
        provider: "anthropic".to_string(),
        model: "claude-sonnet".to_string(),
    };
    assert_eq!(route_text(&route), "claude-sonnet · Anthropic");
    route.provider = "meta".to_string();
    assert_eq!(route_text(&route), "claude-sonnet");
    let mut model = ModelInfo {
        provider: "openai".to_string(),
        model: "gpt-4o".to_string(),
        display_name: None,
        input_types: Vec::new(),
        output_types: Vec::new(),
        supports_tools: true,
        context_window: None,
        configured: false,
        pricing: None,
    };
    assert_eq!(model_label(&model), "gpt-4o");
    model.display_name = Some("GPT-4o".to_string());
    assert_eq!(model_label(&model), "GPT-4o");
    assert_eq!(host("https://www.openrouter.ai/docs?x#y"), "openrouter.ai");
    assert_eq!(host("example.com/a"), "example.com");
    assert_eq!(
        source_label("https://www.openrouter.ai/models?input=obj"),
        "openrouter.ai/models"
    );
    assert_eq!(source_label("https://meshwise.dev/"), "meshwise.dev");
    assert_eq!(source_label("https://meshwise.dev"), "meshwise.dev");
}

#[test]
fn a_model_listed_pinned_and_bare_reads_as_one_model_by_its_bare_name() {
    let graph = json!({"stages": [
        {"name": "plan", "model": {"models": [
            {"provider": "meta", "model": "muse-spark-1.3"},
            {"model": "muse-spark-1.3"}
        ]}},
        {"name": "render", "model": {"models": [{"provider": "openai", "model": "gpt-image-2"}]}},
        {"name": "odd", "model": {"models": [
            {"provider": "meta", "model": "muse-spark-1.3"},
            {"model": "claude-opus-5"}
        ]}},
        {"name": "bare"},
        {"name": "edit", "model": {"models": [], "allow_user_default": false}},
        {"name": "empty", "model": {"models": []}},
        {"name": "dig", "clarity": "open", "model": {"models": [{"model": "muse-spark-1.3"}]}},
        {"name": "think", "clarity": "by_task", "model": {"models": [{"model": "muse-spark-1.3"}]}},
        {"name": "do", "clarity": "defined", "model": {"models": [{"model": "muse-spark-1.3"}]}}
    ]});
    assert_eq!(
        stage_lines(&graph),
        vec![
            "plan: muse-spark-1.3".to_string(),
            "render: gpt-image-2".to_string(),
            "odd: muse-spark-1.3, claude-opus-5".to_string(),
            "bare: no model named".to_string(),
            "edit: picked for each task".to_string(),
            "empty: no model named".to_string(),
            "dig: muse-spark-1.3 (open work: the open role's models)".to_string(),
            "think: muse-spark-1.3 (the open role's models for an ambiguous task)".to_string(),
            "do: muse-spark-1.3".to_string(),
        ]
    );
}

#[test]
fn a_region_reads_as_its_kind_budget_and_reason() {
    let region = |name: &str, kind: &str, budget: &str, reason: &str, on_continue| RegionChoice {
        name: name.to_string(),
        kind: kind.to_string(),
        budget: budget.to_string(),
        reason: reason.to_string(),
        on_continue,
    };
    let lines = region_lines(&[
        region(
            "brief",
            "pinned",
            "5%",
            "the plan every stage follows",
            Some(Continuation::Keep),
        ),
        region(
            "run_output",
            "temporary",
            "8%",
            "",
            Some(Continuation::Clear),
        ),
        region(
            "conversation",
            "compacting",
            "",
            "old turns may go",
            Some(Continuation::Compact),
        ),
        region("task", "pinned", "2%", "", None),
        region("bare", "", "", "", None),
    ]);
    assert_eq!(
        lines,
        [
            "brief: pinned, 5% (the plan every stage follows; keeps when continued)",
            "run_output: temporary, 8% (clears when continued)",
            "conversation: compacting (old turns may go; compacts when continued)",
            "task: pinned, 2%",
            "bare: ",
        ]
    );
    assert!(region_lines(&[]).is_empty());
}
